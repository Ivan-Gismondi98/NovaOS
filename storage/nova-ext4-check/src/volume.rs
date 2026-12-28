//! Accesso al disco per blocchi, e blocchi già assegnati.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};

use crate::Error;
use crate::inode::Inode;
use crate::layout::{BLOCKS_UNUSED, Group, INODES_UNUSED, Map, SUPERBLOCK, Superblock};

/// Filesystem di cui si conoscono descrizione e gruppi.
pub(crate) struct Volume<'a, D> {
    disk: &'a mut D,
    pub(crate) superblock: Superblock,
    pub(crate) groups: Vec<Group>,
}

impl<'a, D: Disk> Volume<'a, D> {
    pub(crate) fn new(disk: &'a mut D, superblock: Superblock, groups: Vec<Group>) -> Self {
        Self {
            disk,
            superblock,
            groups,
        }
    }

    /// Restituisce anche i gruppi la cui descrizione è danneggiata, già sostituita con la sua seconda copia se è valida.
    pub(crate) fn open(disk: &'a mut D, superblock: Superblock) -> Result<(Self, Vec<u32>), Error> {
        let mut volume = Self::new(disk, superblock, Vec::new());
        let first = volume.read_groups(0)?;
        let is_valid = |volume: &Self, (index, group): (usize, &Group)| {
            group.is_valid(&volume.superblock, index as u32)
        };
        let damaged: Vec<_> = (first.iter().enumerate())
            .filter(|group| !is_valid(&volume, *group))
            .map(|(index, _)| index as u32)
            .collect();
        volume.groups = first;
        if !damaged.is_empty() {
            // Un filesystem piccolo ha un solo gruppo, senza copia.
            let copies = match volume.superblock.groups {
                1 => Vec::new(),
                _ => volume.read_groups(1)?,
            };
            for index in damaged.iter().map(|index| *index as usize) {
                let copy = copies.get(index);
                let copy = copy.filter(|copy| is_valid(&volume, (index, copy)));
                let mut group = copy.unwrap_or(&volume.groups[index]).clone();
                // Se le posizioni sono sbagliate, le strutture non saranno dove ci si aspetta e non si scrive nulla.
                if !group.is_placed(&volume.superblock) {
                    return Err(Error::Damaged);
                }
                // La copia può risalire alla creazione del filesystem: si guarda tutta la tabella dei file.
                group.clear_flags(INODES_UNUSED | BLOCKS_UNUSED);
                group.clear_unused();
                volume.groups[index] = group;
            }
        }
        Ok((volume, damaged))
    }

    fn read_groups(&mut self, copy: u32) -> Result<Vec<Group>, Error> {
        let superblock = &self.superblock;
        let start = superblock.group_start(copy) + 1;
        let size = superblock.group_size;
        let count = superblock.groups as usize;
        let mut data = vec![0; superblock.group_blocks() as usize * superblock.block_size];
        self.read_blocks(start, &mut data)?;
        let groups = data.chunks_exact(size).take(count);
        Ok(groups.map(|raw| Group { raw: raw.to_vec() }).collect())
    }

    /// Scrive le descrizioni dei gruppi, con le loro somme.
    pub(crate) fn write_groups(&mut self) -> Result<(), DiskError> {
        self.write_groups_at(self.superblock.first_block + 1)
    }

    pub(crate) fn write_groups_at(&mut self, start: u64) -> Result<(), DiskError> {
        let superblock = &self.superblock;
        let mut data = vec![0; superblock.group_blocks() as usize * superblock.block_size];
        let groups = self.groups.iter_mut().enumerate();
        for (raw, (index, group)) in data.chunks_exact_mut(superblock.group_size).zip(groups) {
            group.seal(superblock, index as u32);
            raw.copy_from_slice(&group.raw);
        }
        self.write_block(start, &data)
    }

    pub(crate) fn write_superblock(&mut self) -> Result<(), DiskError> {
        let sector = (SUPERBLOCK / SECTOR) as u64;
        self.disk.write(sector, self.superblock.encode())
    }

