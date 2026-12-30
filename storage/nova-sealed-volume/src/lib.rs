//! Volume in sola lettura che si controlla man mano che si legge.
//!
//! Dopo il contenuto c'è l'elenco delle impronte SHA-256, una per ogni blocco di [`BLOCK`] byte. Il [`Seal`] dice
//! quanto è lungo il contenuto e qual è l'impronta dell'elenco: chi lo conosce da una fonte fidata riconosce ogni
//! modifica del volume, anche nell'elenco.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use nova_vfs::{Disk, DiskError, SECTOR};
use sha2::{Digest, Sha256};

/// Byte controllati insieme: per usarne uno si leggono tutti.
pub const BLOCK: usize = 64 * 1024;
const BLOCK_SECTORS: u64 = (BLOCK / SECTOR) as u64;
const HASH: usize = 32;
type Hash = [u8; HASH];

/// Byte del contenuto, al massimo: l'elenco resta in memoria, e ne occupa 2 MiB.
const MAX_BLOCKS: u64 = 64 * 1024;
/// Blocchi già controllati che restano in memoria.
const KEPT: usize = 8;

/// Ciò che serve per controllare un volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seal {
    /// Blocchi del contenuto. L'elenco li segue.
    blocks: u32,
    /// Impronta dell'elenco.
    root: Hash,
}

impl Seal {
    pub const LENGTH: usize = 4 + HASH;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..4].copy_from_slice(&self.blocks.to_le_bytes());
        data[4..].copy_from_slice(&self.root);
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (blocks, root) = data.split_first_chunk()?;
        Self {
            blocks: u32::from_le_bytes(*blocks),
            root: root.try_into().ok()?,
        }
        .checked()
    }

    /// Legge la forma scritta da [`fmt::Display`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (blocks, digits) = text.split_once(':')?;
        let digits = digits.as_bytes();
        if digits.len() != 2 * HASH {
            return None;
        }
        let mut root = [0; HASH];
        for (byte, pair) in root.iter_mut().zip(digits.as_chunks::<2>().0) {
            let [high, low] = pair.map(|digit| char::from(digit).to_digit(16));
            *byte = (high? << 4 | low?) as u8;
        }
        let blocks = blocks.parse().ok()?;
        Self { blocks, root }.checked()
    }

    fn checked(self) -> Option<Self> {
        (1..=MAX_BLOCKS)
            .contains(&self.blocks.into())
            .then_some(self)
    }
}

impl fmt::Display for Seal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:", self.blocks)?;
        self.root
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

/// Byte del contenuto in un volume lungo `length`: il resto serve all'elenco. `None` se il volume non va bene.
#[must_use]
pub fn content_length(length: u64) -> Option<u64> {
    let blocks = length / BLOCK as u64;
    let list = (blocks * HASH as u64).div_ceil(BLOCK as u64);
    let content = blocks.checked_sub(list)?;
    (length.is_multiple_of(BLOCK as u64) && (1..=MAX_BLOCKS).contains(&content))
        .then_some(content * BLOCK as u64)
}

/// Scrive l'elenco dopo il contenuto di un volume, lungo [`content_length`]. `None` se la lunghezza non va bene.
pub fn seal(volume: &mut [u8]) -> Option<Seal> {
    let length = content_length(volume.len() as u64)?;
    let (content, rest) = volume.split_at_mut(usize::try_from(length).ok()?);
    let (blocks, _) = content.as_chunks::<BLOCK>();
    let mut root = Sha256::new();
    rest.fill(0);
    for (block, place) in blocks.iter().zip(rest.as_chunks_mut::<HASH>().0) {
        *place = Sha256::digest(block).into();
        root.update(*place);
    }
    Some(Seal {
        blocks: blocks.len() as u32,
        root: root.finalize().into(),
    })
}

/// Che cosa non corrisponde a quanto atteso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Altered {
    /// L'elenco delle impronte, o la lunghezza del volume.
    List,
    /// Un blocco del contenuto.
    Block(u32),
}

/// Blocco già controllato.
struct Kept {
    number: u32,
    /// Quando è servito l'ultima volta.
    used: u64,
    data: Box<[u8]>,
}

/// Il contenuto di un volume. Ciò che non corrisponde alla propria impronta non si può leggere.
pub struct SealedDisk<D> {
    disk: D,
    hashes: Vec<Hash>,
    kept: Vec<Kept>,
    clock: u64,
    report: fn(Altered),
}

impl<D: Disk> SealedDisk<D> {
    /// Legge e controlla l'elenco. `report` riceve ogni differenza trovata, ora o in seguito.
    pub fn new(mut disk: D, seal: &Seal, report: fn(Altered)) -> Result<Self, DiskError> {
        let start = u64::from(seal.blocks) * BLOCK_SECTORS;
        let length = seal.blocks as usize * HASH;
        let mut list = vec![0; length.next_multiple_of(SECTOR)];
        let end = start + (list.len() / SECTOR) as u64;
        let is_long_enough = end <= disk.sectors();
        if is_long_enough {
            disk.read(start, &mut list)?;
        }
        list.truncate(length);
        if !is_long_enough || Hash::from(Sha256::digest(&list)) != seal.root {
            report(Altered::List);
            return Err(DiskError);
        }
        Ok(Self {
            disk,
            hashes: list.as_chunks().0.to_vec(),
            kept: Vec::with_capacity(KEPT),
            clock: 0,
            report,
        })
    }

    /// Posizione tra i blocchi in memoria.
    fn load(&mut self, number: u32) -> Result<usize, DiskError> {
        self.clock += 1;
        if let Some(place) = self.kept.iter().position(|kept| kept.number == number) {
            self.kept[place].used = self.clock;
            return Ok(place);
        }
        let expected = self.hashes.get(number as usize).ok_or(DiskError)?;
        let mut data = if self.kept.len() < KEPT {
            vec![0; BLOCK].into_boxed_slice()
        } else {
            let oldest = (0..KEPT).min_by_key(|place| self.kept[*place].used);
            self.kept.swap_remove(oldest.unwrap_or(0)).data
        };
        // Si controlla la copia che si userà, non il disco: può cambiare tra una lettura e l'altra.
        self.disk
            .read(u64::from(number) * BLOCK_SECTORS, &mut data)?;
        if Hash::from(Sha256::digest(&data)) != *expected {
            (self.report)(Altered::Block(number));
            return Err(DiskError);
        }
        self.kept.push(Kept {
            number,
            used: self.clock,
            data,
        });
        Ok(self.kept.len() - 1)
    }
}

impl<D: Disk> Disk for SealedDisk<D> {
    fn sectors(&self) -> u64 {
        self.hashes.len() as u64 * BLOCK_SECTORS
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn block(&self) -> u32 {
        self.disk.block()
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let end = sector.checked_add(target.len().div_ceil(SECTOR) as u64);
        if !target.len().is_multiple_of(SECTOR) || end.is_none_or(|end| end > self.sectors()) {
            return Err(DiskError);
        }
        let mut number = (sector / BLOCK_SECTORS) as u32;
        let mut offset = (sector % BLOCK_SECTORS) as usize * SECTOR;
        let mut rest = target;
        while !rest.is_empty() {
            let place = self.load(number)?;
            let length = rest.len().min(BLOCK - offset);
            let (part, next) = rest.split_at_mut(length);
            part.copy_from_slice(&self.kept[place].data[offset..][..length]);
            rest = next;
            offset = 0;
            number += 1;
        }
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
