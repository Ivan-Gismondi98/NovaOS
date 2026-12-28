//! Copia su un altro disco di tutto ciò che si legge ancora. Il disco danneggiato non cambia.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::mem;

use nova_filesystem::Now;
use nova_vfs::{Disk, FileSystem, Kind, Name, Node};

use crate::inode::{self, Inode};
use crate::losses::{complete, contested};
use crate::overlay::Overlay;
use crate::patient::Patient;
use crate::pieces::Pieces;
use crate::rescued::{Fate, Item, Rescued};
use crate::scan::{ROOT, scan};
use crate::sum::sum;
use crate::volume::{Used, Volume};
use crate::{Error, Problem, directory};

/// Cartella con i file, nella stessa posizione di prima.
pub const CONTENT: &str = "File";
/// Cartella con ciò che non ha più un nome.
pub const NAMELESS: &str = "Senza nome";
pub const REPORT: &str = "Rapporto.txt";

/// Dove un controllo mette ciò che non ha più un nome.
const LOST: &[u8] = b"lost+found";

const MAX_ITEMS: usize = 10_000;
/// Byte letti e scritti insieme.
const CHUNK: usize = 256 * 1024;
/// File da rileggere insieme, dopo che la copia è permanente.
const BATCH: usize = 256;
/// Tentativi di trovare un nome libero.
const MAX_NAMES: u32 = 1000;

