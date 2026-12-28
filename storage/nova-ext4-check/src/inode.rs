//! Descrizione di un file: tipo, dimensione e blocchi che occupa.

use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError};

use crate::layout::{Superblock, put_u16, put_u32, u16_at, u32_at};
use crate::sum::sum;
use crate::volume::{Conflict, Used, Volume};

const HUGE: u32 = 0x4_0000;
const EXTENTS: u32 = 0x8_0000;
const INDEXED: u32 = 0x1000;
/// Contenuto cifrato, compresso o conservato nella descrizione stessa: servono funzioni non previste.
const UNKNOWN: u32 = 0x4 | 0x800 | 0x10_0000 | 0x20_0000 | 0x1000_0000;

const BLOCKS: usize = 0x28;
const BLOCKS_LENGTH: usize = 60;
const SHORT: usize = 128;
pub(crate) const ATTRIBUTES_MAGIC: u32 = 0xea02_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
    /// Dispositivi, code e socket.
    Special(u8),
}

impl Kind {
    /// Come compare negli elenchi delle cartelle.
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::File => 1,
            Self::Directory => 2,
            Self::Link => 7,
            Self::Special(code) => code,
        }
    }
}

/// Perché un file non si può controllare fino in fondo.
pub(crate) enum Bad {
    Disk(DiskError),
    Damaged,
    /// Un suo blocco appartiene anche ad altri.
    Shared,
}

impl From<DiskError> for Bad {
    fn from(error: DiskError) -> Self {
        Self::Disk(error)
    }
}

impl From<Conflict> for Bad {
    fn from(conflict: Conflict) -> Self {
        if conflict.is_outside {
            Self::Damaged
        } else {
            Self::Shared
        }
    }
}

pub(crate) struct Inode {
    pub(crate) raw: Vec<u8>,
    pub(crate) number: u32,
}

impl Inode {
    pub(crate) fn mode(&self) -> u16 {
        u16_at(&self.raw, 0)
    }

    pub(crate) fn kind(&self) -> Option<Kind> {
        Some(match self.mode() >> 12 {
            1 => Kind::Special(5),
            2 => Kind::Special(3),
            4 => Kind::Directory,
            6 => Kind::Special(4),
            8 => Kind::File,
            10 => Kind::Link,
            12 => Kind::Special(6),
            _ => return None,
        })
    }

    pub(crate) fn links(&self) -> u16 {
        u16_at(&self.raw, 0x1a)
    }

    pub(crate) fn set_links(&mut self, links: u16) {
        put_u16(&mut self.raw, 0x1a, links);
    }

    pub(crate) fn is_used(&self) -> bool {
        self.links() != 0 || self.mode() != 0 && u32_at(&self.raw, 0x14) == 0
    }

    fn flags(&self) -> u32 {
        u32_at(&self.raw, 0x20)
    }

    pub(crate) fn has_extents(&self) -> bool {
        self.flags() & EXTENTS != 0
    }

    /// Sostituisce gli elenchi dei blocchi.
    pub(crate) fn set_area(&mut self, area: &[u8; BLOCKS_LENGTH], has_extents: bool) {
        self.raw[BLOCKS..BLOCKS + BLOCKS_LENGTH].copy_from_slice(area);
        let flags = match has_extents {
            true => self.flags() | EXTENTS,
            false => self.flags() & !EXTENTS,
        };
        put_u32(&mut self.raw, 0x20, flags);
    }

    /// Al posto dei blocchi c'è altro, come il numero di un dispositivo.
    pub(crate) fn set_no_extents(&mut self) {
        let flags = self.flags() & !EXTENTS;
        put_u32(&mut self.raw, 0x20, flags);
    }

    /// Rende accettabili i campi che non riguardano i blocchi. Se la somma non garantisce la descrizione, i permessi
    /// tornano quelli del solo proprietario: quelli letti potrebbero aprire il file a tutti.
    pub(crate) fn clean(&mut self, kind: Kind, is_certain: bool) {
        if !is_certain || self.kind() != Some(kind) {
            let kind = match kind {
                Kind::File => 0o100_600,
                Kind::Directory => 0o40_700,
                Kind::Link => 0o120_777,
                Kind::Special(_) => self.mode() & 0o170_000 | 0o600,
            };
            put_u16(&mut self.raw, 0, kind);
        }
        let flags = self.flags() & !(UNKNOWN | HUGE | INDEXED);
        put_u32(&mut self.raw, 0x20, flags);
        put_u32(&mut self.raw, 0x14, 0);
        put_u32(&mut self.raw, 0x70, 0);
        if self.links() == 0 {
            self.set_links(1);
        }
        if self.has_valid_fields() {
            return;
        }
        // Gli attributi accanto al file non sono leggibili, o non si sa dove comincino.
        const EXTRA: usize = 32;
        let extra = usize::from(u16_at(&self.raw, SHORT));
        if extra > self.raw.len() - SHORT || !extra.is_multiple_of(4) {
            let extra = EXTRA.min(self.raw.len() - SHORT);
            put_u16(&mut self.raw, SHORT, extra as u16);
        }
        let start = SHORT + usize::from(u16_at(&self.raw, SHORT));
        self.raw[start..].fill(0);
    }

