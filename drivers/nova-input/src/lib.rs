//! Protocollo tra i dispositivi di input e chi ne riceve gli eventi, uguale per ogni driver.
//!
//! Un solo client alla volta riceve gli eventi, dopo [`OPEN`]: tutto ciò che è accaduto prima va perso, così
//! nessuno legge ciò che era destinato ad altri. Il driver segnala un evento del sistema quando c'è
//! qualcosa da leggere con [`READ`].
//!
//! Gli eventi sono quelli del dispositivo: disposizione della tastiera, ripetizione dei tasti, velocità del
//! puntatore e gesti spettano a chi li riceve.

#![no_std]
#![forbid(unsafe_code)]

mod event;
mod queue;

pub use event::{Button, Event, EventKind, Phase};
pub use queue::Queue;

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x494e_0001;

/// Chiede che cosa offre il dispositivo, senza dati. Risposta: [`reply::DESCRIPTION`]. È ammessa a ogni
/// client.
pub const DESCRIBE: u32 = 1;
/// Chiede di ricevere gli eventi, da ora fino alla chiusura del canale. Risposta: [`reply::OPENED`], oppure
/// [`reply::BUSY`].
pub const OPEN: u32 = 2;
/// Chiede gli eventi in attesa. Risposta: [`reply::EVENTS`], senza attendere.
pub const READ: u32 = 3;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Handle: evento segnalato quando c'è qualcosa da leggere.
    pub const OPENED: u32 = 2;
    /// Dati: da zero a [`super::MAX_EVENTS`] eventi. Se sono [`super::MAX_EVENTS`] possono essercene altri.
    pub const EVENTS: u32 = 3;
    /// Gli eventi sono di un altro client.
    pub const BUSY: u32 = 4;
    /// Richiesta errata, oppure client che non riceve gli eventi.
    pub const REFUSED: u32 = 5;
}

/// Eventi di una risposta, al massimo.
pub const MAX_EVENTS: usize = 1024 / Event::LENGTH;
/// Valore massimo delle posizioni assolute, qualunque sia la precisione del dispositivo.
pub const MAX_POSITION: u16 = u16::MAX;
/// Unità di uno scatto della rotellina.
pub const NOTCH: i32 = 120;
/// Dita riconosciute insieme, al massimo.
pub const MAX_FINGERS: usize = 16;

/// Che cosa può inviare un dispositivo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub has_keys: bool,
    /// Movimenti, come quelli di un mouse.
    pub has_motion: bool,
    /// Posizioni assolute, come quelle di una tavoletta.
    pub has_position: bool,
    pub has_buttons: bool,
    pub has_wheel: bool,
    /// Dita riconosciute insieme; zero se non è uno schermo tattile.
    pub fingers: u8,
}

impl Description {
    pub const LENGTH: usize = 2;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let flags = [
            self.has_keys,
            self.has_motion,
            self.has_position,
            self.has_buttons,
            self.has_wheel,
        ];
        let flags = flags.iter().enumerate();
        let flags = flags.fold(0, |bits, (index, flag)| bits | u8::from(*flag) << index);
        [flags, self.fingers]
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let [flags @ 0..32, fingers] = *data else {
            return None;
        };
        let has = |index: u8| flags >> index & 1 != 0;
        Some(Self {
            has_keys: has(0),
            has_motion: has(1),
            has_position: has(2),
            has_buttons: has(3),
            has_wheel: has(4),
            fingers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_survive_the_round_trip() {
        for flags in 0..32 {
            let description = Description::decode(&[flags, 10]).unwrap();
            assert_eq!(description.encode(), [flags, 10]);
        }
        for data in [&[][..], &[1], &[32, 0], &[0, 0, 0]] {
            assert_eq!(Description::decode(data), None);
        }
    }
}