/// Copia in `folder`, vuota e su un altro disco, i file e le cartelle che si leggono ancora, anche in parte, poi li
/// rilegge. Accanto ai file lascia un rapporto.
///
/// I settori illeggibili non lo fermano. `show` riceve i byte copiati di volta in volta. Chi chiama deve garantire che
/// `target` non si trovi sul disco danneggiato.
pub fn rescue<D: Disk>(
    disk: &mut D,
    target: (&mut dyn FileSystem, Node),
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Rescued, Error> {
    copy(disk, None, target, now, show)
}

/// Come [`rescue`], ma delle cartelle principali copia soltanto `name`. Ciò che non ha più una posizione si copia
/// comunque, perché non si sa a che cosa appartenga.
pub fn rescue_folder<D: Disk>(
    disk: &mut D,
    name: &[u8],
    target: (&mut dyn FileSystem, Node),
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Rescued, Error> {
    copy(disk, Some(name), target, now, show)
}

fn copy<D: Disk>(
    disk: &mut D,
    only: Option<&[u8]>,
    (target, folder): (&mut dyn FileSystem, Node),
    now: Now,
    show: &mut dyn FnMut(u64),
) -> Result<Rescued, Error> {
    let missing = Cell::new(0);
    let mut patient = Patient::new(disk, &missing);
    let mut overlay = Overlay::new(&mut patient);
    let is_current = complete(&mut overlay, now) == Ok(true);
    if !is_current {
        // Un registro completato a metà sarebbe peggio di uno ignorato.
        overlay.discard();
    }
    let (mut volume, scan) = scan(&mut overlay)?;

    let mut rescue = Rescue {
        only,
        system: volume.system_blocks()?,
        contested: None,
        damaged: BTreeSet::new(),
        altered: BTreeSet::new(),
        folders: BTreeMap::new(),
        others: BTreeSet::new(),
        seen: BTreeSet::from([ROOT]),
        volume: &mut volume,
        missing: &missing,
        target,
        show,
        copies: Vec::new(),
        result: Rescued {
            is_current,
            ..Rescued::default()
        },
    };
    let mut owners = BTreeSet::new();
    for problem in scan.report.lossy.iter().chain(&scan.report.problems) {
        match *problem {
            Problem::File(number) | Problem::Directory(number) => {
                rescue.damaged.insert(number);
            }
            Problem::Shared(number) => {
                owners.insert(number);
            }
            Problem::Altered(number) => {
                rescue.altered.insert(number);
            }
            Problem::Journal => rescue.result.is_current = false,
            _ => {}
        }
    }
    drop(scan);
    rescue.contested = contested(rescue.volume, &rescue.system, &owners)?;
    rescue.find()?;

    let content = rescue.create_own(folder, CONTENT, Kind::Directory)?;
    if rescue.folders.contains_key(&ROOT) {
        rescue.tree(ROOT, content, Vec::new())?;
        rescue.skip_unwanted()?;
    } else {
        rescue.note(b"/", Fate::Folder);
    }
    rescue.nameless(folder)?;
    rescue.verify()?;
    rescue.save_report(folder)?;
    Ok(rescue.result)
}

/// Numeri e nomi in una cartella.
type Names = Vec<(u32, Vec<u8>)>;

/// File copiato, da rileggere.
struct Copy {
    node: Node,
    path: Vec<u8>,
    /// Parti scritte, come posizione e lunghezza in byte. Il resto contiene zeri.
    parts: Vec<(u64, u64)>,
    sum: u32,
}

/// Dove mettere una copia.
struct Place<'a> {
    folder: Node,
    name: &'a [u8],
    path: Vec<u8>,
}

struct Rescue<'a, 'b, D> {
    /// Tra le cartelle principali si copia solo questa, con [`LOST`].
    only: Option<&'a [u8]>,
    volume: &'a mut Volume<'b, D>,
    system: Used,
    /// Blocchi che appartengono a più file.
    contested: Option<Used>,
    damaged: BTreeSet<u32>,
    altered: BTreeSet<u32>,
    /// Blocchi di ogni cartella, come inizio e numero.
    folders: BTreeMap<u32, Vec<(u64, u64)>>,
    /// Tutto ciò che non è una cartella.
    others: BTreeSet<u32>,
    /// Ciò che ha già un posto.
    seen: BTreeSet<u32>,
    /// Byte illeggibili incontrati finora.
    missing: &'a Cell<u64>,
    target: &'a mut dyn FileSystem,
    show: &'a mut dyn FnMut(u64),
    copies: Vec<Copy>,
    result: Rescued,
}

impl<D: Disk> Rescue<'_, '_, D> {
    fn note(&mut self, path: &[u8], fate: Fate) {
        if self.result.items.len() < MAX_ITEMS {
            let path = path.to_vec();
            self.result.items.push(Item { path, fate });
        } else {
            self.result.unlisted += 1;
        }
    }

    /// Annota un rifiuto del disco di destinazione che riguarda un solo file. Gli altri interrompono tutto.
    fn refuse(&mut self, path: &[u8], error: nova_vfs::Error) -> Result<(), Error> {
        use nova_vfs::Error::{Exists, Full, Invalid, TooLarge, Unsupported};
        if !matches!(error, Full | TooLarge | Unsupported | Invalid | Exists) {
            return Err(Error::Target(error));
        }
        self.result.too_large += u64::from(error == Full);
        self.note(path, Fate::Refused(error));
        Ok(())
    }

    /// Trova ogni file e ogni cartella.
    fn find(&mut self) -> Result<(), Error> {
        let first = self.volume.superblock.first_inode;
        let Self {
            volume,
            system,
            damaged,
            folders,
            others,
            ..
        } = self;
        volume.each_inode(|volume, inode| {
            let number = inode.number;
            if !inode.is_used() || number < first && number != ROOT {
                return Ok(());
            }
            if inode.kind() == Some(inode::Kind::Directory) {
                let pieces = Pieces::of(&inode, volume, system)?;
                if pieces.has_gaps {
                    damaged.insert(number);
                }
                let list = pieces.list.iter().map(|piece| (piece.block, piece.count));
                folders.insert(number, list.collect());
            } else if number != ROOT {
                others.insert(number);
            }
            Ok(())
        })
    }

    /// Nomi leggibili in una cartella. Il secondo valore è falso se un settore non si legge.
    fn names(&mut self, folder: u32) -> Result<(Names, bool), Error> {
        let before = self.missing.get();
        let mut names = Vec::new();
        for (start, count) in self.folders.get(&folder).into_iter().flatten() {
            for block in *start..start + count {
                let data = self.volume.block(block)?;
                let found = directory::readable(&data).into_iter();
                names.extend(found.map(|entry| (entry.number, entry.name.to_vec())));
            }
        }
        Ok((names, self.missing.get() == before))
    }

    /// Copia ciò che una cartella contiene, a ogni livello.
    fn tree(&mut self, folder: u32, node: Node, path: Vec<u8>) -> Result<(), Error> {
        let mut next = vec![(folder, node, path)];
        while let Some((folder, node, path)) = next.pop() {
            let (names, is_readable) = self.names(folder)?;
            let shown: &[u8] = if path.is_empty() { b"/" } else { &path };
            if !is_readable || self.damaged.contains(&folder) {
                self.note(shown, Fate::Folder);
            } else if self.altered.contains(&folder) {
                self.note(shown, Fate::Altered);
            }
            for (number, name) in names {
                if folder == ROOT && !self.is_wanted(&name) {
                    continue;
                }
                let path = [&path[..], b"/", &name].concat();
                let place = Place {
                    folder: node,
                    name: &name,
                    path,
                };
                if self.others.contains(&number) {
                    self.seen.insert(number);
                    self.copy(number, place)?;
                } else if self.folders.contains_key(&number) && self.seen.insert(number) {
                    if let Some(entry) = self.folder(number, place)? {
                        next.push(entry);
                    }
                } else {
                    self.note(&place.path, Fate::Missing);
                }
            }
        }
        Ok(())
    }

    /// Una cartella principale da copiare.
    fn is_wanted(&self, name: &[u8]) -> bool {
        self.only.is_none_or(|only| name == only || name == LOST)
    }

    /// Ciò che non si è copiato di proposito ha comunque un posto, con tutto ciò che contiene. Va fatto dopo la copia: in
    /// una cartella danneggiata può comparire anche qualcosa che si trova altrove.
    fn skip_unwanted(&mut self) -> Result<(), Error> {
        let (names, _) = self.names(ROOT)?;
        let unwanted = names.into_iter().filter(|(_, name)| !self.is_wanted(name));
        let mut next: Vec<_> = unwanted.map(|(number, _)| number).collect();
        while let Some(number) = next.pop() {
            if self.seen.insert(number) && self.folders.contains_key(&number) {
                let (names, _) = self.names(number)?;
                next.extend(names.into_iter().map(|(number, _)| number));
            }
        }
        Ok(())
    }

    /// Crea una cartella, ancora vuota.
    fn folder(
        &mut self,
        number: u32,
        place: Place<'_>,
    ) -> Result<Option<(u32, Node, Vec<u8>)>, Error> {
        match self.create(&place, Kind::Directory) {
            Ok((node, _)) => {
                self.result.folders += 1;
                Ok(Some((number, node, place.path)))
            }
            Err(error) => {
                self.refuse(&place.path, error)?;
                Ok(None)
            }
        }
    }

    /// Copia ciò che nessuna cartella contiene più.
    fn nameless(&mut self, folder: Node) -> Result<(), Error> {
        let is_lost = |number: &u32| !self.seen.contains(number);
        let folders: Vec<_> = self.folders.keys().copied().filter(is_lost).collect();
        let others: Vec<_> = self.others.iter().copied().filter(is_lost).collect();
        if folders.is_empty() && others.is_empty() {
            return Ok(());
        }
        let own = self.create_own(folder, NAMELESS, Kind::Directory)?;
        // Prima le cartelle che non stanno in un'altra, poi quelle che si contengono a vicenda.
        let mut inner = BTreeSet::new();
        for folder in &folders {
            let (names, _) = self.names(*folder)?;
            inner.extend(names.iter().map(|(number, _)| *number));
        }
        let (inside, outside): (Vec<_>, Vec<_>) =
            folders.iter().partition(|number| inner.contains(number));
        for number in outside.into_iter().chain(inside).chain(others) {
            if !self.seen.insert(number) {
                continue;
            }
            self.result.nameless += 1;
            let name = format!("#{number}");
            let place = Place {
                folder: own,
                name: name.as_bytes(),
                path: name.clone().into(),
            };
            if !self.folders.contains_key(&number) {
                self.copy(number, place)?;
            } else if let Some((number, node, path)) = self.folder(number, place)? {
                self.tree(number, node, path)?;
            }
        }
        Ok(())
    }

    fn create_own(&mut self, folder: Node, name: &str, kind: Kind) -> Result<Node, Error> {
        let created =
            Name::new(name.as_bytes()).and_then(|name| self.target.create(folder, name, kind));
        created.map(|info| info.node).map_err(Error::Target)
    }

    /// Crea un file o una cartella, se serve con un nome diverso, che restituisce.
    fn create(
        &mut self,
        place: &Place<'_>,
        kind: Kind,
    ) -> Result<(Node, Vec<u8>), nova_vfs::Error> {
        use nova_vfs::Error::{Exists, Invalid};
        let mut create = |name: &[u8]| self.target.create(place.folder, Name::new(name)?, kind);
        match create(place.name) {
            Ok(info) => return Ok((info.node, place.name.to_vec())),
            Err(Exists | Invalid) => {}
            Err(error) => return Err(error),
        }
        let simple = simple(place.name);
        for number in 1..=MAX_NAMES {
            let name = match number {
                1 => simple.clone(),
                _ => numbered(&simple, number),
            };
            match create(name.as_bytes()) {
                Ok(info) => {
                    self.note(&place.path, Fate::Renamed(name.clone()));
                    return Ok((info.node, name.into()));
                }
                Err(Exists) => {}
                Err(error) => return Err(error),
            }
        }
        Err(Exists)
    }

    /// Copia un file, o annota perché non si può.
    fn copy(&mut self, number: u32, place: Place<'_>) -> Result<(), Error> {
        let inode = self.volume.inode(number)?;
        let pieces = Pieces::of(&inode, self.volume, &self.system)?;
        match inode.kind() {
            Some(inode::Kind::Link) => {
                let target = self.link(&inode, &pieces)?;
                self.note(&place.path, Fate::Link(target));
                return Ok(());
            }
            Some(inode::Kind::Special(_)) => {
                self.note(&place.path, Fate::Special);
                return Ok(());
            }
            _ => {}
        }

        let superblock = &self.volume.superblock;
        let mut is_damaged =
            pieces.has_gaps || self.damaged.contains(&number) || inode.kind().is_none();
        let is_certain = if superblock.has_sums {
            inode.is_intact(superblock)
        } else {
            !is_damaged
        };
        let block_size = superblock.block_size as u64;
        let length = length(&inode, &pieces, is_certain, block_size);
        // Alcuni filesystem scrivono davvero anche gli zeri: meglio saperlo prima di riempire il disco.
        if length > self.target.space().free {
            return self.refuse(&place.path, nova_vfs::Error::Full);
        }
        let (node, name) = match self.create(&place, Kind::File) {
            Ok(created) => created,
            Err(error) => return self.refuse(&place.path, error),
        };

        let before = self.missing.get();
        let mut copy = Copy {
            node,
            path: place.path,
            parts: Vec::new(),
            sum: 0,
        };
        let written = self.write(&mut copy, &pieces, length)?;
        if let Err(error) = written {
            // Un file incompleto sembrerebbe buono.
            self.discard(place.folder, &name)?;
            return self.refuse(&copy.path, error);
        }
        let missing = self.missing.get() - before;
        is_damaged |= missing > 0;
        let copied = copy.parts.iter().map(|(_, length)| length).sum::<u64>();
        let copied = copied.saturating_sub(missing);
        self.result.files += 1;
        self.result.bytes += copied;
        let is_shared = self.contested.as_ref().is_some_and(|contested| {
            let mut places = pieces.places();
            places.any(|(start, count)| contested.is_any(start, count))
        });
        if is_damaged {
            let size = is_certain.then(|| inode.size());
            self.note(&copy.path, Fate::Damaged { size, copied });
        } else if is_shared {
            self.note(&copy.path, Fate::Shared);
        } else if !is_certain || self.altered.contains(&number) {
            self.note(&copy.path, Fate::Altered);
        }
        self.copies.push(copy);
        if self.copies.len() == BATCH {
            self.verify()?;
        }
        Ok(())
    }

    /// Copia le parti trovate. L'errore interno è del disco di destinazione.
    fn write(
        &mut self,
        copy: &mut Copy,
        pieces: &Pieces,
        length: u64,
    ) -> Result<Result<(), nova_vfs::Error>, Error> {
        let block_size = self.volume.superblock.block_size as u64;
        let mut data = vec![0; CHUNK];
        let mut end = 0;
        for piece in &pieces.list {
            let start = piece.at * block_size;
            let stop = (start + piece.count * block_size).min(length);
            let mut at = start;
            while at < stop {
                let count = (stop - at).min(CHUNK as u64);
                let whole = &mut data[..count.next_multiple_of(block_size) as usize];
                let block = piece.block + (at - start) / block_size;
                self.volume.read_blocks(block, whole)?;
                let part = &whole[..count as usize];
                if let Err(error) = self.target.write(copy.node, at, part) {
                    return Ok(Err(error));
                }
                copy.sum = sum(copy.sum, part);
                at += count;
                (self.show)(count);
            }
            if at > start {
                copy.parts.push((start, at - start));
                end = at;
            }
        }
        if end < length {
            return Ok(self.target.set_length(copy.node, length));
        }
        Ok(Ok(()))
    }

    /// Toglie un file rimasto a metà.
    fn discard(&mut self, folder: Node, name: &[u8]) -> Result<(), Error> {
        let removed = Name::new(name).and_then(|name| self.target.remove(folder, name));
        let released = removed.and_then(|node| match node {
            Some(node) => self.target.release(node),
            None => Ok(()),
        });
        // Lo spazio torna disponibile solo dopo.
        released
            .and_then(|()| self.target.sync())
            .map_err(Error::Target)
    }

    fn link(&mut self, inode: &Inode, pieces: &Pieces) -> Result<Vec<u8>, Error> {
        let data = match pieces.list.first() {
            _ if !inode.has_blocks() => inode.area().to_vec(),
            Some(piece) => self.volume.block(piece.block)?,
            None => Vec::new(),
        };
        let size = data.len().min(inode.size() as usize);
        Ok(data[..size].to_vec())
    }

    /// Rende permanenti le copie e le rilegge.
    fn verify(&mut self) -> Result<(), Error> {
        self.target.sync().map_err(Error::Target)?;
        let mut data = vec![0; CHUNK];
        for copy in mem::take(&mut self.copies) {
            let mut value = 0;
            let mut is_readable = true;
            for (start, length) in copy.parts {
                let end = start + length;
                let mut at = start;
                while at < end && is_readable {
                    let part = &mut data[..(end - at).min(CHUNK as u64) as usize];
                    is_readable = self.target.read(copy.node, at, part) == Ok(part.len());
                    value = sum(value, part);
                    at += part.len() as u64;
                }
            }
            if !is_readable || value != copy.sum {
                self.note(&copy.path, Fate::Unverified);
            }
        }
        Ok(())
    }

    /// Scrive il rapporto accanto ai file, se c'è posto.
    fn save_report(&mut self, folder: Node) -> Result<(), Error> {
        use nova_vfs::Error::Full;
        let text = self.result.to_string();
        let node = match self.create_own(folder, REPORT, Kind::File) {
            Ok(node) => node,
            Err(Error::Target(Full)) => return Ok(()),
            Err(error) => return Err(error),
        };
        match self.target.write(node, 0, text.as_bytes()) {
            Ok(()) => self.target.sync().map_err(Error::Target)?,
            Err(Full) => return self.discard(folder, REPORT.as_bytes()),
            Err(error) => return Err(Error::Target(error)),
        }
        self.result.is_report_saved = true;
        Ok(())
    }
}

/// Byte da copiare. Una dimensione incerta vale solo se va d'accordo con i blocchi: una sbagliata riempirebbe il disco.
pub(crate) fn length(inode: &Inode, pieces: &Pieces, is_certain: bool, block_size: u64) -> u64 {
    let last = pieces.list.last();
    let end = last.map_or(0, |piece| (piece.at + piece.count) * block_size);
    let is_long_enough = inode.size() >= end.saturating_sub(block_size);
    if is_long_enough && (is_certain || inode.size() <= end) {
        inode.size()
    } else {
        end
    }
}

/// Nome accettato da tutti i formati previsti.
fn simple(name: &[u8]) -> String {
    const MAX: usize = 200;
    let text = String::from_utf8_lossy(name);
    let is_allowed = |character: char| {
        !character.is_control() && !r#""*/:<>?\|"#.contains(character) && character != '\u{fffd}'
    };
    let text: String = (text.chars())
        .map(|character| {
            if is_allowed(character) {
                character
            } else {
                '_'
            }
        })
        .collect();
    let text = &text[..text.floor_char_boundary(MAX)];
    match text.trim_end_matches(['.', ' ']) {
        "" => "_".into(),
        text => text.into(),
    }
}

/// Aggiunge un numero prima dell'estensione.
fn numbered(name: &str, number: u32) -> String {
    match name.rfind('.') {
        Some(at) if at > 0 => format!("{} ({number}){}", &name[..at], &name[at..]),
        _ => format!("{name} ({number})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_acceptable() {
        for (name, expected) in [
            (&b"foto.jpg"[..], "foto.jpg"),
            (b"a:b?.txt", "a_b_.txt"),
            (b"caff\xe8", "caff_"),
            (b"fine. .", "fine"),
            (b"...", "_"),
            (b"a\nb", "a_b"),
        ] {
            assert_eq!(simple(name), expected);
        }
        let long = "è".repeat(127);
        assert_eq!(simple(long.as_bytes()), "è".repeat(100));
        assert_eq!(numbered("foto.jpg", 2), "foto (2).jpg");
        assert_eq!(numbered(".nascosto", 3), ".nascosto (3)");
    }
}