    /// Dove cominciano gli elenchi dei blocchi, o il testo di un collegamento breve.
    pub(crate) fn area(&self) -> &[u8] {
        &self.raw[BLOCKS..BLOCKS + BLOCKS_LENGTH]
    }

    pub(crate) fn is_short_link(&self) -> bool {
        self.kind() == Some(Kind::Link) && !self.has_extents() && self.size() < 60
    }

    /// Falso se al posto dei blocchi c'è altro.
    pub(crate) fn has_blocks(&self) -> bool {
        !self.is_short_link() && !matches!(self.kind(), Some(Kind::Special(_)))
    }

    pub(crate) fn is_indexed(&self) -> bool {
        self.flags() & INDEXED != 0
    }

    pub(crate) fn size(&self) -> u64 {
        u64::from(u32_at(&self.raw, 0x6c)) << 32 | u64::from(u32_at(&self.raw, 4))
    }

    pub(crate) fn set_size(&mut self, size: u64) {
        put_u32(&mut self.raw, 4, size as u32);
        put_u32(&mut self.raw, 0x6c, (size >> 32) as u32);
    }

    /// Spazio occupato, in blocchi del filesystem. `None` se non è un numero intero di blocchi.
    pub(crate) fn occupied(&self, superblock: &Superblock) -> Option<u64> {
        if !superblock.has_huge_files() {
            let sectors = u64::from(u32_at(&self.raw, 0x1c));
            return whole(sectors, superblock);
        }
        let high = u64::from(u16_at(&self.raw, 0x74));
        let value = high << 32 | u64::from(u32_at(&self.raw, 0x1c));
        if self.flags() & HUGE != 0 {
            Some(value)
        } else {
            whole(value, superblock)
        }
    }

    /// Blocco che elenca altri elenchi di blocchi, nei file senza extent.
    pub(crate) fn list_of_lists(&self) -> u32 {
        u32_at(&self.raw, 0x28 + 13 * 4)
    }

    pub(crate) fn set_occupied(&mut self, blocks: u64, superblock: &Superblock) {
        let value = match self.flags() & HUGE {
            0 => blocks * (superblock.block_size / 512) as u64,
            _ => blocks,
        };
        put_u32(&mut self.raw, 0x1c, value as u32);
        if superblock.has_huge_files() {
            put_u16(&mut self.raw, 0x74, (value >> 32) as u16);
        }
    }

    /// Inizio delle somme di ciò che appartiene al file.
    pub(crate) fn seed(&self, superblock: &Superblock) -> u32 {
        let seed = sum(superblock.seed, &self.number.to_le_bytes());
        sum(seed, &self.raw[0x64..0x68])
    }

    fn has_long_sum(&self) -> bool {
        self.raw.len() > SHORT && u16_at(&self.raw, SHORT) >= 4
    }

    fn sum(&self, superblock: &Superblock) -> u32 {
        let mut raw = self.raw.clone();
        put_u16(&mut raw, 0x7c, 0);
        if self.has_long_sum() {
            put_u16(&mut raw, 0x82, 0);
        }
        let value = sum(self.seed(superblock), &raw);
        if self.has_long_sum() {
            value
        } else {
            value & 0xffff
        }
    }

    pub(crate) fn is_intact(&self, superblock: &Superblock) -> bool {
        let high = match self.has_long_sum() {
            true => u32::from(u16_at(&self.raw, 0x82)) << 16,
            false => 0,
        };
        !superblock.has_sums || high | u32::from(u16_at(&self.raw, 0x7c)) == self.sum(superblock)
    }

    pub(crate) fn seal(&mut self, superblock: &Superblock) {
        if superblock.has_sums {
            let value = self.sum(superblock);
            put_u16(&mut self.raw, 0x7c, value as u16);
            if self.has_long_sum() {
                put_u16(&mut self.raw, 0x82, (value >> 16) as u16);
            }
        }
    }

