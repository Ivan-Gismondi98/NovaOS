//! Descrizioni nelle cartelle: ogni elemento ne ha una, preceduta da quelle con il nome lungo.

use alloc::string::String;
use alloc::vec::Vec;

use nova_vfs::{Error, Info, Kind, MAX_NAME, Node, SECTOR};

/// Byte di una descrizione.
pub(crate) const ENTRY: usize = 32;
/// Descrizione come si trova sul disco.
pub(crate) type Raw = [u8; ENTRY];

const HIDDEN_NAME: u8 = 0x0f;
const VOLUME: u8 = 1 << 3;
const PROTECTED: u8 = 1;
const DIRECTORY: u8 = 1 << 4;
/// Modificato dall'ultima copia di sicurezza.
const ARCHIVE: u8 = 1 << 5;
pub(crate) const REMOVED: u8 = 0xe5;

#[derive(Clone, Copy)]
pub(crate) struct Entry(pub(crate) Raw);

impl Entry {
    pub(crate) fn read(sector: &[u8; SECTOR], index: usize) -> Self {
        Self(sector.as_chunks().0[index])
    }

    fn short(&self, offset: usize) -> u16 {
        u16::from_le_bytes([self.0[offset], self.0[offset + 1]])
    }

    /// Non segue nessun altro elemento.
    pub(crate) fn is_end(&self) -> bool {
        self.0[0] == 0
    }

    fn attributes(&self) -> u8 {
        self.0[11] & 0x3f
    }

    /// Contiene una parte di un nome lungo.
    pub(crate) fn is_name(&self) -> bool {
        self.0[0] != REMOVED && self.attributes() == HIDDEN_NAME
    }

    /// File o cartella. Sono esclusi il nome del disco, `.` e `..`.
    pub(crate) fn is_used(&self) -> bool {
        self.0[0] != REMOVED && self.attributes() & VOLUME == 0 && self.0[0] != b'.'
    }

    /// Nome del disco, se questa descrizione lo contiene.
    pub(crate) fn volume_name(&self) -> Option<String> {
        if self.0[0] == REMOVED || self.is_name() || self.attributes() & VOLUME == 0 {
            return None;
        }
        let name = self.0[..11].trim_ascii_end().iter();
        Some(name.map(|byte| char::from(known(*byte))).collect())
    }

    /// Il posto si può usare per un altro elemento.
    pub(crate) fn is_free(first: u8) -> bool {
        matches!(first, 0 | REMOVED)
    }

    /// Chi l'ha scritto non vuole che il contenuto cambi.
    pub(crate) fn is_protected(&self) -> bool {
        self.attributes() & PROTECTED != 0
    }

    /// Descrizione di un elemento nuovo, ancora senza nome.
    pub(crate) fn new(kind: Kind, now: u64) -> Self {
        let mut entry = Self([0; ENTRY]);
        entry.0[11] = match kind {
            Kind::Directory => DIRECTORY,
            _ => ARCHIVE,
        };
        let (date, time) = encode(now);
        entry.put(14, time);
        entry.put(16, date);
        entry.put(18, date);
        entry
    }

    /// Descrizione di `.` o `..`, con il primo blocco della cartella che indica.
    pub(crate) fn link(name: &[u8], first: u32, now: u64) -> Self {
        let mut entry = Self::new(Kind::Directory, now);
        entry.0[..11].fill(b' ');
        entry.0[..name.len()].copy_from_slice(name);
        entry.set_content(first, 0, now);
        entry
    }

