//! Modifiche. Senza un registro, la sicurezza dipende dall'ordine delle scritture:
//!
//! - i blocchi risultano occupati sul disco prima che una descrizione li indichi;
//! - una descrizione non indica più i blocchi prima che risultino liberi.
//!
//! Dopo un'interruzione restano al massimo blocchi occupati da nessuno, oppure due nomi per il file che si stava
//! spostando.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use nova_vfs::{Disk, Error, Info, Kind, Name, Node};

use crate::blocks::{Area, Chain, Place, Width};
use crate::entry::{ENTRY, Entry, REMOVED, Raw, ShortNames, check_name};
use crate::exfat::{self, Set};
use crate::fat::{self, ENTRIES};
use crate::layout::state_byte;
use crate::{Element, FatFileSystem, Format, Found, ROOT};

/// Elementi spostati che si ricordano, e cartelle esaminate prima di spostarne una.
const MAX_MOVED: usize = 1 << 14;
/// Oltre questo numero di blocchi contare quelli liberi richiederebbe troppo tempo.
const MAX_COUNTED: u32 = 1 << 22;

/// Secondi dal 1970.
pub type Now = fn() -> u64;

#[derive(Default)]
pub(crate) struct Changes {
    /// Assente in sola lettura.
    now: Option<Now>,
    /// Maiuscole del volume, solo con exFAT.
    upper: Vec<u16>,
    /// Il disco dice che il volume non è chiuso, e lo diceva già prima.
    is_open: bool,
    pub(crate) was_open: bool,
    /// Il numero di blocchi liberi è affidabile.
    is_counted: bool,
    /// Il disco ha dato un errore: non si sa che cosa contenga.
    has_failed: bool,
    /// File modificato, la cui descrizione non è ancora sul disco.
    pending: Option<Element>,
    /// Il numero di un elemento indica dove si trovava la prima volta. Se è stato spostato, qui c'è la posizione.
    moved: BTreeMap<Node, Node>,
    /// Il contrario di `moved`.
    nodes: BTreeMap<Node, Node>,
    /// Elementi rimossi ma ancora in uso.
    removed: BTreeMap<Node, Element>,
    /// Dopo una rimozione il disco può mostrare ancora i vecchi nomi.
    is_unflushed: bool,
    /// Cartella in cui si è scritto per ultima, e primo posto che può essere libero.
    place: Option<(Node, u64)>,
}

impl Changes {
    /// Elemento che sul disco non è aggiornato.
    pub(crate) fn element(&self, node: Node) -> Option<Element> {
        let pending = self.pending.filter(|element| element.info.node == node);
        pending.or_else(|| self.removed.get(&node).copied())
    }

    pub(crate) fn position(&self, node: Node) -> Node {
        self.moved.get(&node).copied().unwrap_or(node)
    }

    pub(crate) fn node(&self, position: Node) -> Node {
        self.nodes.get(&position).copied().unwrap_or(position)
    }

    pub(crate) fn is_removed(&self, node: Node) -> bool {
        self.removed.contains_key(&node)
    }

    /// Il numero di questa posizione appartiene ancora a un elemento che non è più qui.
    fn is_taken(&self, position: Node) -> bool {
        self.moved.contains_key(&position) || self.removed.contains_key(&position)
    }

    fn time(&self) -> u64 {
        self.now.map_or(0, |now| now())
    }
}

/// Descrizioni di un elemento, da scrivere con un altro nome.
enum Template {
    Fat(Entry),
    ExFat(Box<Set>),
}

