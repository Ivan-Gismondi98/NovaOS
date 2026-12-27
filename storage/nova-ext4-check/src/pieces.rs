//! Parti di un file che si trovano ancora, anche se la sua descrizione è danneggiata.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError};

use crate::inode::Inode;
use crate::layout::{u16_at, u32_at};
use crate::volume::{Used, Volume};

pub(crate) const HEADER: usize = 12;
pub(crate) const EXTENT: usize = 12;
pub(crate) const MAGIC: u16 = 0xf30a;
const MAX_LEVEL: u16 = 5;
/// Lunghezza massima di un extent scritto. Oltre, lo spazio è solo riservato.
pub(crate) const WRITTEN: u32 = 0x8000;

/// Blocchi vicini, sia nel file sia sul disco.
pub(crate) struct Piece {
    /// Posizione nel file, in blocchi.
    pub(crate) at: u64,
    pub(crate) block: u64,
    pub(crate) count: u64,
}

#[derive(Default)]
pub(crate) struct Pieces {
    /// In ordine di posizione, senza sovrapposizioni nel file.
    pub(crate) list: Vec<Piece>,
    /// Blocchi che indicano gli altri, e quello degli attributi.
    pub(crate) nodes: BTreeSet<u64>,
    /// Spazio riservato e mai scritto, come inizio e lunghezza.
    pub(crate) reserved: Vec<(u64, u64)>,
    /// Qualcosa non è valido ed è stato saltato.
    pub(crate) has_gaps: bool,
    /// Posizione del prossimo blocco.
    next: u64,
}

impl Pieces {
    /// Segue ciò che è valido e salta il resto. `system` sono i blocchi delle strutture del filesystem, che non possono
    /// contenere un file.
    pub(crate) fn of<D: Disk>(
        inode: &Inode,
        volume: &mut Volume<'_, D>,
        system: &Used,
    ) -> Result<Self, DiskError> {
        let mut pieces = Self::default();
        let area = inode.area();
        if u16_at(area, 0) == MAGIC {
            pieces.extents(volume, system, area, None)?;
        } else if !inode.has_extents() && inode.has_blocks() {
            let blocks = area.as_chunks::<4>().0;
            let is_valid = |block: &[u8; 4]| {
                let block = u32_at(block, 0).into();
                block == 0 || is_free(system, block, 1)
            };
            // Senza una somma giusta, un numero impossibile fa dubitare anche degli altri.
            let superblock = &volume.superblock;
            let is_certain = superblock.has_sums && inode.is_intact(superblock);
            if is_certain || blocks.iter().all(is_valid) {
                for (index, block) in blocks.iter().enumerate() {
                    let depth = index.saturating_sub(11) as u32;
                    pieces.old(volume, system, u32_at(block, 0).into(), depth)?;
                }
            } else {
                pieces.has_gaps = true;
            }
        } else {
            pieces.has_gaps = inode.has_blocks();
        }
        let attributes = inode.attributes();
        if is_free(system, attributes, 1) {
            pieces.nodes.insert(attributes);
        }
        Ok(pieces)
    }

    pub(crate) fn blocks(&self) -> u64 {
        self.list.iter().map(|piece| piece.count).sum()
    }

    /// Byte trovati in un file lungo `size`.
    pub(crate) fn bytes(&self, block_size: u64, size: u64) -> u64 {
        let lengths = self.list.iter().map(|piece| {
            let start = piece.at * block_size;
            size.saturating_sub(start).min(piece.count * block_size)
        });
        lengths.sum()
    }

    /// Tutti i blocchi occupati, come inizio e lunghezza.
    pub(crate) fn places(&self) -> impl Iterator<Item = (u64, u64)> {
        let list = self.list.iter().map(|piece| (piece.block, piece.count));
        let nodes = self.nodes.iter().map(|block| (*block, 1));
        list.chain(nodes).chain(self.reserved.iter().copied())
    }

    fn extents<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        system: &Used,
        node: &[u8],
        expected: Option<u16>,
    ) -> Result<(), DiskError> {
        let level = u16_at(node, 6);
        if u16_at(node, 0) != MAGIC
            || level > MAX_LEVEL
            || expected.is_some_and(|expected| level != expected)
        {
            self.has_gaps = true;
            return Ok(());
        }
        let count = usize::from(u16_at(node, 2));
        let entries = node[HEADER..].as_chunks::<EXTENT>().0;
        self.has_gaps |= count > entries.len() || count == 0 && expected.is_some();
        for entry in entries.iter().take(count) {
            if level > 0 {
                let block = u64::from(u16_at(entry, 8)) << 32 | u64::from(u32_at(entry, 4));
                // Un blocco già visto porterebbe in tondo.
                if is_free(system, block, 1) && self.nodes.insert(block) {
                    let data = volume.block(block)?;
                    self.extents(volume, system, &data, Some(level - 1))?;
                } else {
                    self.has_gaps = true;
                }
                continue;
            }
            let length = u32::from(u16_at(entry, 4));
            let at = u64::from(u32_at(entry, 0));
            let block = u64::from(u16_at(entry, 6)) << 32 | u64::from(u32_at(entry, 8));
            if (1..=WRITTEN).contains(&length)
                && at >= self.next
                && is_free(system, block, length.into())
            {
                self.next = at + u64::from(length);
                self.list.push(Piece {
                    at,
                    block,
                    count: length.into(),
                });
            } else if length <= WRITTEN {
                self.has_gaps = true;
            } else if is_free(system, block, u64::from(length - WRITTEN)) {
                self.reserved.push((block, u64::from(length - WRITTEN)));
            }
        }
        Ok(())
    }

    /// Segue una mappa di ext2 o ext3: `depth` è il numero di livelli sotto `block`.
    fn old<D: Disk>(
        &mut self,
        volume: &mut Volume<'_, D>,
        system: &Used,
        block: u64,
        depth: u32,
    ) -> Result<(), DiskError> {
        let is_readable = is_free(system, block, 1);
        if depth == 0 {
            if is_readable {
                self.add(block);
            } else {
                self.has_gaps |= block != 0;
            }
            self.next += 1;
        } else if is_readable && self.nodes.insert(block) {
            let data = volume.block(block)?;
            for chunk in data.as_chunks::<4>().0 {
                self.old(volume, system, u32_at(chunk, 0).into(), depth - 1)?;
            }
        } else {
            self.has_gaps |= block != 0;
            let per_block = (volume.superblock.block_size / 4) as u64;
            self.next += per_block.pow(depth);
        }
        Ok(())
    }

    fn add(&mut self, block: u64) {
        push(&mut self.list, self.next, block);
    }
}

/// Aggiunge un blocco alla fine, unito al precedente se è vicino.
pub(crate) fn push(list: &mut Vec<Piece>, at: u64, block: u64) {
    match list.last_mut() {
        Some(last) if last.at + last.count == at && last.block + last.count == block => {
            last.count += 1;
        }
        _ => list.push(Piece {
            at,
            block,
            count: 1,
        }),
    }
}

/// I blocchi esistono e non appartengono alle strutture del filesystem.
pub(crate) fn is_free(system: &Used, start: u64, length: u64) -> bool {
    system.has(start, length) && !system.is_any(start, length)
}
