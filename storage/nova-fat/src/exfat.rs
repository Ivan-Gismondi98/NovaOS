//! exFAT, usato di solito da chiavette e schede oltre i 32 GB.
//!
//! Ogni elemento di una cartella ha più descrizioni di seguito: la prima con date e tipo, poi quella con
//! lunghezza e blocchi, infine il nome.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_vfs::{Disk, Error, Info, Kind, Node, SECTOR};

use crate::blocks::{Area, Blocks, Chain, Place, Width};
use crate::entry::{ENTRY, Raw as Entry, Text, encode, seconds};
use crate::{Element, Found, NAME_LIMIT};

const ENTRIES: u64 = (SECTOR / ENTRY) as u64;
/// Elementi di una cartella, al massimo.
pub(crate) const MAX_ENTRIES: u64 = 1 << 23;
/// Descrizioni di un elemento, al massimo.
const MAX_SET: usize = 19;
/// Unità UTF-16 in ogni parte del nome.
const PART: usize = 15;

/// Tipi di descrizione.
const END: u8 = 0;
pub(crate) const BITMAP: u8 = 0x81;
pub(crate) const UPPER_CASE: u8 = 0x82;
pub(crate) const VOLUME_NAME: u8 = 0x83;
const FILE: u8 = 0x85;
const CONTENT: u8 = 0xc0;
const NAME: u8 = 0xc1;
/// Questa parte del tipo distingue una descrizione in uso da una libera.
const IN_USE: u8 = 0x80;

/// Tipo di una descrizione libera che ne precede altre.
pub(crate) const REMOVED: u8 = FILE & !IN_USE;

const PROTECTED: u16 = 1;
const DIRECTORY: u16 = 1 << 4;
const ARCHIVE: u16 = 1 << 5;
/// Il contenuto può avere dei blocchi.
const POSSIBLE: u8 = 1;
/// I blocchi sono vicini e la tabella non li descrive.
const ADJACENT: u8 = 1 << 1;

/// Byte del primo settore con lo stato del volume, e quello con la parte occupata.
pub(crate) const STATE_BYTE: usize = 106;
pub(crate) const USED_BYTE: usize = 112;

fn short(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn long(data: &[u8], offset: usize) -> u32 {
    u32::from(short(data, offset)) | u32::from(short(data, offset + 2)) << 16
}

fn wide(data: &[u8], offset: usize) -> u64 {
    u64::from(long(data, offset)) | u64::from(long(data, offset + 4)) << 32
}

/// Descrizione del filesystem, dal suo primo settore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Description {
    pub(crate) area: Area,
    pub(crate) root: u32,
    /// Parte occupata, in centesimi, se il disco la indica.
    used: Option<u8>,
}

impl Description {
    pub(crate) fn is_present(data: &[u8; SECTOR]) -> bool {
        &data[3..11] == b"EXFAT   " && data[510..] == [0x55, 0xaa]
    }

    pub(crate) fn read(data: &[u8; SECTOR], sectors: u64) -> Result<Self, Error> {
        let (sector, cluster) = (data[108], data[109]);
        // Questa parte è zero, per non sembrare un volume FAT.
        let is_valid = data[11..64].iter().all(|byte| *byte == 0)
            && (9..=12).contains(&sector)
            && cluster <= 25 - sector;
        if !is_valid {
            return Err(Error::Damaged);
        }
        // Le due tabelle servono solo a una variante per dispositivi particolari.
        if data[105] != 1 || data[110] != 1 {
            return Err(Error::Unsupported);
        }
        let scale = |value: u32| u64::from(value) << (sector - 9);
        let [table, table_length, start] = [80, 84, 88].map(|offset| scale(long(data, offset)));
        let clusters = long(data, 92);
        let cluster_sectors = 1 << (cluster + sector - 9);
        let area = Area::new(
            Width::Bits32,
            (table, table_length),
            start,
            cluster_sectors,
            clusters.into(),
        );
        let end = start + u64::from(clusters) * cluster_sectors;
        let is_valid = table != 0 && table + table_length <= start && end <= sectors;
        if !is_valid || area.clusters != clusters {
            return Err(Error::Damaged);
        }
        let root = area.check(long(data, 96))?;
        Ok(Self {
            area,
            root,
            used: Some(data[112]).filter(|used| *used <= 100),
        })
    }

