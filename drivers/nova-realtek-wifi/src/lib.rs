//! Scheda Wi-Fi Realtek RTL8821CE.
//!
//! Il crate segue il driver `rtw88` di Linux, di Realtek, nella sua licenza BSD-3-Clause: sequenze, tabelle e valori sono
//! quelli. Vedere LICENSES/README.md. Usa canali larghi 20 MHz e una sola antenna, fino a 54 Mb/s. Dentro la scheda
//! lavora un programma di Realtek, un file a parte che il driver riceve già letto.
//!
//! Non dipende dal sistema: riceve registri e memoria già accessibili.

#![no_std]

#[cfg(test)]
extern crate std;

mod antenna;
mod bus;
mod card;
mod firmware;
mod frame;
mod mac;
mod power;
mod program;
mod queues;
mod radio;
mod settings;
#[cfg(test)]
mod simulated;
mod tables;
#[cfg(test)]
mod tests;

pub use bus::Bus;
pub use card::{Card, Interrupts, MAX_RECEIVED, Received, silence};
pub use firmware::Firmware;
pub use queues::MEMORY;

pub const VENDOR: u16 = 0x10ec;
pub const DEVICE: u16 = 0xc821;
/// Byte dei registri, nella regione 2.
pub const REGISTERS: usize = 0x1_0000;
/// Il messaggio più lungo da trasmettere, senza la somma di controllo finale.
pub const MAX_FRAME: usize = 1600;

/// Canali ammessi in Europa. Vedere [`needs_announcement`].
pub const CHANNELS: [u8; 32] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112,
    116, 120, 124, 128, 132, 136, 140,
];

/// Canali usati anche dai radar: chi non li sa riconoscere può trasmettere solo dove sente già un punto di accesso.
#[must_use]
pub const fn needs_announcement(channel: u8) -> bool {
    channel >= 52
}

/// Perché la scheda non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure(pub &'static str);
