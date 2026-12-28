//! Ingrandimento di un filesystem che nessuno sta usando, dopo che la sua partizione è stata allungata.
//!
//! Nessun file si sposta. Le descrizioni dei gruppi nuovi vanno accanto a quelle esistenti: gli strumenti di Linux
//! lasciano lì dei blocchi riservati, NOVA OS no, e allora prima si spostano le strutture che occupano quel posto.
//!
//! Il filesystem resta valido dopo ogni scrittura, ma finché non si finisce è segnato come da controllare: dopo
//! un'interruzione [`crate::repair`] lo sistema senza perdere nulla, e l'ingrandimento si può ripetere.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, SECTOR};

use crate::Error;
use crate::inode::Inode;
use crate::layout::{Group, Map, Superblock, put_u16, put_u32};
use crate::scan::{RESIZE, scan};
use crate::sum::sum;
use crate::volume::{Used, Volume};

/// Blocchi utili che un gruppo nuovo deve avere, oltre a quelli che lo descrivono. Lo stesso limite degli strumenti di
/// Linux.
const MIN_USEFUL: u64 = 50;

/// Ingrandimento già controllato, che non ha ancora scritto nulla.
pub struct Growth {
    superblock: Superblock,
    groups: Vec<Group>,
    used: Used,
    next: Superblock,
    moves: Vec<Move>,
}

/// Struttura di un gruppo da spostare per far posto alle descrizioni.
struct Move {
    group: usize,
    part: Part,
    from: u64,
    to: u64,
    length: u64,
}

/// Posizione e contenuto.
type Block = (u64, Vec<u8>);

#[derive(Clone, Copy)]
enum Part {
    Map(Map),
    Table,
}

/// Vero se il disco ha spazio che il filesystem non usa. Legge solo l'inizio: se quello spazio si possa davvero usare lo
/// dice [`plan_growth`].
pub fn is_short(disk: &mut impl Disk) -> Result<bool, Error> {
    let sectors = disk.sectors();
    let (superblock, _) = Superblock::read(disk)?;
    let target = sectors / (superblock.block_size / SECTOR) as u64;
    Ok(superblock.grown(target, u64::MAX).is_some())
}

/// Esamina il filesystem e prepara il suo ingrandimento fino alla fine del disco, senza scrivere. `None` se è già grande
/// quanto si può.
///
/// L'errore è [`Error::Unrepaired`] se contiene problemi, e [`Error::Full`] se non c'è posto per descrivere altro
/// spazio.
pub fn plan_growth(disk: &mut impl Disk) -> Result<Option<Growth>, Error> {
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    let sectors = disk.sectors();
    let (volume, scan) = scan(disk)?;
    if !scan.report.is_clean() {
        return Err(Error::Unrepaired);
    }
    let Volume {
        superblock, groups, ..
    } = volume;
    let used = scan.used.ok_or(Error::Unrepaired)?;
    // Le copie stanno in altri gruppi.
    if superblock.has_chosen_copies() {
        return Err(Error::Unsupported);
    }
    let target = sectors / (superblock.block_size / SECTOR) as u64;
    let growth = |next, moves| Growth {
        superblock: superblock.clone(),
        groups: groups.clone(),
        used: used.clone(),
        next,
        moves,
    };

    let Some(wanted) = superblock.grown(target, u64::MAX) else {
        return Ok(None);
    };
    let room = superblock.group_blocks() + superblock.reserved_blocks();
    if wanted.group_blocks() <= room {
        return Ok(Some(growth(wanted, Vec::new())));
    }
    // Un elenco di blocchi riservati non si può allungare.
    if !superblock.has_resize_file()
        && superblock.reserved_blocks() == 0
        && let Some(moves) = moves(&superblock, &groups, &used, wanted.group_blocks())
    {
        return Ok(Some(growth(wanted, moves)));
    }
    let next = superblock.grown(target, room).ok_or(Error::Full)?;
    Ok(Some(growth(next, Vec::new())))
}