    fn put(&mut self, offset: usize, value: u16) {
        self.0[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn set_content(&mut self, first: u32, length: u32, now: u64) {
        self.set_first(first);
        self.0[28..].copy_from_slice(&length.to_le_bytes());
        let (date, time) = encode(now);
        self.put(22, time);
        self.put(24, date);
        if self.attributes() & DIRECTORY == 0 {
            self.0[11] |= ARCHIVE;
        }
    }

    pub(crate) fn set_first(&mut self, first: u32) {
        self.put(20, (first >> 16) as u16);
        self.put(26, first as u16);
    }

    /// Prende tutto da un altro elemento, tranne il nome.
    pub(crate) fn replace(&mut self, other: &Self) {
        let case = self.0[12];
        self.0[11..].copy_from_slice(&other.0[11..]);
        self.0[12] = case;
    }

    fn kind(&self) -> Kind {
        if self.attributes() & DIRECTORY != 0 {
            Kind::Directory
        } else {
            Kind::File
        }
    }

    /// Primo blocco. Zero per un file vuoto.
    pub(crate) fn first(&self) -> u32 {
        // I 4 bit più alti non fanno parte del numero. Con FAT12 e FAT16 tutta la metà alta è zero.
        u32::from(self.short(26)) | u32::from(self.short(20) & 0xfff) << 16
    }

    fn length(&self) -> u32 {
        u32::from(self.short(28)) | u32::from(self.short(30)) << 16
    }

    pub(crate) fn info(&self, node: Node) -> Info {
        let kind = self.kind();
        Info {
            node,
            kind,
            length: if kind == Kind::File {
                self.length().into()
            } else {
                0
            },
            modified: seconds(self.short(24), self.short(22)),
        }
    }

    pub(crate) fn short_name(&self) -> ShortName {
        const LOWER_NAME: u8 = 1 << 3;
        const LOWER_EXTENSION: u8 = 1 << 4;
        let mut name = ShortName {
            text: [0; 12],
            length: 0,
        };
        let parts = [(0..8, LOWER_NAME), (8..11, LOWER_EXTENSION)];
        for (index, (range, is_lower)) in parts.into_iter().enumerate() {
            let part = self.0[range].trim_ascii_end();
            if index == 1 && !part.is_empty() {
                name.push(b'.');
            }
            for byte in part {
                name.push(match known(*byte) {
                    byte if self.0[12] & is_lower != 0 => byte.to_ascii_lowercase(),
                    byte => byte,
                });
            }
        }
        name
    }

    /// Numero che lega il nome lungo a quello breve.
    fn checksum(&self) -> u8 {
        let name = self.0[..11].iter();
        name.fold(0_u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte))
    }
}

/// Il significato degli altri valori dipende dalla lingua del computer che ha scritto il nome.
fn known(byte: u8) -> u8 {
    if byte.is_ascii() && byte >= b' ' {
        byte
    } else {
        b'_'
    }
}

/// Nome nella forma `NOME.EST`, solo con caratteri ASCII.
pub(crate) struct ShortName {
    text: [u8; 12],
    length: usize,
}

impl ShortName {
    fn push(&mut self, byte: u8) {
        self.text[self.length] = byte;
        self.length += 1;
    }

    pub(crate) fn text(&self) -> &str {
        str::from_utf8(&self.text[..self.length]).unwrap_or_default()
    }
}

/// Unità UTF-16 di ogni parte di un nome lungo, e parti al massimo.
const PART: usize = 13;
const MAX_PARTS: usize = 20;

/// Segna la parte finale di un nome lungo, che è la prima sul disco.
const LAST: u8 = 0x40;
/// Posti delle unità in una parte.
const OFFSETS: [usize; PART] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// Nome lungo, letto una parte alla volta a partire dall'ultima.
pub(crate) struct LongName {
    units: [u16; PART * MAX_PARTS],
    /// Parti del nome, e quante ne mancano.
    parts: usize,
    missing: usize,
    checksum: u8,
}

impl Default for LongName {
    fn default() -> Self {
        Self {
            units: [0; PART * MAX_PARTS],
            parts: 0,
            missing: 0,
            checksum: 0,
        }
    }
}

impl LongName {
    /// Aggiunge una parte. Vero se con questa comincia un nome nuovo.
    pub(crate) fn add(&mut self, entry: &Entry) -> bool {
        let (order, checksum) = (entry.0[0], entry.0[13]);
        let number = usize::from(order & !LAST);
        let is_new = order & LAST != 0;
        if is_new && number <= MAX_PARTS {
            (self.parts, self.missing, self.checksum) = (number, number, checksum);
        }
        if number == 0 || number != self.missing || checksum != self.checksum {
            // Le parti che seguono non bastano più.
            (self.parts, self.missing) = (0, 0);
            return is_new;
        }
        self.missing -= 1;
        let units = &mut self.units[PART * self.missing..][..PART];
        for (unit, offset) in units.iter_mut().zip(OFFSETS) {
            *unit = entry.short(offset);
        }
        is_new
    }

