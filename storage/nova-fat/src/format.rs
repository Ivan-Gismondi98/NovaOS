//! Creazione di un volume exFAT vuoto.

use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, DiskError, Error, SECTOR};

use crate::exfat::{BITMAP, UPPER_CASE, USED_BYTE, VOLUME_NAME};

/// Con volumi più piccoli la mappa e le tabelle occuperebbero quasi tutto.
const MINIMUM: u64 = (8 << 20) / SECTOR as u64;
/// Settori del volume che contengono la descrizione, ripetuta due volte.
const START: usize = 12;
/// Primo blocco del volume.
const FIRST: u32 = 2;
const ENTRY: usize = 32;
/// Unità di UTF-16 del nome più lungo.
const NAME: usize = 11;
/// Settori scritti insieme.
const PART: usize = 128;

/// Crea un volume vuoto che occupa tutto il disco. **Cancella tutto il contenuto del disco.**
///
/// `serial` distingue il volume dagli altri. Il nome può essere vuoto, e ha al massimo 11 unità di UTF-16. La descrizione si scrive per ultima: se ci si interrompe prima, il
/// disco non contiene alcun volume.
pub fn format_exfat<D: Disk>(mut disk: D, serial: u32, name: &str) -> Result<D, Error> {
    if name.encode_utf16().count() > NAME {
        return Err(Error::Invalid);
    }
    if disk.is_read_only() {
        return Err(Error::ReadOnly);
    }
    let layout = Layout::new(disk.sectors(), disk.block()).ok_or(Error::Unsupported)?;
    write(&mut disk, &layout, serial, name).map_err(|_| Error::Device)?;
    Ok(disk)
}

/// Posizioni e lunghezze sono in settori da [`SECTOR`] byte, e multiple di `block`.
struct Layout {
    sectors: u64,
    /// Quanti ne ha ognuno dei settori del volume, grandi come quelli del disco.
    block: u32,
    /// Settori di un blocco, una potenza di due.
    cluster: u32,
    table: u32,
    table_length: u32,
    /// Primo settore dei blocchi.
    start: u32,
    clusters: u32,
}

impl Layout {
    fn new(sectors: u64, block: u32) -> Option<Self> {
        const GIB: u64 = (1 << 30) / SECTOR as u64;
        if !matches!(block, 1 | 2 | 4 | 8) {
            return None;
        }
        let sectors = sectors - sectors % u64::from(block);
        // Le stesse dimensioni scelte da Windows.
        let cluster = match sectors {
            ..MINIMUM => return None,
            _ if sectors <= GIB / 4 => 8,
            _ if sectors <= 32 * GIB => 64,
            _ => 256,
        };
        // Le memorie flash scrivono gruppi di settori: tabella e blocchi iniziano con uno di loro.
        let step = if sectors >= GIB { 2048 } else { cluster };
        let table = 2 * START as u64 * u64::from(block);
        let table = table.next_multiple_of(step);
        let length = (4 * (sectors / cluster + 2)).div_ceil(SECTOR as u64);
        let length = length.next_multiple_of(block.into());
        let start = (table + length).next_multiple_of(step);
        let clusters = sectors.checked_sub(start)? / cluster;
        // I valori da `0xfffffff7` hanno altri significati.
        let clusters = clusters.min(0xffff_fff5);
        Some(Self {
            sectors,
            block,
            cluster: cluster as u32,
            table: table.try_into().ok()?,
            table_length: length.try_into().ok()?,
            start: start.try_into().ok()?,
            clusters: clusters as u32,
        })
    }

    /// Primo settore del blocco.
    fn sector(&self, cluster: u32) -> u64 {
        u64::from(self.start) + u64::from(cluster - FIRST) * u64::from(self.cluster)
    }

    fn count(&self, bytes: usize) -> u32 {
        bytes.div_ceil(self.cluster as usize * SECTOR) as u32
    }
}

fn write<D: Disk>(disk: &mut D, layout: &Layout, serial: u32, name: &str) -> Result<(), DiskError> {
    let start_length = START as u64 * u64::from(layout.block);
    clear(disk, 0, 2 * start_length)?;
    disk.flush()?;

    let upper = upper_table();
    let bitmap_length = layout.clusters.div_ceil(8);
    let bitmap = FIRST;
    let table = bitmap + layout.count(bitmap_length as usize);
    let root = table + layout.count(upper.len());
    let used = root + 1 - FIRST;

    // Tre catene di blocchi vicini.
    let mut links = vec![0xffff_fff8, u32::MAX];
    links.extend((FIRST..=root).map(|cluster| {
        let is_last = [table - 1, root - 1, root].contains(&cluster);
        if is_last { u32::MAX } else { cluster + 1 }
    }));
    let links: Vec<u8> = links.into_iter().flat_map(u32::to_le_bytes).collect();
    clear(disk, layout.table.into(), layout.table_length.into())?;
    put(disk, layout.table.into(), &links)?;

    let start = layout.sector(bitmap);
    clear(disk, start, layout.sector(root + 1) - start)?;
    let mut map = vec![0; used.div_ceil(8) as usize];
    for index in 0..used as usize {
        map[index / 8] |= 1 << (index % 8);
    }
    put(disk, start, &map)?;
    put(disk, layout.sector(table), &upper)?;

    let mut entries = [[0; ENTRY]; 3];
    entries[0][0] = BITMAP;
    entries[1][0] = UPPER_CASE;
    entries[1][4..8].copy_from_slice(&sum(0, &upper).to_le_bytes());
    let contents = [
        (bitmap, u64::from(bitmap_length)),
        (table, upper.len() as u64),
    ];
    // Senza un nome resta la fine dell'elenco.
    if !name.is_empty() {
        let units: Vec<u16> = name.encode_utf16().collect();
        entries[2][0] = VOLUME_NAME;
        entries[2][1] = units.len() as u8;
        let places = entries[2][2..].as_chunks_mut().0;
        for (place, unit) in places.iter_mut().zip(units) {
            *place = unit.to_le_bytes();
        }
    }
    for (entry, (first, length)) in entries.iter_mut().zip(contents) {
        entry[20..24].copy_from_slice(&first.to_le_bytes());
        entry[24..].copy_from_slice(&length.to_le_bytes());
    }
    put(disk, layout.sector(root), entries.as_flattened())?;
    disk.flush()?;

    let description = describe(layout, root, used, serial);
    disk.write(start_length, &description)?;
    disk.flush()?;
    disk.write(0, &description)?;
    disk.flush()
}

