//! Descrizione del volume, nel primo settore, e lettura dei byte che contiene.

use alloc::vec::Vec;
use core::mem;

use nova_vfs::{Disk, Error, SECTOR};

use crate::compression;
use crate::record::{Coding, Content, Run, UNIT};

const SIGNATURE: &[u8] = b"NTFS    ";
/// Byte del blocco più grande previsto dal formato.
const MAX_CLUSTER: u64 = 2 << 20;
/// Una descrizione o una parte di cartella non è mai più grande.
const MAX_RECORD: u64 = 64 << 10;
/// Si comprimono solo i volumi con blocchi fino a 4 KiB.
const MAX_UNIT: u64 = 64 << 10;

/// Legge un numero in un punto dei dati. È un errore se è fuori.
pub(crate) fn number<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], Error> {
    let bytes = data.get(offset..).and_then(|data| data.first_chunk());
    bytes.copied().ok_or(Error::Damaged)
}

pub(crate) fn short(data: &[u8], offset: usize) -> Result<u16, Error> {
    number(data, offset).map(u16::from_le_bytes)
}

pub(crate) fn word(data: &[u8], offset: usize) -> Result<u32, Error> {
    number(data, offset).map(u32::from_le_bytes)
}

pub(crate) fn long(data: &[u8], offset: usize) -> Result<u64, Error> {
    number(data, offset).map(u64::from_le_bytes)
}

/// Dimensioni in byte, posizioni in blocchi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) cluster: u64,
    pub(crate) clusters: u64,
    /// Tabella con la descrizione di ogni file.
    pub(crate) table: u64,
    pub(crate) record: usize,
}

impl Layout {
    pub(crate) fn is_present(first: &[u8; SECTOR]) -> bool {
        first[3..].starts_with(SIGNATURE)
    }

    pub(crate) fn read(first: &[u8; SECTOR], sectors: u64) -> Result<Self, Error> {
        if !Self::is_present(first) {
            return Err(Error::Unsupported);
        }
        let sector = usize::from(short(first, 11)?);
        if !sector.is_power_of_two() || !(SECTOR..=4096).contains(&sector) {
            return Err(Error::Damaged);
        }
        // Oltre 128 il valore è l'esponente, cambiato di segno.
        let count = match first[13] {
            count @ 0..=128 => u64::from(count),
            exponent => 1_u64.checked_shl(256 - u32::from(exponent)).unwrap_or(0),
        };
        let cluster = count.saturating_mul(sector as u64);
        if !cluster.is_power_of_two() || cluster > MAX_CLUSTER {
            return Err(Error::Damaged);
        }
        let length = long(first, 40)?.checked_mul(sector as u64);
        let length = length.ok_or(Error::Damaged)?;
        if length > sectors.saturating_mul(SECTOR as u64) {
            return Err(Error::Damaged);
        }
        // Se è positivo sono blocchi, altrimenti l'esponente dei byte, cambiato di segno.
        let size = i8::from_le_bytes([first[64]]);
        let record = if size > 0 {
            u64::from(size.unsigned_abs()) * cluster
        } else {
            1_u64.checked_shl(size.unsigned_abs().into()).unwrap_or(0)
        };
        if !record.is_power_of_two() || !(sector as u64..=MAX_RECORD).contains(&record) {
            return Err(Error::Damaged);
        }
        let layout = Self {
            cluster,
            clusters: length / cluster,
            table: long(first, 48)?,
            record: record as usize,
        };
        layout.check(layout.table, 1)?;
        Ok(layout)
    }

    /// Controlla che dei blocchi siano nel volume.
    pub(crate) fn check(&self, first: u64, count: u64) -> Result<(), Error> {
        let end = first.checked_add(count);
        let is_valid = end.is_some_and(|end| end <= self.clusters);
        is_valid.then_some(()).ok_or(Error::Damaged)
    }
}

pub(crate) struct Volume<D> {
    disk: D,
    pub(crate) layout: Layout,
    /// Ultimo gruppo di blocchi decompresso, con la sua posizione: di solito la lettura successiva lo usa ancora.
    unit: (u64, Vec<u8>),
}

impl<D: Disk> Volume<D> {
    pub(crate) fn new(disk: D, layout: Layout) -> Self {
        Self {
            disk,
            layout,
            unit: (0, Vec::new()),
        }
    }

    /// Legge una parte di un contenuto, che deve esserci tutta.
    pub(crate) fn content(
        &mut self,
        content: &Content,
        position: u64,
        target: &mut [u8],
    ) -> Result<(), Error> {
        let extents = match content {
            Content::Inside(data) => {
                let start = usize::try_from(position).map_err(|_| Error::Damaged)?;
                let data = data.get(start..).and_then(|data| data.get(..target.len()));
                target.copy_from_slice(data.ok_or(Error::Damaged)?);
                return Ok(());
            }
            Content::Outside(extents) => extents,
        };
        let end = position.checked_add(target.len() as u64);
        if end.is_none_or(|end| end > extents.length) {
            return Err(Error::Damaged);
        }
        let written = extents.written.saturating_sub(position);
        let written = usize::try_from(written).map_or(target.len(), |it| it.min(target.len()));
        let (target, empty) = target.split_at_mut(written);
        empty.fill(0);
        match extents.coding {
            Coding::Plain => self.plain(&extents.runs, position, target),
            Coding::Compressed => self.compressed(&extents.runs, position, target),
            Coding::Unknown => Err(Error::Unsupported),
        }
    }