/// Spostamenti che liberano, in ogni gruppo con una copia, il posto per `count` blocchi di descrizioni. `None` se
/// quel posto contiene file, o se non ce n'è un altro.
fn moves(superblock: &Superblock, groups: &[Group], used: &Used, count: u64) -> Option<Vec<Move>> {
    let areas: Vec<_> = (0..superblock.groups)
        .filter(|group| superblock.has_copy(*group))
        .map(|group| {
            let start = superblock.group_start(group) + 1 + superblock.group_blocks();
            let end = superblock.group_start(group) + 1 + count;
            // L'ultimo gruppo può essere corto.
            start.min(superblock.blocks)..end.min(superblock.blocks)
        })
        .collect();
    let mut busy = used.clone();
    let mut left = used.clone();
    for area in &areas {
        busy.mark(area.start, area.end - area.start);
    }
    let mut moves = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        for (part, from, length) in [
            (Part::Map(Map::Blocks), group.map(Map::Blocks), 1),
            (Part::Map(Map::Inodes), group.map(Map::Inodes), 1),
            (Part::Table, group.table(), superblock.table_blocks()),
        ] {
            let is_in_the_way =
                |area: &core::ops::Range<u64>| area.start < from + length && from < area.end;
            if !areas.iter().any(is_in_the_way) {
                continue;
            }
            // Meglio nello stesso gruppo.
            let own = index as u32;
            let others = (0..superblock.groups).filter(|other| *other != own);
            let to = core::iter::once(own)
                .chain(others)
                .find_map(|group| busy.find(superblock, group, length))?;
            busy.mark(to, length);
            left.release(from, length);
            moves.push(Move {
                group: index,
                part,
                from,
                to,
                length,
            });
        }
    }
    let is_free = |area: &core::ops::Range<u64>| !left.is_any(area.start, area.end - area.start);
    areas.iter().all(is_free).then_some(moves)
}

impl Growth {
    /// Byte che il filesystem avrà in più.
    #[must_use]
    pub const fn added(&self) -> u64 {
        (self.next.blocks - self.superblock.blocks) * self.superblock.block_size as u64
    }

    /// Ingrandisce il filesystem. `disk` è quello esaminato, che nessuno ha cambiato.
    pub fn apply(self, disk: &mut impl Disk) -> Result<(), Error> {
        let Self {
            superblock,
            groups,
            mut used,
            mut next,
            moves,
        } = self;
        let old = superblock.clone();
        let mut volume = Volume::new(disk, superblock, groups);
        volume.superblock.set_errors();
        let has_moved_away = |one: &Move| old.group_of(one.to) != one.group as u32;
        if moves.iter().any(has_moved_away) {
            volume.superblock.set_scattered();
            next.set_scattered();
        }
        volume.write_superblock()?;
        volume.flush()?;

        let mut changed: Vec<_> = moves
            .iter()
            .flat_map(|one| [one.from, one.to])
            .map(|block| old.group_of(block))
            .collect();
        for one in &moves {
            volume.copy(one.from, one.to, one.length)?;
            let group = &mut volume.groups[one.group];
            match one.part {
                Part::Map(map) => group.set_map(map, one.to),
                Part::Table => group.set_table(one.to),
            }
            used.release(one.from, one.length);
            used.mark(one.to, one.length);
        }
        if !moves.is_empty() {
            volume.flush()?;
            volume.write_groups()?;
            volume.flush()?;
        }

        // Da qui il posto delle descrizioni nuove è libero, e lo spazio aggiunto non è ancora di nessuno.
        used.extend(&next);
        let system = 1 + next.group_blocks() + next.reserved_blocks();
        for group in (0..old.groups).filter(|group| old.has_copy(*group)) {
            used.mark(next.group_start(group), system);
            changed.push(group);
        }
        changed.push(old.groups - 1);
        changed.sort_unstable();
        changed.dedup();
        for index in old.groups..next.groups {
            let group = volume.create_group(&next, &mut used, index, system)?;
            volume.groups.push(group);
        }
        let mut maps = Vec::new();
        for index in changed {
            let map = used.map(&next, index);
            let group = &mut volume.groups[index as usize];
            group.set_block_map(&next, &map);
            maps.push((group.map(Map::Blocks), map));
        }
        let free = volume.groups.iter().map(Group::counts);
        let free = free.fold((0, 0), |(blocks, inodes), counts| {
            (blocks + u64::from(counts[0]), inodes + counts[1])
        });
        next.set_free(free.0, free.1);
        next.set_errors();
        volume.superblock = next;

        // Le descrizioni in più non contano finché la dimensione non cambia.
        volume.flush()?;
        volume.write_groups()?;
        volume.flush()?;
        volume.write_copies()?;
        volume.flush()?;
        volume.write_superblock()?;
        volume.flush()?;
        for (block, map) in maps {
            volume.write_block(block, &map)?;
        }
        volume.list_reserved()?;
        volume.flush()?;
        volume.superblock.clear_errors();
        volume.write_superblock()?;
        volume.flush()?;
        Ok(())
    }
}

