//! Descrizione del filesystem e dei gruppi in cui è diviso.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, SECTOR};

use crate::Error;
use crate::hash::Hasher;
use crate::sum::sum;

/// Dimensione della descrizione del filesystem.
pub(crate) const SUPERBLOCK: usize = 1024;

const HAS_JOURNAL: u32 = 0x4;
const RESIZE_FILE: u32 = 0x10;
const CHOSEN_COPIES: u32 = 0x200;
const ORPHAN_FILE: u32 = 0x1000;
const RECOVER: u32 = 0x4;
const WIDE: u32 = 0x80;
const SCATTERED: u32 = 0x200;
const HAS_SUM_SEED: u32 = 0x2000;
/// Tipo negli elenchi, registro da completare, extent, 64 bit, gruppi uniti, seme delle somme.
const SUPPORTED: u32 = 0x2 | RECOVER | 0x40 | WIDE | SCATTERED | HAS_SUM_SEED;
const REQUIRED: u32 = 0x2;
const FEW_COPIES: u32 = 0x1;
const HUGE_FILES: u32 = 0x8;
const MANY_DIRECTORIES: u32 = 0x20;
const HAS_SUMS: u32 = 0x400;
/// Anche file grandi, campi aggiuntivi dei file e progetti.
const SUPPORTED_WRITABLE: u32 =
    FEW_COPIES | 0x2 | HUGE_FILES | MANY_DIRECTORIES | 0x40 | HAS_SUMS | 0x2000;

const STATE: usize = 0x3a;
const IS_CLEAN: u16 = 1;
const HAS_ERRORS: u16 = 2;

pub(crate) fn u16_at(data: &[u8], at: usize) -> u16 {
    data[at..]
        .first_chunk()
        .map_or(0, |bytes| u16::from_le_bytes(*bytes))
}

pub(crate) fn u32_at(data: &[u8], at: usize) -> u32 {
    data[at..]
        .first_chunk()
        .map_or(0, |bytes| u32::from_le_bytes(*bytes))
}

