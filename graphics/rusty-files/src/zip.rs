//! Formato ZIP: elenco di ciò che un archivio contiene, e le intestazioni per crearne uno.
//!
//! Un archivio può venire da chiunque: nomi, posizioni e lunghezze si controllano prima di usarli. Un elemento non può
//! uscire dalla cartella in cui si estrae, né occupare più di quanto ha dichiarato.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Elementi di un archivio, al massimo.
const MAX_MEMBERS: u64 = 100_000;
/// Byte dell'elenco, al massimo.
const MAX_INDEX: u64 = 32 << 20;
/// Cartelle una dentro l'altra, al massimo.
pub(crate) const MAX_DEPTH: usize = 64;
const MAX_NAME: usize = 255;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const LARGE_END: u32 = 0x0606_4b50;
const LARGE_LOCATOR: u32 = 0x0706_4b50;
const END_LENGTH: u64 = 22;
const LOCATOR_LENGTH: u64 = 20;
const LOCAL_LENGTH: u64 = 30;
/// Campo aggiuntivo con lunghezze e posizioni di 64 bit.
const LARGE: u16 = 1;
/// Il nome è in UTF-8.
const UTF8: u16 = 1 << 11;
const PROTECTED: u16 = 1;
/// Tipo di file di Unix, nei 16 bit alti degli attributi.
const FILE_TYPE: u32 = 0o170_000;
const LINK: u32 = 0o120_000;

/// I caratteri da 128 a 255 nei nomi degli archivi più vecchi.
const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
                    αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// Perché un archivio non si può usare.
#[derive(Debug)]
pub enum Fault {
    File(io::Error),
    Damaged,
    /// Serve una password.
    Protected,
    /// Compresso in un modo che non si sa leggere.
    Method,
    /// Un nome uscirebbe dalla cartella in cui si estrae, o non è un nome.
    Name,
    /// Contiene un collegamento.
    Link,
    /// Troppi elementi.
    Limit,
}

impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        // Il file finisce prima di ciò che dichiara.
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Damaged
        } else {
            Self::File(error)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Stored,
    Deflated,
}

/// Elemento di un archivio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    /// Relativo, e fatto di soli nomi.
    pub(crate) path: PathBuf,
    pub(crate) is_folder: bool,
    pub(crate) method: Method,
    pub(crate) crc: u32,
    pub(crate) compressed: u64,
    pub(crate) size: u64,
    /// Posizione della sua intestazione.
    header: u64,
}

/// Lettura di numeri in ordine. `None` se i byte finiscono prima.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }
}

fn read_at(file: &mut File, position: u64, length: u64) -> Result<Vec<u8>, Fault> {
    file.seek(SeekFrom::Start(position))?;
    let mut data = vec![0; usize::try_from(length).map_err(|_| Fault::Limit)?];
    file.read_exact(&mut data)?;
    Ok(data)
}

fn decode_name(bytes: &[u8]) -> String {
    // Molti programmi scrivono UTF-8 senza dichiararlo.
    if let Ok(name) = str::from_utf8(bytes) {
        return name.into();
    }
    let letter = |byte: &u8| match byte.checked_sub(128) {
        None => char::from(*byte),
        Some(index) => HIGH.chars().nth(index.into()).unwrap_or('\u{fffd}'),
    };
    bytes.iter().map(letter).collect()
}

/// Il percorso di un elemento, solo se resta dentro alla cartella in cui si estrae.
fn safe_path(name: &str) -> Option<PathBuf> {
    // Alcuni programmi per Windows separano le cartelle così.
    let name = name.replace('\\', "/");
    let name = name.strip_suffix('/').unwrap_or(&name);
    let mut path = PathBuf::new();
    let mut depth = 0;
    for part in name.split('/').filter(|part| *part != ".") {
        let is_valid = !part.is_empty() && part != ".." && part.len() <= MAX_NAME;
        if !is_valid || part.contains(char::is_control) || depth == MAX_DEPTH {
            return None;
        }
        path.push(part);
        depth += 1;
    }
    (depth > 0).then_some(path)
}

/// Posizione, lunghezza ed elementi dell'elenco.
struct Index {
    position: u64,
    length: u64,
    count: u64,
}