    /// Blocco con altri attributi, zero se assente.
    pub(crate) fn attributes(&self) -> u64 {
        u64::from(u16_at(&self.raw, 0x76)) << 32 | u64::from(u32_at(&self.raw, 0x68))
    }

    pub(crate) fn set_attributes(&mut self, block: u64) {
        put_u32(&mut self.raw, 0x68, block as u32);
        put_u16(&mut self.raw, 0x76, (block >> 32) as u16);
    }

    /// Campi che nessun controllo sui blocchi rivelerebbe. Serve quando la somma è sbagliata: qualunque campo può
    /// essere cambiato.
    pub(crate) fn has_valid_fields(&self) -> bool {
        if u32_at(&self.raw, 0x70) != 0 {
            return false;
        }
        if self.raw.len() == SHORT {
            return true;
        }
        let extra = usize::from(u16_at(&self.raw, SHORT));
        if extra > self.raw.len() - SHORT || !extra.is_multiple_of(4) {
            return false;
        }
        // Un file creato prima che esistessero altri campi.
        if extra == 0 {
            return true;
        }
        let inside = &self.raw[SHORT + extra..];
        inside.len() < 8
            || u32_at(inside, 0) != ATTRIBUTES_MAGIC
            || are_attributes_valid(&inside[4..], 0)
    }

    /// Controlla quali blocchi occupa il file, e li assegna in `used`.
    pub(crate) fn walk<D: Disk>(
        &self,
        volume: &mut Volume<'_, D>,
        used: &mut Used,
    ) -> Result<Content, Bad> {
        let kind = self.kind().ok_or(Bad::Damaged)?;
        if self.flags() & UNKNOWN != 0 {
            return Err(Bad::Damaged);
        }
        let mut content = Content {
            is_directory: kind == Kind::Directory,
            ..Content::default()
        };
        let area = self.area();
        if self.is_short_link() {
            let (text, rest) = area.split_at(self.size() as usize);
            if text.is_empty() || text.contains(&0) || rest[0] != 0 {
                return Err(Bad::Damaged);
            }
        } else if matches!(kind, Kind::Special(_)) {
            // Al posto dei blocchi c'è il numero del dispositivo.
            if self.flags() & (EXTENTS | INDEXED) != 0 || self.size() != 0 {
                return Err(Bad::Damaged);
            }
        } else if self.has_extents() {
            let mut walk = Walk {
                seed: self.seed(&volume.superblock),
                volume,
                used,
                content: &mut content,
            };
            walk.node(area, None, (0, 1 << 32))?;
        } else {
            for (index, chunk) in area.as_chunks::<4>().0.iter().enumerate() {
                let depth = index.saturating_sub(11) as u32;
                content.old(volume, used, u32_at(chunk, 0), depth)?;
            }
        }
        Ok(content)
    }

    /// Ciò che va corretto in dimensione e spazio occupato, dato il contenuto.
    pub(crate) fn check_size(
        &self,
        content: &Content,
        superblock: &Superblock,
    ) -> Result<(Option<u64>, bool), Bad> {
        let block_size = superblock.block_size as u64;
        let size = match self.kind() {
            Some(Kind::Directory) => {
                let blocks = content.blocks.len() as u64;
                let is_whole =
                    (content.blocks.iter().zip(0..)).all(|((at, _), index)| *at == index);
                if blocks == 0 || !is_whole {
                    return Err(Bad::Damaged);
                }
                (self.size() != blocks * block_size).then_some(blocks * block_size)
            }
            Some(Kind::Link) if content.occupied != 0 && content.end != 0 => {
                if content.end != 1 || self.size() == 0 || self.size() >= block_size {
                    return Err(Bad::Damaged);
                }
                None
            }
            // Lo spazio riservato e mai scritto può stare anche oltre la fine.
            Some(Kind::File) if self.size() < content.end.saturating_sub(1) * block_size => {
                Some(content.end * block_size)
            }
            _ => None,
        };
        let is_occupied_wrong = self.occupied(superblock) != Some(content.occupied);
        Ok((size, is_occupied_wrong))
    }
}

fn whole(sectors: u64, superblock: &Superblock) -> Option<u64> {
    let per_block = (superblock.block_size / 512) as u64;
    sectors
        .is_multiple_of(per_block)
        .then(|| sectors / per_block)
}

