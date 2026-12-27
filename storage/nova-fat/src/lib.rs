//! Lettura dei filesystem FAT12, FAT16, FAT32 ed exFAT, usati da chiavette e schede di memoria.
//!
//! Offre l'interfaccia comune [`nova_vfs::FileSystem`], in sola lettura: questi formati non hanno un registro delle
//! modifiche, e una scrittura interrotta può rovinare anche gli altri file.
//!
//! Il disco può essere danneggiato o preparato da altri. Ogni valore si controlla prima dell'uso, e nessuna catena
//! di blocchi si segue più a lungo di quanto il disco permetta.

#![no_std]
#![forbid(unsafe_code)]

mod blocks;
mod entry;
mod exfat;
mod fat;
mod layout;

use nova_vfs::{Disk, Error, FileSystem, Info, Kind, Name, Node, Position, Space};

use blocks::{Blocks, Cache, Chain, Place};
use entry::{ShortName, Text};
use layout::Layout;

/// Numero della cartella principale. Quello degli altri elementi indica dove si trova la loro descrizione sul disco, e
/// non è mai zero.
const ROOT: Node = Node(0);

enum Format {
    Fat(Layout),
    ExFat(exfat::Description),
}

pub struct FatFileSystem<D> {
    blocks: Blocks<D>,
    format: Format,
    /// Blocchi liberi.
    free: u64,
}

/// File o cartella, con i blocchi del suo contenuto.
struct Element {
    info: Info,
    chain: Chain,
    /// Byte già scritti. Quelli che seguono, fino alla lunghezza, valgono zero.
    written: u64,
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
    pub fn mount(mut disk: D) -> Result<Self, Error> {
        let mut first = Cache::EMPTY;
        let first = first.read(&mut disk, 0)?;
        let (format, area) = if exfat::Description::is_present(first) {
            let description = exfat::Description::read(first, disk.sectors())?;
            (Format::ExFat(description), description.area)
        } else {
            let layout = Layout::read(first, disk.sectors())?;
            (Format::Fat(layout), layout.area)
        };
        let mut blocks = Blocks::new(disk, area);
        let free = match &format {
            Format::Fat(layout) => fat::count_free(&mut blocks, layout),
            Format::ExFat(description) => description.count_free(&mut blocks),
        }?;
        Ok(Self {
            blocks,
            format,
            free,
        })
    }

    fn element(&mut self, node: Node) -> Result<Element, Error> {
        match &self.format {
            Format::Fat(layout) => fat::element(&mut self.blocks, layout, node),
            Format::ExFat(_) => exfat::element(&mut self.blocks, node),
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
        let place = self.place(directory)?;
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::NotFound)?;
        let mut position = 0;
        while let Some(found) = self.find_from(place, position)? {
            if found.is(name) {
                return Ok(found.info);
            }
            position = found.next;
        }
        Err(Error::NotFound)
    }

    fn list(
        &mut self,
        directory: Node,
        position: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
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
            if !visit(name, found.info.node, found.info.kind) {
                return Ok(Position::At([found.start, 0]));
            }
        }
        Ok(Position::End)
    }

    fn create(&mut self, _: Node, _: Name<'_>, _: Kind) -> Result<Info, Error> {
        Err(Error::ReadOnly)
    }

    fn remove(&mut self, _: Node, _: Name<'_>) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn rename(&mut self, _: (Node, Name<'_>), _: (Node, Name<'_>)) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn release(&mut self, _: Node) -> Result<(), Error> {
        Err(Error::ReadOnly)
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

    fn write(&mut self, _: Node, _: u64, _: &[u8]) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn set_length(&mut self, _: Node, _: u64) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn sync(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

/// Questi formati conservano le maiuscole ma non le distinguono.
fn is_same(first: &str, second: &str) -> bool {
    let [first, second] = [first, second].map(|name| name.chars().flat_map(char::to_lowercase));
    first.eq(second)
}

#[cfg(test)]
mod tests;