impl Superblock {
    /// La descrizione dello stesso filesystem con `blocks` blocchi, o un po' meno: al massimo `room` blocchi di
    /// descrizioni dei gruppi. `None` se non sarebbe più grande.
    fn grown(&self, blocks: u64, room: u64) -> Option<Self> {
        let per_group = u64::from(self.blocks_per_group);
        let groups = room.saturating_mul((self.block_size / self.group_size) as u64);
        let groups = groups.min(u64::from(u32::MAX / self.inodes_per_group));
        let mut blocks = blocks.min(
            groups
                .saturating_mul(per_group)
                .saturating_add(self.first_block),
        );
        if self.group_size < 64 || self.has_resize_file() {
            blocks = blocks.min(u32::MAX.into());
        }
        loop {
            if blocks <= self.blocks {
                return None;
            }
            let mut next = self.clone();
            next.set_blocks(blocks);
            let last = next.groups - 1;
            let system = 1 + next.group_blocks() + next.reserved_blocks();
            let own = if next.has_copy(last) { system } else { 0 } + 2 + next.table_blocks();
            let is_enough = last < self.groups && u64::from(next.blocks_in(last)) >= system
                || u64::from(next.blocks_in(last)) >= own + MIN_USEFUL;
            if is_enough {
                return (system + 2 + next.table_blocks() < per_group).then_some(next);
            }
            // Un ultimo gruppo troppo corto resta fuori.
            blocks = next.group_start(last);
        }
    }

    fn set_blocks(&mut self, blocks: u64) {
        let before = self.group_blocks() + self.reserved_blocks();
        // Lo spazio riservato all'amministratore cresce in proporzione.
        let wide = self.group_size >= 64;
        let high = if wide { self.u32(0x154) } else { 0 };
        let reserved = u128::from(high) << 32 | u128::from(self.u32(8));
        let reserved = reserved * u128::from(blocks) / u128::from(self.blocks);
        let reserved = reserved.min((blocks / 2).into()) as u64;
        for (low, high, value) in [(4, 0x150, blocks), (8, 0x154, reserved)] {
            put_u32(&mut self.raw, low, value as u32);
            if wide {
                put_u32(&mut self.raw, high, (value >> 32) as u32);
            }
        }
        self.blocks = blocks;
        let groups = (blocks - self.first_block).div_ceil(self.blocks_per_group.into());
        self.groups = groups as u32;
        put_u32(&mut self.raw, 0, self.groups * self.inodes_per_group);
        let reserved = before.saturating_sub(self.group_blocks());
        // Se non bastano, le strutture si spostano e non ne restano.
        put_u16(&mut self.raw, 0xce, reserved as u16);
        // Spazio occupato dalle descrizioni: zero indica che va ricalcolato.
        put_u32(&mut self.raw, 0x248, 0);
    }

    fn group_of(&self, block: u64) -> u32 {
        ((block - self.first_block) / u64::from(self.blocks_per_group)) as u32
    }

    fn table_blocks(&self) -> u64 {
        let length = self.inodes_per_group as usize * self.inode_size;
        length.div_ceil(self.block_size) as u64
    }
}

