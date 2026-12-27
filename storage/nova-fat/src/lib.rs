//! Lettura dei filesystem FAT12, FAT16, FAT32 ed exFAT, usati da chiavette e schede di memoria.
//!
//! Offre l'interfaccia comune [`nova_vfs::FileSystem`]. Questi formati non hanno un registro delle modifiche: l'ordine
//! delle scritture evita che un'interruzione rovini gli altri file, ma può lasciare spazio occupato da nessuno. Mentre
//! ci sono modifiche in sospeso il volume risulta non chiuso, così un altro sistema propone di controllarlo.
//!
//! Il disco può essere danneggiato o preparato da altri. Ogni valore si controlla prima dell'uso, e nessuna catena
//! di blocchi si segue più a lungo di quanto il disco permetta.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod blocks;
mod cache;
mod changes;
mod entry;
mod exfat;
mod fat;
mod format;
mod layout;

use alloc::string::String;

use nova_vfs::{Disk, Error, FileSystem, Info, Kind, Name, Node, Position, Space};

use blocks::{Blocks, Chain, Place};
use cache::Sector;
use changes::Changes;
pub use changes::Now;
use entry::{ShortName, Text};
pub use format::format_exfat;
use layout::Layout;

/// Numero della cartella principale. Quello degli altri elementi indica dove si trova la loro descrizione sul disco, e
/// non è mai zero.
const ROOT: Node = Node(0);
/// Elementi tra cui cercare il nome del volume: di solito è il primo.
const NAME_LIMIT: u64 = 1024;

enum Format {
    Fat(Layout),
    ExFat(exfat::Description),
}

/// Nome del volume, vuoto se non ne ha. Legge pochi settori.
pub fn volume_name(disk: impl Disk) -> Result<String, Error> {
    let (format, mut blocks) = open(disk)?;
    let name = match &format {
        Format::Fat(layout) => fat::volume_name(&mut blocks, layout),
        Format::ExFat(description) => description.volume_name(&mut blocks),
    }?;
    Ok(name.unwrap_or_default())
}

/// Riconosce il formato dal primo settore.
fn open<D: Disk>(mut disk: D) -> Result<(Format, Blocks<D>), Error> {
    let mut first: Sector = [0; _];
    disk.read(0, &mut first).map_err(|_| Error::Device)?;
    let (format, area) = if exfat::Description::is_present(&first) {
        let description = exfat::Description::read(&first, disk.sectors())?;
        (Format::ExFat(description), description.area)
    } else {
        let layout = Layout::read(&first, disk.sectors())?;
        (Format::Fat(layout), layout.area)
    };
    Ok((format, Blocks::new(disk, area)))
}

pub struct FatFileSystem<D> {
    blocks: Blocks<D>,
    format: Format,
    /// Blocchi liberi.
    free: u64,
    changes: Changes,
}

/// File o cartella, con i blocchi del suo contenuto.
#[derive(Clone, Copy)]
struct Element {
    info: Info,
    chain: Chain,
    /// Byte già scritti. Quelli che seguono, fino alla lunghezza, valgono zero.
    written: u64,
    /// Il contenuto non si può cambiare.
    is_protected: bool,
}

/// Elemento trovato in una cartella.
struct Found {
    info: Info,
    /// Vuoto se non è utilizzabile.
    name: Text,
    /// Nome in caratteri ASCII, che solo FAT possiede.
    short: Option<ShortName>,
    /// Posizione della prima descrizione, nome compreso, e di quella che segue l'ultima.
    start: u64,
    next: u64,
}

impl Found {
    /// Nome da mostrare, se ce n'è uno utilizzabile.
    fn name(&self) -> Option<Name<'_>> {
        let short = self.short.as_ref().map(ShortName::text);
        let names = [Some(self.name.text()), short].into_iter().flatten();
        names
            .filter_map(|text| Name::new(text.as_bytes()).ok())
            .next()
    }

    /// Il nome breve vale anche quando ce n'è uno lungo.
    fn is(&self, name: &str) -> bool {
        let short = self.short.as_ref().map(ShortName::text);
        is_same(self.name.text(), name) || short.is_some_and(|short| is_same(short, name))
    }
}

impl<D: Disk> FatFileSystem<D> {
    /// Comincia a usare il filesystem, in sola lettura.
    pub fn mount(disk: D) -> Result<Self, Error> {
        let (format, mut blocks) = open(disk)?;
        let free = match &format {
            Format::Fat(layout) => fat::count_free(&mut blocks, layout),
            Format::ExFat(description) => description.count_free(&mut blocks),
        }?;
        Ok(Self {
            blocks,
            format,
            free,
            changes: Changes::default(),
        })
    }

    fn element(&mut self, node: Node) -> Result<Element, Error> {
        if let Some(element) = self.changes.element(node) {
            return Ok(element);
        }
        let mut element = self.stored(self.changes.position(node))?;
        element.info.node = node;
        Ok(element)
    }

    /// Elemento come si trova sul disco.
    fn stored(&mut self, position: Node) -> Result<Element, Error> {
        match &self.format {
            Format::Fat(layout) => fat::element(&mut self.blocks, layout, position),
            Format::ExFat(_) => exfat::element(&mut self.blocks, position),
        }
    }