    /// Conclude il nome. Assente se non è completo o non appartiene a questo elemento, vuoto se non è utilizzabile.
    pub(crate) fn finish(&self, entry: &Entry) -> Option<Text> {
        if self.parts == 0 || self.missing != 0 || self.checksum != entry.checksum() {
            return None;
        }
        let units = &self.units[..PART * self.parts];
        // Uno zero segna la fine, se avanza spazio.
        let units = units.split(|unit| *unit == 0).next().unwrap_or_default();
        let mut text = Text::default();
        for character in char::decode_utf16(units.iter().copied()) {
            // Se è errato o troppo lungo in UTF-8 resta quello breve.
            if !character.is_ok_and(|character| text.push(character)) {
                return Some(Text::default());
            }
        }
        Some(text)
    }
}

/// Nome in UTF-8.
pub(crate) struct Text {
    text: [u8; MAX_NAME],
    length: usize,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            text: [0; MAX_NAME],
            length: 0,
        }
    }
}

impl Text {
    /// Falso se non c'è più spazio.
    pub(crate) fn push(&mut self, character: char) -> bool {
        let end = self.length + character.len_utf8();
        let Some(place) = self.text.get_mut(self.length..end) else {
            return false;
        };
        character.encode_utf8(place);
        self.length = end;
        true
    }

    pub(crate) fn text(&self) -> &str {
        str::from_utf8(&self.text[..self.length]).unwrap_or_default()
    }
}

/// Un nome accettato anche da Windows: gli altri sarebbero difficili da aprire o eliminare.
pub(crate) fn check_name(name: &str) -> Result<(), Error> {
    let is_wrong = |character: char| character < ' ' || "\"*/:<>?\\|\u{7f}".contains(character);
    if name.contains(is_wrong) || name.ends_with([' ', '.']) || name.encode_utf16().count() > 255 {
        return Err(Error::Invalid);
    }
    Ok(())
}

/// Nome breve, come si trova sul disco.
type Short = [u8; 11];

/// Parti del nome breve ricavate da uno lungo. Falso se si perde qualcosa.
fn shorten(name: &str) -> (Short, bool) {
    let mut short = [b' '; 11];
    let mut is_exact = true;
    let (base, extension) = match name.trim_start_matches('.').rsplit_once('.') {
        Some(parts) => parts,
        None => (name, ""),
    };
    for (text, target) in [(base, 0..8), (extension, 8..11)] {
        let mut places = short[target].iter_mut();
        for character in text.chars() {
            if matches!(character, ' ' | '.') {
                is_exact = false;
                continue;
            }
            let is_valid =
                character.is_ascii_alphanumeric() || "!#$%&'()-@^_`{}~".contains(character);
            let byte = if is_valid { character as u8 } else { b'_' };
            is_exact &= is_valid && !byte.is_ascii_lowercase();
            match places.next() {
                Some(place) => *place = byte.to_ascii_uppercase(),
                None => is_exact = false,
            }
        }
    }
    (short, is_exact && short[0] != b' ')
}

/// Nomi brevi tra cui scegliere, dal migliore.
pub(crate) struct ShortNames {
    base: Short,
    is_exact: bool,
    sum: u16,
    /// Un bit per ogni nome già usato nella cartella.
    used: u64,
}

impl ShortNames {
    const COUNT: u32 = 64;

