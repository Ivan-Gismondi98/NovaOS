//! Partizioni dei dischi, nel formato GPT. Dei dischi esterni si legge anche il formato precedente.
//!
//! Il disco può essere danneggiato o preparato da altri: ogni valore si controlla prima dell'uso. Se
//! la prima copia della tabella non è valida si usa la seconda, alla fine del disco.

#![no_std]
#![forbid(unsafe_code)]

mod record;

pub use record::{NTFS_DATA, WINDOWS_DATA, read_external};

pub const SECTOR: usize = 512;
pub const MAX_PARTITIONS: usize = 128;

const SIGNATURE: &[u8; 8] = b"EFI PART";
const REVISION: u32 = 0x0001_0000;
const HEADER: usize = 92;
const ENTRY: usize = 128;
const ENTRIES_PER_SECTOR: usize = SECTOR / ENTRY;
const ENTRY_SECTORS: u64 = (MAX_PARTITIONS / ENTRIES_PER_SECTOR) as u64;

type Sector = [u8; SECTOR];

/// Dimensione di un disco. Posizioni e lunghezze sono sempre in settori da [`SECTOR`] byte, anche quando il disco ne usa
/// di più grandi e la tabella li conta così.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub sectors: u64,
    /// Settori in ognuno di quelli del disco: 1 oppure 8.
    pub block: u32,
}

impl From<u64> for Size {
    /// Disco con settori da [`SECTOR`] byte.
    fn from(sectors: u64) -> Self {
        Self { sectors, block: 1 }
    }
}

impl Size {
    /// Quante unità della tabella occupa il disco, e quanti settori ha ognuna.
    fn units<E>(self) -> Result<(u64, u64), Error<E>> {
        // Le descrizioni delle partizioni devono occupare un numero intero di unità.
        let is_known = matches!(self.block, 1 | 2 | 4 | 8);
        let block = is_known.then_some(self.block.into());
        let block = block.ok_or(Error::Unsupported)?;
        Ok((self.sectors / block, block))
    }
}

/// Identificatore nella forma usata sul disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    /// Dai numeri della forma testuale: `C12A7328-F81F-11D2-BA4B-00A0C93EC93B` è
    /// `0xc12a7328_f81f_11d2_ba4b_00a0c93ec93b`.
    #[must_use]
    pub const fn new(number: u128) -> Self {
        let mut bytes = number.to_be_bytes();
        // I primi tre gruppi sono memorizzati al contrario.
        let mut index = 0;
        while index < 8 {
            let source = match index {
                0..4 => 3 - index,
                4..6 => 9 - index,
                _ => 13 - index,
            };
            bytes[index] = number.to_be_bytes()[source];
            index += 1;
        }
        Self(bytes)
    }

    /// Dalla forma testuale, con lettere maiuscole o minuscole.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut number = 0;
        for (index, byte) in text.bytes().enumerate() {
            if matches!(index, 8 | 13 | 18 | 23) {
                if byte != b'-' {
                    return None;
                }
                continue;
            }
            let digit = char::from(byte).to_digit(16)?;
            number = number << 4 | u128::from(digit);
        }
        (text.len() == 36).then(|| Self::new(number))
    }
}