pub(crate) fn put_u16(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_u32(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[derive(Clone)]
pub(crate) struct Superblock {
    pub(crate) raw: Vec<u8>,
    pub(crate) block_size: usize,
    pub(crate) blocks: u64,
    pub(crate) first_block: u64,
    pub(crate) blocks_per_group: u32,
    pub(crate) inodes_per_group: u32,
    pub(crate) first_inode: u32,
    pub(crate) inode_size: usize,
    pub(crate) group_size: usize,
    pub(crate) groups: u32,
    pub(crate) has_sums: bool,
    pub(crate) seed: u32,
}

impl Superblock {
    /// `None` se non è una descrizione valida per un disco di `sectors` settori.
    fn decode(raw: &[u8], sectors: u64) -> Option<Result<Self, Error>> {
        let u32_at = |at| u32_at(raw, at);
        if u16_at(raw, 0x38) != 0xef53 {
            return None;
        }
        let has_sums = u32_at(0x64) & HAS_SUMS != 0;
        if has_sums && sum(!0, &raw[..0x3fc]) != u32_at(0x3fc) {
            return None;
        }
        let incompatible = u32_at(0x60);
        let writable = u32_at(0x64);
        // Un registro su un altro disco, o somme di un tipo futuro.
        let is_other = u32_at(0xe4) != 0 || has_sums && raw[0x175] != 1;
        if incompatible & !SUPPORTED != 0
            || incompatible & REQUIRED != REQUIRED
            || writable & !SUPPORTED_WRITABLE != 0
            || u32_at(0x4c) == 0
            || u32_at(0x18) > 2
            || is_other
        {
            return Some(Err(Error::Unsupported));
        }

        let block_size = SUPERBLOCK << u32_at(0x18);
        let is_wide = incompatible & WIDE != 0;
        let high = if is_wide { u32_at(0x150) } else { 0 };
        let blocks = u64::from(high) << 32 | u64::from(u32_at(0x4));
        let first_block = u64::from(u32_at(0x14));
        let blocks_per_group = u32_at(0x20);
        let inodes_per_group = u32_at(0x28);
        let inode_size = usize::from(u16_at(raw, 0x58));
        let group_size: usize = if is_wide {
            u16_at(raw, 0xfe).into()
        } else {
            32
        };
        let first_inode = u32_at(0x54);
        let bits = block_size as u32 * 8;
        let reserved =
            u64::from(if is_wide { u32_at(0x154) } else { 0 }) << 32 | u64::from(u32_at(8));
        let is_valid = first_block == u64::from(block_size == 1024)
            && blocks > first_block + 8
            && blocks <= sectors / (block_size / SECTOR) as u64
            && (256..=bits).contains(&blocks_per_group)
            && blocks_per_group.is_multiple_of(8)
            && (8..=bits).contains(&inodes_per_group)
            && inodes_per_group.is_multiple_of(8)
            && inode_size.is_power_of_two()
            && (128..=block_size).contains(&inode_size)
            && group_size.is_power_of_two()
            && (if is_wide { 64 } else { 32 }..=block_size).contains(&group_size)
            && reserved <= blocks / 2
            && first_inode > 10
            && first_inode < inodes_per_group;
        if !is_valid {
            return None;
        }
        let groups = (blocks - first_block).div_ceil(blocks_per_group.into());
        let groups = u32::try_from(groups).ok()?;
        let inodes = u32_at(0);
        if groups.checked_mul(inodes_per_group) != Some(inodes) {
            return None;
        }
        let seed = match incompatible & HAS_SUM_SEED {
            0 => sum(!0, &raw[0x68..0x78]),
            _ => u32_at(0x270),
        };
        let superblock = Self {
            raw: raw.to_vec(),
            block_size,
            blocks,
            first_block,
            blocks_per_group,
            inodes_per_group,
            first_inode,
            inode_size,
            group_size,
            groups,
            has_sums,
            seed,
        };
        let system = 1 + superblock.group_blocks() + superblock.reserved_blocks();
        (system < blocks_per_group.into()).then_some(Ok(superblock))
    }

    /// Legge la descrizione, oppure la sua seconda copia se è danneggiata. Vero nel secondo caso.
    pub(crate) fn read(disk: &mut impl Disk) -> Result<(Self, bool), Error> {
        let sectors = disk.sectors();
        let mut read = |start: u64| -> Result<_, Error> {
            let sector = start / SECTOR as u64;
            let mut raw = vec![0; SUPERBLOCK];
            if sector + 2 > sectors {
                return Ok(None);
            }
            disk.read(sector, &mut raw)?;
            let has_sums = u32_at(&raw, 0x64) & HAS_SUMS != 0;
            Ok(Self::decode(&raw, sectors).map(|decoded| (decoded, has_sums)))
        };
        let first = read(SUPERBLOCK as u64)?;
        // Senza somme potrebbe averle perse perché è danneggiata.
        if let Some((first, true)) = first {
            return first.map(|first| (first, false));
        }
        // La seconda copia sta all'inizio del secondo gruppo, che di solito è il più grande possibile.
        for block_size in [4096_u64, 1024, 2048] {
            let block = block_size * 8 + u64::from(block_size == 1024);
            if let Some((Ok(copy), has_sums)) = read(block * block_size)?
                && copy.block_size as u64 == block_size
                // Chi crea il filesystem dovrebbe scrivere uno, ma `rsext4` lascia zero.
                && u16_at(&copy.raw, 0x5a) <= 1
                && (first.is_none() || has_sums)
            {
                return Ok((copy, true));
            }
        }
        let (first, _) = first.ok_or(Error::Damaged)?;
        first.map(|first| (first, false))
    }

    pub(crate) fn u32(&self, at: usize) -> u32 {
        u32_at(&self.raw, at)
    }

    /// Blocchi occupati dalle descrizioni dei gruppi.
    pub(crate) fn group_blocks(&self) -> u64 {
        (u64::from(self.groups) * self.group_size as u64).div_ceil(self.block_size as u64)
    }

    /// Blocchi riservati per descrivere altri gruppi, se il filesystem si allarga.
    pub(crate) fn reserved_blocks(&self) -> u64 {
        u16_at(&self.raw, 0xce).into()
    }

    pub(crate) fn has_copy(&self, group: u32) -> bool {
        let is_power = |base: u32| {
            let mut power = base;
            while power < group {
                power = power.saturating_mul(base);
            }
            power == group
        };
        self.u32(0x64) & FEW_COPIES == 0 || group <= 1 || [3, 5, 7].into_iter().any(is_power)
    }

    pub(crate) fn group_start(&self, group: u32) -> u64 {
        self.first_block + u64::from(group) * u64::from(self.blocks_per_group)
    }

    pub(crate) fn blocks_in(&self, group: u32) -> u32 {
        let left = self.blocks - self.group_start(group);
        left.min(self.blocks_per_group.into()) as u32
    }

    pub(crate) fn has_huge_files(&self) -> bool {
        self.u32(0x64) & HUGE_FILES != 0
    }

    pub(crate) fn has_many_directories(&self) -> bool {
        self.u32(0x64) & MANY_DIRECTORIES != 0
    }

    /// Come si trovano i nomi nelle cartelle con un indice.
    pub(crate) fn hasher(&self, kind: u8) -> Hasher {
        Hasher {
            kind,
            seed: core::array::from_fn(|index| self.u32(0xec + index * 4)),
            is_unsigned: self.u32(0x160) & 2 != 0,
        }
    }

    pub(crate) fn journal(&self) -> Option<u32> {
        (self.u32(0x5c) & HAS_JOURNAL != 0).then(|| self.u32(0xe0))
    }

    /// File interno che elenca quelli eliminati ma ancora aperti.
    pub(crate) fn orphan_file(&self) -> Option<u32> {
        (self.u32(0x5c) & ORPHAN_FILE != 0).then(|| self.u32(0x280))
    }

    /// L'uso precedente si è interrotto: il registro contiene modifiche da completare.
    pub(crate) fn is_pending(&self) -> bool {
        self.u32(0x60) & RECOVER != 0 || self.u32(0xe8) != 0
    }

    pub(crate) fn set_pending(&mut self) {
        let value = self.u32(0x60) | RECOVER;
        put_u32(&mut self.raw, 0x60, value);
    }

    /// Dimentica le modifiche in sospeso.
    pub(crate) fn clear_pending(&mut self) {
        let value = self.u32(0x60) & !RECOVER;
        put_u32(&mut self.raw, 0x60, value);
        put_u32(&mut self.raw, 0xe8, 0);
    }

    /// I file possono indicare i propri blocchi con gli extent.
    pub(crate) fn has_extents(&self) -> bool {
        self.u32(0x60) & 0x40 != 0
    }

    /// Le copie stanno in due gruppi scelti alla creazione.
    pub(crate) fn has_chosen_copies(&self) -> bool {
        self.u32(0x5c) & CHOSEN_COPIES != 0
    }

    /// Un file interno elenca i blocchi riservati per descrivere altri gruppi.
    pub(crate) fn has_resize_file(&self) -> bool {
        self.u32(0x5c) & RESIZE_FILE != 0
    }

    /// Le strutture di un gruppo possono stare in un altro.
    pub(crate) fn set_scattered(&mut self) {
        let value = self.u32(0x60) | SCATTERED;
        put_u32(&mut self.raw, 0x60, value);
    }

    pub(crate) fn has_errors(&self) -> bool {
        u16_at(&self.raw, STATE) & HAS_ERRORS != 0
    }

    pub(crate) fn set_errors(&mut self) {
        let state = u16_at(&self.raw, STATE) | HAS_ERRORS;
        put_u16(&mut self.raw, STATE, state);
    }

    pub(crate) fn clear_errors(&mut self) {
        let state = u16_at(&self.raw, STATE) & !HAS_ERRORS | IS_CLEAN;
        put_u16(&mut self.raw, STATE, state);
    }

    pub(crate) fn free(&self) -> (u64, u32) {
        let high = if self.group_size >= 64 {
            self.u32(0x158)
        } else {
            0
        };
        (
            u64::from(high) << 32 | u64::from(self.u32(0xc)),
            self.u32(0x10),
        )
    }

    pub(crate) fn set_free(&mut self, blocks: u64, inodes: u32) {
        put_u32(&mut self.raw, 0xc, blocks as u32);
        if self.group_size >= 64 {
            put_u32(&mut self.raw, 0x158, (blocks >> 32) as u32);
        }
        put_u32(&mut self.raw, 0x10, inodes);
    }

    /// Prima copia, pronta per il disco.
    pub(crate) fn encode(&mut self) -> &[u8] {
        self.encode_copy(0)
    }

    /// La copia che sta in un gruppo.
    pub(crate) fn encode_copy(&mut self, group: u32) -> &[u8] {
        put_u16(&mut self.raw, 0x5a, group as u16);
        if self.has_sums {
            let sum = sum(!0, &self.raw[..0x3fc]);
            put_u32(&mut self.raw, 0x3fc, sum);
        }
        &self.raw
    }
}

/// Descrizione di un gruppo.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Group {
    pub(crate) raw: Vec<u8>,
}

/// Nessun file del gruppo è mai stato usato.
pub(crate) const INODES_UNUSED: u16 = 1;
/// Nessun blocco del gruppo è mai stato usato, a parte quelli del filesystem.
pub(crate) const BLOCKS_UNUSED: u16 = 2;

/// Mappe di un gruppo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Map {
    Blocks,
    Inodes,
}

