//! Descrizioni nelle cartelle: ogni elemento ne ha una, preceduta da quelle con il nome lungo.

use nova_vfs::{Info, Kind, MAX_NAME, Node, SECTOR};

/// Byte di una descrizione.
pub(crate) const ENTRY: usize = 32;

const HIDDEN_NAME: u8 = 0x0f;
const VOLUME: u8 = 1 << 3;
const DIRECTORY: u8 = 1 << 4;
const REMOVED: u8 = 0xe5;

#[derive(Clone, Copy)]
pub(crate) struct Entry([u8; ENTRY]);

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
                name.push(match *byte {
                    // Il significato degli altri valori dipende dalla lingua del computer che ha scritto il nome.
                    byte if !byte.is_ascii() || byte < b' ' => b'_',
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
        const LAST: u8 = 0x40;
        const OFFSETS: [usize; PART] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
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
    // Giorni tra il primo marzo dell'anno zero e il primo gennaio 1970.
    const EPOCH: u64 = 719_468;
    ((days - EPOCH) * 24 + hours) * 3600 + minutes * 60 + pairs * 2
}

#[cfg(test)]
mod tests {
    use super::*;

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