fn find_index(file: &mut File, length: u64) -> Result<Index, Fault> {
    // Alla fine del file, prima di un commento di 65535 byte al massimo.
    let start = length.saturating_sub(END_LENGTH + u64::from(u16::MAX));
    let tail = read_at(file, start, length - start)?;
    let signature = END.to_le_bytes();
    let mut places = (0..tail.len().saturating_sub(END_LENGTH as usize - 1)).rev();
    let place = places.find(|place| {
        let Some(end) = tail.get(*place..) else {
            return false;
        };
        let comment = [end[20], end[21]].map(usize::from);
        end.starts_with(&signature)
            && END_LENGTH as usize + comment[0] + (comment[1] << 8) == end.len()
    });
    let place = place.ok_or(Fault::Damaged)?;
    let end_position = start + place as u64;
    let mut end = Bytes(&tail[place + 8..]);
    let fields = (|| Some((end.u16()?, end.u16()?, end.u32()?, end.u32()?)))();
    let (_, count, size, offset) = fields.ok_or(Fault::Damaged)?;
    if count != u16::MAX && size != u32::MAX && offset != u32::MAX {
        // Prima dell'archivio può esserci altro, come il programma che lo estrae.
        let position = end_position.checked_sub(size.into());
        return Ok(Index {
            position: position.ok_or(Fault::Damaged)?,
            length: size.into(),
            count: count.into(),
        });
    }
    let locator = end_position.checked_sub(LOCATOR_LENGTH);
    let locator = read_at(file, locator.ok_or(Fault::Damaged)?, LOCATOR_LENGTH)?;
    let mut locator = Bytes(&locator);
    let fields = (|| Some((locator.u32()?, locator.u32()?, locator.u64()?)))();
    let Some((LARGE_LOCATOR, _, large_end)) = fields else {
        return Err(Fault::Damaged);
    };
    let large = read_at(file, large_end, 56)?;
    let mut large = Bytes(&large);
    if large.u32() != Some(LARGE_END) {
        return Err(Fault::Damaged);
    }
    large.take(28);
    let fields = (|| Some((large.u64()?, large.u64()?, large.u64()?)))();
    let (count, length, position) = fields.ok_or(Fault::Damaged)?;
    Ok(Index {
        position,
        length,
        count,
    })
}

/// Legge un elemento dell'elenco. `Ok(None)` se manca qualcosa.
fn read_member(bytes: &mut Bytes<'_>) -> Result<Option<Member>, Fault> {
    let Some(CENTRAL) = bytes.u32() else {
        return Ok(None);
    };
    let fields = (|| {
        bytes.take(4)?;
        let (flags, method) = (bytes.u16()?, bytes.u16()?);
        bytes.take(4)?;
        let (crc, compressed, size) = (bytes.u32()?, bytes.u32()?, bytes.u32()?);
        let [name, extra, comment] = [bytes.u16()?, bytes.u16()?, bytes.u16()?].map(usize::from);
        bytes.take(4)?;
        let (attributes, header) = (bytes.u32()?, bytes.u32()?);
        let (name, extra) = (bytes.take(name)?, bytes.take(extra)?);
        bytes.take(comment)?;
        Some((
            flags,
            method,
            crc,
            [size, compressed, header],
            attributes,
            name,
            extra,
        ))
    })();
    let Some((flags, method, crc, numbers, attributes, name, extra)) = fields else {
        return Ok(None);
    };
    if flags & PROTECTED != 0 {
        return Err(Fault::Protected);
    }
    if (attributes >> 16) & FILE_TYPE == LINK {
        return Err(Fault::Link);
    }
    let method = match method {
        0 => Method::Stored,
        8 => Method::Deflated,
        _ => return Err(Fault::Method),
    };
    // I numeri che non entrano in 32 bit sono nel campo aggiuntivo, in quest'ordine.
    let mut large = large_field(extra);
    let mut wide = [0; 3];
    for (target, number) in wide.iter_mut().zip(numbers) {
        *target = if number == u32::MAX {
            let number = large.as_mut().and_then(Bytes::u64);
            number.ok_or(Fault::Damaged)?
        } else {
            number.into()
        };
    }
    let [size, compressed, header] = wide;
    let name = decode_name(name);
    let is_folder = name.ends_with(['/', '\\']);
    if is_folder && size > 0 || method == Method::Stored && compressed != size {
        return Err(Fault::Damaged);
    }
    Ok(Some(Member {
        path: safe_path(&name).ok_or(Fault::Name)?,
        is_folder,
        method,
        crc,
        compressed,
        size,
        header,
    }))
}

fn large_field(extra: &[u8]) -> Option<Bytes<'_>> {
    let mut extra = Bytes(extra);
    loop {
        let (kind, length) = (extra.u16()?, extra.u16()?);
        let data = extra.take(length.into())?;
        if kind == LARGE {
            return Some(Bytes(data));
        }
    }
}

