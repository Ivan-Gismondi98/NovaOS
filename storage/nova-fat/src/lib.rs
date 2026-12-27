//! Lettura dei filesystem FAT12, FAT16 e FAT32, usati da chiavette e schede di memoria.
//!
//! Offre l'interfaccia comune [`nova_vfs::FileSystem`], in sola lettura: FAT non ha un registro delle modifiche, e
//! una scrittura interrotta può rovinare anche gli altri file.
//!
//! Il disco può essere danneggiato o preparato da altri. Ogni valore si controlla prima dell'uso, e nessuna catena
//! di blocchi si segue più a lungo di quanto il disco permetta.

#![no_std]
#![forbid(unsafe_code)]

mod entry;
mod layout;

use nova_vfs::{Disk, Error, FileSystem, Info, Kind, Name, Node, Position, SECTOR, Space};

use entry::{ENTRY, Entry, LongName};
use layout::{Layout, Width};

/// Numero della cartella principale. Quello degli altri elementi è la posizione della loro descrizione sul disco, che
/// non è mai zero.
const ROOT: Node = Node(0);
const ENTRIES: u64 = (SECTOR / ENTRY) as u64;
/// Elementi di una cartella, al massimo, compresi quelli rimossi e le parti dei nomi.
const MAX_ENTRIES: u64 = 1 << 16;

type Sector = [u8; SECTOR];

/// Ultimo settore letto.
struct Cache {
    sector: Option<u64>,
    data: Sector,
}

impl Cache {
    const EMPTY: Self = Self {
        sector: None,
        data: [0; SECTOR],
    };

    fn read(&mut self, disk: &mut impl Disk, sector: u64) -> Result<&Sector, Error> {
        if self.sector != Some(sector) {
            self.sector = None;
            disk.read(sector, &mut self.data)
                .map_err(|_| Error::Device)?;
            self.sector = Some(sector);
        }
        Ok(&self.data)
    }
}

/// Dove si trova il contenuto di una cartella.
#[derive(Clone, Copy)]
enum Place {
    /// Settori fissi, per la cartella principale di FAT12 e FAT16.
    Fixed,
    /// Catena di blocchi, a partire da questo.
    Chain(u32),
}

/// Punto di una catena già raggiunto.
#[derive(Clone, Copy, Default)]
struct Reached {
    first: u32,
    index: u32,
    cluster: u32,
}

pub struct FatFileSystem<D> {
    disk: D,
    layout: Layout,
    free: u64,
    /// Settore della tabella dei blocchi.
    table: Cache,
    data: Cache,
    reached: Reached,
}

/// Elemento trovato in una cartella.
struct Found {
    entry: Entry,
    long: LongName,
    node: Node,
    /// Posizione della prima descrizione, nome compreso, e di quella che segue.
    start: u64,
    next: u64,
}

impl<D: Disk> FatFileSystem<D> {
    pub fn mount(mut disk: D) -> Result<Self, Error> {
        let mut table = Cache::EMPTY;
        let layout = Layout::read(table.read(&mut disk, 0)?, disk.sectors())?;
        let mut files = Self {
            disk,
            layout,
            free: 0,
            table: Cache::EMPTY,
            data: Cache::EMPTY,
            reached: Reached::default(),
        };
        files.free = files.count_free()?;
        Ok(files)
    }

    /// Blocchi liberi. Con FAT32 contarli richiederebbe troppo tempo: vale il numero indicato dal disco, che può
    /// non essere esatto.
    fn count_free(&mut self) -> Result<u64, Error> {
        if let Some(sector) = self.layout.summary {
            let data = self.data.read(&mut self.disk, sector)?;
            return Ok(layout::free_clusters(data)
                .filter(|free| *free <= self.layout.clusters)
                .unwrap_or(0)
                .into());
        }
        let mut free = 0;
        for cluster in 0..self.layout.clusters {
            free += u64::from(self.link(layout::FIRST + cluster)? == 0);
        }
        Ok(free)
    }

    /// Valore della tabella per un blocco.
    fn link(&mut self, cluster: u32) -> Result<u32, Error> {
        let (offset, length) = self.layout.width.position(cluster);
        let mut bytes = [0; 4];
        for (index, byte) in (offset..).zip(&mut bytes[..length]) {
            let sector = self.layout.table + index / SECTOR as u64;
            let data = self.table.read(&mut self.disk, sector)?;
            *byte = data[(index % SECTOR as u64) as usize];
        }
        let value = u32::from_le_bytes(bytes);
        Ok(match self.layout.width {
            Width::Bits12 if !cluster.is_multiple_of(2) => value >> 4,
            Width::Bits12 => value & 0xfff,
            Width::Bits16 => value,
            Width::Bits32 => value & 0x0fff_ffff,
        })
    }

    /// Blocco che segue, se non è l'ultimo.
    fn next(&mut self, cluster: u32) -> Result<Option<u32>, Error> {
        let link = self.link(cluster)?;
        if link >= self.layout.width.end() {
            return Ok(None);
        }
        self.layout.check(link).map(Some)
    }

    /// Blocco in questa posizione di una catena. Assente se la catena finisce prima.
    fn cluster(&mut self, first: u32, index: u32) -> Result<Option<u32>, Error> {
        // Una catena più lunga del disco passa due volte dallo stesso blocco.
        if index >= self.layout.clusters {
            return Err(Error::Damaged);
        }
        let mut reached = Reached {
            first,
            index: 0,
            cluster: self.layout.check(first)?,
        };
        if self.reached.first == first && self.reached.index <= index {
            reached = self.reached;
        }
        while reached.index < index {
            let Some(next) = self.next(reached.cluster)? else {
                return Ok(None);
            };
            (reached.cluster, reached.index) = (next, reached.index + 1);
        }
        self.reached = reached;
        Ok(Some(reached.cluster))
    }