    /// Legge blocchi non compressi.
    pub(crate) fn plain(
        &mut self,
        runs: &[Run],
        mut position: u64,
        mut target: &mut [u8],
    ) -> Result<(), Error> {
        let size = self.layout.cluster;
        while !target.is_empty() {
            let cluster = position / size;
            let index = runs.partition_point(|run| run.start + run.count <= cluster);
            let run = runs.get(index).ok_or(Error::Damaged)?;
            let distance = position - run.start * size;
            let left = run.count.saturating_mul(size) - distance;
            let length = usize::try_from(left).map_or(target.len(), |it| it.min(target.len()));
            let (part, rest) = target.split_at_mut(length);
            match run.place {
                Some(place) => {
                    self.layout.check(place, run.count)?;
                    self.read(place * size + distance, part)?;
                }
                None => part.fill(0),
            }
            position += length as u64;
            target = rest;
        }
        Ok(())
    }

    fn compressed(
        &mut self,
        runs: &[Run],
        mut position: u64,
        mut target: &mut [u8],
    ) -> Result<(), Error> {
        let size = self.layout.cluster * UNIT;
        if size > MAX_UNIT {
            return Err(Error::Damaged);
        }
        while !target.is_empty() {
            let first = position / size * UNIT;
            let start = (position % size) as usize;
            let length = target.len().min(size as usize - start);
            let (part, rest) = target.split_at_mut(length);
            let index = runs.partition_point(|run| run.start + run.count <= first);
            let near = runs[index..].iter();
            let near = near.take_while(|run| run.start < first + UNIT);
            let present = near.filter(|run| run.place.is_some()).map(|run| {
                let end = (run.start + run.count).min(first + UNIT);
                end - run.start.max(first)
            });
            // Un gruppo compresso occupa meno blocchi, seguiti da altri che mancano.
            match present.sum::<u64>() {
                0 => part.fill(0),
                UNIT => self.plain(runs, position, part)?,
                present => {
                    let run = &runs[index];
                    let place = run.place.ok_or(Error::Damaged)? + (first - run.start);
                    if self.unit.0 != place || self.unit.1.is_empty() {
                        let mut source = buffer((present * self.layout.cluster) as usize)?;
                        self.plain(runs, first * self.layout.cluster, &mut source)?;
                        let mut data = mem::take(&mut self.unit.1);
                        data.clear();
                        data.try_reserve_exact(size as usize)
                            .map_err(|_| Error::Memory)?;
                        data.resize(size as usize, 0);
                        compression::expand(&source, &mut data)?;
                        self.unit = (place, data);
                    }
                    part.copy_from_slice(&self.unit.1[start..start + length]);
                }
            }
            position += length as u64;
            target = rest;
        }
        Ok(())
    }

    /// Legge a partire da un byte del volume, che chi chiama ha già controllato.
    fn read(&mut self, position: u64, target: &mut [u8]) -> Result<(), Error> {
        let sector = position / SECTOR as u64;
        let start = position as usize % SECTOR;
        if start == 0 && target.len().is_multiple_of(SECTOR) {
            return self.sectors(sector, target);
        }
        let length = (start + target.len()).next_multiple_of(SECTOR);
        let mut data = buffer(length)?;
        self.sectors(sector, &mut data)?;
        target.copy_from_slice(&data[start..start + target.len()]);
        Ok(())
    }

    fn sectors(&mut self, sector: u64, target: &mut [u8]) -> Result<(), Error> {
        let read = self.disk.read(sector, target);
        read.map_err(|_| Error::Device)
    }
}

/// Memoria azzerata.
pub(crate) fn buffer(length: usize) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    data.try_reserve_exact(length).map_err(|_| Error::Memory)?;
    data.resize(length, 0);
    Ok(data)
}

/// Controlla e toglie le protezioni di una descrizione: gli ultimi due byte di ogni settore sono sostituiti da un
/// numero comune, e i valori veri stanno all'inizio. Se un settore non è stato scritto il numero è diverso.
pub(crate) fn restore(data: &mut [u8], signature: &[u8; 4]) -> Result<(), Error> {
    if !data.starts_with(signature) {
        return Err(Error::Damaged);
    }
    let start = usize::from(short(data, 4)?);
    let count = usize::from(short(data, 6)?);
    // Un valore ogni 512 byte, anche se i settori del disco sono più grandi.
    if count != data.len() / SECTOR + 1 {
        return Err(Error::Damaged);
    }
    let values = data.get(start..start + count * 2).ok_or(Error::Damaged)?;
    let values = values.to_vec();
    let (common, values) = values.split_at(2);
    let sectors = data.as_chunks_mut::<SECTOR>().0.iter_mut();
    for (sector, value) in sectors.zip(values.as_chunks::<2>().0) {
        let (_, last) = sector.split_at_mut(SECTOR - 2);
        if last != common {
            return Err(Error::Damaged);
        }
        last.copy_from_slice(value);
    }
    Ok(())
}
