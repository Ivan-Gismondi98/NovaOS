//! Blocchi del disco e catene che li legano, comuni a tutti i formati.

use alloc::collections::BTreeMap;
use alloc::vec;

use nova_vfs::{Disk, Error, SECTOR};

use crate::cache::{Cache, Sector};

/// Numero del primo blocco.
pub(crate) const FIRST: u32 = 2;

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

    /// Valore dell'ultimo blocco di una catena.
    fn last(self) -> u32 {
        self.end() | 7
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
    /// Settori di una copia, e quante vanno tenute uguali a partire da quella in uso.
    pub(crate) table_length: u64,
    pub(crate) copies: u64,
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
            table_length,
            copies: 1,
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
    /// Contenuto vuoto.
    pub(crate) const EMPTY: Self = Self::linked(0);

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

/// Punto di una catena già raggiunto.
#[derive(Clone, Copy, Default)]
struct Reached {
    first: u32,
    index: u32,
    cluster: u32,
}

pub(crate) struct Blocks<D> {
    pub(crate) disk: D,
    pub(crate) area: Area,
    /// Tabella dei blocchi. Le modifiche raggiungono il disco con [`Self::settle`].
    table: Cache,
    /// Cartelle e parti di settore dei file. Le modifiche raggiungono il disco subito.
    data: Cache,
    /// Mappa dei blocchi occupati, solo con exFAT.
    bitmap: Option<(Chain, Cache)>,
    reached: Reached,
    /// Da dove cercare un blocco libero.
    pub(crate) hint: u32,
    /// Ci sono blocchi appena occupati che il disco può non aver ancora registrato.
    is_unsettled: bool,
    /// Cartelle exFAT i cui blocchi non sono più tutti vicini: primo blocco, e quanti lo erano.
    pub(crate) divided: BTreeMap<u32, u32>,
}

impl<D: Disk> Blocks<D> {
    pub(crate) fn new(disk: D, area: Area) -> Self {
        Self {
            disk,
            area,
            table: Cache::new(16, area.copies, area.table_length),
            data: Cache::new(64, 1, 0),
            bitmap: None,
            reached: Reached::default(),
            hint: FIRST,
            is_unsettled: false,
            divided: BTreeMap::new(),
        }
    }

    /// Da ora i blocchi si occupano e si liberano in questa mappa.
    pub(crate) fn use_bitmap(&mut self, chain: Chain) {
        self.bitmap = Some((chain, Cache::new(8, 1, 0)));
    }

    pub(crate) fn sector(&mut self, sector: u64) -> Result<&Sector, Error> {
        self.data.read(&mut self.disk, sector)
    }

    /// Cambia una parte di un settore, che raggiunge il disco con [`Self::write_back`].
    pub(crate) fn change(&mut self, sector: u64, start: usize, data: &[u8]) -> Result<(), Error> {
        self.data.change(&mut self.disk, sector, start, data)
    }

    pub(crate) fn write_back(&mut self) -> Result<(), Error> {
        self.data.write_back(&mut self.disk)
    }

    pub(crate) fn flush(&mut self) -> Result<(), Error> {
        self.disk.flush().map_err(|_| Error::Device)
    }

    /// Registra sul disco i blocchi occupati e liberati. Va chiamata prima di scrivere una descrizione che li usa:
    /// dopo un'interruzione un blocco non deve appartenere a un file e risultare libero.
    pub(crate) fn settle(&mut self) -> Result<(), Error> {
        self.table.write_back(&mut self.disk)?;
        if let Some((_, bitmap)) = &mut self.bitmap {
            bitmap.write_back(&mut self.disk)?;
        }
        if self.is_unsettled {
            self.flush()?;
            self.is_unsettled = false;
        }
        Ok(())
    }

    /// Settore, byte e lunghezza del valore di un blocco nella tabella. Con FAT12 può stare in due settori.
    fn link_bytes(&mut self, cluster: u32) -> Result<([u8; 4], usize), Error> {
        let (offset, length) = self.area.width.position(cluster);
        let mut bytes = [0; 4];
        for (index, byte) in (offset..).zip(&mut bytes[..length]) {
            let sector = self.area.table + index / SECTOR as u64;
            let data = self.table.read(&mut self.disk, sector)?;
            *byte = data[(index % SECTOR as u64) as usize];
        }
        Ok((bytes, length))
    }

    /// Valore della tabella per un blocco.
    pub(crate) fn link(&mut self, cluster: u32) -> Result<u32, Error> {
        let value = u32::from_le_bytes(self.link_bytes(cluster)?.0);
        Ok(match self.area.width {
            Width::Bits12 if !cluster.is_multiple_of(2) => value >> 4,
            Width::Bits12 => value & 0xfff,
            Width::Bits28 => value & 0x0fff_ffff,
            Width::Bits16 | Width::Bits32 => value,
        })
    }

    pub(crate) fn set_link(&mut self, cluster: u32, value: u32) -> Result<(), Error> {
        let (bytes, length) = self.link_bytes(cluster)?;
        let old = u32::from_le_bytes(bytes);
        let value = match self.area.width {
            Width::Bits12 if !cluster.is_multiple_of(2) => old & 0xf | value << 4,
            Width::Bits12 => old & 0xf000 | value,
            // I 4 bit più alti non sono nostri.
            Width::Bits28 => old & 0xf000_0000 | value,
            Width::Bits16 | Width::Bits32 => value,
        };
        let (offset, _) = self.area.width.position(cluster);
        for (index, byte) in (offset..).zip(&value.to_le_bytes()[..length]) {
            let sector = self.area.table + index / SECTOR as u64;
            let start = (index % SECTOR as u64) as usize;
            self.table.change(&mut self.disk, sector, start, &[*byte])?;
        }
        Ok(())
    }

    /// Settore, byte e bit di un blocco nella mappa di quelli occupati.
    fn bit(&mut self, chain: Chain, cluster: u32) -> Result<(u64, usize, u8), Error> {
        let index = cluster - FIRST;
        let sector = u64::from(index / 8) / SECTOR as u64;
        let sector = self.directory_sector(Place::Chain(chain), sector)?;
        let start = (index / 8) as usize % SECTOR;
        Ok((sector.ok_or(Error::Damaged)?, start, 1 << (index % 8)))
    }

    pub(crate) fn is_free(&mut self, cluster: u32) -> Result<bool, Error> {
        let Some((chain, _)) = &self.bitmap else {
            return Ok(self.link(cluster)? == 0);
        };
        let chain = *chain;
        let (sector, start, bit) = self.bit(chain, cluster)?;
        let Some((_, bitmap)) = &mut self.bitmap else {
            return Err(Error::Damaged);
        };
        Ok(bitmap.read(&mut self.disk, sector)?[start] & bit == 0)
    }

    /// Occupa o libera un blocco. Uno occupato è l'ultimo della sua catena.
    fn mark(&mut self, cluster: u32, is_used: bool) -> Result<(), Error> {
        let Some((chain, _)) = &self.bitmap else {
            return self.set_link(cluster, if is_used { self.area.width.last() } else { 0 });
        };
        let chain = *chain;
        let (sector, start, bit) = self.bit(chain, cluster)?;
        let Some((_, bitmap)) = &mut self.bitmap else {
            return Err(Error::Damaged);
        };
        let old = bitmap.read(&mut self.disk, sector)?[start];
        let new = if is_used { old | bit } else { old & !bit };
        bitmap.change(&mut self.disk, sector, start, &[new])
    }

    /// Occupa un blocco libero, se può proprio `near`.
    fn allocate(&mut self, near: Option<u32>) -> Result<u32, Error> {
        let end = FIRST + self.area.clusters;
        let hint = if (FIRST..end).contains(&self.hint) {
            self.hint
        } else {
            FIRST
        };
        let near = near.filter(|cluster| *cluster < end);
        for cluster in near.into_iter().chain(hint..end).chain(FIRST..hint) {
            if self.is_free(cluster)? {
                self.mark(cluster, true)?;
                self.is_unsettled = true;
                self.hint = cluster + 1;
                return Ok(cluster);
            }
        }
        Err(Error::Full)
    }

    /// Allunga una catena, che ha già `have` blocchi, fino ad averne `need`. Se lo spazio non basta non cambia nulla.
    ///
    /// Dopo un'interruzione l'ultimo blocco può indicarne uno libero. Per un file non importa, perché vale la sua
    /// lunghezza; per una cartella `is_directory` lo evita.
    pub(crate) fn grow(
        &mut self,
        chain: &mut Chain,
        have: u32,
        need: u32,
        is_directory: bool,
    ) -> Result<(), Error> {
        for count in have..need {
            let added = self.add(chain, count, is_directory);
            if added == Err(Error::Full) {
                self.shrink(chain, count, have)?;
            }
            added?;
        }
        Ok(())
    }

    /// Aggiunge un blocco dopo i primi `count`.
    fn add(&mut self, chain: &mut Chain, count: u32, is_directory: bool) -> Result<(), Error> {
        if count == 0 {
            let first = self.allocate(None)?;
            // Finché può, exFAT non usa la tabella.
            let adjacent = self.bitmap.is_some().then_some(1);
            *chain = Chain { first, adjacent };
            return Ok(());
        }
        let last = self.cluster(*chain, count - 1)?.ok_or(Error::Damaged)?;
        let new = self.allocate(Some(last + 1))?;
        if chain.adjacent.is_some() {
            if new == last + 1 {
                chain.adjacent = Some(count + 1);
                return Ok(());
            }
            for cluster in chain.first..last {
                self.set_link(cluster, cluster + 1)?;
            }
            chain.adjacent = None;
        }
        // Con exFAT la mappa non dice quale sia l'ultimo.
        self.set_link(new, self.area.width.last())?;
        if is_directory {
            self.clear_cluster(new)?;
            self.settle()?;
        }
        self.is_unsettled = true;
        self.set_link(last, new)
    }

    /// Libera i blocchi di una catena che ne ha `have`, dopo i primi `keep`, e dice quanti. Nessuna descrizione deve
    /// più usarli.
    pub(crate) fn shrink(&mut self, chain: &mut Chain, have: u32, keep: u32) -> Result<u32, Error> {
        self.reached = Reached::default();
        if chain.first == 0 || keep >= have {
            return Ok(0);
        }
        let mut next = self.cluster(*chain, keep)?;
        self.reached = Reached::default();
        if keep > 0 && chain.adjacent.is_none() && next.is_some() {
            let last = self.cluster(*chain, keep - 1)?.ok_or(Error::Damaged)?;
            self.set_link(last, self.area.width.last())?;
        }
        let mut freed = 0;
        while keep + freed < have
            && let Some(cluster) = next
        {
            next = match chain.adjacent {
                Some(count) => (keep + freed + 1 < count).then_some(cluster + 1),
                // Una catena danneggiata si libera fin dove è valida.
                None => self.next(cluster).or_else(|error| match error {
                    Error::Damaged => Ok(None),
                    error => Err(error),
                })?,
            };
            self.mark(cluster, false)?;
            self.hint = self.hint.min(cluster);
            freed += 1;
        }
        match keep {
            0 => *chain = Chain::EMPTY,
            _ => chain.adjacent = chain.adjacent.map(|count| count.min(keep)),
        }
        self.reached = Reached::default();
        Ok(freed)
    }

    /// Numero di blocchi di una catena.
    pub(crate) fn count(&mut self, chain: Chain) -> Result<u32, Error> {
        if let Some(count) = chain.adjacent {
            return Ok(count);
        }
        let mut count = 0;
        while self.cluster(chain, count)?.is_some() {
            count += 1;
        }
        Ok(count)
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
        if index > self.area.clusters {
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

    /// Settore che contiene un byte di una catena, e quanti ne seguono sul disco senza interruzioni, fino a `most`.
    fn locate(&mut self, chain: Chain, position: u64, most: usize) -> Result<(u64, usize), Error> {
        let size = self.area.cluster_sectors;
        let sector = position / SECTOR as u64;
        let inside = sector % size;
        let mut index = u32::try_from(sector / size).map_err(|_| Error::Damaged)?;
        let mut last = self.cluster(chain, index)?.ok_or(Error::Damaged)?;
        let first = self.area.sector(last) + inside;
        // I blocchi vicini si usano insieme.
        let mut sectors = size - inside;
        while sectors < most as u64 && self.cluster(chain, index + 1)? == Some(last + 1) {
            (index, last, sectors) = (index + 1, last + 1, sectors + size);
        }
        Ok((first, most.min(sectors as usize)))
    }

    /// Riempie `target` con il contenuto di una catena. È un errore se finisce prima.
    pub(crate) fn read(
        &mut self,
        chain: Chain,
        position: u64,
        target: &mut [u8],
    ) -> Result<(), Error> {
        let mut done = 0;
        while done < target.len() {
            let position = position + done as u64;
            let start = position as usize % SECTOR;
            let rest = &mut target[done..];
            let whole = rest.len() / SECTOR;
            if start != 0 || whole == 0 {
                let (sector, _) = self.locate(chain, position, 1)?;
                let data = &self.data.read(&mut self.disk, sector)?[start..];
                let count = data.len().min(rest.len());
                rest[..count].copy_from_slice(&data[..count]);
                done += count;
                continue;
            }
            let (sector, sectors) = self.locate(chain, position, whole)?;
            let count = sectors * SECTOR;
            let read = self.disk.read(sector, &mut rest[..count]);
            read.map_err(|_| Error::Device)?;
            done += count;
        }
        Ok(())
    }

    /// Scrive in una catena, che deve avere già tutti i blocchi.
    pub(crate) fn write(
        &mut self,
        chain: Chain,
        position: u64,
        source: &[u8],
    ) -> Result<(), Error> {
        let mut done = 0;
        while done < source.len() {
            let position = position + done as u64;
            let start = position as usize % SECTOR;
            let rest = &source[done..];
            let whole = rest.len() / SECTOR;
            if start != 0 || whole == 0 {
                let (sector, _) = self.locate(chain, position, 1)?;
                let count = rest.len().min(SECTOR - start);
                self.change(sector, start, &rest[..count])?;
                self.write_back()?;
                done += count;
                continue;
            }
            let (sector, sectors) = self.locate(chain, position, whole)?;
            let count = sectors * SECTOR;
            self.write_sectors(sector, &rest[..count])?;
            done += count;
        }
        Ok(())
    }

    fn write_sectors(&mut self, sector: u64, source: &[u8]) -> Result<(), Error> {
        self.data.forget(sector, (source.len() / SECTOR) as u64);
        let written = self.disk.write(sector, source);
        written.map_err(|_| Error::Device)
    }

    fn clear_cluster(&mut self, cluster: u32) -> Result<(), Error> {
        let zeros = vec![0; self.area.cluster_bytes() as usize];
        self.write_sectors(self.area.sector(cluster), &zeros)
    }

    /// Scrive zeri da un byte di una catena fino a un altro, escluso.
    pub(crate) fn clear(&mut self, chain: Chain, mut start: u64, end: u64) -> Result<(), Error> {
        let zeros = vec![0; 64 << 10];
        while start < end {
            // Dopo la prima parte si scrivono settori interi.
            let length = zeros.len() as u64 - start % SECTOR as u64;
            let length = length.min(end - start);
            self.write(chain, start, &zeros[..length as usize])?;
            start += length;
        }
        Ok(())
    }
}
