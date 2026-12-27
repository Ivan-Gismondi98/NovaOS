//! Esame completo: legge ogni struttura e annota ciò che non torna e come correggerlo.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::Disk;

use crate::directory;
use crate::inode::{self, Bad, Inode, Kind};
use crate::layout::{BLOCKS_UNUSED, INODES_UNUSED, Map, Superblock, put_u32, u32_at};
use crate::sum::sum;
use crate::volume::{Used, Volume};
use crate::{Error, Problem, Report};

const ROOT: u32 = 2;
const RESIZE: u32 = 7;
pub(crate) const FOUND: &[u8] = b"lost+found";
/// Oltre questo numero di collegamenti una cartella ne dichiara uno solo.
const MAX_LINKS: u32 = 65_000;

/// Correzione che non elimina nulla.
pub(crate) enum Fix {
    /// Riscrive la descrizione di un file, almeno con la somma giusta.
    Inode {
        number: u32,
        size: Option<u64>,
        occupied: Option<u64>,
        links: Option<u16>,
    },
    Extents {
        block: u64,
        seed: u32,
    },
    Index {
        block: u64,
        start: usize,
        seed: u32,
    },
    Attributes {
        block: u64,
        owners: u32,
    },
    /// Riscrive il blocco di una cartella, dopo l'eventuale modifica di un elemento.
    Entry {
        block: u64,
        seed: u32,
        change: Option<(usize, Change)>,
    },
    Map {
        block: u64,
        data: Vec<u8>,
    },
}

pub(crate) enum Change {
    Number(u32),
    Kind(u8),
}

/// File trovato nella tabella.
struct File {
    kind: Kind,
    links: u16,
    names: u32,
    /// Cartelle al suo interno.
    folders: u32,
}

pub(crate) struct Folder {
    number: u32,
    pub(crate) seed: u32,
    pub(crate) is_indexed: bool,
    pub(crate) blocks: Vec<u64>,
}

/// L'elemento `..` di una cartella.
struct Upward {
    block: u64,
    at: usize,
    seed: u32,
    number: u32,
}

#[derive(Default)]
pub(crate) struct Scan {
    pub(crate) report: Report,
    pub(crate) fixes: Vec<Fix>,
    pub(crate) nameless: Vec<(u32, Kind)>,
    /// Cartella `lost+found`, dove tornano i file rimasti senza nome.
    found: Option<u32>,
    files: BTreeMap<u32, File>,
    folders: Vec<Folder>,
    /// Blocchi di attributi, e quanti file li usano.
    attributes: BTreeMap<u64, u32>,
    parents: BTreeMap<u32, u32>,
    upward: BTreeMap<u32, Upward>,
}

/// Esamina il disco. In `volume` descrizione e gruppi sono già corretti, ma solo in memoria.
pub(crate) fn scan<D: Disk>(disk: &mut D) -> Result<(Volume<'_, D>, Scan), Error> {
    let mut scan = Scan::default();
    let (superblock, is_copy) = Superblock::read(disk)?;
    if is_copy {
        scan.report.add(Problem::Description);
    }
    let (mut volume, groups) = Volume::open(disk, superblock)?;
    for group in groups {
        scan.report.add(Problem::Group(group));
    }
    let mut used = volume.system_blocks()?;
    let is_pending = scan.journal(&mut volume, used.clone())?;
    if is_pending || volume.superblock.is_pending() {
        // Le altre strutture sono vecchie finché il registro non si completa.
        volume.superblock.set_pending();
        scan.report.add(Problem::Pending);
        return Ok((volume, scan));
    }
    if volume.superblock.has_errors() {
        scan.report.add(Problem::Marked);
    }
    let system =
        (0..volume.superblock.groups).map(|group| count(&used.map(&volume.superblock, group)));
    let system: Vec<_> = system.collect();
    scan.inodes(&mut volume, &mut used)?;
    scan.shared_attributes(&mut volume)?;
    scan.directories(&mut volume)?;
    scan.tree();
    scan.links(&volume.superblock);
    scan.maps(&mut volume, &used, &system)?;
    Ok((volume, scan))
}

fn count(map: &[u8]) -> u32 {
    map.iter().map(|byte| byte.count_ones()).sum()
}