    pub(crate) fn root(&self) -> Place {
        Place::Chain(Chain::linked(self.root))
    }

    /// Blocchi liberi, contati nella mappa di quelli occupati. Se manca o è troppo grande vale la parte indicata
    /// dal disco, meno precisa.
    pub(crate) fn count_free(&self, blocks: &mut Blocks<impl Disk>) -> Result<u64, Error> {
        const MAX_BITMAP: u32 = 4 << 20;
        let clusters = self.area.clusters;
        let length = clusters.div_ceil(8);
        let bitmap = self.bitmap(blocks)?;
        let bitmap = bitmap.filter(|(_, stored)| *stored >= length.into() && length <= MAX_BITMAP);
        let Some((chain, _)) = bitmap else {
            let free = 100 - u64::from(self.used.unwrap_or(100));
            return Ok(u64::from(clusters) * free / 100);
        };
        let mut used = 0;
        let mut part = [0; 4 * SECTOR];
        let mut left = clusters;
        while left > 0 {
            let position = (clusters - left) / 8;
            let count = left.min(8 * part.len() as u32);
            let part = &mut part[..count.div_ceil(8) as usize];
            blocks.read(chain, position.into(), part)?;
            if let (Some(last), rest @ 1..) = (part.last_mut(), count % 8) {
                // I bit dopo l'ultimo blocco non contano.
                *last &= (1 << rest) - 1;
            }
            used += part.iter().map(|byte| byte.count_ones()).sum::<u32>();
            left -= count;
        }
        Ok((clusters - used).into())
    }

    /// Maiuscole usate dal volume, da cui dipende il numero che accompagna ogni nome.
    pub(crate) fn upper_case(&self, blocks: &mut Blocks<impl Disk>) -> Result<Vec<u16>, Error> {
        const COUNT: usize = 1 << 16;
        // Un gruppo di caratteri senza maiuscola si riduce a questo valore, seguito da quanti sono.
        const SAME: u16 = 0xffff;
        for index in 0..MAX_ENTRIES {
            let entry = read_entry(blocks, self.root(), index)?;
            let entry = entry
                .filter(|entry| entry[0] != END)
                .ok_or(Error::Damaged)?;
            if entry[0] != UPPER_CASE {
                continue;
            }
            let length = wide(&entry, 24);
            if length > 2 * COUNT as u64 || !length.is_multiple_of(2) {
                return Err(Error::Damaged);
            }
            let mut data = vec![0; length as usize];
            blocks.read(Chain::linked(long(&entry, 20)), 0, &mut data)?;
            let mut upper = Vec::with_capacity(COUNT);
            let mut units = data.as_chunks().0.iter().copied().map(u16::from_le_bytes);
            while let Some(unit) = units.next()
                && upper.len() < COUNT
            {
                if unit == SAME
                    && let Some(count) = units.next()
                {
                    let end = (upper.len() + usize::from(count)).min(COUNT);
                    upper.extend((upper.len()..end).map(|unit| unit as u16));
                } else {
                    upper.push(unit);
                }
            }
            upper.extend((upper.len()..COUNT).map(|unit| unit as u16));
            return Ok(upper);
        }
        Err(Error::Damaged)
    }

    /// Nome del volume, se è tra i primi elementi della cartella principale.
    pub(crate) fn volume_name(
        &self,
        blocks: &mut Blocks<impl Disk>,
    ) -> Result<Option<String>, Error> {
        for index in 0..NAME_LIMIT {
            match read_entry(blocks, self.root(), index)? {
                None => break,
                Some(entry) if entry[0] == END => break,
                Some(entry) if entry[0] == VOLUME_NAME => {
                    let units = entry[2..24].as_chunks().0.iter();
                    let units = units.copied().map(u16::from_le_bytes);
                    let name = char::decode_utf16(units.take(entry[1].into()));
                    let name = name.map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER));
                    return Ok(Some(name.collect()));
                }
                Some(_) => {}
            }
        }
        Ok(None)
    }

    /// Blocchi e byte della mappa di quelli occupati.
    pub(crate) fn bitmap(
        &self,
        blocks: &mut Blocks<impl Disk>,
    ) -> Result<Option<(Chain, u64)>, Error> {
        for index in 0..MAX_ENTRIES {
            match read_entry(blocks, self.root(), index)? {
                None => break,
                Some(entry) if entry[0] == END => break,
                Some(entry) if entry[0] == BITMAP => {
                    return Ok(Some((Chain::linked(long(&entry, 20)), wide(&entry, 24))));
                }
                Some(_) => {}
            }
        }
        Ok(None)
    }
}