/// Elementi di un archivio, nell'ordine in cui vi sono elencati.
pub(crate) fn read_index(file: &mut File) -> Result<Vec<Member>, Fault> {
    let length = file.seek(SeekFrom::End(0))?;
    let index = find_index(file, length)?;
    if index.count > MAX_MEMBERS || index.length > MAX_INDEX {
        return Err(Fault::Limit);
    }
    let end = index.position.checked_add(index.length);
    if end.is_none_or(|end| end > length) {
        return Err(Fault::Damaged);
    }
    let data = read_at(file, index.position, index.length)?;
    let mut data = Bytes(&data);
    let mut members = Vec::new();
    while (members.len() as u64) < index.count {
        members.push(read_member(&mut data)?.ok_or(Fault::Damaged)?);
    }
    // Elementi sovrapposti permettono a pochi byte di diventarne moltissimi.
    let mut left = index.position;
    for member in &members {
        let used = member.compressed.checked_add(LOCAL_LENGTH);
        let rest = used.and_then(|used| left.checked_sub(used));
        left = rest.ok_or(Fault::Damaged)?;
    }
    Ok(members)
}

/// Porta il file all'inizio dei dati di un elemento.
pub(crate) fn seek_data(file: &mut File, member: &Member) -> Result<(), Fault> {
    let header = read_at(file, member.header, LOCAL_LENGTH)?;
    let mut header = Bytes(&header);
    if header.u32() != Some(LOCAL) {
        return Err(Fault::Damaged);
    }
    header.take(22);
    let lengths = (|| Some((header.u16()?, header.u16()?)))();
    let (name, extra) = lengths.ok_or(Fault::Damaged)?;
    file.seek_relative(i64::from(name) + i64::from(extra))?;
    Ok(())
}

/// Elemento da scrivere. Le lunghezze di un file si conoscono solo dopo averlo compresso.
#[derive(Clone, Debug)]
pub(crate) struct Written {
    /// Con «/» tra una cartella e l'altra, e alla fine di una cartella.
    pub(crate) name: String,
    /// Data e ora nella forma di questo formato.
    pub(crate) time: (u16, u16),
    pub(crate) crc: u32,
    pub(crate) compressed: u64,
    pub(crate) size: u64,
    pub(crate) header: u64,
    /// Le lunghezze possono richiedere 64 bit.
    pub(crate) is_large: bool,
}

/// Data e ora del luogo in cui si crea l'archivio, dal 1980 al 2107 e a passi di 2 secondi.
pub(crate) fn time(time: SystemTime, utc_quarters: i8) -> (u16, u16) {
    const FIRST: (u16, u16) = (0, 1 << 5 | 1);
    let Ok(time) = time.duration_since(UNIX_EPOCH) else {
        return FIRST;
    };
    let seconds = crate::text::local(time.as_secs(), utc_quarters);
    let (year, month, day) = nova_ui::calendar(seconds);
    let Ok(year) = u16::try_from(year.saturating_sub(1980)) else {
        return FIRST;
    };
    if nova_ui::calendar(seconds).0 < 1980 || year > 127 {
        return FIRST;
    }
    let rest = (seconds % 86400) as u32;
    let clock = ((rest / 3600) << 11) | ((rest / 60 % 60) << 5) | (rest % 60 / 2);
    (clock as u16, (year << 9) | (month << 5) | day)
}