impl Scan {
    pub(crate) fn lost_and_found(&self) -> Option<&Folder> {
        let number = self.found?;
        self.folders.iter().find(|folder| folder.number == number)
    }

    /// Vero se il registro contiene modifiche da completare.
    fn journal<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        mut used: Used,
    ) -> Result<bool, Error> {
        let Some(number) = volume.superblock.journal() else {
            return Ok(false);
        };
        let mut first = None;
        if (1..=volume.superblock.inodes_per_group).contains(&number) {
            let (block, at) = volume.inode_place(number);
            let raw = volume.block(block)?[at..][..volume.superblock.inode_size].to_vec();
            let inode = Inode { raw, number };
            match inode.walk(volume, &mut used) {
                Ok(content) => first = content.first,
                Err(Bad::Disk(_)) => return Err(Error::Disk),
                Err(_) => {}
            }
        }
        let Some(first) = first else {
            self.report.add(Problem::Journal);
            return Ok(false);
        };
        let data = volume.block(first)?;
        let field = |at| u32_at(&data, at).swap_bytes();
        const VERSION: u32 = 4;
        const HAS_SUM: u32 = 0x8 | 0x10;
        let is_whole = field(0) == 0xc03b_3998 && field(4) == VERSION;
        let mut header = data[..1024].to_vec();
        put_u32(&mut header, 0xfc, 0);
        if !is_whole || field(0x28) & HAS_SUM != 0 && field(0xfc) != sum(!0, &header) {
            self.report.add(Problem::Journal);
            return Ok(false);
        }
        Ok(field(0x1c) != 0)
    }

    fn inodes<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        used: &mut Used,
    ) -> Result<(), Error> {
        let superblock = volume.superblock.clone();
        let size = superblock.inode_size;
        let per_block = (superblock.block_size / size) as u32;
        for group in 0..superblock.groups {
            let description = &volume.groups[group as usize];
            let unused = match description.flags() & INODES_UNUSED {
                0 => description.unused(),
                _ => superblock.inodes_per_group,
            };
            let count = superblock.inodes_per_group - unused;
            let table = description.table();
            for index in 0..count.div_ceil(per_block) {
                let data = volume.block(table + u64::from(index))?;
                if data.iter().all(|byte| *byte == 0) {
                    continue;
                }
                let first = group * superblock.inodes_per_group + index * per_block + 1;
                for (number, raw) in (first..).zip(data.chunks_exact(size)) {
                    let raw = raw.to_vec();
                    self.inode(volume, used, Inode { raw, number })?;
                }
            }
        }
        Ok(())
    }

    fn inode<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        used: &mut Used,
        inode: Inode,
    ) -> Result<(), Error> {
        let superblock = volume.superblock.clone();
        let number = inode.number;
        let is_internal = number < superblock.first_inode && number != ROOT;
        let is_intact = inode.is_intact(&superblock);
        if !(inode.is_used() || is_internal && inode.mode() != 0) {
            // Un file rovinato può sembrare eliminato: i suoi blocchi non vanno considerati liberi.
            if !is_intact && inode.raw.iter().any(|byte| *byte != 0) {
                self.report.add(Problem::File(number));
            }
            return Ok(());
        }
        let result = if !(is_intact && superblock.has_sums || inode.has_valid_fields()) {
            Err(Bad::Damaged)
        } else if number == RESIZE {
            // Indica i blocchi riservati alle descrizioni dei gruppi, già assegnati: suo è solo il blocco che li elenca.
            let list = u32_at(&inode.raw, 0x28 + 13 * 4);
            match list {
                0 => Ok(()),
                _ => used.claim(list.into(), 1).map_err(Bad::from),
            }
            .map(|()| (None, None, Vec::new(), Vec::new()))
        } else {
            self.contents(volume, used, &inode, &superblock)
        };
        let (size, occupied, blocks, unsealed) = match result {
            Ok(result) => result,
            Err(Bad::Disk(_)) => return Err(Error::Disk),
            Err(Bad::Damaged) => {
                self.report.add(Problem::File(number));
                return Ok(());
            }
            Err(Bad::Shared) => {
                self.report.add(Problem::Shared(number));
                return Ok(());
            }
        };
        let seed = inode.seed(&superblock);
        if !is_intact || !unsealed.is_empty() {
            self.report.add(Problem::Altered(number));
        }
        if size.is_some() || occupied.is_some() {
            self.report.add(Problem::Size(number));
        }
        if !is_intact || size.is_some() || occupied.is_some() {
            self.fixes.push(Fix::Inode {
                number,
                size,
                occupied,
                links: None,
            });
        }
        let extents = unsealed
            .into_iter()
            .map(|block| Fix::Extents { block, seed });
        self.fixes.extend(extents);
        let Some(kind) = inode.kind().filter(|_| !is_internal) else {
            return Ok(());
        };
        if kind == Kind::Directory {
            self.folders.push(Folder {
                number,
                seed,
                is_indexed: inode.is_indexed(),
                blocks,
            });
        }
        let file = File {
            kind,
            links: inode.links(),
            names: 0,
            folders: 0,
        };
        self.files.insert(number, file);
        Ok(())
    }

    /// Dimensione e spazio da correggere, blocchi di una cartella ed extent da firmare di nuovo.
    #[expect(clippy::type_complexity, reason = "usato in un solo punto")]
    fn contents<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        used: &mut Used,
        inode: &Inode,
        superblock: &Superblock,
    ) -> Result<(Option<u64>, Option<u64>, Vec<u64>, Vec<u64>), Bad> {
        let mut content = inode.walk(volume, used)?;
        let attributes = inode.attributes();
        if attributes != 0 {
            let owners = self.attributes.entry(attributes).or_insert(0);
            if *owners == 0 {
                used.claim(attributes, 1)?;
            }
            *owners += 1;
            content.occupied += 1;
        }
        let (size, is_wrong) = inode.check_size(&content, superblock)?;
        let blocks = content.blocks.into_iter().map(|(_, block)| block).collect();
        let occupied = is_wrong.then_some(content.occupied);
        Ok((size, occupied, blocks, content.unsealed))
    }

    fn shared_attributes<D: Disk>(&mut self, volume: &mut Volume<'_, D>) -> Result<(), Error> {
        for (block, owners) in &self.attributes {
            let data = volume.block(*block)?;
            let is_valid = u32_at(&data, 0) == 0xea02_0000
                && u32_at(&data, 8) == 1
                && inode::are_attributes_valid(&data[32..], 32);
            if !is_valid {
                self.report.add(Problem::Attributes(*block));
            } else if u32_at(&data, 4) != *owners
                || volume.superblock.has_sums
                    && u32_at(&data, 0x10) != attributes_sum(&data, *block, &volume.superblock)
            {
                self.report.add(Problem::AttributeOwners(*block));
                self.fixes.push(Fix::Attributes {
                    block: *block,
                    owners: *owners,
                });
            }
        }
        Ok(())
    }

    fn directories<D: Disk>(&mut self, volume: &mut Volume<'_, D>) -> Result<(), Error> {
        let folders = core::mem::take(&mut self.folders);
        for folder in &folders {
            if !self.directory(volume, folder)? {
                self.report.add(Problem::Directory(folder.number));
            }
        }
        self.folders = folders;
        Ok(())
    }

    /// Falso se la cartella è danneggiata.
    fn directory<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        folder: &Folder,
    ) -> Result<bool, Error> {
        let has_sums = volume.superblock.has_sums;
        let mut is_altered = false;
        let indexed = if folder.is_indexed {
            let seed = has_sums.then_some(folder.seed);
            let count = folder.blocks.len() as u32;
            let read = |index: u32| volume.block(folder.blocks[index as usize]);
            let Some(index) = directory::index(count, seed, read)? else {
                return Ok(false);
            };
            is_altered = !index.unsealed.is_empty();
            let unsealed = index.unsealed.iter().map(|(number, start)| Fix::Index {
                block: folder.blocks[*number as usize],
                start: *start,
                seed: folder.seed,
            });
            self.fixes.extend(unsealed);
            let hasher = volume.superblock.hasher(index.kind);
            Some((index, hasher))
        } else {
            None
        };
        let mut names = BTreeSet::new();
        for (index, block) in (0..).zip(&folder.blocks) {
            let is_node = (indexed.as_ref()).is_some_and(|(found, _)| found.nodes.contains(&index));
            if is_node && index != 0 {
                continue;
            }
            let data = volume.block(*block)?;
            let Some(entries) = directory::entries(&data, has_sums && !is_node) else {
                return Ok(false);
            };
            if has_sums && !is_node && !directory::is_intact(&data, folder.seed) {
                is_altered = true;
                self.fixes.push(Fix::Entry {
                    block: *block,
                    seed: folder.seed,
                    change: None,
                });
            }
            for (position, entry) in entries.iter().enumerate() {
                let expected: Option<&[u8]> = match (index, position) {
                    (0, 0) => Some(b"."),
                    (0, 1) => Some(b".."),
                    _ => None,
                };
                let is_reserved = entry.number != 0 && matches!(entry.name, b"." | b"..");
                if expected.is_some_and(|name| entry.name != name || entry.number == 0)
                    || expected.is_none() && is_reserved
                {
                    return Ok(false);
                }
                let mut change = |change| {
                    self.fixes.push(Fix::Entry {
                        block: *block,
                        seed: folder.seed,
                        change: Some((entry.at, change)),
                    });
                };
                if let Some(name) = expected {
                    if name == b".." {
                        let upward = Upward {
                            block: *block,
                            at: entry.at,
                            seed: folder.seed,
                            number: entry.number,
                        };
                        self.upward.insert(folder.number, upward);
                    } else if entry.number != folder.number {
                        change(Change::Number(folder.number));
                        is_altered = true;
                    }
                    if entry.kind != Kind::Directory.code() {
                        change(Change::Kind(Kind::Directory.code()));
                        is_altered = true;
                    }
                    continue;
                }
                if entry.number == 0 {
                    continue;
                }
                // Un nome che non sta dove dice l'indice non si troverebbe.
                let is_misplaced = indexed.as_ref().is_some_and(|(found, hasher)| {
                    let range = found.leaves.get(&index);
                    let hash = hasher.hash(entry.name);
                    range
                        .zip(hash)
                        .is_none_or(|(range, hash)| !range.contains(hash))
                });
                if is_misplaced || !names.insert(entry.name.to_vec()) {
                    return Ok(false);
                }
                let file = match entry.number {
                    ROOT => None,
                    number => self.files.get_mut(&number),
                };
                let Some(file) = file else {
                    self.report.add(Problem::Name {
                        directory: folder.number,
                        file: entry.number,
                    });
                    continue;
                };
                file.names += 1;
                let kind = file.kind;
                if entry.kind != kind.code() {
                    change(Change::Kind(kind.code()));
                    is_altered = true;
                }
                if kind == Kind::Directory {
                    self.parents.insert(entry.number, folder.number);
                    if folder.number == ROOT && entry.name == FOUND {
                        self.found = Some(entry.number);
                    }
                }
            }
            if folder.blocks.len() == 1 && index == 0 && entries.len() < 2 {
                return Ok(false);
            }
        }
        if is_altered {
            self.report.add(Problem::Altered(folder.number));
        }
        Ok(true)
    }

    /// Controlla che ogni cartella stia in una sola altra, a partire dalla radice.
    fn tree(&mut self) {
        let mut children = BTreeMap::<u32, Vec<u32>>::new();
        for (child, parent) in &self.parents {
            children.entry(*parent).or_default().push(*child);
        }
        for (parent, children) in &children {
            if let Some(file) = self.files.get_mut(parent) {
                file.folders = children.len() as u32;
            }
        }
        let folders = || {
            let files = self.files.iter();
            files.filter(|(_, file)| file.kind == Kind::Directory)
        };
        if !folders().any(|(number, _)| *number == ROOT) {
            self.report.add(Problem::Directory(ROOT));
        }
        let mut reached = BTreeSet::new();
        let mut next: Vec<_> = folders()
            .filter(|(number, file)| **number == ROOT || file.names == 0)
            .map(|(number, _)| *number)
            .collect();
        while let Some(number) = next.pop() {
            if reached.insert(number) {
                next.extend(children.get(&number).into_iter().flatten());
            }
        }
        for (number, file) in folders() {
            // Due nomi, oppure cartelle una dentro l'altra senza fine.
            if file.names > 1 || !reached.contains(number) {
                self.report.add(Problem::Directory(*number));
            }
        }
        for (number, upward) in &self.upward {
            let parent = match *number {
                ROOT => Some(ROOT),
                number => self.parents.get(&number).copied(),
            };
            let Some(parent) = parent.filter(|parent| *parent != upward.number) else {
                continue;
            };
            self.report.add(Problem::Altered(*number));
            self.fixes.push(Fix::Entry {
                block: upward.block,
                seed: upward.seed,
                change: Some((upward.at, Change::Number(parent))),
            });
        }
    }

    fn links(&mut self, superblock: &Superblock) {
        for (number, file) in &self.files {
            let expected = match file.kind {
                Kind::Directory => 2 + file.folders,
                _ => file.names,
            };
            if file.names == 0 && *number != ROOT {
                if Some(*number) == superblock.orphan_file() {
                    continue;
                }
                self.report.add(Problem::Nameless(*number));
                self.nameless.push((*number, file.kind));
                continue;
            }
            let is_many = file.kind == Kind::Directory && superblock.has_many_directories();
            let expected = match expected {
                MAX_LINKS.. if is_many => 1,
                _ => expected,
            };
            let Ok(expected) = u16::try_from(expected) else {
                self.report.add(Problem::File(*number));
                continue;
            };
            // Una cartella che ne ha avute moltissime continua a dichiarare un solo collegamento.
            if file.links != expected && !(is_many && file.links == 1) {
                self.report.add(Problem::Links(*number));
                self.fixes.push(Fix::Inode {
                    number: *number,
                    size: None,
                    occupied: None,
                    links: Some(expected),
                });
            }
        }
    }

    /// Ricava le mappe e i conteggi da ciò che è davvero in uso.
    fn maps<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        used: &Used,
        system: &[u32],
    ) -> Result<(), Error> {
        let superblock = volume.superblock.clone();
        let per_group = superblock.inodes_per_group;
        let mut free = (0, 0);
        for (index, system) in (0..superblock.groups).zip(system) {
            let blocks = used.map(&superblock, index);
            let busy = count(&blocks);
            let first = index * per_group + 1;
            let mut inodes = vec![0; superblock.block_size];
            let mut directories = 0;
            for (number, file) in self.files.range(first..first + per_group) {
                let bit = number - first;
                inodes[bit as usize / 8] |= 1 << (bit % 8);
                directories += u32::from(file.kind == Kind::Directory);
            }
            if index == 0 {
                for bit in 0..superblock.first_inode - 1 {
                    inodes[bit as usize / 8] |= 1 << (bit % 8);
                }
            }
            let used_inodes = count(&inodes);
            inodes[per_group as usize / 8..].fill(0xff);

            let bits = superblock.block_size as u32 * 8;
            let counts = [bits - busy, per_group - used_inodes, directories];
            free.0 += u64::from(counts[0]);
            free.1 += counts[1];
            let maps = [
                (
                    Map::Blocks,
                    blocks,
                    superblock.blocks_per_group,
                    BLOCKS_UNUSED,
                    busy == *system,
                ),
                (
                    Map::Inodes,
                    inodes,
                    per_group,
                    INODES_UNUSED,
                    used_inodes == 0,
                ),
            ];
            for (map, data, bits, flag, is_unused) in maps {
                let group = &volume.groups[index as usize];
                let block = group.map(map);
                let has_flag = group.flags() & flag != 0;
                if has_flag && is_unused {
                    continue;
                }
                let value = sum(superblock.seed, &data[..bits as usize / 8]);
                let has_sum = !superblock.has_sums || group.has_map_sum(map, value);
                if has_flag || !has_sum || volume.block(block)? != data {
                    self.report.add(Problem::Map(index));
                    self.fixes.push(Fix::Map { block, data });
                    let group = &mut volume.groups[index as usize];
                    group.clear_flags(flag);
                    if superblock.has_sums {
                        group.set_map_sum(map, value);
                    }
                }
            }
            let group = &mut volume.groups[index as usize];
            if group.counts() != counts {
                self.report.add(Problem::Count);
                group.set_counts(counts);
            }
        }
        if superblock.free() != free {
            self.report.add(Problem::Count);
            volume.superblock.set_free(free.0, free.1);
        }
        Ok(())
    }
}

/// Somma di un blocco di attributi.
pub(crate) fn attributes_sum(data: &[u8], block: u64, superblock: &Superblock) -> u32 {
    let mut data = data.to_vec();
    put_u32(&mut data, 0x10, 0);
    sum(sum(superblock.seed, &block.to_le_bytes()), &data)
}
