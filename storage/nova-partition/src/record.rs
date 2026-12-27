//! Formato precedente a GPT (MBR), usato da quasi tutte le chiavette e schede di memoria.
//!
//! I dischi del sistema usano solo GPT. Qui si leggono quelli preparati da altri, senza modificarli.

use crate::{
    Error, Guid, LINUX_DATA, MAX_PARTITIONS, Partition, Sector, Size, Table, WHOLE_DISK, overlap,
    read_bytes, read_u32,
};

/// Tipo delle partizioni dati di Windows: FAT, exFAT oppure NTFS.
pub const WINDOWS_DATA: Guid = Guid::new(0xebd0_a0a2_b9e5_4433_87c0_68b6_b726_99c7);
/// Come [`WINDOWS_DATA`], ma contiene NTFS, che si può solo leggere. Questo valore non è mai sul disco.
pub const NTFS_DATA: Guid = Guid::new(0x4e4f_5641_4e54_4653);

const ENTRIES: usize = 446;
const ENTRY: usize = 16;

/// Legge le partizioni di un disco esterno, in uno dei due formati. Un disco senza partizioni, con un solo
/// filesystem, risulta averne una che lo occupa tutto.
///
/// Con il formato precedente gli identificatori non esistono: si ricavano dal contenuto, e restano uguali finché il
/// disco non viene formattato di nuovo. Mancano le partizioni logiche, contenute in una estesa.
pub fn read_external<E>(
    size: impl Into<Size>,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
) -> Result<Table, Error<E>> {
    let mut table = read_table(size.into(), &mut read)?;
    // Windows usa lo stesso tipo per tutti i suoi filesystem.
    let partitions = table.partitions.iter_mut().flatten();
    for partition in partitions.filter(|partition| partition.kind == WINDOWS_DATA) {
        let mut start = [0; _];
        read(partition.first, &mut start).map_err(Error::Disk)?;
        if is_ntfs(&start) {
            partition.kind = NTFS_DATA;
        }
    }
    Ok(table)
}

fn read_table<E>(
    size: Size,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
) -> Result<Table, Error<E>> {
    let (units, block) = size.units()?;
    if units == 0 {
        return Err(Error::Unsupported);
    }
    let sectors = size.sectors;
    let mut record = [0; _];
    read(0, &mut record).map_err(Error::Disk)?;
    if record[510..] != [0x55, 0xaa] {
        return crate::read(size, read);
    }
    let mut partitions = [None; MAX_PARTITIONS];
    if is_filesystem(&record) {
        partitions[0] = Some(Partition {
            kind: WINDOWS_DATA,
            id: identify(sectors as u32, 0, &record),
            first: 0,
            sectors,
        });
        return Ok(Table {
            partitions,
            from_backup: false,
        });
    }
    let entries = record[ENTRIES..510].as_chunks::<ENTRY>().0;
    if entries.iter().all(|entry| entry[4] == 0) || entries.iter().any(|e| e[4] == WHOLE_DISK) {
        return crate::read(size, read);
    }
    for (slot, entry) in partitions.iter_mut().zip(entries) {
        let (first, length) = (read_u32(entry, 8), read_u32(entry, 12));
        if entry[4] == 0 || length == 0 {
            continue;
        }
        let kind = match entry[4] {
            // FAT nelle sue varianti, exFAT e NTFS.
            0x01 | 0x04 | 0x06 | 0x07 | 0x0b | 0x0c | 0x0e => WINDOWS_DATA,
            0x83 => LINUX_DATA,
            // Un tipo senza equivalente, che nessuno userà.
            other => Guid::new(other.into()),
        };
        let start_sector = u64::from(first) * block;
        let end = start_sector + u64::from(length) * block;
        // Il primo byte dice solo se è la partizione di avvio.
        if first == 0 || end > sectors || entry[0] & 0x7f != 0 {
            return Err(Error::Damaged);
        }
        let mut start = [0; _];
        read(start_sector, &mut start).map_err(Error::Disk)?;
        let mut id = identify(read_u32(&record, 440), first, &start);
        if kind == LINUX_DATA && end - start_sector > EXT4_DESCRIPTION {
            read(start_sector + EXT4_DESCRIPTION, &mut start).map_err(Error::Disk)?;
            id = identify_ext4(&start).unwrap_or(id);
        }
        *slot = Some(Partition {
            kind,
            id,
            first: start_sector,
            sectors: end - start_sector,
        });
    }
    if overlap(&partitions) {
        return Err(Error::Damaged);
    }
    Ok(Table {
        partitions,
        from_backup: false,
    })
}

/// Il settore è il primo di un filesystem, non una tabella delle partizioni.
fn is_filesystem(data: &Sector) -> bool {
    let is_jump = matches!(data[0], 0xeb | 0xe9);
    let is_fat = matches!(read_bytes(data, 11), [0, 2 | 4 | 8 | 16]) && data[13].is_power_of_two();
    is_jump && (is_fat || is_exfat(data) || is_ntfs(data))
}

fn is_exfat(data: &Sector) -> bool {
    &data[3..11] == b"EXFAT   "
}

fn is_ntfs(data: &Sector) -> bool {
    &data[3..11] == b"NTFS    "
}

/// Settore di un volume ext4 che ne contiene la descrizione.
const EXT4_DESCRIPTION: u64 = 2;

/// Identificatore scritto in un volume ext4. Il suo primo settore è vuoto, quindi non basterebbe a distinguere due
/// dischi preparati allo stesso modo.
fn identify_ext4(description: &Sector) -> Option<Guid> {
    let is_ext4 = read_bytes(description, 56) == [0x53, 0xef];
    let id = Guid(read_bytes(description, 104));
    (is_ext4 && id.0 != [0; 16]).then_some(id)
}

/// Identificatore di una partizione: il numero del disco, il primo settore e i numeri di serie che FAT tiene in
/// due posti diversi, secondo la variante. exFAT ne ha un terzo, e lascia vuoto il primo. NTFS ne ha uno di 8 byte.
fn identify(disk: u32, first: u32, start: &Sector) -> Guid {
    let serials = match (is_exfat(start), is_ntfs(start)) {
        (true, _) => [39, 100],
        (_, true) => [72, 76],
        _ => [39, 67],
    };
    let [low, high] = serials.map(|offset| read_u32(start, offset));
    let parts = [disk, first, low, high];
    let mut id = [0; 16];
    for (target, part) in id.as_chunks_mut::<4>().0.iter_mut().zip(parts) {
        *target = part.to_le_bytes();
    }
    Guid(id)
}