impl Group {
    /// Numero diviso in due metà, la seconda presente solo nelle descrizioni lunghe.
    fn wide(&self, low: usize) -> u64 {
        let high = match self.raw.len() {
            64.. => u32_at(&self.raw, low + 0x20),
            _ => 0,
        };
        u64::from(high) << 32 | u64::from(u32_at(&self.raw, low))
    }

    fn count(&self, low: usize, high: usize) -> u32 {
        let high = match self.raw.len() {
            64.. => u16_at(&self.raw, high),
            _ => 0,
        };
        u32::from(high) << 16 | u32::from(u16_at(&self.raw, low))
    }

    fn set_count(&mut self, low: usize, high: usize, value: u32) {
        put_u16(&mut self.raw, low, value as u16);
        if self.raw.len() >= 64 {
            put_u16(&mut self.raw, high, (value >> 16) as u16);
        }
    }

    pub(crate) fn map(&self, map: Map) -> u64 {
        match map {
            Map::Blocks => self.wide(0),
            Map::Inodes => self.wide(4),
        }
    }

    fn set_wide(&mut self, low: usize, value: u64) {
        put_u32(&mut self.raw, low, value as u32);
        if self.raw.len() >= 64 {
            put_u32(&mut self.raw, low + 0x20, (value >> 32) as u32);
        }
    }