    fn place(&mut self, directory: Node) -> Result<Place, Error> {
        if directory == ROOT {
            return Ok(match &self.format {
                Format::Fat(layout) => layout.root(),
                Format::ExFat(description) => description.root(),
            });
        }
        let element = self.element(directory)?;
        if element.info.kind != Kind::Directory {
            return Err(Error::NotDirectory);
        }
        Ok(Place::Chain(element.chain))
    }

    /// Cerca un nome in una cartella.
    fn look(&mut self, directory: Node, name: &str) -> Result<Option<Found>, Error> {
        if self.changes.is_removed(directory) {
            return Ok(None);
        }
        let place = self.place(directory)?;
        let mut position = 0;
        while let Some(found) = self.find_from(place, position)? {
            if found.is(name) {
                return Ok(Some(found));
            }
            position = found.next;
        }
        Ok(None)
    }

    /// Informazioni aggiornate con le modifiche non ancora scritte.
    fn current(&self, info: Info) -> Info {
        let node = self.changes.node(info.node);
        let element = self.changes.element(node);
        element.map_or(Info { node, ..info }, |element| element.info)
    }

    /// Primo elemento a partire da questa posizione.
    fn find_from(&mut self, place: Place, index: u64) -> Result<Option<Found>, Error> {
        match self.format {
            Format::Fat(_) => fat::find_from(&mut self.blocks, place, index),
            Format::ExFat(_) => exfat::find_from(&mut self.blocks, place, index),
        }
    }
}

impl<D: Disk> FileSystem for FatFileSystem<D> {
    fn root(&self) -> Node {
        ROOT
    }

    fn space(&self) -> Space {
        let size = self.blocks.area.cluster_bytes();
        Space {
            total: u64::from(self.blocks.area.clusters) * size,
            free: self.free * size,
        }
    }

    fn info(&mut self, node: Node) -> Result<Info, Error> {
        if node == ROOT {
            return Ok(Info {
                node,
                kind: Kind::Directory,
                length: 0,
                modified: 0,
            });
        }
        Ok(self.element(node)?.info)
    }

    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error> {
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::NotFound)?;
        let found = self.look(directory, name)?.ok_or(Error::NotFound)?;
        Ok(self.current(found.info))
    }

    fn list(
        &mut self,
        directory: Node,
        position: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
        if self.changes.is_removed(directory) {
            return Ok(Position::End);
        }
        let place = self.place(directory)?;
        let mut position = match position {
            Position::Start => 0,
            Position::At([position, 0]) => position,
            Position::At(_) => return Err(Error::Invalid),
            Position::End => return Ok(Position::End),
        };
        while let Some(found) = self.find_from(place, position)? {
            position = found.next;
            let Some(name) = found.name() else {
                continue;
            };
            let node = self.changes.node(found.info.node);
            if !visit(name, node, found.info.kind) {
                return Ok(Position::At([found.start, 0]));
            }
        }
        Ok(Position::End)
    }

    fn create(&mut self, directory: Node, name: Name<'_>, kind: Kind) -> Result<Info, Error> {
        self.change(|files| files.create_element(directory, name, kind))
    }

    fn remove(&mut self, directory: Node, name: Name<'_>) -> Result<Option<Node>, Error> {
        self.change(|files| files.remove_element(directory, name).map(Some))
    }

    fn rename(
        &mut self,
        from: (Node, Name<'_>),
        to: (Node, Name<'_>),
    ) -> Result<Option<Node>, Error> {
        self.change(|files| files.rename_element(from, to))
    }

    fn release(&mut self, node: Node) -> Result<(), Error> {
        self.change(|files| files.release_element(node))
    }

    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        if node == ROOT {
            return Err(Error::IsDirectory);
        }
        let element = self.element(node)?;
        match element.info.kind {
            Kind::File => {}
            Kind::Directory => return Err(Error::IsDirectory),
            Kind::Other => return Err(Error::Unsupported),
        }
        let left = element.info.length.saturating_sub(position);
        let length = usize::try_from(left).map_or(target.len(), |left| left.min(target.len()));
        let written = element.written.saturating_sub(position);
        let written = usize::try_from(written).map_or(length, |written| written.min(length));
        let (written, empty) = target[..length].split_at_mut(written);
        self.blocks.read(element.chain, position, written)?;
        empty.fill(0);
        Ok(length)
    }

    fn write(&mut self, node: Node, position: u64, source: &[u8]) -> Result<(), Error> {
        self.change(|files| files.write_file(node, position, source))
    }

    fn set_length(&mut self, node: Node, length: u64) -> Result<(), Error> {
        self.change(|files| files.set_file_length(node, length))
    }

    fn sync(&mut self) -> Result<(), Error> {
        self.save_all()
    }
}

/// Questi formati conservano le maiuscole ma non le distinguono.
fn is_same(first: &str, second: &str) -> bool {
    let [first, second] = [first, second].map(|name| name.chars().flat_map(char::to_lowercase));
    first.eq(second)
}

#[cfg(test)]
mod tests;
