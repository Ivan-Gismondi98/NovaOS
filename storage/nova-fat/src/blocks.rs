//! Blocchi del disco e catene che li legano, comuni a tutti i formati.

use nova_vfs::{Disk, Error, SECTOR};

/// Numero del primo blocco.
pub(crate) const FIRST: u32 = 2;

type Sector = [u8; SECTOR];

/// Bit di ogni valore della tabella dei blocchi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    Bits12,
    Bits16,
    /// FAT32, che usa 28 bit su 32.
    Bits28,
    /// exFAT.
    Bits32,
}

impl Width {
    /// Bit occupati nella tabella.
    pub(crate) fn bits(self) -> u64 {
        match self {
            Self::Bits12 => 12,
            Self::Bits16 => 16,
            Self::Bits28 | Self::Bits32 => 32,
        }
    }

    /// Primo byte del valore di un blocco, e quanti leggerne.
    fn position(self, cluster: u32) -> (u64, usize) {
        let cluster = u64::from(cluster);
        match self {
            Self::Bits12 => (cluster + cluster / 2, 2),
            Self::Bits16 => (cluster * 2, 2),
            Self::Bits28 | Self::Bits32 => (cluster * 4, 4),
        }
    }

    /// Primo dei valori che indicano l'ultimo blocco di una catena.
    pub(crate) fn end(self) -> u32 {
        match self {
            Self::Bits12 => 0xff8,
            Self::Bits16 => 0xfff8,
            Self::Bits28 => 0x0fff_fff8,
            Self::Bits32 => 0xffff_fff8,
        }
    }
}

/// Parte del disco divisa in blocchi. Posizioni e dimensioni sono in settori da [`SECTOR`] byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) width: Width,
    /// Copia in uso della tabella dei blocchi.
    pub(crate) table: u64,
    pub(crate) start: u64,
    pub(crate) cluster_sectors: u64,
    pub(crate) clusters: u32,
}

impl Area {
    /// Con `table_length` settori per la tabella. Contano solo i blocchi che vi hanno un posto.
    pub(crate) fn new(
        width: Width,
        (table, table_length): (u64, u64),
        start: u64,
        cluster_sectors: u64,
        clusters: u64,
    ) -> Self {
        let places = table_length * (SECTOR * 8) as u64 / width.bits();
        let clusters = clusters
            .min(places.saturating_sub(FIRST.into()))
            .min((width.end() - 8).into());
        Self {
            width,
            table,
            start,
            cluster_sectors,
            clusters: clusters as u32,
        }
    }

    pub(crate) fn end(&self) -> u64 {
        self.start + u64::from(self.clusters) * self.cluster_sectors
    }

    pub(crate) fn cluster_bytes(&self) -> u64 {
        self.cluster_sectors * SECTOR as u64
    }

    /// Controlla il numero di un blocco.
    pub(crate) fn check(&self, cluster: u32) -> Result<u32, Error> {
        let is_valid = (FIRST..FIRST + self.clusters).contains(&cluster);
        is_valid.then_some(cluster).ok_or(Error::Damaged)
    }

    /// Primo settore di un blocco controllato.
    pub(crate) fn sector(&self, cluster: u32) -> u64 {
        self.start + u64::from(cluster - FIRST) * self.cluster_sectors
    }
}

/// Blocchi di un file o di una cartella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chain {
    pub(crate) first: u32,
    /// Quanti sono, se stanno uno dopo l'altro e la tabella non li descrive.
    pub(crate) adjacent: Option<u32>,
}

impl Chain {
    /// Catena descritta dalla tabella.
    pub(crate) const fn linked(first: u32) -> Self {
        Self {
            first,
            adjacent: None,
        }
    }
}

/// Dove si trova il contenuto di una cartella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Settori fissi, per la cartella principale di FAT12 e FAT16.
    Fixed {
        start: u64,
        sectors: u64,
    },
    Chain(Chain),
}

/// Ultimo settore letto.
pub(crate) struct Cache {
    sector: Option<u64>,
    data: Sector,
}

impl Cache {
    pub(crate) const EMPTY: Self = Self {
        sector: None,
        data: [0; SECTOR],
    };

    pub(crate) fn read(&mut self, disk: &mut impl Disk, sector: u64) -> Result<&Sector, Error> {
        if self.sector != Some(sector) {
            self.sector = None;
            disk.read(sector, &mut self.data)
                .map_err(|_| Error::Device)?;
            self.sector = Some(sector);
        }
        Ok(&self.data)
    }
}

