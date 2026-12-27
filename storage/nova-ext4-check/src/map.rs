//! Nuovi elenchi dei blocchi di un file. Non sovrascrivono quelli esistenti: valgono solo quando si scrive la
//! descrizione del file.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::Disk;

use crate::Error;
use crate::layout::{put_u16, put_u32};
use crate::pieces::{EXTENT, HEADER, MAGIC, Piece, WRITTEN};
use crate::sum::sum;
use crate::volume::{Used, Volume};

const AREA: usize = 60;
/// Blocchi indicati direttamente nella descrizione, senza extent.
const DIRECT: u64 = 12;

/// Blocchi che nessuno usa.
pub(crate) struct Free {
    /// Tutto ciò che appartiene a qualcuno, anche solo in parte leggibile.
    pub(crate) taken: Used,
    next: u64,
}

impl Free {
    pub(crate) const fn new(taken: Used, first: u64) -> Self {
        Self { taken, next: first }
    }

    pub(crate) fn take(&mut self) -> Result<u64, Error> {
        while self.taken.has(self.next, 1) {
            let block = self.next;
            self.next += 1;
            if !self.taken.is_any(block, 1) {
                self.taken.mark(block, 1);
                return Ok(block);
            }
        }
        Err(Error::Full)
    }
}

/// Elenco fatto di extent. Scrive i blocchi che servono e restituisce la parte da mettere nella descrizione.
pub(crate) fn extents<D: Disk>(
    volume: &mut Volume<'_, D>,
    free: &mut Free,
    pieces: &[Piece],
    seed: u32,
) -> Result<[u8; AREA], Error> {
    let size = volume.superblock.block_size;
    let mut level = Vec::new();
    for piece in pieces {
        let mut done = 0;
        while done < piece.count {
            let count = (piece.count - done).min(WRITTEN.into());
            let (at, block) = (piece.at + done, piece.block + done);
            let at = u32::try_from(at).map_err(|_| Error::Unsupported)?;
            let mut entry = [0; EXTENT];
            put_u32(&mut entry, 0, at);
            put_u16(&mut entry, 4, count as u16);
            put_u16(&mut entry, 6, (block >> 32) as u16);
            put_u32(&mut entry, 8, block as u32);
            level.push((at, entry));
            done += count;
        }
    }
    let mut depth = 0;
    while level.len() > (AREA - HEADER) / EXTENT {
        let limit = (size - HEADER) / EXTENT;
        let mut next = Vec::new();
        for part in level.chunks(limit) {
            let mut data = node(part, vec![0; size], depth);
            let end = HEADER + limit * EXTENT;
            if volume.superblock.has_sums {
                let value = sum(seed, &data[..end]);
                put_u32(&mut data, end, value);
            }
            let block = free.take()?;
            volume.write_block(block, &data)?;
            let mut entry = [0; EXTENT];
            put_u32(&mut entry, 0, part[0].0);
            put_u32(&mut entry, 4, block as u32);
            put_u16(&mut entry, 8, (block >> 32) as u16);
            next.push((part[0].0, entry));
        }
        level = next;
        depth += 1;
    }
    Ok(node(&level, [0; AREA], depth))
}

fn node<T: AsMut<[u8]>>(entries: &[(u32, [u8; EXTENT])], mut target: T, depth: u16) -> T {
    let data = target.as_mut();
    // Un blocco può avere alla fine il posto per la somma.
    let limit = (data.len() - HEADER) / EXTENT;
    put_u16(data, 0, MAGIC);
    put_u16(data, 2, entries.len() as u16);
    put_u16(data, 4, limit as u16);
    put_u16(data, 6, depth);
    for (place, (_, entry)) in data[HEADER..].as_chunks_mut().0.iter_mut().zip(entries) {
        *place = *entry;
    }
    target
}

/// Elenco come quelli di ext2 ed ext3.
pub(crate) fn old<D: Disk>(
    volume: &mut Volume<'_, D>,
    free: &mut Free,
    pieces: &[Piece],
) -> Result<[u8; AREA], Error> {
    let mut area = [0; AREA];
    let per_block = (volume.superblock.block_size / 4) as u64;
    let mut start = 0;
    for index in 0..DIRECT + 3 {
        let depth = index.saturating_sub(DIRECT - 1) as u32;
        let block = old_node(volume, free, pieces, start, depth)?;
        put_u32(&mut area, index as usize * 4, block);
        start += per_block.pow(depth);
    }
    match pieces.last() {
        Some(last) if last.at + last.count > start => Err(Error::Unsupported),
        _ => Ok(area),
    }
}

/// Indica le parti che cominciano da `start`: un blocco del file, oppure un elenco con `depth` livelli. Zero se non ce
/// ne sono.
fn old_node<D: Disk>(
    volume: &mut Volume<'_, D>,
    free: &mut Free,
    pieces: &[Piece],
    start: u64,
    depth: u32,
) -> Result<u32, Error> {
    let size = volume.superblock.block_size;
    let per_block = (size / 4) as u64;
    let end = start + per_block.pow(depth);
    let first = pieces.partition_point(|piece| piece.at + piece.count <= start);
    let last = pieces.partition_point(|piece| piece.at < end);
    let pieces = &pieces[first..last.max(first)];
    let Some(piece) = pieces.first() else {
        return Ok(0);
    };
    let block = if depth == 0 {
        piece.block + (start - piece.at)
    } else {
        let mut data = vec![0; size];
        for index in 0..per_block {
            let start = start + index * per_block.pow(depth - 1);
            let block = old_node(volume, free, pieces, start, depth - 1)?;
            put_u32(&mut data, index as usize * 4, block);
        }
        let block = free.take()?;
        volume.write_block(block, &data)?;
        block
    };
    u32::try_from(block).map_err(|_| Error::Unsupported)
}