fn read_entry(
    blocks: &mut Blocks<impl Disk>,
    place: Place,
    index: u64,
) -> Result<Option<Entry>, Error> {
    let Some(sector) = blocks.directory_sector(place, index / ENTRIES)? else {
        return Ok(None);
    };
    let data = blocks.sector(sector)?;
    Ok(Some(data.as_chunks().0[(index % ENTRIES) as usize]))
}

/// Descrizioni di un elemento, già controllate.
pub(crate) struct Set {
    entries: [Entry; MAX_SET],
    count: usize,
}

impl Set {
    /// Assente se in questa posizione non comincia un elemento valido.
    fn read(
        blocks: &mut Blocks<impl Disk>,
        place: Place,
        index: u64,
        first: Entry,
    ) -> Result<Option<Self>, Error> {
        let count = usize::from(first[1]) + 1;
        if first[0] != FILE || !(3..=MAX_SET).contains(&count) {
            return Ok(None);
        }
        let mut set = Self {
            entries: [[0; ENTRY]; MAX_SET],
            count,
        };
        set.entries[0] = first;
        for (index, target) in (index + 1..).zip(&mut set.entries[1..count]) {
            let Some(entry) = read_entry(blocks, place, index)? else {
                return Ok(None);
            };
            *target = entry;
        }
        Ok(set.is_valid().then_some(set))
    }

    fn is_valid(&self) -> bool {
        let entries = self.entries();
        let parts = usize::from(entries[1][3]).div_ceil(PART);
        let names = entries.get(2..2 + parts);
        self.sum() == short(&entries[0], 2)
            && entries[1][0] == CONTENT
            && names.is_some_and(|names| {
                !names.is_empty() && names.iter().all(|entry| entry[0] == NAME)
            })
    }

    fn sum(&self) -> u16 {
        let bytes = self.entries().as_flattened().iter().enumerate();
        // La somma non comprende sé stessa.
        let bytes = bytes.filter(|(index, _)| !matches!(index, 2 | 3));
        bytes.fold(0, |sum, (_, byte)| {
            sum.rotate_right(1).wrapping_add((*byte).into())
        })
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries[..self.count]
    }

    /// Descrizioni di un elemento nuovo e vuoto.
    pub(crate) fn new(kind: Kind, now: u64) -> Self {
        let mut set = Self {
            entries: [[0; ENTRY]; MAX_SET],
            count: 2,
        };
        let attributes = match kind {
            Kind::Directory => DIRECTORY,
            _ => ARCHIVE,
        };
        let file = &mut set.entries[0];
        file[0] = FILE;
        file[4..6].copy_from_slice(&attributes.to_le_bytes());
        for (time, zone) in [(8, 22), (12, 23), (16, 24)] {
            set_time(file, time, zone, now);
        }
        set.entries[1][0] = CONTENT;
        set
    }

    /// Cambia il nome, con le maiuscole del volume.
    pub(crate) fn set_name(&mut self, name: &str, upper: &[u16]) {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut hash = 0_u16;
        for unit in &units {
            for byte in upper[usize::from(*unit)].to_le_bytes() {
                hash = hash.rotate_right(1).wrapping_add(byte.into());
            }
        }
        let parts = units.chunks(PART);
        self.count = 2 + parts.len();
        for (entry, part) in self.entries[2..].iter_mut().zip(parts) {
            *entry = [0; ENTRY];
            entry[0] = NAME;
            for (place, unit) in entry[2..].as_chunks_mut().0.iter_mut().zip(part) {
                *place = unit.to_le_bytes();
            }
        }
        self.entries[0][1] = (self.count - 1) as u8;
        self.entries[1][3] = units.len() as u8;
        self.entries[1][4..6].copy_from_slice(&hash.to_le_bytes());
        self.update_sum();
    }