/// Punto di una catena già raggiunto.
#[derive(Clone, Copy, Default)]
struct Reached {
    first: u32,
    index: u32,
    cluster: u32,
}

pub(crate) struct Blocks<D> {
    disk: D,
    pub(crate) area: Area,
    /// Settore della tabella dei blocchi.
    table: Cache,
    data: Cache,
    reached: Reached,
}

impl<D: Disk> Blocks<D> {
    pub(crate) fn new(disk: D, area: Area) -> Self {
        Self {
            disk,
            area,
            table: Cache::EMPTY,
            data: Cache::EMPTY,
            reached: Reached::default(),
        }
    }

    pub(crate) fn sector(&mut self, sector: u64) -> Result<&Sector, Error> {
        self.data.read(&mut self.disk, sector)
    }

    /// Valore della tabella per un blocco.
    pub(crate) fn link(&mut self, cluster: u32) -> Result<u32, Error> {
        let (offset, length) = self.area.width.position(cluster);
        let mut bytes = [0; 4];
        for (index, byte) in (offset..).zip(&mut bytes[..length]) {
            let sector = self.area.table + index / SECTOR as u64;
            let data = self.table.read(&mut self.disk, sector)?;
            *byte = data[(index % SECTOR as u64) as usize];
        }
        let value = u32::from_le_bytes(bytes);
        Ok(match self.area.width {
            Width::Bits12 if !cluster.is_multiple_of(2) => value >> 4,
            Width::Bits12 => value & 0xfff,
            Width::Bits28 => value & 0x0fff_ffff,
            Width::Bits16 | Width::Bits32 => value,
        })
    }

    /// Blocco che segue, se non è l'ultimo.
    fn next(&mut self, cluster: u32) -> Result<Option<u32>, Error> {
        let link = self.link(cluster)?;
        if link >= self.area.width.end() {
            return Ok(None);
        }
        self.area.check(link).map(Some)
    }

    /// Blocco in questa posizione di una catena. Assente se la catena finisce prima.
    pub(crate) fn cluster(&mut self, chain: Chain, index: u32) -> Result<Option<u32>, Error> {
        let first = self.area.check(chain.first)?;
        // Una catena più lunga del disco passa due volte dallo stesso blocco.
        if index >= self.area.clusters {
            return Err(Error::Damaged);
        }
        if let Some(count) = chain.adjacent {
            // La somma non supera mai il doppio dei blocchi, ma il loro numero può occupare tutti i 32 bit.
            let cluster = first.checked_add(index).ok_or(Error::Damaged)?;
            return if index < count {
                self.area.check(cluster).map(Some)
            } else {
                Ok(None)
            };
        }
        if index == 0 {
            return Ok(Some(first));
        }
        let mut reached = Reached {
            first,
            index: 0,
            cluster: first,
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

    /// Settore di una cartella. Assente dopo l'ultimo.
    pub(crate) fn directory_sector(
        &mut self,
        place: Place,
        index: u64,
    ) -> Result<Option<u64>, Error> {
        let chain = match place {
            Place::Fixed { start, sectors } => return Ok((index < sectors).then(|| start + index)),
            Place::Chain(chain) => chain,
        };
        let size = self.area.cluster_sectors;
        let block = u32::try_from(index / size).map_err(|_| Error::Damaged)?;
        let cluster = self.cluster(chain, block)?;
        Ok(cluster.map(|cluster| self.area.sector(cluster) + index % size))
    }

    /// Riempie `target` con il contenuto di una catena. È un errore se finisce prima.
    pub(crate) fn read(
        &mut self,
        chain: Chain,
        position: u64,
        target: &mut [u8],
    ) -> Result<(), Error> {
        let size = self.area.cluster_sectors;
        let mut done = 0;
        while done < target.len() {
            let position = position + done as u64;
            let (sector, start) = (position / SECTOR as u64, position as usize % SECTOR);
            let inside = sector % size;
            let mut index = u32::try_from(sector / size).map_err(|_| Error::Damaged)?;
            let mut last = self.cluster(chain, index)?.ok_or(Error::Damaged)?;
            let sector = self.area.sector(last) + inside;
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
            while sectors < whole as u64 && self.cluster(chain, index + 1)? == Some(last + 1) {
                (index, last, sectors) = (index + 1, last + 1, sectors + size);
            }
            let count = whole.min(sectors as usize) * SECTOR;
            let read = self.disk.read(sector, &mut rest[..count]);
            read.map_err(|_| Error::Device)?;
            done += count;
        }
        Ok(())
    }
}