impl<D: Disk> Volume<'_, D> {
    fn copy(&mut self, from: u64, to: u64, length: u64) -> Result<(), Error> {
        for block in 0..length {
            let data = self.block(from + block)?;
            self.write_block(to + block, &data)?;
        }
        Ok(())
    }

    /// Scrive le strutture di un gruppo vuoto, che inizia con `system` blocchi se contiene una copia.
    fn create_group(
        &mut self,
        next: &Superblock,
        used: &mut Used,
        index: u32,
        system: u64,
    ) -> Result<Group, Error> {
        let start = next.group_start(index);
        let first = if next.has_copy(index) {
            start + system
        } else {
            start
        };
        let table = next.table_blocks();
        used.mark(start, first - start + 2 + table);
        let mut group = Group {
            raw: vec![0; next.group_size],
        };
        group.set_map(Map::Blocks, first);
        group.set_map(Map::Inodes, first + 1);
        group.set_table(first + 2);
        let inodes = next.inodes_per_group;
        group.set_counts([0, inodes, 0]);
        let blocks = used.map(next, index);
        group.set_block_map(next, &blocks);
        let mut map = vec![0; next.block_size];
        map[inodes as usize / 8..].fill(0xff);
        if next.has_sums {
            group.set_map_sum(Map::Inodes, sum(next.seed, &map[..inodes as usize / 8]));
            // La tabella non si legge finché non si usa.
            group.set_unused(inodes);
        } else {
            let empty = vec![0; next.block_size];
            for block in 0..table {
                self.write_block(first + 2 + block, &empty)?;
            }
        }
        self.write_block(first, &blocks)?;
        self.write_block(first + 1, &map)?;
        Ok(group)
    }

    /// Riscrive tutte le copie di descrizione e gruppi.
    fn write_copies(&mut self) -> Result<(), Error> {
        let mut copy = self.superblock.clone();
        copy.clear_errors();
        for group in 1..copy.groups {
            if !copy.has_copy(group) {
                continue;
            }
            let mut data = vec![0; copy.block_size];
            data[..crate::layout::SUPERBLOCK].copy_from_slice(copy.encode_copy(group));
            let start = copy.group_start(group);
            self.write_block(start, &data)?;
            self.write_groups_at(start + 1)?;
        }
        Ok(())
    }

    /// Contenuto giusto del file interno che elenca i blocchi riservati alle descrizioni, di cui la prima copia elenca
    /// le altre: i blocchi da scrivere e quanti ne occupa. `None` se il file non c'è.
    fn reserved_lists(&self, file: &Inode) -> Option<(Vec<Block>, u64)> {
        let superblock = &self.superblock;
        let list = u64::from(file.list_of_lists());
        if !superblock.has_resize_file() || list == 0 {
            return None;
        }
        let copies: Vec<_> = (1..superblock.groups)
            .filter(|group| superblock.has_copy(*group))
            .collect();
        let size = superblock.block_size;
        let mut lists = vec![0; size];
        let mut blocks = Vec::new();
        let first = superblock.group_blocks();
        for index in first..first + superblock.reserved_blocks() {
            let block = superblock.first_block + 1 + index;
            put_u32(&mut lists, index as usize * 4 % size, block as u32);
            let mut data = vec![0; size];
            for (place, group) in data.as_chunks_mut::<4>().0.iter_mut().zip(&copies) {
                let copy = block + u64::from(*group) * u64::from(superblock.blocks_per_group);
                put_u32(place, 0, copy as u32);
            }
            blocks.push((block, data));
        }
        blocks.push((list, lists));
        let occupied = 1 + superblock.reserved_blocks() * (1 + copies.len() as u64);
        Some((blocks, occupied))
    }

    /// Falso se quel file non corrisponde alla dimensione del filesystem, come dopo un ingrandimento interrotto.
    pub(crate) fn is_reserved_listed(&mut self, file: &Inode) -> Result<bool, DiskError> {
        let Some((blocks, occupied)) = self.reserved_lists(file) else {
            return Ok(true);
        };
        for (block, data) in blocks {
            if self.block(block)? != data {
                return Ok(false);
            }
        }
        Ok(file.occupied(&self.superblock) == Some(occupied))
    }

    /// Corregge quel file.
    pub(crate) fn list_reserved(&mut self) -> Result<(), DiskError> {
        let mut file = self.inode(RESIZE)?;
        if let Some((blocks, occupied)) = self.reserved_lists(&file) {
            for (block, data) in blocks {
                self.write_block(block, &data)?;
            }
            let superblock = self.superblock.clone();
            file.set_occupied(occupied, &superblock);
            self.write_inode(&mut file)?;
        }
        Ok(())
    }
}

impl Group {
    fn set_block_map(&mut self, superblock: &Superblock, map: &[u8]) {
        let bits = superblock.block_size as u32 * 8;
        let busy: u32 = map.iter().map(|byte| byte.count_ones()).sum();
        let [_, inodes, directories] = self.counts();
        self.set_counts([bits - busy, inodes, directories]);
        self.clear_flags(crate::layout::BLOCKS_UNUSED);
        if superblock.has_sums {
            let length = superblock.blocks_per_group as usize / 8;
            self.set_map_sum(Map::Blocks, sum(superblock.seed, &map[..length]));
        }
    }
}