    /// Cambia il contenuto. `length` comprende tutti i blocchi, se è una cartella.
    pub(crate) fn set_content(&mut self, chain: Chain, written: u64, length: u64, now: u64) {
        let [file, content, ..] = &mut self.entries;
        content[1] = match (chain.first, chain.adjacent) {
            (0, _) | (_, None) => POSSIBLE,
            _ => POSSIBLE | ADJACENT,
        };
        content[8..16].copy_from_slice(&written.to_le_bytes());
        content[20..24].copy_from_slice(&chain.first.to_le_bytes());
        content[24..].copy_from_slice(&length.to_le_bytes());
        set_time(file, 12, 23, now);
        if short(file, 4) & DIRECTORY == 0 {
            file[4] |= ARCHIVE as u8;
        }
        self.update_sum();
    }

    /// Prende tutto da un altro elemento, tranne il nome.
    pub(crate) fn replace(&mut self, other: &Self) {
        self.entries[0][4..].copy_from_slice(&other.entries[0][4..]);
        self.entries[1][1] = other.entries[1][1];
        self.entries[1][8..].copy_from_slice(&other.entries[1][8..]);
        self.update_sum();
    }

    fn update_sum(&mut self) {
        let sum = self.sum();
        self.entries[0][2..4].copy_from_slice(&sum.to_le_bytes());
    }

    fn element(&self, node: Node, area: &Area) -> Element {
        let [file, content, ..] = &self.entries;
        let length = wide(content, 24);
        let is_directory = short(file, 4) & DIRECTORY != 0;
        let blocks = length.div_ceil(area.cluster_bytes());
        Element {
            info: Info {
                node,
                kind: if is_directory {
                    Kind::Directory
                } else {
                    Kind::File
                },
                length: if is_directory { 0 } else { length },
                modified: modified(file),
            },
            chain: Chain {
                first: long(content, 20),
                adjacent: (content[1] & ADJACENT != 0)
                    .then(|| u32::try_from(blocks).unwrap_or(u32::MAX)),
            },
            written: wide(content, 8).min(length),
            is_protected: short(file, 4) & PROTECTED != 0,
        }
    }

    /// Se il nome supera il limite di NOVA OS ne resta la prima parte: non ce n'è uno breve da usare al suo posto, e
    /// il file sparirebbe.
    fn name(&self) -> Text {
        let length = self.entries[1][3].into();
        let parts = self.entries[2..self.count].iter();
        let units = parts.flat_map(|entry| (0..PART).map(|index| short(entry, 2 + 2 * index)));
        let mut name = Text::default();
        for character in char::decode_utf16(units.take(length)) {
            if !name.push(character.unwrap_or(char::REPLACEMENT_CHARACTER)) {
                break;
            }
        }
        name
    }
}

fn set_time(file: &mut Entry, offset: usize, zone: usize, now: u64) {
    let (date, time) = encode(now);
    file[offset..offset + 2].copy_from_slice(&time.to_le_bytes());
    file[offset + 2..offset + 4].copy_from_slice(&date.to_le_bytes());
    // Il fuso orario è indicato, ed è UTC.
    file[zone] = 0x80;
}

/// Il posto si può usare per un altro elemento.
pub(crate) fn is_free(first: u8) -> bool {
    first & IN_USE == 0
}

/// Ultima modifica, in secondi dal 1970. Senza fuso orario vale come se fosse UTC.
fn modified(file: &Entry) -> u64 {
    let local = seconds(short(file, 14), short(file, 12));
    let zone = file[23];
    if zone & 0x80 == 0 {
        return local;
    }
    // Quarti d'ora, con segno, in 7 bit.
    let quarters = i64::from((zone << 1).cast_signed() >> 1);
    local.saturating_add_signed(-quarters * 15 * 60)
}