    pub(crate) fn new(name: &str) -> Self {
        let (base, is_exact) = shorten(name);
        let sum = name.encode_utf16();
        let sum = sum.fold(0_u16, |sum, unit| sum.wrapping_mul(37).wrapping_add(unit));
        Self {
            base,
            is_exact,
            sum,
            used: 0,
        }
    }

    fn candidate(&self, number: u32) -> Short {
        let mut name = self.base;
        if self.is_exact && number == 0 {
            return name;
        }
        // Con molti nomi simili i numeri non basterebbero: si aggiunge una parte che dipende dal nome intero.
        const HEXADECIMAL: &[u8; 16] = b"0123456789ABCDEF";
        let value = self.sum.wrapping_add(number as u16);
        let digits = [12, 8, 4, 0].map(|shift| HEXADECIMAL[usize::from(value >> shift & 0xf)]);
        let (keep, middle, last) = if number < 4 {
            (6, &[][..], b'1' + number as u8)
        } else {
            (2, &digits[..], b'1')
        };
        let length = name[..keep]
            .iter()
            .position(|byte| *byte == b' ')
            .unwrap_or(keep);
        name[length..8].fill(b' ');
        let end = length + middle.len();
        name[length..end].copy_from_slice(middle);
        name[end] = b'~';
        name[end + 1] = last;
        name
    }

    /// Esclude un nome già presente.
    pub(crate) fn exclude(&mut self, entry: &Entry) {
        for number in 0..Self::COUNT {
            if entry.0[..11] == self.candidate(number) {
                self.used |= 1 << number;
            }
        }
    }

    /// Descrizioni da scrivere: il nome lungo, se serve, e quella dell'elemento.
    pub(crate) fn finish(&self, name: &str, mut entry: Entry) -> Result<Vec<Raw>, Error> {
        let number = self.used.trailing_ones();
        if number >= Self::COUNT {
            return Err(Error::Full);
        }
        entry.0[..11].copy_from_slice(&self.candidate(number));
        entry.0[12] = 0;
        let mut entries = Vec::new();
        if !(self.is_exact && number == 0) {
            let units: Vec<u16> = name.encode_utf16().collect();
            let parts = units.len().div_ceil(PART);
            for number in (0..parts).rev() {
                let mut part = Entry([0; ENTRY]);
                let is_last = number + 1 == parts;
                part.0[0] = (number + 1) as u8 | if is_last { LAST } else { 0 };
                part.0[11] = HIDDEN_NAME;
                part.0[13] = entry.checksum();
                // Dopo il nome viene uno zero, poi si riempie.
                let units = units[PART * number..].iter().copied().chain([0]);
                let units = units.chain(core::iter::repeat(0xffff));
                for (offset, unit) in OFFSETS.into_iter().zip(units) {
                    part.put(offset, unit);
                }
                entries.push(part.0);
            }
        }
        entries.push(entry.0);
        Ok(entries)
    }
}

/// Secondi dal 1970, da data e ora nel formato di FAT. Il fuso orario non è indicato: vale come se fosse UTC.
pub(crate) fn seconds(date: u16, time: u16) -> u64 {
    let [year, month, day] = [date >> 9, date >> 5 & 0xf, date & 0x1f].map(u64::from);
    let [hours, minutes, pairs] = [time >> 11, time >> 5 & 0x3f, time & 0x1f].map(u64::from);
    if !(1..=12).contains(&month) || day == 0 {
        return 0;
    }
    // Con marzo come primo mese il giorno in più cade alla fine dell'anno.
    let year = 1980 + year - u64::from(month <= 2);
    let month = (month + 9) % 12;
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    ((days - EPOCH) * 24 + hours) * 3600 + minutes * 60 + pairs * 2
}

/// Giorni tra il primo marzo dell'anno zero e il primo gennaio 1970.
const EPOCH: u64 = 719_468;