/// Tipo delle partizioni con un filesystem Linux, come ext4.
pub const LINUX_DATA: Guid = Guid::new(0x0fc6_3daf_8483_4772_8e79_3d69_d847_7de4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partition {
    pub kind: Guid,
    pub id: Guid,
    pub first: u64,
    pub sectors: u64,
}

impl Partition {
    fn last(&self) -> u64 {
        self.first + (self.sectors - 1)
    }

    /// Nelle unità della tabella, da `block` settori. `None` se è vuota o non ne occupa un numero intero.
    fn in_units(&self, block: u64) -> Option<Self> {
        let numbers = [self.first, self.sectors];
        let is_whole = numbers.iter().all(|sectors| sectors.is_multiple_of(block));
        (is_whole && self.sectors > 0).then(|| Self {
            first: self.first / block,
            sectors: self.sectors / block,
            ..*self
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// La posizione è il numero della partizione, da zero.
    pub partitions: [Option<Partition>; MAX_PARTITIONS],
    /// La prima copia era danneggiata.
    pub from_backup: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// Lettura o scrittura non riuscita.
    Disk(E),
    /// Nessuna delle due copie è presente.
    Missing,
    /// La tabella esiste ma non è valida.
    Damaged,
    /// Dimensioni non previste, oppure disco troppo piccolo.
    Unsupported,
    /// Le partizioni chieste non stanno nel disco o si sovrappongono.
    Layout,
    /// La tabella non è più quella letta in precedenza.
    Changed,
}

/// Legge le partizioni di un disco.
pub fn read<E>(
    size: impl Into<Size>,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
) -> Result<Table, Error<E>> {
    let size = size.into();
    let (units, _) = size.units()?;
    let last = units.checked_sub(1).ok_or(Error::Unsupported)?;
    let first = match read_copy(size, 1, last, &mut read) {
        Err(error) if !matches!(error, Error::Unsupported) => error,
        result => return result,
    };
    match read_copy(size, last, 1, &mut read) {
        Ok(table) => Ok(Table {
            from_backup: true,
            ..table
        }),
        Err(Error::Missing) => Err(first),
        Err(error) => Err(error),
    }
}

/// Legge la copia descritta dall'unità `position`. L'altra è descritta da `other`.
fn read_copy<E>(
    size: Size,
    position: u64,
    other: u64,
    read: &mut impl FnMut(u64, &mut Sector) -> Result<(), E>,
) -> Result<Table, Error<E>> {
    let (units, block) = size.units()?;
    let mut header = [0; SECTOR];
    if position == 0 || position >= units {
        return Err(Error::Unsupported);
    }
    read(position * block, &mut header).map_err(Error::Disk)?;
    if &header[..8] != SIGNATURE {
        return Err(Error::Missing);
    }
    let length = read_u32(&header, 12) as usize;
    let checksum = read_u32(&header, 16);
    header[16..20].fill(0);
    if !(HEADER..=SECTOR).contains(&length) || crc32(0, &header[..length]) != checksum {
        return Err(Error::Damaged);
    }
    if read_u32(&header, 8) != REVISION
        || read_u32(&header, 80) as usize != MAX_PARTITIONS
        || read_u32(&header, 84) as usize != ENTRY
    {
        return Err(Error::Unsupported);
    }
    let [current, backup, first, last] = [24, 32, 40, 48].map(|offset| read_u64(&header, offset));
    let entries = read_u64(&header, 72);
    // Il disco può essere stato ingrandito dopo la creazione: allora la copia non è più alla fine.
    let is_consistent = current == position
        && (backup == other || position == 1 && backup < units)
        && first <= last
        && last < units
        && entries > 1
        && entries
            .checked_add(ENTRY_SECTORS / block)
            .is_some_and(|end| end <= first || entries > last && end <= units);
    if !is_consistent {
        return Err(Error::Damaged);
    }

    let mut partitions = [None; MAX_PARTITIONS];
    let mut checksum = 0;
    for (index, slots) in partitions.chunks_mut(ENTRIES_PER_SECTOR).enumerate() {
        let mut sector = [0; SECTOR];
        read(entries * block + index as u64, &mut sector).map_err(Error::Disk)?;
        checksum = crc32(checksum, &sector);
        for (slot, entry) in slots.iter_mut().zip(sector.as_chunks::<ENTRY>().0) {
            let kind = read_guid(entry, 0);
            if kind.0 == [0; 16] {
                continue;
            }
            let (start, end) = (read_u64(entry, 32), read_u64(entry, 40));
            if start < first || end > last || start > end {
                return Err(Error::Damaged);
            }
            *slot = Some(Partition {
                kind,
                id: read_guid(entry, 16),
                first: start * block,
                sectors: (end - start + 1) * block,
            });
        }
    }
    if checksum != read_u32(&header, 88) || overlap(&partitions) {
        return Err(Error::Damaged);
    }
    Ok(Table {
        partitions,
        from_backup: false,
    })
}

/// Scrive una nuova tabella con le partizioni indicate. **Sostituisce quella esistente.**
///
/// `id` identifica il disco e deve essere diverso per ogni disco. Con settori grandi si scrive solo l'inizio di quelli che
/// descrivono la tabella: il resto deve essere già zero.
pub fn create<E>(
    size: impl Into<Size>,
    id: Guid,
    partitions: &[Partition],
    mut write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let (units, block) = size.into().units()?;
    let entry_units = ENTRY_SECTORS / block;
    let first = 2 + entry_units;
    let last = units
        .checked_sub(first)
        .filter(|last| *last >= first)
        .ok_or(Error::Unsupported)?;
    let mut slots = [None; MAX_PARTITIONS];
    for (index, partition) in partitions.iter().enumerate() {
        let own = partition.in_units(block).filter(|own| {
            own.first >= first
                && last
                    .checked_sub(own.first)
                    .is_some_and(|room| own.sectors - 1 <= room)
        });
        *slots.get_mut(index).ok_or(Error::Layout)? = Some(own.ok_or(Error::Layout)?);
    }
    if overlap(&slots) {
        return Err(Error::Layout);
    }

    let mut checksum = 0;
    for (index, slots) in (0..).zip(slots.chunks(ENTRIES_PER_SECTOR)) {
        let mut sector = [0; SECTOR];
        for (partition, entry) in slots.iter().zip(sector.as_chunks_mut::<ENTRY>().0) {
            if let Some(partition) = partition {
                write_entry(entry, partition);
            }
        }
        checksum = crc32(checksum, &sector);
        write(2 * block + index, &sector).map_err(Error::Disk)?;
        write((last + 1) * block + index, &sector).map_err(Error::Disk)?;
    }
    for (position, other, entries) in [(units - 1, 1, last + 1), (1, units - 1, 2)] {
        let mut header = [0; SECTOR];
        header[..8].copy_from_slice(SIGNATURE);
        for (offset, value) in [
            (8, REVISION),
            (12, HEADER as u32),
            (80, MAX_PARTITIONS as u32),
            (84, ENTRY as u32),
            (88, checksum),
        ] {
            header[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (offset, value) in [
            (24, position),
            (32, other),
            (40, first),
            (48, last),
            (72, entries),
        ] {
            header[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        header[56..72].copy_from_slice(&id.0);
        let checksum = crc32(0, &header[..HEADER]);
        header[16..20].copy_from_slice(&checksum.to_le_bytes());
        write(position * block, &header).map_err(Error::Disk)?;
    }
    write(0, &protective_record(units)).map_err(Error::Disk)
}

/// Aggiunge partizioni a una tabella esistente: vedere [`change`].
pub fn add<E>(
    size: impl Into<Size>,
    expected: &Table,
    partitions: &[Partition],
    read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    change(size, expected, &[], partitions, read, write)
}

/// Toglie da una tabella le partizioni nelle posizioni `removed`, poi aggiunge `added`. Le altre restano identiche, con
/// nomi e attributi, e ogni interruzione lascia valida almeno una delle due copie: quella precedente o quella nuova. Il
/// contenuto delle partizioni non si tocca.
///
/// `expected` è la tabella letta in precedenza: se intanto è cambiata, o la prima copia è danneggiata, non
/// si scrive nulla.
pub fn change<E>(
    size: impl Into<Size>,
    expected: &Table,
    removed: &[usize],
    added: &[Partition],
    read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let choose = |slots: &mut Slots, is_inside: &dyn Fn(&Partition) -> bool| {
        let mut edits = [Edit::Keep; MAX_PARTITIONS];
        for index in removed {
            slots.get_mut(*index)?.take()?;
            edits[*index] = Edit::Replace;
        }
        for partition in added {
            let index = slots.iter().position(Option::is_none)?;
            if !is_inside(partition) {
                return None;
            }
            slots[index] = Some(*partition);
            edits[index] = Edit::Replace;
        }
        Some(edits)
    };
    rewrite(size.into(), expected, choose, read, write)
}

/// Cambia la lunghezza della partizione nella posizione `index`, che conserva inizio, nome e attributi. Per il resto vale
/// ciò che dice [`change`].
pub fn resize<E>(
    size: impl Into<Size>,
    expected: &Table,
    index: usize,
    sectors: u64,
    read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let choose = |slots: &mut Slots, is_inside: &dyn Fn(&Partition) -> bool| {
        let partition = slots.get_mut(index)?.as_mut()?;
        partition.sectors = sectors;
        let mut edits = [Edit::Keep; MAX_PARTITIONS];
        edits[index] = Edit::Resize;
        is_inside(partition).then_some(edits)
    };
    rewrite(size.into(), expected, choose, read, write)
}

type Slots = [Option<Partition>; MAX_PARTITIONS];

/// Che cosa cambia in una posizione della tabella.
#[derive(Clone, Copy)]
enum Edit {
    /// Conserva ogni byte.
    Keep,
    Replace,
    /// Cambia solo la fine.
    Resize,
}

/// Scrive la tabella con le modifiche scelte da `choose`, che le applica alle partizioni e può sapere se una sta
/// nello spazio permesso.
fn rewrite<E>(
    size: Size,
    expected: &Table,
    choose: impl FnOnce(&mut Slots, &dyn Fn(&Partition) -> bool) -> Option<[Edit; MAX_PARTITIONS]>,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    mut write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let table = self::read(size, &mut read)?;
    // Con la prima copia danneggiata un'interruzione potrebbe rovinare anche la seconda.
    if table.from_backup || table != *expected {
        return Err(Error::Changed);
    }
    let (units, block) = size.units()?;
    let last = units.checked_sub(1).ok_or(Error::Unsupported)?;
    let mut first = [0; SECTOR];
    read(block, &mut first).map_err(Error::Disk)?;
    let [backup, start, end, here] = [32, 40, 48, 72].map(|offset| read_u64(&first, offset));
    let there = last.checked_sub(ENTRY_SECTORS / block);
    let there = there.ok_or(Error::Unsupported)?;
    // Se il disco è stato ingrandito la seconda copia va prima spostata alla fine.
    if backup != last || end >= there {
        return Err(Error::Unsupported);
    }
    let mut second = first;
    for (offset, value) in [(24, last), (32, 1), (72, there)] {
        second[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    let mut slots = table.partitions;
    let is_inside = |partition: &Partition| {
        partition.in_units(block).is_some_and(|own| {
            let room = end.checked_sub(own.first);
            own.sectors > 0
                && own.first >= start
                && room.is_some_and(|room| own.sectors - 1 <= room)
        })
    };
    let edits = choose(&mut slots, &is_inside).ok_or(Error::Layout)?;
    if overlap(&slots) {
        return Err(Error::Layout);
    }

    // Prima la seconda copia, poi quella usata di solito.
    for (position, entries, mut header) in [(last, there, second), (1, here, first)] {
        let mut checksum = 0;
        for index in 0..ENTRY_SECTORS {
            let mut sector = [0; SECTOR];
            read(here * block + index, &mut sector).map_err(Error::Disk)?;
            for (number, entry) in
                (index as usize * ENTRIES_PER_SECTOR..).zip(sector.as_chunks_mut::<ENTRY>().0)
            {
                let own = slots[number].and_then(|partition| partition.in_units(block));
                match (edits[number], own) {
                    (Edit::Keep, _) => {}
                    (Edit::Resize, Some(own)) => write_end(entry, &own),
                    (_, own) => {
                        entry.fill(0);
                        if let Some(own) = own {
                            write_entry(entry, &own);
                        }
                    }
                }
            }
            checksum = crc32(checksum, &sector);
            write(entries * block + index, &sector).map_err(Error::Disk)?;
        }
        header[88..92].copy_from_slice(&checksum.to_le_bytes());
        seal(&mut header);
        write(position * block, &header).map_err(Error::Disk)?;
    }
    Ok(())
}

/// Settori di 1 MiB: conviene che ogni partizione nuova inizi da un suo multiplo.
pub const ALIGNMENT: u64 = (1 << 20) / SECTOR as u64;

impl Table {
    /// Inizio e lunghezza degli spazi che nessuna partizione usa, in ordine e allineati a [`ALIGNMENT`]. Il primo e
    /// l'ultimo MiB, dove si trova la tabella, non contano.
    pub fn free_areas(&self, sectors: u64) -> impl Iterator<Item = (u64, u64)> {
        let end = sectors.saturating_sub(ENTRY_SECTORS + 1) / ALIGNMENT * ALIGNMENT;
        let mut next = ALIGNMENT;
        core::iter::from_fn(move || {
            while next < end {
                let used = self.partitions.iter().flatten();
                let ends = |partition: &Partition| {
                    let end = partition.first + partition.sectors;
                    end.next_multiple_of(ALIGNMENT)
                };
                // Un inizio non allineato riduce lo spazio che lo precede.
                let start = |partition: &Partition| partition.first / ALIGNMENT * ALIGNMENT;
                if let Some(partition) = used
                    .clone()
                    .find(|partition| start(partition) <= next && next < ends(partition))
                {
                    next = ends(partition);
                    continue;
                }
                let limit = used.map(start).filter(|start| *start > next).min();
                let limit = limit.unwrap_or(end).min(end);
                let area = (next, limit - next);
                next = limit;
                return Some(area);
            }
            None
        })
    }
}

/// Ricostruisce la prima copia della tabella dalla seconda, se il disco usa ancora questo formato. `expected` è la tabella letta in precedenza, dalla
/// seconda copia: se intanto è cambiata non si scrive nulla. La seconda copia non si tocca, quindi dopo
/// un'interruzione si può riprovare. Vale solo per i dischi con settori da [`SECTOR`] byte.
pub fn restore<E>(
    sectors: u64,
    expected: &Table,
    mut read: impl FnMut(u64, &mut Sector) -> Result<(), E>,
    mut write: impl FnMut(u64, &Sector) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let table = self::read(sectors, &mut read)?;
    if !table.from_backup || table != *expected {
        return Err(Error::Changed);
    }
    let mut record = [0; SECTOR];
    read(0, &mut record).map_err(Error::Disk)?;
    let is_valid = record[510..] == [0x55, 0xaa];
    let kinds = [450, 466, 482, 498].map(|offset| record[offset]);
    let is_protected = is_valid && kinds.contains(&WHOLE_DISK);
    if is_valid && !is_protected && kinds != [0; 4] {
        // Il disco usa ora un altro formato: questa copia è un resto di quello precedente.
        return Err(Error::Unsupported);
    }
    let last = sectors.checked_sub(1).ok_or(Error::Unsupported)?;
    let mut header = [0; SECTOR];
    read(last, &mut header).map_err(Error::Disk)?;
    let [start, there] = [40, 72].map(|offset| read_u64(&header, offset));
    let here = 2;
    if start < here + ENTRY_SECTORS {
        return Err(Error::Unsupported);
    }
    for index in 0..ENTRY_SECTORS {
        let mut sector = [0; SECTOR];
        read(there + index, &mut sector).map_err(Error::Disk)?;
        write(here + index, &sector).map_err(Error::Disk)?;
    }
    for (offset, value) in [(24, 1), (32, last), (72, here)] {
        header[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }
    seal(&mut header);
    write(1, &header).map_err(Error::Disk)?;

    // Il firmware richiede anche la tabella nel formato precedente. L'eventuale programma di avvio che la
    // accompagna resta.
    if !is_protected {
        record[446..].copy_from_slice(&protective_record(sectors)[446..]);
        write(0, &record).map_err(Error::Disk)?;
    }
    Ok(())
}

/// Aggiorna il controllo di una descrizione della tabella.
fn seal(header: &mut Sector) {
    header[16..20].fill(0);
    let length = read_u32(header, 12) as usize;
    let checksum = crc32(0, &header[..length]);
    header[16..20].copy_from_slice(&checksum.to_le_bytes());
}

fn write_entry(entry: &mut [u8; ENTRY], partition: &Partition) {
    entry[..16].copy_from_slice(&partition.kind.0);
    entry[16..32].copy_from_slice(&partition.id.0);
    entry[32..40].copy_from_slice(&partition.first.to_le_bytes());
    entry[40..48].copy_from_slice(&partition.last().to_le_bytes());
}

fn write_end(entry: &mut [u8; ENTRY], partition: &Partition) {
    entry[40..48].copy_from_slice(&partition.last().to_le_bytes());
}

/// Tipo di partizione che indica l'intero disco, nel formato precedente.
const WHOLE_DISK: u8 = 0xee;

/// Tabella nel formato precedente, che segnala il disco come occupato a chi non conosce GPT.
fn protective_record(sectors: u64) -> Sector {
    let mut record = [0; SECTOR];
    let length = u32::try_from(sectors - 1).unwrap_or(u32::MAX);
    record[446..454].copy_from_slice(&[0, 0, 2, 0, WHOLE_DISK, 0xff, 0xff, 0xff]);
    record[454..458].copy_from_slice(&1_u32.to_le_bytes());
    record[458..462].copy_from_slice(&length.to_le_bytes());
    record[510..].copy_from_slice(&[0x55, 0xaa]);
    record
}

fn overlap(partitions: &[Option<Partition>]) -> bool {
    let present = || partitions.iter().flatten().enumerate();
    present().any(|(index, a)| {
        present()
            .skip(index + 1)
            .any(|(_, b)| a.first <= b.last() && b.first <= a.last())
    })
}

/// Continua il controllo CRC-32 da `previous`, zero per iniziare.
#[must_use]
pub fn crc32(previous: u32, bytes: &[u8]) -> u32 {
    let mut value = !previous;
    for byte in bytes {
        value ^= u32::from(*byte);
        for _ in 0..8 {
            value = value >> 1 ^ if value & 1 != 0 { 0xedb8_8320 } else { 0 };
        }
    }
    !value
}

fn read_bytes<const N: usize>(bytes: &[u8], offset: usize) -> [u8; N] {
    core::array::from_fn(|index| bytes[offset + index])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(read_bytes(bytes, offset))
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(read_bytes(bytes, offset))
}

fn read_guid(bytes: &[u8], offset: usize) -> Guid {
    Guid(read_bytes(bytes, offset))
}

#[cfg(test)]
mod tests;