/// Controlla l'elenco degli attributi. `hidden` sono i byte che precedono l'elenco nello stesso blocco.
pub(crate) fn are_attributes_valid(list: &[u8], hidden: usize) -> bool {
    let mut at = 0;
    loop {
        let Some(entry) = list.get(at..).filter(|entry| entry.len() >= 4) else {
            return false;
        };
        if u32_at(entry, 0) == 0 {
            return true;
        }
        let name = 16..16 + usize::from(entry[0]);
        let Some(name) = entry.get(name).filter(|name| !name.contains(&0)) else {
            return false;
        };
        // Un valore conservato in un altro file richiede una funzione non prevista.
        if u32_at(entry, 4) != 0 {
            return false;
        }
        let length = u32_at(entry, 8) as usize;
        let place = usize::from(u16_at(entry, 2)).checked_sub(hidden);
        let value = match (length, place) {
            (0, _) => Some(&[][..]),
            (_, Some(place)) => list.get(place..place.saturating_add(length)),
            _ => None,
        };
        let Some(value) = value else {
            return false;
        };
        let written = u32_at(entry, 12);
        if written != 0 && written != attribute_sum(name, value) {
            return false;
        }
        at += (16 + name.len()).next_multiple_of(4);
    }
}

/// Un blocco con gli attributi ancora validi di uno danneggiato. `None` se non ne resta nessuno.
pub(crate) fn valid_attributes(data: &[u8]) -> Option<Vec<u8>> {
    const HEADER: usize = 32;
    let mut new = alloc::vec![0; data.len()];
    let (mut from, mut to, mut end) = (HEADER, HEADER, data.len());
    while let Some(entry) = data.get(from..).filter(|entry| entry.len() >= 16) {
        if u32_at(entry, 0) == 0 {
            break;
        }
        let space = (16 + usize::from(entry[0])).next_multiple_of(4);
        let Some(entry) = entry.get(..space) else {
            break;
        };
        from += space;
        // Il solo elemento, seguito dalla fine dell'elenco, si controlla come un elenco intero.
        let length = u32_at(entry, 8) as usize;
        let place = usize::from(u16_at(entry, 2));
        let value = match length {
            0 => Some(&[][..]),
            _ => data.get(place..place.saturating_add(length)),
        };
        let mut alone = entry.to_vec();
        put_u16(&mut alone, 2, (space + 4) as u16);
        alone.extend([0; 4]);
        alone.extend(value.unwrap_or_default());
        let value = value.filter(|_| are_attributes_valid(&alone, 0));
        let Some(value) = value else {
            continue;
        };
        let start = end.checked_sub(value.len().next_multiple_of(4));
        let Some(start) = start.filter(|start| *start >= to + space + 4) else {
            break;
        };
        new[to..to + space].copy_from_slice(entry);
        put_u16(&mut new, to + 2, if length == 0 { 0 } else { start as u16 });
        new[start..start + value.len()].copy_from_slice(value);
        (to, end) = (to + space, start);
    }
    put_u32(&mut new, 0, ATTRIBUTES_MAGIC);
    put_u32(&mut new, 4, 1);
    put_u32(&mut new, 8, 1);
    (to > HEADER).then_some(new)
}

fn attribute_sum(name: &[u8], value: &[u8]) -> u32 {
    let start = name
        .iter()
        .fold(0_u32, |sum, byte| sum << 5 ^ sum >> 27 ^ u32::from(*byte));
    value.chunks(4).fold(start, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum << 16 ^ sum >> 16 ^ u32::from_le_bytes(word)
    })
}

/// Ciò che si trova seguendo i blocchi di un file.
#[derive(Default)]
pub(crate) struct Content {
    /// Blocchi occupati, compresi quelli che indicano gli altri.
    pub(crate) occupied: u64,
    /// Fine dell'ultimo blocco scritto, in blocchi dall'inizio del file.
    pub(crate) end: u64,
    /// Primo blocco del file.
    pub(crate) first: Option<u64>,
    is_directory: bool,
    /// Posizione e blocco, solo per le cartelle.
    pub(crate) blocks: Vec<(u32, u64)>,
    /// Blocchi di extent con la somma sbagliata, ma per il resto validi.
    pub(crate) unsealed: Vec<u64>,
    /// Posizione del prossimo blocco, con le mappe di ext2 ed ext3.
    next: u64,
}

