//! Richieste di controllo. Gli indirizzi delle unità contengono anche l'interfaccia di controllo del dispositivo.

use nova_sound::RATE;
use nova_usb::{Endpoint, Recipient, Request};

/// Scrive il valore attuale (`SET_CUR`).
const SET: u8 = 0x01;
/// Legge il valore più alto (`GET_MAX`).
const READ_HIGHEST: u8 = 0x83;

/// Controlli di un regolatore e di un canale di dati.
const MUTE: u16 = 1 << 8;
const VOLUME: u16 = 2 << 8;
const SAMPLING_RATE: u16 = 1 << 8;

fn unit(unit: u8, interface: u8) -> u16 {
    u16::from_le_bytes([interface, unit])
}

/// Accende o spegne il suono di un canale; il canale 0 vale per tutti. Restituisce anche i dati da inviare.
#[must_use]
pub fn set_mute(interface: u8, feature: u8, channel: u8, is_muted: bool) -> (Request, [u8; 1]) {
    let value = MUTE | u16::from(channel);
    let index = unit(feature, interface);
    (
        Request::class(Recipient::Interface, SET, value, index, 1),
        [is_muted.into()],
    )
}

/// Legge il volume più alto di un canale: due byte, come per [`set_volume`].
#[must_use]
pub fn read_highest_volume(interface: u8, feature: u8, channel: u8) -> Request {
    let value = VOLUME | u16::from(channel);
    let index = unit(feature, interface);
    Request::class(Recipient::Interface, READ_HIGHEST, value, index, 2)
}

/// Sceglie il volume di un canale, in 256esimi di decibel. Zero non altera il suono.
#[must_use]
pub fn set_volume(interface: u8, feature: u8, channel: u8, volume: i16) -> (Request, [u8; 2]) {
    let value = VOLUME | u16::from(channel);
    let index = unit(feature, interface);
    (
        Request::class(Recipient::Interface, SET, value, index, 2),
        volume.to_le_bytes(),
    )
}

/// Collega un selettore a uno dei suoi ingressi, numerati da 1.
#[must_use]
pub fn select(interface: u8, selector: u8, input: u8) -> (Request, [u8; 1]) {
    let index = unit(selector, interface);
    (
        Request::class(Recipient::Interface, SET, 0, index, 1),
        [input],
    )
}

/// Chiede [`RATE`] campioni al secondo.
#[must_use]
pub fn set_rate(endpoint: &Endpoint) -> (Request, [u8; 3]) {
    let [a, b, c, _] = RATE.to_le_bytes();
    let index = endpoint.address().into();
    (
        Request::class(Recipient::Endpoint, SET, SAMPLING_RATE, index, 3),
        [a, b, c],
    )
}
