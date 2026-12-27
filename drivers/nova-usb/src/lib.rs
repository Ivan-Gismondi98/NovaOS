//! Descrizioni e richieste comuni a tutti i dispositivi USB, qualunque sia il controller.
//!
//! Le descrizioni arrivano da dispositivi sconosciuti e possono contenere qualunque valore.

#![no_std]
#![forbid(unsafe_code)]

mod configuration;
mod hub;
mod request;

pub use configuration::{Configuration, Endpoint, Interface, Interfaces, Transfer};
pub use hub::{Changes, Hub, PortStatus};
pub use request::{Recipient, Request};

/// Tipi di descrizione.
pub mod descriptor {
    pub const DEVICE: u8 = 1;
    pub const CONFIGURATION: u8 = 2;
    /// Testo, oppure elenco delle lingue disponibili.
    pub const STRING: u8 = 3;
    pub const INTERFACE: u8 = 4;
    pub const ENDPOINT: u8 = 5;
    pub(crate) const HID: u8 = 0x21;
    /// Descrizione dei rapporti di una tastiera o di un mouse.
    pub const REPORT: u8 = 0x22;
    /// Descrizione di una parte di un dispositivo audio, e di un suo canale di dati.
    pub const AUDIO: u8 = 0x24;
    pub const AUDIO_ENDPOINT: u8 = 0x25;
    pub(crate) const HUB: u8 = 0x29;
    /// Concentratore dalla versione 3.
    pub(crate) const HUB_3: u8 = 0x2a;
    pub(crate) const COMPANION: u8 = 0x30;
}

/// Classe di tastiere, mouse e simili.
pub const HID_CLASS: u8 = 3;
/// Classe dei concentratori, che aggiungono altre porte.
pub const HUB_CLASS: u8 = 9;

/// Identità di un dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub class: u8,
    pub vendor: u16,
    pub product: u16,
    /// Numero del testo con il nome. Zero se non c'è.
    pub name: u8,
}

impl Device {
    /// Byte della descrizione.
    pub const LENGTH: usize = 18;
    /// Byte sufficienti per [`control_size`].
    pub const START: usize = 8;

    #[must_use]
    pub fn read(data: &[u8]) -> Option<Self> {
        let data: &[u8; Self::LENGTH] = data.first_chunk()?;
        if data[..2] != [Self::LENGTH as u8, descriptor::DEVICE] {
            return None;
        }
        Some(Self {
            class: data[4],
            vendor: u16::from_le_bytes([data[8], data[9]]),
            product: u16::from_le_bytes([data[10], data[11]]),
            name: data[15],
        })
    }
}

/// Prima lingua dell'elenco letto con [`Request::read_languages`].
#[must_use]
pub fn first_language(data: &[u8]) -> Option<u16> {
    let (language, _) = text(data)?.split_first_chunk()?;
    Some(u16::from_le_bytes(*language))
}

/// Caratteri letti con [`Request::read_text`]. Quelli errati sono sostituiti.
pub fn read_text(data: &[u8]) -> impl Iterator<Item = char> {
    let (units, _) = text(data).unwrap_or_default().as_chunks();
    let units = units.iter().map(|unit| u16::from_le_bytes(*unit));
    let characters = char::decode_utf16(units);
    characters.map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
}

/// Contenuto di una descrizione di tipo [`descriptor::STRING`].
fn text(data: &[u8]) -> Option<&[u8]> {
    let length = usize::from(*data.first()?);
    let [_, kind, text @ ..] = data.get(..length)? else {
        return None;
    };
    (*kind == descriptor::STRING).then_some(text)
}

/// Byte che il dispositivo accetta in un pacchetto di controllo, dall'inizio della sua descrizione.
#[must_use]
pub fn control_size(data: &[u8]) -> Option<u16> {
    let data: &[u8; Device::START] = data.first_chunk()?;
    if data[1] != descriptor::DEVICE {
        return None;
    }
    match data[7] {
        size @ (8 | 16 | 32 | 64) => Some(size.into()),
        // Dalla versione 3 è un esponente, con un solo valore ammesso.
        9 if data[3] >= 3 => Some(512),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
