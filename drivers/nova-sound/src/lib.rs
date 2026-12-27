//! Protocollo tra le schede audio e chi le usa, uguale per ogni driver.
//!
//! Il client chiede con [`DESCRIBE`] che cosa offre la scheda e con [`OPEN`] una porta, per riprodurre o
//! per registrare. La porta è una memoria condivisa con una fila di [periodi](PERIOD), vedere
//! [`Producer`] e [`Consumer`], più due eventi con cui ciascuna parte avvisa l'altra. Dopo l'apertura il
//! suono non passa più dal canale.
//!
//! Il suono ha sempre lo stesso formato: [`RATE`] campioni al secondo per ciascuno dei [`CHANNELS`]
//! canali, prima il sinistro, su 16 bit con segno. Convertire gli altri formati spetta a chi usa la
//! porta.

#![no_std]
#![forbid(unsafe_code)]

mod name;
mod ring;

pub use name::Name;
pub use ring::{Broken, Consumer, Memory, PORT_LENGTH, Producer, SLOTS};

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x534e_0001;

/// Chiede che cosa offre la scheda, senza dati. Risposta: [`reply::DESCRIPTION`].
pub const DESCRIBE: u32 = 1;
/// Chiede una porta. Dati: [`Direction`], su un byte. Risposta: [`reply::OPENED`], oppure
/// [`reply::BUSY`] se quella direzione è di un altro client. Una nuova porta sostituisce quella
/// precedente dello stesso client nella stessa direzione.
pub const OPEN: u32 = 2;
/// Chiude la porta di questo client, se c'è, e la scheda smette di suonare o di registrare. Dati:
/// [`Direction`]. Risposta: [`reply::CLOSED`].
pub const CLOSE: u32 = 3;
/// Chiede il nome scelto dal produttore, senza dati. Risposta: [`reply::NAME`].
pub const IDENTIFY: u32 = 4;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Handle, nell'ordine: memoria della porta, evento da segnalare al driver, evento segnalato dal
    /// driver.
    pub const OPENED: u32 = 2;
    pub const BUSY: u32 = 3;
    /// Richiesta errata, direzione assente oppure memoria esaurita.
    pub const REFUSED: u32 = 4;
    pub const CLOSED: u32 = 5;
    /// Dati: [`super::Name`].
    pub const NAME: u32 = 6;
}

/// Protocollo con cui un driver consegna le proprie schede, quando si possono collegare e togliere.
///
/// Un canale verso una scheda si chiude quando viene tolta. Se la si ricollega è un'altra scheda.
pub mod removable {
    /// I 16 bit bassi sono la versione.
    pub const PROTOCOL: u32 = 0x5352_0001;

    /// Il canale consegnato usa [`super::PROTOCOL`].
    pub use nova_driver_manifest::removable::{
        BUSY, FOUND as CARD, NONE, REFUSED, TAKE, WATCH, WATCHING,
    };
}

/// Campioni al secondo per canale.
pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
/// Durata di un periodo in campioni per canale: 5 millisecondi. Schede e client si scambiano solo
/// periodi interi.
pub const PERIOD: usize = 240;
/// Byte di un periodo.
pub const PERIOD_LENGTH: usize = PERIOD * FRAME_LENGTH;
const FRAME_LENGTH: usize = CHANNELS * size_of::<i16>();

/// Un campione per canale.
pub type Frame = [i16; CHANNELS];
/// Contenuto di un periodo.
pub type Period = [Frame; PERIOD];
pub const SILENCE: Period = [[0; CHANNELS]; PERIOD];

/// Periodo come si trova in memoria.
#[must_use]
pub fn encode(period: &Period) -> [u8; PERIOD_LENGTH] {
    let mut data = [0; PERIOD_LENGTH];
    let (words, _) = data.as_chunks_mut();
    for (word, sample) in words.iter_mut().zip(period.as_flattened()) {
        *word = sample.to_le_bytes();
    }
    data
}

/// Operazione inversa di [`encode`].
#[must_use]
pub fn decode(data: &[u8; PERIOD_LENGTH]) -> Period {
    let mut period = SILENCE;
    let (words, _) = data.as_chunks();
    for (sample, word) in period.as_flattened_mut().iter_mut().zip(words) {
        *sample = i16::from_le_bytes(*word);
    }
    period
}

/// Verso del suono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Dal client alla scheda.
    Playback,
    /// Dalla scheda al client.
    Capture,
}

impl Direction {
    pub const ALL: [Self; 2] = [Self::Playback, Self::Capture];

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        match data {
            [0] => Some(Self::Playback),
            [1] => Some(Self::Capture),
            _ => None,
        }
    }

    #[must_use]
    pub fn encode(self) -> [u8; 1] {
        [self as u8]
    }
}

/// Che cosa offre una scheda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Description {
    pub playback: bool,
    pub capture: bool,
}

impl Description {
    pub const LENGTH: usize = 1;

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let [flags @ 0..=3] = data else {
            return None;
        };
        Some(Self {
            playback: flags & 1 != 0,
            capture: flags & 2 != 0,
        })
    }

    #[must_use]
    pub fn encode(self) -> [u8; Self::LENGTH] {
        [u8::from(self.playback) | u8::from(self.capture) << 1]
    }

    #[must_use]
    pub fn has(self, direction: Direction) -> bool {
        match direction {
            Direction::Playback => self.playback,
            Direction::Capture => self.capture,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_survives_the_round_trip() {
        let period =
            core::array::from_fn(|index| [index as i16 * 137 - 16_000, i16::MIN + index as i16]);
        let data = encode(&period);
        assert_eq!(decode(&data), period);
        // Prima il canale sinistro, prima il byte meno significativo.
        assert_eq!(data[..4], [0x80, 0xc1, 0x00, 0x80]);
    }

    #[test]
    fn messages_survive_the_round_trip() {
        for direction in Direction::ALL {
            assert_eq!(Direction::decode(&direction.encode()), Some(direction));
        }
        for (playback, capture) in [(false, false), (true, false), (false, true), (true, true)] {
            let description = Description { playback, capture };
            assert_eq!(
                Description::decode(&description.encode()),
                Some(description)
            );
            assert_eq!(description.has(Direction::Playback), playback);
            assert_eq!(description.has(Direction::Capture), capture);
        }
        for data in [&[][..], &[4], &[2, 0]] {
            assert_eq!(Description::decode(data), None);
            assert_eq!(Direction::decode(data), None);
        }
    }
}