/// Primo elemento a partire da questa posizione. Quelli con una descrizione danneggiata non compaiono.
pub(crate) fn find_from(
    blocks: &mut Blocks<impl Disk>,
    place: Place,
    start: u64,
) -> Result<Option<Found>, Error> {
    for index in start..MAX_ENTRIES {
        let Some(entry) = read_entry(blocks, place, index)? else {
            return Ok(None);
        };
        if entry[0] == END {
            return Ok(None);
        }
        let Some(set) = Set::read(blocks, place, index, entry)? else {
            continue;
        };
        let node = node(blocks, place, index, set.count as u64)?;
        return Ok(Some(Found {
            info: set.element(node, &blocks.area).info,
            name: set.name(),
            short: None,
            start: index,
            next: index + set.count as u64,
        }));
    }
    Ok(None)
}

/// Il numero di un elemento indica il blocco che ne contiene la prima descrizione, la posizione nel blocco e se i
/// blocchi di quella cartella sono vicini: le altre descrizioni possono trovarsi nel blocco che segue.
const INDEX_BITS: u32 = 20;
const ADJACENT_NODE: u64 = 1 << 63;

/// Numero dell'elemento che comincia in questa posizione e ha `count` descrizioni.
pub(crate) fn node(
    blocks: &mut Blocks<impl Disk>,
    place: Place,
    index: u64,
    count: u64,
) -> Result<Node, Error> {
    let Place::Chain(chain) = place else {
        return Err(Error::Invalid);
    };
    let entries = blocks.area.cluster_sectors * ENTRIES;
    let block = u32::try_from(index / entries).map_err(|_| Error::Damaged)?;
    let cluster = blocks.cluster(chain, block)?.ok_or(Error::Damaged)?;
    // Quando una cartella cresce i suoi blocchi possono non essere più vicini, ma i numeri già usati non cambiano.
    let old = blocks.divided.get(&chain.first).copied().unwrap_or(0);
    let is_old = index + count <= u64::from(old) * entries;
    let mode = if chain.adjacent.is_some() || is_old {
        ADJACENT_NODE
    } else {
        0
    };
    Ok(Node(
        mode | u64::from(cluster) << INDEX_BITS | (index % entries),
    ))
}

/// Elemento con questo numero.
pub(crate) fn element(blocks: &mut Blocks<impl Disk>, node: Node) -> Result<Element, Error> {
    let (set, ..) = read_set(blocks, node)?;
    Ok(set.element(node, &blocks.area))
}

/// Descrizioni dell'elemento con questo numero, e dove si trovano.
pub(crate) fn read_set(
    blocks: &mut Blocks<impl Disk>,
    node: Node,
) -> Result<(Set, Place, u64), Error> {
    let first = u32::try_from((node.0 & !ADJACENT_NODE) >> INDEX_BITS);
    let index = node.0 & ((1 << INDEX_BITS) - 1);
    let first = first.ok().and_then(|first| blocks.area.check(first).ok());
    let Some(first) = first.filter(|_| index < blocks.area.cluster_sectors * ENTRIES) else {
        return Err(Error::Invalid);
    };
    let place = Place::Chain(Chain {
        first,
        adjacent: (node.0 & ADJACENT_NODE != 0).then_some(MAX_SET as u32),
    });
    let entry = read_entry(blocks, place, index)?.ok_or(Error::Invalid)?;
    let set = Set::read(blocks, place, index, entry)?.ok_or(Error::Invalid)?;
    Ok((set, place, index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_zones_are_applied() {
        let date = |zone: u8| {
            let mut file = [0; ENTRY];
            // Primo gennaio 2000, mezzogiorno.
            file[14..16].copy_from_slice(&(20_u16 << 9 | 1 << 5 | 1).to_le_bytes());
            file[12..14].copy_from_slice(&(12_u16 << 11).to_le_bytes());
            file[23] = zone;
            modified(&file)
        };
        const NOON: u64 = 946_728_000;
        assert_eq!([date(0), date(0x80)], [NOON; 2]);
        assert_eq!(date(0x80 | 4), NOON - 3600);
        assert_eq!(date(0x80 | (0x80 - 20)), NOON + 5 * 3600);
    }
}