/// Il numero nei 32 bit, oppure il segno che è nel campo aggiuntivo.
fn narrow(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl Written {
    fn is_folder(&self) -> bool {
        self.name.ends_with('/')
    }

    /// Dalla versione richiesta alla lunghezza del nome: uguale nelle due intestazioni.
    fn common(&self, needs_large: bool, sizes: [u32; 2]) -> Vec<u8> {
        let version = if needs_large { 45_u16 } else { 20 };
        let method = if self.is_folder() { 0_u16 } else { 8 };
        let (clock, day) = self.time;
        let mut data = Vec::new();
        for number in [version, UTF8, method, clock, day] {
            data.extend(number.to_le_bytes());
        }
        let [compressed, size] = sizes;
        for number in [self.crc, compressed, size] {
            data.extend(number.to_le_bytes());
        }
        // I nomi troppo lunghi si rifiutano prima.
        data.extend((self.name.len() as u16).to_le_bytes());
        data
    }

    /// Intestazione davanti ai dati. La sua lunghezza non cambia quando si conoscono quelle del file.
    pub(crate) fn local(&self) -> Vec<u8> {
        let sizes = if self.is_large {
            [u32::MAX; 2]
        } else {
            [self.compressed, self.size].map(narrow)
        };
        let mut data = LOCAL.to_le_bytes().to_vec();
        data.extend(self.common(self.is_large, sizes));
        data.extend(if self.is_large { 20_u16 } else { 0 }.to_le_bytes());
        data.extend(self.name.as_bytes());
        if self.is_large {
            data.extend(LARGE.to_le_bytes());
            data.extend(16_u16.to_le_bytes());
            data.extend(self.size.to_le_bytes());
            data.extend(self.compressed.to_le_bytes());
        }
        data
    }

    /// Voce dell'elenco.
    fn central(&self) -> Vec<u8> {
        let numbers = [self.size, self.compressed, self.header];
        let large: Vec<_> = numbers
            .into_iter()
            .filter(|number| narrow(*number) == u32::MAX)
            .collect();
        let needs_large = self.is_large || !large.is_empty();
        let mut data = CENTRAL.to_le_bytes().to_vec();
        // Creato su Unix: gli attributi hanno la forma di quei sistemi.
        data.extend((3_u16 << 8 | 45).to_le_bytes());
        data.extend(self.common(needs_large, [self.compressed, self.size].map(narrow)));
        let extra = if large.is_empty() {
            0
        } else {
            4 + 8 * large.len() as u16
        };
        data.extend(extra.to_le_bytes());
        // Commento, disco e attributi interni.
        data.extend([0; 6]);
        let attributes: u32 = if self.is_folder() {
            0o040_755 << 16 | 0x10
        } else {
            0o100_644 << 16
        };
        data.extend(attributes.to_le_bytes());
        data.extend(narrow(self.header).to_le_bytes());
        data.extend(self.name.as_bytes());
        if !large.is_empty() {
            data.extend(LARGE.to_le_bytes());
            data.extend((extra - 4).to_le_bytes());
            data.extend(large.into_iter().flat_map(u64::to_le_bytes));
        }
        data
    }
}

/// Elenco e fine di un archivio, da scrivere alla posizione indicata.
pub(crate) fn finish(members: &[Written], position: u64) -> Vec<u8> {
    let mut data: Vec<u8> = members.iter().flat_map(Written::central).collect();
    let length = data.len() as u64;
    let count = members.len() as u64;
    let short = u16::try_from(count).unwrap_or(u16::MAX);
    if short == u16::MAX || [length, position].map(narrow).contains(&u32::MAX) {
        let end = position + length;
        data.extend(LARGE_END.to_le_bytes());
        data.extend(44_u64.to_le_bytes());
        data.extend([45_u16; 2].into_iter().flat_map(u16::to_le_bytes));
        data.extend([0; 8]);
        for number in [count, count, length, position] {
            data.extend(number.to_le_bytes());
        }
        data.extend(LARGE_LOCATOR.to_le_bytes());
        data.extend([0; 4]);
        data.extend(end.to_le_bytes());
        data.extend(1_u32.to_le_bytes());
    }
    data.extend(END.to_le_bytes());
    data.extend([0; 4]);
    data.extend([short; 2].into_iter().flat_map(u16::to_le_bytes));
    data.extend(narrow(length).to_le_bytes());
    data.extend(narrow(position).to_le_bytes());
    data.extend([0; 2]);
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        for (name, expected) in [
            ("foto/mare.jpg", Some("foto/mare.jpg")),
            ("foto\\mare.jpg", Some("foto/mare.jpg")),
            ("./foto/./mare.jpg", Some("foto/mare.jpg")),
            ("foto/", Some("foto")),
            ("..foto", Some("..foto")),
            ("../mare.jpg", None),
            ("foto/../../mare.jpg", None),
            ("/mare.jpg", None),
            ("\\mare.jpg", None),
            ("foto//mare.jpg", None),
            ("mare\0.jpg", None),
            ("", None),
            ("/", None),
            ("./", None),
        ] {
            assert_eq!(safe_path(name), expected.map(PathBuf::from), "{name:?}");
        }
        assert!(safe_path(&"a/".repeat(MAX_DEPTH)).is_some());
        assert!(safe_path(&"a/".repeat(MAX_DEPTH + 1)).is_none());
        assert!(safe_path(&"a".repeat(MAX_NAME + 1)).is_none());
    }

    #[test]
    fn old_names_are_readable() {
        assert_eq!(HIGH.chars().count(), 128);
        assert_eq!(decode_name(b"citt\x85.txt"), "città.txt");
        assert_eq!(decode_name("città.txt".as_bytes()), "città.txt");
    }

    #[test]
    fn times_fit_the_format() {
        let at = |seconds| time(UNIX_EPOCH + std::time::Duration::from_secs(seconds), 0);
        assert_eq!(at(0), (0, 0x21));
        // 27 dicembre 2026, 05:31:40.
        assert_eq!(
            at(1_798_349_500),
            (5 << 11 | 31 << 5 | 20, 46 << 9 | 12 << 5 | 27)
        );
        assert_eq!(at(u64::from(u32::MAX) * 4), (0, 0x21));
    }
}