    pub(crate) fn set_map(&mut self, map: Map, block: u64) {
        match map {
            Map::Blocks => self.set_wide(0, block),
            Map::Inodes => self.set_wide(4, block),
        }
    }

    pub(crate) fn set_table(&mut self, block: u64) {
        self.set_wide(8, block);
    }

    pub(crate) fn table(&self) -> u64 {
        self.wide(8)
    }

    pub(crate) fn flags(&self) -> u16 {
        u16_at(&self.raw, 0x12)
    }

    pub(crate) fn clear_flags(&mut self, flags: u16) {
        let value = self.flags() & !flags;
        put_u16(&mut self.raw, 0x12, value);
    }

    /// File alla fine della tabella mai usati.
    pub(crate) fn unused(&self) -> u32 {
        self.count(0x1c, 0x32)
    }

    pub(crate) fn clear_unused(&mut self) {
        self.set_unused(0);
    }

    pub(crate) fn set_unused(&mut self, count: u32) {
        self.set_count(0x1c, 0x32, count);
    }

    /// Blocchi liberi, file liberi e cartelle.
    pub(crate) fn counts(&self) -> [u32; 3] {
        [
            self.count(0xc, 0x2c),
            self.count(0xe, 0x2e),
            self.count(0x10, 0x30),
        ]
    }

    pub(crate) fn set_counts(&mut self, [blocks, inodes, directories]: [u32; 3]) {
        self.set_count(0xc, 0x2c, blocks);
        self.set_count(0xe, 0x2e, inodes);
        self.set_count(0x10, 0x30, directories);
    }

    const fn sum_place(map: Map) -> (usize, usize) {
        match map {
            Map::Blocks => (0x18, 0x38),
            Map::Inodes => (0x1a, 0x3a),
        }
    }

    pub(crate) fn has_map_sum(&self, map: Map, sum: u32) -> bool {
        let (low, high) = Self::sum_place(map);
        let mask = if self.raw.len() >= 64 { !0 } else { 0xffff };
        self.count(low, high) == sum & mask
    }

    pub(crate) fn set_map_sum(&mut self, map: Map, sum: u32) {
        let (low, high) = Self::sum_place(map);
        self.set_count(low, high, sum);
    }

    fn sum(&self, superblock: &Superblock, group: u32) -> u16 {
        let mut raw = self.raw.clone();
        put_u16(&mut raw, 0x1e, 0);
        sum(sum(superblock.seed, &group.to_le_bytes()), &raw) as u16
    }

    pub(crate) fn seal(&mut self, superblock: &Superblock, group: u32) {
        if superblock.has_sums {
            let sum = self.sum(superblock, group);
            put_u16(&mut self.raw, 0x1e, sum);
        }
    }

    /// Le sue strutture stanno in posizioni possibili.
    pub(crate) fn is_placed(&self, superblock: &Superblock) -> bool {
        let table = superblock.inodes_per_group as usize * superblock.inode_size;
        let table = table.div_ceil(superblock.block_size) as u64;
        let places = [
            (self.map(Map::Blocks), 1),
            (self.map(Map::Inodes), 1),
            (self.table(), table),
        ];
        places.into_iter().all(|(start, length)| {
            let end = start.checked_add(length);
            start > superblock.first_block && end.is_some_and(|end| end <= superblock.blocks)
        })
    }

    pub(crate) fn is_valid(&self, superblock: &Superblock, group: u32) -> bool {
        let is_intact = match superblock.has_sums {
            true => u16_at(&self.raw, 0x1e) == self.sum(superblock, group),
            // Senza somme non si può sapere quali parti non sono mai state usate, quindi lo sono tutte.
            false => self.flags() & (INODES_UNUSED | BLOCKS_UNUSED) == 0 && self.unused() == 0,
        };
        self.is_placed(superblock) && is_intact && self.unused() <= superblock.inodes_per_group
    }
}