    fn sector(&self, block: u64) -> u64 {
        block * (self.superblock.block_size / SECTOR) as u64
    }

    pub(crate) fn read_blocks(&mut self, block: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.disk.read(self.sector(block), target)
    }

    pub(crate) fn block(&mut self, block: u64) -> Result<Vec<u8>, DiskError> {
        let mut data = vec![0; self.superblock.block_size];
        self.read_blocks(block, &mut data)?;
        Ok(data)
    }

    pub(crate) fn write_block(&mut self, block: u64, data: &[u8]) -> Result<(), DiskError> {
        self.disk.write(self.sector(block), data)
    }

    pub(crate) fn flush(&mut self) -> Result<(), DiskError> {
        self.disk.flush()
    }

    /// Mostra a `visit` la descrizione di ogni file, anche di quelli eliminati.
    pub(crate) fn each_inode(
        &mut self,
        mut visit: impl FnMut(&mut Self, Inode) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let superblock = self.superblock.clone();
        let size = superblock.inode_size;
        let per_block = (superblock.block_size / size) as u32;
        for group in 0..superblock.groups {
            let description = &self.groups[group as usize];
            let unused = match description.flags() & INODES_UNUSED {
                0 => description.unused(),
                _ => superblock.inodes_per_group,
            };
            let count = superblock.inodes_per_group - unused;
            let table = description.table();
            for index in 0..count.div_ceil(per_block) {
                let data = self.block(table + u64::from(index))?;
                if data.iter().all(|byte| *byte == 0) {
                    continue;
                }
                let first = group * superblock.inodes_per_group + index * per_block + 1;
                for (number, raw) in (first..).zip(data.chunks_exact(size)) {
                    let raw = raw.to_vec();
                    visit(self, Inode { raw, number })?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn inode(&mut self, number: u32) -> Result<Inode, DiskError> {
        let (block, at) = self.inode_place(number);
        let raw = self.block(block)?[at..at + self.superblock.inode_size].to_vec();
        Ok(Inode { raw, number })
    }

    /// Scrive la descrizione di un file, con la sua somma.
    pub(crate) fn write_inode(&mut self, inode: &mut Inode) -> Result<(), DiskError> {
        inode.seal(&self.superblock);
        let (block, at) = self.inode_place(inode.number);
        let mut data = self.block(block)?;
        data[at..at + inode.raw.len()].copy_from_slice(&inode.raw);
        self.write_block(block, &data)
    }

    /// Blocco che contiene la descrizione di un file, e posizione al suo interno.
    pub(crate) fn inode_place(&self, number: u32) -> (u64, usize) {
        let superblock = &self.superblock;
        let index = number - 1;
        let group = &self.groups[(index / superblock.inodes_per_group) as usize];
        let at = (index % superblock.inodes_per_group) as usize * superblock.inode_size;
        let block = group.table() + (at / superblock.block_size) as u64;
        (block, at % superblock.block_size)
    }

    /// Blocchi occupati dal filesystem stesso. Errore se due strutture si sovrappongono.
    pub(crate) fn system_blocks(&self) -> Result<Used, Error> {
        let superblock = &self.superblock;
        let mut used = Used::new(superblock);
        let table = superblock.inodes_per_group as usize * superblock.inode_size;
        let table = table.div_ceil(superblock.block_size) as u64;
        for (index, group) in (0..).zip(&self.groups) {
            if superblock.has_copy(index) {
                let length = 1 + superblock.group_blocks() + superblock.reserved_blocks();
                let start = superblock.group_start(index);
                let left = superblock.blocks - start;
                used.claim(start, length.min(left)).map_err(damaged)?;
            }
            for (start, length) in [
                (group.map(Map::Blocks), 1),
                (group.map(Map::Inodes), 1),
                (group.table(), table),
            ] {
                used.claim(start, length).map_err(damaged)?;
            }
        }
        Ok(used)
    }
}

fn damaged(_: Conflict) -> Error {
    Error::Damaged
}

/// I blocchi appartengono già ad altri, o non esistono.
pub(crate) struct Conflict {
    pub(crate) is_outside: bool,
}

/// Blocchi in uso, uno per bit, come sul disco.
#[derive(Clone)]
pub(crate) struct Used {
    bits: Vec<u8>,
    first: u64,
    blocks: u64,
}

impl Used {
    pub(crate) fn new(superblock: &Superblock) -> Self {
        let blocks = superblock.blocks - superblock.first_block;
        Self {
            bits: vec![0; blocks.div_ceil(8) as usize],
            first: superblock.first_block,
            blocks,
        }
    }

    pub(crate) fn claim(&mut self, start: u64, length: u64) -> Result<(), Conflict> {
        let outside = Conflict { is_outside: true };
        let Some(start) = start.checked_sub(self.first) else {
            return Err(outside);
        };
        if start
            .checked_add(length)
            .is_none_or(|end| end > self.blocks)
        {
            return Err(outside);
        }
        for block in start..start + length {
            let bit = 1 << (block % 8);
            let byte = &mut self.bits[(block / 8) as usize];
            if *byte & bit != 0 {
                return Err(Conflict { is_outside: false });
            }
            *byte |= bit;
        }
        Ok(())
    }

    /// I blocchi esistono tutti.
    pub(crate) fn has(&self, start: u64, length: u64) -> bool {
        let start = start.checked_sub(self.first);
        let end = start.and_then(|start| start.checked_add(length));
        end.is_some_and(|end| end <= self.blocks)
    }

    /// Assegna i blocchi, che esistono, anche se appartengono già ad altri.
    pub(crate) fn mark(&mut self, start: u64, length: u64) {
        for block in start - self.first..start - self.first + length {
            self.bits[(block / 8) as usize] |= 1 << (block % 8);
        }
    }

    /// Libera i blocchi, che esistono.
    pub(crate) fn release(&mut self, start: u64, length: u64) {
        for block in start - self.first..start - self.first + length {
            self.bits[(block / 8) as usize] &= !(1 << (block % 8));
        }
    }

    /// Primo di `length` blocchi liberi di seguito in un gruppo.
    pub(crate) fn find(&self, superblock: &Superblock, group: u32, length: u64) -> Option<u64> {
        let start = superblock.group_start(group);
        let mut free = 0;
        for block in start..start + u64::from(superblock.blocks_in(group)) {
            free = if self.is_any(block, 1) { 0 } else { free + 1 };
            if free == length {
                return Some(block + 1 - length);
            }
        }
        None
    }

    /// Aggiunge i blocchi, tutti liberi, di un filesystem ingrandito.
    pub(crate) fn extend(&mut self, superblock: &Superblock) {
        self.blocks = superblock.blocks - self.first;
        self.bits.resize(self.blocks.div_ceil(8) as usize, 0);
    }

    /// Almeno uno dei blocchi, che esistono, appartiene a qualcuno.
    pub(crate) fn is_any(&self, start: u64, length: u64) -> bool {
        (start - self.first..start - self.first + length)
            .any(|block| self.bits[(block / 8) as usize] & 1 << (block % 8) != 0)
    }

    /// Mappa di un gruppo, lunga un blocco. I bit oltre la fine valgono uno.
    pub(crate) fn map(&self, superblock: &Superblock, group: u32) -> Vec<u8> {
        let start = (superblock.group_start(group) - self.first) as usize / 8;
        let count = superblock.blocks_in(group) as usize;
        let mut map = vec![0xff; superblock.block_size];
        let bytes = count.div_ceil(8);
        map[..bytes].copy_from_slice(&self.bits[start..start + bytes]);
        fill_after(&mut map, count);
        map
    }
}

/// Imposta i bit da `count` alla fine del byte.
pub(crate) fn fill_after(map: &mut [u8], count: usize) {
    if !count.is_multiple_of(8) {
        map[count / 8] |= 0xff << (count % 8);
    }
}