/// Data e ora nel formato di FAT, che va dal 1980 al 2107.
pub(crate) fn encode(seconds: u64) -> (u16, u16) {
    const FIRST: u64 = 315_532_800;
    const LAST: u64 = 4_354_819_198;
    let seconds = seconds.clamp(FIRST, LAST);
    let days = seconds / 86_400 + EPOCH;
    let time = seconds % 86_400;
    // Gli anni bisestili si ripetono ogni 400 anni, un'epoca. Anche qui l'anno comincia da marzo.
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let year = days / 146_097 * 400 + year + u64::from(month >= 10);
    let month = (month + 2) % 12 + 1;
    let date = (year - 1980) << 9 | month << 5 | day;
    let [hours, minutes, pairs] = [time / 3600, time / 60 % 60, time % 60 / 2];
    let time = hours << 11 | minutes << 5 | pairs;
    (date as u16, time as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_return_to_seconds() {
        let step = 86_400 * 13 + 7201;
        for time in (315_532_800..4_354_819_198).step_by(step) {
            let (date, hour) = encode(time);
            assert_eq!(seconds(date, hour), time / 2 * 2);
        }
        assert_eq!(encode(0), encode(315_532_800));
        assert_eq!(encode(u64::MAX), encode(4_354_819_198));
    }

    #[test]
    fn short_names_are_like_those_of_other_systems() {
        let first = |name: &str, used: u32| {
            let mut names = ShortNames::new(name);
            for number in 0..used {
                let mut entry = Entry::new(Kind::File, 0);
                entry.0[..11].copy_from_slice(&names.candidate(number));
                names.exclude(&entry);
            }
            let entries = names.finish(name, Entry::new(Kind::File, 0)).unwrap();
            let short = Entry(*entries.last().unwrap()).short_name();
            (alloc::string::String::from(short.text()), entries.len())
        };
        let expect = |name, used, short: &str, count| {
            assert_eq!(first(name, used), (short.into(), count), "{name}");
        };
        expect("README.TXT", 0, "README.TXT", 1);
        expect("README.TXT", 1, "README~2.TXT", 2);
        expect("readme.txt", 0, "README~1.TXT", 2);
        expect("Relazione finale.docx", 0, "RELAZI~1.DOC", 3);
        expect("Relazione finale.docx", 3, "RELAZI~4.DOC", 3);
        expect("a.b.c", 0, "AB~1.C", 2);
        expect(".nascosto", 0, "NASCOS~1", 2);
        expect("perché", 0, "PERCH_~1", 2);
        assert!(first("Relazione finale.docx", 4).0.starts_with("RE"));
        assert_eq!(first(&"n".repeat(255), 0).1, 21);
    }

    #[test]
    fn names_refused_by_windows_are_refused() {
        for name in ["a:b", "a?", "fine.", "fine ", "a\nb", "\\"] {
            assert_eq!(check_name(name), Err(Error::Invalid), "{name}");
        }
        for name in ["Relazione (1).txt", ".nascosto", "日本 🎵", "a+b=c,[d]"] {
            assert_eq!(check_name(name), Ok(()));
        }
    }

    #[test]
    fn dates_are_converted() {
        let date = |year: u16, month: u16, day: u16| (year - 1980) << 9 | month << 5 | day;
        let time =
            |hours: u16, minutes: u16, seconds: u16| hours << 11 | minutes << 5 | (seconds / 2);
        assert_eq!(seconds(date(1980, 1, 1), 0), 315_532_800);
        assert_eq!(seconds(date(2000, 2, 29), time(12, 34, 56)), 951_827_696);
        assert_eq!(seconds(date(2026, 12, 27), time(23, 59, 58)), 1_798_415_998);
        assert_eq!(seconds(date(2100, 3, 1), 0), 4_107_542_400);
        assert_eq!((seconds(0, 0), seconds(date(2026, 13, 1), 0)), (0, 0));
        // Valori impossibili non sono un errore.
        let _ = seconds(u16::MAX, u16::MAX);
    }
}