impl<D: Disk> FatFileSystem<D> {
    /// Comincia a usare il filesystem, anche per modificarlo se il disco lo permette.
    pub fn mount_to_change(disk: D, now: Now) -> Result<Self, Error> {
        let mut files = Self::mount(disk)?;
        if files.blocks.disk.is_read_only() {
            return Ok(files);
        }
        let offset = state_byte(files.blocks.area.width);
        let byte = files.blocks.sector(0)?[offset];
        let was_open = byte & files.open_bit() != 0;
        let mut upper = Vec::new();
        let mut is_counted = true;
        match &files.format {
            Format::ExFat(description) => {
                let bitmap = description.bitmap(&mut files.blocks)?;
                let needed = u64::from(files.blocks.area.clusters.div_ceil(8));
                let bitmap = bitmap.filter(|(_, length)| *length >= needed);
                let (chain, _) = bitmap.ok_or(Error::Damaged)?;
                upper = description.upper_case(&mut files.blocks)?;
                files.blocks.use_bitmap(chain);
            }
            Format::Fat(layout) if layout.summary.is_some() && (was_open || files.free == 0) => {
                is_counted = files.blocks.area.clusters <= MAX_COUNTED;
                if is_counted {
                    files.free = fat::count_exactly(&mut files.blocks)?;
                }
            }
            Format::Fat(_) => {}
        }
        files.changes = Changes {
            now: Some(now),
            upper,
            is_open: was_open,
            was_open,
            is_counted,
            ..Changes::default()
        };
        Ok(files)
    }

    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.changes.now.is_none()
    }

    /// Conclude l'uso e rende permanente ogni modifica. Solo dopo il disco si può togliere.
    pub fn unmount(mut self) -> Result<(), Error> {
        if self.is_read_only() || self.changes.has_failed {
            return Ok(());
        }
        let removed: Vec<Node> = self.changes.removed.keys().copied().collect();
        for node in removed {
            self.release_element(node)?;
        }
        self.save_all()
    }

    fn open_bit(&self) -> u8 {
        match self.format {
            Format::Fat(_) => 1,
            Format::ExFat(_) => 1 << 1,
        }
    }

    /// Scrive se il volume è in uso: chi lo trova così lo controlla.
    fn set_open(&mut self, is_open: bool) -> Result<(), Error> {
        let width = self.blocks.area.width;
        let (offset, bit) = (state_byte(width), self.open_bit());
        let old = self.blocks.sector(0)?[offset];
        let new = if is_open { old | bit } else { old & !bit };
        self.blocks.change(0, offset, &[new])?;
        // Windows usa un bit della tabella, che vale uno se il volume è chiuso.
        let closed = match width {
            Width::Bits16 => 1 << 15,
            Width::Bits28 => 1 << 27,
            Width::Bits12 | Width::Bits32 => 0,
        };
        if closed != 0 {
            let old = self.blocks.link(1)?;
            let new = if is_open { old & !closed } else { old | closed };
            self.blocks.set_link(1, new)?;
        }
        self.blocks.write_back()?;
        self.blocks.settle()?;
        self.blocks.flush()?;
        self.changes.is_open = is_open;
        Ok(())
    }

    /// Esegue una modifica, se il volume le permette.
    pub(crate) fn change<T>(
        &mut self,
        action: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.is_read_only() {
            return Err(Error::ReadOnly);
        }
        if self.changes.has_failed {
            return Err(Error::Device);
        }
        let result = if self.changes.is_open {
            action(self)
        } else {
            self.set_open(true).and_then(|()| action(self))
        };
        self.changes.has_failed = matches!(result, Err(Error::Device));
        result
    }

    /// Rende permanenti tutte le modifiche.
    pub(crate) fn save_all(&mut self) -> Result<(), Error> {
        if self.is_read_only() || !self.changes.is_open {
            return Ok(());
        }
        if self.changes.has_failed {
            return Err(Error::Device);
        }
        let result = self.save_all_now();
        self.changes.has_failed = result.is_err();
        result
    }

    fn save_all_now(&mut self) -> Result<(), Error> {
        self.save_pending()?;
        self.blocks.settle()?;
        match &self.format {
            Format::Fat(layout) => {
                if let Some(sector) = layout.summary
                    && crate::layout::free_clusters(self.blocks.sector(sector)?).is_some()
                {
                    // Un numero sconosciuto si indica con tutti i bit a uno.
                    let free = if self.changes.is_counted {
                        self.free as u32
                    } else {
                        u32::MAX
                    };
                    let hint = self.blocks.hint;
                    self.blocks.change(sector, 488, &free.to_le_bytes())?;
                    self.blocks.change(sector, 492, &hint.to_le_bytes())?;
                }
            }
            Format::ExFat(_) => {
                let clusters = u64::from(self.blocks.area.clusters);
                let used = (clusters - self.free.min(clusters)) * 100 / clusters;
                self.blocks.change(0, exfat::USED_BYTE, &[used as u8])?;
            }
        }
        self.blocks.write_back()?;
        self.blocks.flush()?;
        self.changes.is_unflushed = false;
        // Da qui fino alla prossima modifica il disco si può togliere. Lo spazio di un elemento rimosso ma ancora in
        // uso, invece, non risulterebbe libero.
        if !self.changes.was_open && self.changes.removed.is_empty() {
            self.set_open(false)?;
        }
        Ok(())
    }

    /// Scrive la descrizione del file modificato per ultimo.
    fn save_pending(&mut self) -> Result<(), Error> {
        if let Some(element) = self.changes.pending {
            let position = self.changes.position(element.info.node);
            self.store(position, &element)?;
            self.changes.pending = None;
        }
        Ok(())
    }

    /// Scrive la descrizione di un elemento, che esiste già.
    fn store(&mut self, position: Node, element: &Element) -> Result<(), Error> {
        self.blocks.settle()?;
        let (chain, info) = (element.chain, &element.info);
        match &self.format {
            Format::Fat(layout) => {
                let mut entry = fat::read_entry(&mut self.blocks, layout, position)?;
                entry.set_content(chain.first, info.length as u32, info.modified);
                self.write_entries(raw(position), &entry.0)
            }
            Format::ExFat(_) => {
                let (mut set, place, index) = exfat::read_set(&mut self.blocks, position)?;
                let (written, length) = if info.kind == Kind::Directory {
                    let count = u64::from(self.blocks.count(chain)?);
                    let length = count * self.blocks.area.cluster_bytes();
                    (length, length)
                } else {
                    (element.written, info.length)
                };
                set.set_content(chain, written, length, info.modified);
                self.write_set(place, index, set.entries())
            }
        }
    }

    fn write_entries(&mut self, (sector, start): (u64, usize), data: &[u8]) -> Result<(), Error> {
        self.blocks.change(sector, start, data)?;
        self.blocks.write_back()
    }

    /// Scrive le descrizioni di un elemento, per ultima quella che le rende valide.
    fn write_set(&mut self, place: Place, start: u64, entries: &[Raw]) -> Result<(), Error> {
        let is_forward = matches!(self.format, Format::Fat(_));
        let mut last = None;
        for step in 0..entries.len() {
            let index = if is_forward {
                step
            } else {
                entries.len() - 1 - step
            };
            let (sector, offset) = self.locate(place, start + index as u64)?;
            if last.is_some_and(|last| last != sector) {
                self.blocks.write_back()?;
            }
            self.blocks.change(sector, offset, &entries[index])?;
            last = Some(sector);
        }
        self.blocks.write_back()
    }

    /// Settore e byte di una descrizione.
    fn locate(&mut self, place: Place, index: u64) -> Result<(u64, usize), Error> {
        let sector = self.blocks.directory_sector(place, index / ENTRIES)?;
        let start = (index % ENTRIES) as usize * ENTRY;
        Ok((sector.ok_or(Error::Damaged)?, start))
    }

    /// Toglie un nome da una cartella. Il contenuto resta.
    fn erase(&mut self, place: Place, found: &Found) -> Result<(), Error> {
        let is_fat = matches!(self.format, Format::Fat(_));
        let mut last = None;
        // Per prima la descrizione che rende valide le altre.
        for step in 0..found.next - found.start {
            let index = if is_fat {
                found.next - 1 - step
            } else {
                found.start + step
            };
            let (sector, start) = self.locate(place, index)?;
            if last.is_some_and(|last| last != sector) {
                self.blocks.write_back()?;
            }
            let old = self.blocks.sector(sector)?[start];
            let new = if is_fat { REMOVED } else { old & 0x7f };
            self.blocks.change(sector, start, &[new])?;
            last = Some(sector);
        }
        self.blocks.write_back()?;
        self.changes.is_unflushed = true;
        self.changes.place = None;
        Ok(())
    }

    /// Cartella esistente, con i suoi blocchi.
    fn directory(&mut self, node: Node) -> Result<Place, Error> {
        if self.changes.is_removed(node) {
            return Err(Error::NotFound);
        }
        self.place(node)
    }

    /// Scrive un elemento in una cartella, che se serve si allunga, e ne restituisce la posizione.
    fn insert(&mut self, directory: Node, entries: &[Raw]) -> Result<Node, Error> {
        self.blocks.settle()?;
        let place = self.directory(directory)?;
        let count = entries.len() as u64;
        let (is_free, limit): (fn(u8) -> bool, u64) = match self.format {
            Format::Fat(_) => (Entry::is_free, fat::MAX_ENTRIES),
            Format::ExFat(_) => (exfat::is_free, exfat::MAX_ENTRIES),
        };
        let hint = self.changes.place.filter(|(node, _)| *node == directory);
        let mut start = hint.map_or(0, |(_, index)| index);
        let mut first_free = None;
        let mut index = start;
        // Dopo la fine della cartella ogni posto è libero.
        let mut end = None;
        let mut place = place;
        while index < start + count {
            if index >= limit {
                return Err(Error::Full);
            }
            let Some(sector) = self.blocks.directory_sector(place, index / ENTRIES)? else {
                place = self.extend(directory, place)?;
                continue;
            };
            let first = self.blocks.sector(sector)?[(index % ENTRIES) as usize * ENTRY];
            if first == 0 {
                end = end.or(Some(index));
            }
            index += 1;
            if end.is_none() && !is_free(first) {
                start = index;
                continue;
            }
            first_free = first_free.or(Some(index - 1));
            // Il posto da cui dipende il numero dell'elemento può essere riservato.
            let deciding = if matches!(self.format, Format::Fat(_)) {
                start + count - 1
            } else {
                start
            };
            if index - 1 == deciding {
                let position = self.position_of(place, start, count)?;
                if self.changes.is_taken(position) {
                    start += 1;
                }
            }
        }
        if let Some(end) = end {
            // Un posto saltato non deve sembrare la fine.
            let free = match self.format {
                Format::Fat(_) => REMOVED,
                Format::ExFat(_) => exfat::REMOVED,
            };
            for skipped in end..start {
                let place = self.locate(place, skipped)?;
                self.write_entries(place, &[free])?;
            }
        }
        if end.is_some()
            && index < limit
            && let Some(sector) = self.blocks.directory_sector(place, index / ENTRIES)?
        {
            // Oltre la fine possono esserci resti di altri dati.
            let end = (index % ENTRIES) as usize * ENTRY;
            if self.blocks.sector(sector)?[end] != 0 {
                self.write_entries((sector, end), &[0])?;
            }
        }
        self.write_set(place, start, entries)?;
        let next = match first_free {
            Some(free) if free < start => free,
            _ => index,
        };
        self.changes.place = Some((directory, next));
        self.position_of(place, start, count)
    }

    /// Posizione di un elemento, dal posto della sua prima descrizione.
    fn position_of(&mut self, place: Place, start: u64, count: u64) -> Result<Node, Error> {
        if matches!(self.format, Format::ExFat(_)) {
            return exfat::node(&mut self.blocks, place, start, count);
        }
        let last = start + count - 1;
        let sector = self.blocks.directory_sector(place, last / ENTRIES)?;
        Ok(Node(sector.unwrap_or(0) * ENTRIES + last % ENTRIES))
    }

    /// Aggiunge un blocco a una cartella.
    fn extend(&mut self, directory: Node, place: Place) -> Result<Place, Error> {
        let Place::Chain(mut chain) = place else {
            return Err(Error::Full);
        };
        let count = self.blocks.count(chain)?;
        let was_adjacent = chain.adjacent.is_some();
        self.blocks.grow(&mut chain, count, count + 1, true)?;
        self.free = self.free.saturating_sub(1);
        if chain.adjacent.is_some() {
            let size = self.blocks.area.cluster_bytes();
            let start = u64::from(count) * size;
            self.blocks.clear(chain, start, start + size)?;
        }
        if was_adjacent && chain.adjacent.is_none() {
            self.blocks.divided.insert(chain.first, count);
        }
        if directory != ROOT && matches!(self.format, Format::ExFat(_)) {
            let mut element = self.element(directory)?;
            element.chain = chain;
            self.store(self.changes.position(directory), &element)?;
        }
        self.blocks.settle()?;
        Ok(Place::Chain(chain))
    }

    /// Descrizioni di un elemento con un nome nuovo.
    fn named(
        &mut self,
        directory: Node,
        name: &str,
        template: Template,
    ) -> Result<Vec<Raw>, Error> {
        match template {
            Template::Fat(entry) => {
                let place = self.directory(directory)?;
                let mut names = ShortNames::new(name);
                let mut index = 0;
                while let Some(found) = self.find_from(place, index)? {
                    if let Some(sector) = found.info.node.0.checked_div(ENTRIES) {
                        let data = self.blocks.sector(sector)?;
                        names.exclude(&Entry::read(data, (found.info.node.0 % ENTRIES) as usize));
                    }
                    index = found.next;
                }
                names.finish(name, entry)
            }
            Template::ExFat(mut set) => {
                set.set_name(name, &self.changes.upper);
                Ok(set.entries().to_vec())
            }
        }
    }

    pub(crate) fn create_element(
        &mut self,
        directory: Node,
        name: Name<'_>,
        kind: Kind,
    ) -> Result<Info, Error> {
        let name = text(name)?;
        let place = self.directory(directory)?;
        if self.look(directory, name)?.is_some() {
            return Err(Error::Exists);
        }
        let now = self.changes.time();
        let mut chain = Chain::EMPTY;
        match kind {
            Kind::File => {}
            Kind::Directory => {
                self.blocks.grow(&mut chain, 0, 1, true)?;
                self.free = self.free.saturating_sub(1);
                let size = self.blocks.area.cluster_bytes();
                self.blocks.clear(chain, 0, size)?;
                if matches!(self.format, Format::Fat(_)) {
                    let links = [(&b"."[..], chain.first), (b"..", parent(directory, place))];
                    let links = links.map(|(name, first)| Entry::link(name, first, now).0);
                    self.blocks.write(chain, 0, links.as_flattened())?;
                }
            }
            Kind::Other => return Err(Error::Unsupported),
        }
        let template = match self.format {
            Format::Fat(_) => {
                let mut entry = Entry::new(kind, now);
                entry.set_content(chain.first, 0, now);
                Template::Fat(entry)
            }
            Format::ExFat(_) => {
                let mut set = Set::new(kind, now);
                let length = match kind {
                    Kind::Directory => self.blocks.area.cluster_bytes(),
                    _ => 0,
                };
                set.set_content(chain, length, length, now);
                Template::ExFat(Box::new(set))
            }
        };
        let entries = self.named(directory, name, template);
        let position = match entries.and_then(|entries| self.insert(directory, &entries)) {
            Ok(position) => position,
            Err(error) => {
                let freed = self.blocks.shrink(&mut chain, 1, 0)?;
                self.free += u64::from(freed);
                return Err(error);
            }
        };
        Ok(self.stored(position)?.info)
    }

    /// Conserva un elemento che non ha più un nome, finché qualcuno lo usa.
    fn keep_removed(&mut self, position: Node, mut element: Element) -> Node {
        let node = self.changes.node(position);
        element.info.node = node;
        if self.changes.pending.is_some_and(|it| it.info.node == node) {
            self.changes.pending = None;
        }
        self.changes.nodes.remove(&position);
        self.changes.moved.remove(&node);
        self.changes.removed.insert(node, element);
        node
    }

    /// Controlla che un elemento si possa togliere.
    fn check_empty(&mut self, element: &Element) -> Result<(), Error> {
        let place = Place::Chain(element.chain);
        if element.info.kind == Kind::Directory && self.find_from(place, 0)?.is_some() {
            return Err(Error::NotEmpty);
        }
        Ok(())
    }

    pub(crate) fn remove_element(
        &mut self,
        directory: Node,
        name: Name<'_>,
    ) -> Result<Node, Error> {
        let place = self.directory(directory)?;
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::NotFound)?;
        let found = self.look(directory, name)?.ok_or(Error::NotFound)?;
        let element = self.element(self.changes.node(found.info.node))?;
        self.check_empty(&element)?;
        self.erase(place, &found)?;
        Ok(self.keep_removed(found.info.node, element))
    }

    pub(crate) fn release_element(&mut self, node: Node) -> Result<(), Error> {
        let mut element = self.changes.removed.remove(&node).ok_or(Error::Invalid)?;
        self.blocks.divided.remove(&element.chain.first);
        let have = match element.info.kind {
            Kind::File => clusters(&self.blocks.area, element.info.length)?,
            _ => self.blocks.count(element.chain)?,
        };
        self.free_blocks(&mut element.chain, have, 0)
    }

    /// Libera i blocchi di una catena che ne ha `have`, dopo i primi `keep`, che sul disco non devono essere più di nessuno.
    fn free_blocks(&mut self, chain: &mut Chain, have: u32, keep: u32) -> Result<(), Error> {
        if chain.first != 0 && self.changes.is_unflushed {
            self.blocks.flush()?;
            self.changes.is_unflushed = false;
        }
        let freed = self.blocks.shrink(chain, have, keep)?;
        self.free = (self.free + u64::from(freed)).min(self.blocks.area.clusters.into());
        Ok(())
    }

    pub(crate) fn rename_element(
        &mut self,
        (from, old_name): (Node, Name<'_>),
        (to, new_name): (Node, Name<'_>),
    ) -> Result<Option<Node>, Error> {
        self.save_pending()?;
        let old_name = str::from_utf8(old_name.bytes()).map_err(|_| Error::NotFound)?;
        let new_name = text(new_name)?;
        let from_place = self.directory(from)?;
        self.directory(to)?;
        let source = self.look(from, old_name)?.ok_or(Error::NotFound)?;
        let source_position = source.info.node;
        let element = self.stored(source_position)?;
        let is_directory = element.info.kind == Kind::Directory;
        if is_directory && from != to && self.contains(element.chain, to)? {
            return Err(Error::Invalid);
        }
        let target = self.look(to, new_name)?;
        let target = target.filter(|target| target.info.node != source_position);
        if target.is_none()
            && from == to
            && source
                .name()
                .is_some_and(|name| name.bytes() == new_name.as_bytes())
        {
            return Ok(None);
        }

        let (position, replaced) = if let Some(target) = target {
            let old = self.stored(target.info.node)?;
            match (is_directory, old.info.kind == Kind::Directory) {
                (true, false) => return Err(Error::NotDirectory),
                (false, true) => return Err(Error::IsDirectory),
                _ => self.check_empty(&old)?,
            }
            let element = self.element(self.changes.node(target.info.node))?;
            self.overwrite(target.info.node, source_position)?;
            let node = self.keep_removed(target.info.node, element);
            (target.info.node, Some(node))
        } else {
            if self.changes.moved.len() >= MAX_MOVED {
                return Err(Error::Memory);
            }
            let template = self.template(source_position)?;
            let entries = self.named(to, new_name, template)?;
            (self.insert(to, &entries)?, None)
        };
        // Se si interrompe qui il file ha due nomi, ma non si perde.
        self.blocks.flush()?;
        let node = self.changes.node(source_position);
        self.erase(from_place, &source)?;
        self.changes.nodes.remove(&source_position);
        self.changes.moved.remove(&node);
        if position != node {
            self.changes.moved.insert(node, position);
            self.changes.nodes.insert(position, node);
        }
        if is_directory && from != to && matches!(self.format, Format::Fat(_)) {
            let place = self.place(to)?;
            self.set_parent(element.chain, parent(to, place))?;
        }
        Ok(replaced)
    }

    fn template(&mut self, position: Node) -> Result<Template, Error> {
        Ok(match &self.format {
            Format::Fat(layout) => {
                Template::Fat(fat::read_entry(&mut self.blocks, layout, position)?)
            }
            Format::ExFat(_) => {
                Template::ExFat(Box::new(exfat::read_set(&mut self.blocks, position)?.0))
            }
        })
    }

    /// Sostituisce il contenuto di un elemento con quello di un altro, senza cambiarne il nome.
    fn overwrite(&mut self, target: Node, source: Node) -> Result<(), Error> {
        match (self.template(target)?, self.template(source)?) {
            (Template::Fat(mut entry), Template::Fat(source)) => {
                entry.replace(&source);
                self.write_entries(raw(target), &entry.0)
            }
            (_, Template::ExFat(source)) => {
                let (mut set, place, index) = exfat::read_set(&mut self.blocks, target)?;
                set.replace(&source);
                self.write_set(place, index, set.entries())
            }
            _ => Err(Error::Damaged),
        }
    }

    /// Cambia la cartella indicata da `..`.
    fn set_parent(&mut self, chain: Chain, parent: u32) -> Result<(), Error> {
        let (sector, start) = self.locate(Place::Chain(chain), 1)?;
        let mut entry = Entry::read(self.blocks.sector(sector)?, 1);
        if entry.0[..2] == *b".." {
            entry.set_first(parent);
            self.write_entries((sector, start), &entry.0)?;
        }
        Ok(())
    }

    /// Vero se una cartella si trova dentro quella con questi blocchi, o è la stessa.
    fn contains(&mut self, chain: Chain, directory: Node) -> Result<bool, Error> {
        if directory == ROOT {
            return Ok(false);
        }
        let wanted = self.element(directory)?.chain.first;
        let mut waiting = Vec::from([chain]);
        let mut seen = 0;
        while let Some(chain) = waiting.pop() {
            if chain.first == wanted {
                return Ok(true);
            }
            seen += 1;
            if seen > MAX_MOVED {
                return Err(Error::TooLarge);
            }
            let mut index = 0;
            while let Some(found) = self.find_from(Place::Chain(chain), index)? {
                if found.info.kind == Kind::Directory {
                    waiting.push(self.stored(found.info.node)?.chain);
                }
                index = found.next;
            }
        }
        Ok(false)
    }

    /// File da modificare.
    fn writable(&mut self, node: Node) -> Result<Element, Error> {
        if node == ROOT {
            return Err(Error::IsDirectory);
        }
        let element = self.element(node)?;
        match element.info.kind {
            Kind::File if element.is_protected => Err(Error::ReadOnly),
            Kind::File => Ok(element),
            Kind::Directory => Err(Error::IsDirectory),
            Kind::Other => Err(Error::Unsupported),
        }
    }

    /// Ricorda la nuova descrizione di un file. Raggiunge il disco quando se ne modifica un altro, o con `sync`.
    fn update(&mut self, mut element: Element) -> Result<(), Error> {
        element.info.modified = self.changes.time();
        let node = element.info.node;
        if let Some(removed) = self.changes.removed.get_mut(&node) {
            *removed = element;
            return Ok(());
        }
        if self.changes.pending.is_some_and(|it| it.info.node != node) {
            self.save_pending()?;
        }
        self.changes.pending = Some(element);
        Ok(())
    }

    /// Occupa i blocchi che servono per questa lunghezza.
    fn reserve(&mut self, element: &mut Element, length: u64) -> Result<(), Error> {
        let is_possible = match self.format {
            Format::Fat(_) => u32::try_from(length).is_ok(),
            Format::ExFat(_) => i64::try_from(length).is_ok(),
        };
        if !is_possible {
            return Err(Error::TooLarge);
        }
        let area = self.blocks.area;
        let have = clusters(&area, element.info.length)?;
        // Se non basta tutto il disco non serve provare.
        let need = clusters(&area, length).map_err(|_| Error::Full)?;
        if need > have {
            self.blocks.grow(&mut element.chain, have, need, false)?;
            self.free = self.free.saturating_sub((need - have).into());
        }
        Ok(())
    }

    pub(crate) fn write_file(
        &mut self,
        node: Node,
        position: u64,
        source: &[u8],
    ) -> Result<(), Error> {
        let mut element = self.writable(node)?;
        let end = position.checked_add(source.len() as u64);
        let end = end.ok_or(Error::TooLarge)?;
        if source.is_empty() {
            return Ok(());
        }
        self.reserve(&mut element, end)?;
        // I blocchi occupati vanno ricordati anche se poi qualcosa non riesce.
        let length = element.info.length.max(end);
        if position > element.written {
            self.blocks
                .clear(element.chain, element.written, position)?;
        }
        self.blocks.write(element.chain, position, source)?;
        element.info.length = length;
        element.written = element.written.max(end);
        self.update(element)
    }

    pub(crate) fn set_file_length(&mut self, node: Node, length: u64) -> Result<(), Error> {
        let mut element = self.writable(node)?;
        let old = element.info.length;
        if length >= old {
            self.reserve(&mut element, length)?;
            if matches!(self.format, Format::Fat(_)) {
                // Solo exFAT distingue la parte mai scritta.
                self.blocks.clear(element.chain, old, length)?;
                element.written = length;
            }
            element.info.length = length;
            return self.update(element);
        }
        let area = self.blocks.area;
        let (have, keep) = (clusters(&area, old)?, clusters(&area, length)?);
        element.info.length = length;
        element.written = element.written.min(length);
        if keep == have {
            return self.update(element);
        }
        // Prima la descrizione, poi i blocchi.
        let mut chain = element.chain;
        if keep == 0 {
            element.chain = Chain::EMPTY;
        } else {
            element.chain.adjacent = chain.adjacent.map(|_| keep);
        }
        self.update(element)?;
        self.save_pending()?;
        self.changes.is_unflushed = true;
        self.free_blocks(&mut chain, have, keep)
    }
}

/// Settore e byte di una descrizione FAT, dalla sua posizione.
fn raw(position: Node) -> (u64, usize) {
    let index = (position.0 % ENTRIES) as usize;
    (position.0 / ENTRIES, index * ENTRY)
}

/// Blocchi occupati da un contenuto di questa lunghezza.
fn clusters(area: &Area, length: u64) -> Result<u32, Error> {
    let count = length.div_ceil(area.cluster_bytes());
    let count = u32::try_from(count).ok();
    count
        .filter(|count| *count <= area.clusters)
        .ok_or(Error::Damaged)
}

/// Numero con cui `..` indica una cartella: zero per quella principale.
fn parent(directory: Node, place: Place) -> u32 {
    match place {
        Place::Chain(chain) if directory != ROOT => chain.first,
        _ => 0,
    }
}

fn text(name: Name<'_>) -> Result<&str, Error> {
    let name = str::from_utf8(name.bytes()).map_err(|_| Error::Invalid)?;
    check_name(name)?;
    Ok(name)
}