    fn place(&mut self, directory: Node) -> Result<Place, Error> {
        if directory == ROOT {
            return Ok(self.layout.root.map_or(Place::Fixed, Place::Chain));
        }
        let entry = self.entry(directory)?;
        if entry.kind() != Kind::Directory {
            return Err(Error::NotDirectory);
        }
        Ok(Place::Chain(self.layout.check(entry.first())?))
    }

    /// Settore di una cartella. Assente dopo l'ultimo.
    fn directory_sector(&mut self, place: Place, index: u64) -> Result<Option<u64>, Error> {
        let first = match place {
            Place::Fixed => {
                let is_inside = index < self.layout.root_sectors;
                return Ok(is_inside.then_some(self.layout.root_start + index));
            }
            Place::Chain(first) => first,
        };
        let size = self.layout.cluster_sectors;
        let cluster = self.cluster(first, (index / size) as u32)?;
        Ok(cluster.map(|cluster| self.layout.sector(cluster) + index % size))
    }

    /// Primo elemento a partire da questa posizione.
    fn find_from(&mut self, place: Place, mut index: u64) -> Result<Option<Found>, Error> {
        let mut long = LongName::default();
        let mut start = index;
        while index < MAX_ENTRIES {
            let Some(sector) = self.directory_sector(place, index / ENTRIES)? else {
                return Ok(None);
            };
            let data = self.data.read(&mut self.disk, sector)?;
            let entry = Entry::read(data, (index % ENTRIES) as usize);
            if entry.is_end() {
                return Ok(None);
            }
            if entry.is_name() {
                if long.add(&entry) {
                    start = index;
                }
            } else if entry.is_used() {
                if !long.belongs_to(&entry) {
                    long = LongName::default();
                    start = index;
                }
                return Ok(Some(Found {
                    entry,
                    long,
                    node: Node(sector * ENTRIES + index % ENTRIES),
                    start,
                    next: index + 1,
                }));
            } else {
                long = LongName::default();
            }
            index += 1;
        }
        Ok(None)
    }

    fn entry(&mut self, node: Node) -> Result<Entry, Error> {
        let sector = node.0 / ENTRIES;
        if !(self.layout.root_start..self.layout.end).contains(&sector) {
            return Err(Error::Invalid);
        }
        let data = self.data.read(&mut self.disk, sector)?;
        let entry = Entry::read(data, (node.0 % ENTRIES) as usize);
        if entry.is_end() || entry.is_name() || !entry.is_used() {
            return Err(Error::Invalid);
        }
        Ok(entry)
    }
}

impl<D: Disk> FileSystem for FatFileSystem<D> {
    fn root(&self) -> Node {
        ROOT
    }

    fn space(&self) -> Space {
        let size = self.layout.cluster_sectors * SECTOR as u64;
        Space {
            total: u64::from(self.layout.clusters) * size,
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
        Ok(self.entry(node)?.info(node))
    }

    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error> {
        let place = self.place(directory)?;
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::NotFound)?;
        let mut position = 0;
        while let Some(found) = self.find_from(place, position)? {
            // Il nome breve vale anche quando ce n'è uno lungo.
            let is_same = found.long.text().is_some_and(|known| is_same(known, name))
                || is_same(found.entry.short_name().text(), name);
            if is_same {
                return Ok(found.entry.info(found.node));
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
            let short = found.entry.short_name();
            let long = found.long.text();
            let long = long.and_then(|text| Name::new(text.as_bytes()).ok());
            let Some(name) = long.or_else(|| Name::new(short.text().as_bytes()).ok()) else {
                // Nessuno dei due nomi è utilizzabile.
                continue;
            };
            if !visit(name, found.node, found.entry.kind()) {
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
        let entry = self.entry(node)?;
        match entry.kind() {
            Kind::File => {}
            Kind::Directory => return Err(Error::IsDirectory),
            Kind::Other => return Err(Error::Unsupported),
        }
        let left = u64::from(entry.length()).saturating_sub(position);
        let length = usize::try_from(left).map_or(target.len(), |left| left.min(target.len()));
        let target = &mut target[..length];
        let size = self.layout.cluster_sectors;
        let mut done = 0;
        while done < length {
            let position = position + done as u64;
            let (sector, start) = (position / SECTOR as u64, position as usize % SECTOR);
            let (index, inside) = ((sector / size) as u32, sector % size);
            // Un file più lungo dei suoi blocchi è danneggiato.
            let cluster = self.cluster(entry.first(), index)?;
            let cluster = cluster.ok_or(Error::Damaged)?;
            let sector = self.layout.sector(cluster) + inside;
            let rest = &mut target[done..];
            let whole = rest.len() / SECTOR;
            if start != 0 || whole == 0 {
                let data = &self.data.read(&mut self.disk, sector)?[start..];
                let count = data.len().min(rest.len());
                rest[..count].copy_from_slice(&data[..count]);
                done += count;
                continue;
            }
            // I blocchi vicini si leggono insieme.
            let mut sectors = size - inside;
            let mut last = cluster;
            while sectors < whole as u64 && self.next(last)? == Some(last + 1) {
                (last, sectors) = (last + 1, sectors + size);
            }
            let count = whole.min(sectors as usize) * SECTOR;
            let read = self.disk.read(sector, &mut rest[..count]);
            read.map_err(|_| Error::Device)?;
            done += count;
        }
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

/// FAT conserva le maiuscole ma non le distingue.
fn is_same(first: &str, second: &str) -> bool {
    let [first, second] = [first, second].map(|name| name.chars().flat_map(char::to_lowercase));
    first.eq(second)
}

#[cfg(test)]
mod tests;
