//! Voci dell'archivio e loro forma prima della cifratura: numero delle voci, poi ogni testo con la propria lunghezza,
//! e zeri fino a un multiplo di [`STEP`].

use std::fmt;

use zeroize::Zeroizing;

/// Voci di un archivio.
pub const MAX_ENTRIES: usize = 5000;
/// Byte di un testo di una voce.
pub const MAX_TEXT: usize = 4096;
/// Le dimensioni del file crescono a passi, per non dire quanto è lunga una password.
const STEP: usize = 4096;
/// Byte di una voce, senza i testi: cinque lunghezze e la data.
const FIXED: usize = 5 * 4 + 8;

/// Testo riservato: la memoria che occupa si azzera, e non compare nei messaggi di errore.
pub type Text = Zeroizing<String>;

/// Una password con ciò che serve per usarla.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub title: Text,
    /// Indirizzo del sito, o vuoto.
    pub site: Text,
    pub user: Text,
    pub password: Text,
    pub notes: Text,
    /// Secondi dal 1970 dell'ultima modifica.
    pub changed: u64,
}

impl fmt::Debug for Entry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Entry")
    }
}

impl Entry {
    fn texts(&self) -> [&Text; 5] {
        [
            &self.title,
            &self.site,
            &self.user,
            &self.password,
            &self.notes,
        ]
    }

    fn length(&self) -> usize {
        FIXED + self.texts().iter().map(|text| text.len()).sum::<usize>()
    }
}

/// `None` se supera i limiti.
pub(crate) fn encode(entries: &[Entry]) -> Option<Zeroizing<Vec<u8>>> {
    let is_long = |entry: &Entry| entry.texts().iter().any(|text| text.len() > MAX_TEXT);
    if entries.len() > MAX_ENTRIES || entries.iter().any(is_long) {
        return None;
    }
    let length = 4 + entries.iter().map(Entry::length).sum::<usize>();
    let length = length.next_multiple_of(STEP);
    // Già lungo quanto serve: crescendo lascerebbe in memoria copie non azzerate.
    let mut data = Zeroizing::new(Vec::with_capacity(length));
    data.extend((entries.len() as u32).to_le_bytes());
    for entry in entries {
        for text in entry.texts() {
            data.extend((text.len() as u32).to_le_bytes());
            data.extend(text.as_bytes());
        }
        data.extend(entry.changed.to_le_bytes());
    }
    data.resize(length, 0);
    Some(data)
}

/// `None` se non è ciò che scrive [`encode`].
pub(crate) fn decode(mut data: &[u8]) -> Option<Vec<Entry>> {
    if !data.len().is_multiple_of(STEP) {
        return None;
    }
    let count = read_number(&mut data)?;
    if count > MAX_ENTRIES {
        return None;
    }
    let entries: Option<Vec<_>> = (0..count).map(|_| read_entry(&mut data)).collect();
    let is_complete = data.len() < STEP && data.iter().all(|byte| *byte == 0);
    entries.filter(|_| is_complete)
}

fn read_entry(data: &mut &[u8]) -> Option<Entry> {
    Some(Entry {
        title: read_text(data)?,
        site: read_text(data)?,
        user: read_text(data)?,
        password: read_text(data)?,
        notes: read_text(data)?,
        changed: u64::from_le_bytes(read_bytes(data)?),
    })
}

fn read_text(data: &mut &[u8]) -> Option<Text> {
    let length = read_number(data).filter(|length| *length <= MAX_TEXT)?;
    let text = data.split_off(..length)?;
    str::from_utf8(text)
        .ok()
        .map(|text| Zeroizing::new(text.into()))
}

fn read_number(data: &mut &[u8]) -> Option<usize> {
    let number = u32::from_le_bytes(read_bytes(data)?);
    usize::try_from(number).ok()
}

fn read_bytes<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
    let (bytes, rest) = data.split_first_chunk()?;
    *data = rest;
    Some(*bytes)
}