fn describe(layout: &Layout, root: u32, used: u32, serial: u32) -> Vec<u8> {
    let block = layout.block;
    let size = block as usize * SECTOR;
    let mut data = vec![0; START * size];
    data[..3].copy_from_slice(&[0xeb, 0x76, 0x90]);
    data[3..11].copy_from_slice(b"EXFAT   ");
    data[72..80].copy_from_slice(&(layout.sectors / u64::from(block)).to_le_bytes());
    let numbers = [
        layout.table / block,
        layout.table_length / block,
        layout.start / block,
        layout.clusters,
        root,
        serial,
    ];
    let places = data[80..104].as_chunks_mut().0;
    for (place, number) in places.iter_mut().zip(numbers) {
        *place = number.to_le_bytes();
    }
    // Versione 1.0, senza segnalazioni.
    data[104..106].copy_from_slice(&[0, 1]);
    data[108] = size.ilog2() as u8;
    data[109] = (layout.cluster / block).ilog2() as u8;
    data[110] = 1;
    data[111] = 0x80;
    data[USED_BYTE] = (u64::from(used) * 100 / u64::from(layout.clusters)) as u8;
    // Il volume non serve ad avviare un computer: il programma di avvio si ferma subito.
    data[120..510].fill(0xf4);
    data[510..512].copy_from_slice(&[0x55, 0xaa]);
    for sector in data.chunks_mut(size).take(9).skip(1) {
        sector[size - 2..].copy_from_slice(&[0x55, 0xaa]);
    }

    let (covered, last) = data.split_at_mut((START - 1) * size);
    // I valori che cambiano durante l'uso non fanno parte della somma.
    let total = sum(0, &covered[..106]);
    let total = sum(total, &covered[108..USED_BYTE]);
    let total = sum(total, &covered[USED_BYTE + 1..]);
    for place in last.as_chunks_mut().0 {
        *place = total.to_le_bytes();
    }
    data
}

fn sum(start: u32, data: &[u8]) -> u32 {
    data.iter().fold(start, |sum, byte| {
        sum.rotate_right(1).wrapping_add((*byte).into())
    })
}

/// Tabella delle maiuscole. Un gruppo di caratteri senza maiuscola si riduce a due numeri.
fn upper_table() -> Vec<u8> {
    let mut units = Vec::new();
    let mut same: u16 = 0;
    for unit in 0..=u16::MAX {
        let upper = upper(unit);
        if upper == unit && unit != u16::MAX {
            same += 1;
            continue;
        }
        match same {
            0 => {}
            // Così occupa meno.
            1 => units.push(unit - 1),
            _ => units.extend([u16::MAX, same]),
        }
        same = 0;
        units.push(upper);
    }
    units.into_iter().flat_map(u16::to_le_bytes).collect()
}

fn upper(unit: u16) -> u16 {
    let Some(letter) = char::from_u32(unit.into()) else {
        return unit;
    };
    let mut upper = letter.to_uppercase();
    match (upper.next(), upper.next()) {
        // Un carattere diverso da quelli ASCII non deve confondersi con uno di loro.
        (Some(upper), None) if upper.is_ascii() == letter.is_ascii() => {
            u16::try_from(u32::from(upper)).unwrap_or(unit)
        }
        _ => unit,
    }
}

fn clear<D: Disk>(disk: &mut D, first: u64, count: u64) -> Result<(), DiskError> {
    let empty = vec![0; PART * SECTOR];
    let end = first + count;
    for sector in (first..end).step_by(PART) {
        let count = (end - sector).min(PART as u64) as usize;
        disk.write(sector, &empty[..count * SECTOR])?;
    }
    Ok(())
}

/// Scrive questi dati, completando l'ultimo settore con zeri.
fn put<D: Disk>(disk: &mut D, first: u64, data: &[u8]) -> Result<(), DiskError> {
    let (sectors, rest) = data.as_chunks::<SECTOR>();
    disk.write(first, sectors.as_flattened())?;
    if !rest.is_empty() {
        let mut last = [0; SECTOR];
        last[..rest.len()].copy_from_slice(rest);
        disk.write(first + sectors.len() as u64, &last)?;
    }
    Ok(())
}