impl Content {
    /// Segue una mappa di ext2 o ext3: `depth` è il numero di livelli sotto `block`.
    fn old<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        used: &mut Used,
        block: u32,
        depth: u32,
    ) -> Result<(), Bad> {
        let per_block = (volume.superblock.block_size / 4) as u64;
        if block == 0 {
            self.next += per_block.pow(depth);
            return Ok(());
        }
        let block = block.into();
        used.claim(block, 1)?;
        self.occupied += 1;
        if depth > 0 {
            let data = volume.block(block)?;
            for chunk in data.as_chunks::<4>().0 {
                self.old(volume, used, u32_at(chunk, 0), depth - 1)?;
            }
        } else {
            let at = u32::try_from(self.next).map_err(|_| Bad::Damaged)?;
            self.next += 1;
            self.end = self.next;
            if at == 0 {
                self.first = Some(block);
            }
            if self.is_directory {
                self.blocks.push((at, block));
            }
        }
        Ok(())
    }
}

struct Walk<'a, 'b, D> {
    volume: &'a mut Volume<'b, D>,
    used: &'a mut Used,
    content: &'a mut Content,
    seed: u32,
}

const NODE_HEADER: usize = 12;
const EXTENT: usize = 12;
/// Lunghezza massima di un extent scritto. Oltre, lo spazio è solo riservato.
const WRITTEN: u32 = 0x8000;

impl<D: Disk> Walk<'_, '_, D> {
    /// Segue un nodo che descrive i blocchi nell'intervallo `range` del file.
    fn node(&mut self, node: &[u8], depth: Option<u16>, range: (u64, u64)) -> Result<(), Bad> {
        let entries = usize::from(u16_at(node, 2));
        let limit = usize::from(u16_at(node, 4));
        let level = u16_at(node, 6);
        let is_valid = u16_at(node, 0) == 0xf30a
            && entries <= limit
            && NODE_HEADER + limit * EXTENT <= node.len()
            && level <= 5
            && depth.is_none_or(|depth| level == depth)
            && (entries > 0 || depth.is_none() && level == 0);
        if !is_valid {
            return Err(Bad::Damaged);
        }

        let list = node[NODE_HEADER..]
            .as_chunks::<EXTENT>()
            .0
            .iter()
            .take(entries);
        // Inizio di ogni elemento dopo il primo.
        let mut starts = list.clone().skip(1);
        let mut position = range.0;
        for entry in list {
            let start = u64::from(u32_at(entry, 0));
            let next = starts.next();
            let next = next.map_or(range.1, |entry| u32_at(entry, 0).into());
            if start < position || next <= start {
                return Err(Bad::Damaged);
            }
            if level > 0 {
                let block = u64::from(u16_at(entry, 8)) << 32 | u64::from(u32_at(entry, 4));
                self.child(block, level - 1, (start, next))?;
                position = next;
                continue;
            }
            let length = u32::from(u16_at(entry, 4));
            let is_written = length <= WRITTEN;
            let length = if is_written { length } else { length - WRITTEN };
            let block = u64::from(u16_at(entry, 6)) << 32 | u64::from(u32_at(entry, 8));
            position = start + u64::from(length);
            if length == 0 || position > next {
                return Err(Bad::Damaged);
            }
            self.used.claim(block, length.into())?;
            self.content.occupied += u64::from(length);
            if is_written {
                self.content.end = position;
            }
            if start == 0 {
                self.content.first = Some(block);
            }
            if self.content.is_directory {
                if !is_written {
                    return Err(Bad::Damaged);
                }
                let blocks = (start as u32..position as u32).zip(block..);
                self.content.blocks.extend(blocks);
            }
        }
        Ok(())
    }

    fn child(&mut self, block: u64, depth: u16, range: (u64, u64)) -> Result<(), Bad> {
        self.used.claim(block, 1)?;
        self.content.occupied += 1;
        let data = self.volume.block(block)?;
        self.node(&data, Some(depth), range)?;
        // Un nodo contiene almeno un elemento, quindi la somma ha sempre un posto.
        let end = NODE_HEADER + usize::from(u16_at(&data, 4)) * EXTENT;
        if self.volume.superblock.has_sums {
            let Some(sum_area) = data.get(end..end + 4) else {
                return Err(Bad::Damaged);
            };
            if u32_at(sum_area, 0) != sum(self.seed, &data[..end]) {
                self.content.unsealed.push(block);
            }
        }
        Ok(())
    }
}

/// Riscrive la somma di un blocco di extent.
pub(crate) fn seal_extents(data: &mut [u8], seed: u32) {
    let end = NODE_HEADER + usize::from(u16_at(data, 4)) * EXTENT;
    if end + 4 <= data.len() {
        let value = sum(seed, &data[..end]);
        put_u32(data, end, value);
    }
}
