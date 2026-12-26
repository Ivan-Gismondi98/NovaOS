//! Protocollo tra le schede grafiche e chi disegna sugli schermi, uguale per ogni driver.
//!
//! Un solo client alla volta possiede gli schermi, dopo [`Request::Open`]. A ogni schermo affida un'immagine
//! in memoria condivisa con [`Request::Attach`]; poi la modifica e indica le zone cambiate con
//! [`Request::Show`]. La risposta arriva quando la zona è stata presa: da quel momento il client può
//! modificare di nuovo la memoria, che la scheda non legge più fino alla richiesta successiva.
//!
//! Un punto occupa 32 bit: dal byte meno significativo blu, verde, rosso e uno ignorato. Righe e punti
//! sono consecutivi, senza spazi.

#![no_std]
#![forbid(unsafe_code)]

mod colors;
mod edid;

pub use colors::{Bits, Colors};
pub use edid::Edid;

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5343_0001;

/// Schermi di una scheda, al massimo.
pub const MAX_SCREENS: usize = 4;
/// Lato di un'immagine, in punti.
pub const MAX_SIDE: u32 = 8192;
/// Lato dell'immagine del puntatore, in punti.
pub const CURSOR_SIDE: u32 = 64;
/// Byte di un punto.
pub const PIXEL: usize = 4;
/// Byte dell'immagine del puntatore.
pub const CURSOR_LENGTH: usize = (CURSOR_SIDE * CURSOR_SIDE) as usize * PIXEL;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Description`].
    pub const DESCRIPTION: u32 = 1;
    /// Handle: evento segnalato quando cambia la descrizione di uno schermo.
    pub const OPENED: u32 = 2;
    pub const DONE: u32 = 3;
    /// Gli schermi sono di un altro client.
    pub const BUSY: u32 = 4;
    /// Richiesta errata, schermo inesistente, client che non possiede gli schermi oppure memoria
    /// inadatta o esaurita. Nulla è cambiato.
    pub const REFUSED: u32 = 5;
}

/// Uno schermo, come descritto dalla scheda.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Description {
    /// Schermi della scheda, anche scollegati.
    pub screens: u32,
    /// Dimensione consigliata, in punti. Zero se lo schermo è scollegato.
    pub width: u32,
    pub height: u32,
    /// Immagini al secondo, in millesimi. Zero se non si conosce.
    pub refresh: u32,
    /// Dimensione fisica in millimetri. Zero se non si conosce.
    pub width_mm: u32,
    pub height_mm: u32,
    /// La scheda disegna il puntatore da sola.
    pub has_cursor: bool,
}

impl Description {
    pub const LENGTH: usize = 28;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let words = [
            self.screens,
            self.width,
            self.height,
            self.refresh,
            self.width_mm,
            self.height_mm,
            self.has_cursor.into(),
        ];
        let mut data = [0; Self::LENGTH];
        write_words(&words, &mut data);
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let [
            screens,
            width,
            height,
            refresh,
            width_mm,
            height_mm,
            cursor @ 0..=1,
        ] = read_words(data)?
        else {
            return None;
        };
        Some(Self {
            screens,
            width,
            height,
            refresh,
            width_mm,
            height_mm,
            has_cursor: cursor == 1,
        })
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// Byte di un'immagine, o `None` se la dimensione non è ammessa.
    #[must_use]
    pub fn length(self) -> Option<usize> {
        let sides = 1..=MAX_SIDE;
        (sides.contains(&self.width) && sides.contains(&self.height))
            .then(|| self.width as usize * self.height as usize * PIXEL)
    }

    /// Vero se la zona non è vuota ed è tutta nell'immagine.
    #[must_use]
    pub fn contains(self, area: Area) -> bool {
        let fits = |start: u32, length: u32, side: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= side)
        };
        fits(area.x, area.width, self.width) && fits(area.y, area.height, self.height)
    }
}

/// Zona di un'immagine, in punti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Descrive uno schermo. Risposta: [`reply::DESCRIPTION`]. È ammessa a ogni client.
    Describe(u32),
    /// Ottiene tutti gli schermi, fino alla chiusura del canale. Risposta: [`reply::OPENED`].
    Open,
    /// Mostra su uno schermo, subito e per intero, l'immagine in una memoria condivisa, al posto della
    /// precedente. L'immagine può essere diversa dalla dimensione consigliata. Handle: memoria da leggere, diversa
    /// da quelle in uso.
    Attach {
        screen: u32,
        size: Size,
    },
    /// Spegne uno schermo e lascia la sua memoria.
    Detach(u32),
    /// Aggiorna una zona dello schermo dalla sua memoria.
    Show {
        screen: u32,
        area: Area,
    },
    /// Cambia l'immagine del puntatore, copiata subito. Handle: memoria da leggere, di almeno
    /// [`CURSOR_LENGTH`] byte. L'ultimo byte di ogni punto è l'opacità, già applicata ai colori. Dati: punto
    /// dell'immagine che indica la posizione.
    SetCursor {
        x: u32,
        y: u32,
    },
    /// Mostra il puntatore in una posizione, o lo sposta.
    MoveCursor {
        screen: u32,
        x: u32,
        y: u32,
    },
    HideCursor,
}

/// Dati di una richiesta al massimo.
pub const MAX_LENGTH: usize = 20;

impl Request {
    /// Scrive i dati. Restituisce il tipo della richiesta e la loro lunghezza.
    #[must_use]
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match *self {
            Self::Describe(screen) => (1, write_words(&[screen], data)),
            Self::Open => (2, 0),
            Self::Attach { screen, size } => {
                let words = [screen, size.width, size.height];
                (3, write_words(&words, data))
            }
            Self::Detach(screen) => (4, write_words(&[screen], data)),
            Self::Show { screen, area } => {
                let words = [screen, area.x, area.y, area.width, area.height];
                (5, write_words(&words, data))
            }
            Self::SetCursor { x, y } => (6, write_words(&[x, y], data)),
            Self::MoveCursor { screen, x, y } => (7, write_words(&[screen, x, y], data)),
            Self::HideCursor => (8, 0),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match kind {
            1 => {
                let [screen] = read_words(data)?;
                Self::Describe(screen)
            }
            2 if data.is_empty() => Self::Open,
            3 => {
                let [screen, width, height] = read_words(data)?;
                let size = Size { width, height };
                Self::Attach { screen, size }
            }
            4 => {
                let [screen] = read_words(data)?;
                Self::Detach(screen)
            }
            5 => {
                let [screen, x, y, width, height] = read_words(data)?;
                let area = Area {
                    x,
                    y,
                    width,
                    height,
                };
                Self::Show { screen, area }
            }
            6 => {
                let [x, y] = read_words(data)?;
                Self::SetCursor { x, y }
            }
            7 => {
                let [screen, x, y] = read_words(data)?;
                Self::MoveCursor { screen, x, y }
            }
            8 if data.is_empty() => Self::HideCursor,
            _ => return None,
        })
    }
}

fn write_words(words: &[u32], data: &mut [u8]) -> usize {
    let (chunks, _) = data.as_chunks_mut();
    for (chunk, word) in chunks.iter_mut().zip(words) {
        *chunk = word.to_le_bytes();
    }
    size_of_val(words)
}

/// `None` se la lunghezza non è quella esatta.
fn read_words<const N: usize>(data: &[u8]) -> Option<[u32; N]> {
    let (chunks, []) = data.as_chunks() else {
        return None;
    };
    let chunks: &[[u8; 4]; N] = chunks.try_into().ok()?;
    Some(chunks.map(u32::from_le_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 1,
        y: 2,
        width: 3,
        height: 4,
    };

    #[test]
    fn requests_survive_the_round_trip() {
        let size = Size {
            width: 3840,
            height: 2160,
        };
        for request in [
            Request::Describe(3),
            Request::Open,
            Request::Attach { screen: 1, size },
            Request::Detach(2),
            Request::Show {
                screen: 0,
                area: AREA,
            },
            Request::SetCursor { x: 5, y: 6 },
            Request::MoveCursor {
                screen: 1,
                x: u32::MAX,
                y: 7,
            },
            Request::HideCursor,
        ] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut data);
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
            // Né più corta né più lunga.
            assert_eq!(Request::decode(kind, &[0; MAX_LENGTH + 4]), None);
            if length > 0 {
                assert_eq!(Request::decode(kind, &data[..length - 1]), None);
                assert_eq!(Request::decode(kind, &data[..length - 4]), None);
            }
        }
        for kind in [0, 9, u32::MAX] {
            assert_eq!(Request::decode(kind, &[]), None);
        }
    }

    #[test]
    fn descriptions_survive_the_round_trip() {
        let description = Description {
            screens: 2,
            width: 2560,
            height: 1440,
            refresh: 143_981,
            width_mm: 597,
            height_mm: 336,
            has_cursor: true,
        };
        let mut data = description.encode();
        assert_eq!(Description::decode(&data), Some(description));
        assert!(description.is_connected() && !Description::default().is_connected());
        data[24] = 2;
        assert_eq!(Description::decode(&data), None);
        assert_eq!(Description::decode(&data[..24]), None);
    }

    #[test]
    fn only_areas_in_the_image_are_accepted() {
        let size = Size {
            width: 4,
            height: 6,
        };
        assert!(size.contains(AREA));
        for area in [
            Area { x: 2, ..AREA },
            Area { y: 3, ..AREA },
            Area { width: 0, ..AREA },
            Area { height: 0, ..AREA },
            Area {
                x: u32::MAX,
                ..AREA
            },
            Area {
                height: u32::MAX,
                ..AREA
            },
        ] {
            assert!(!size.contains(area), "{area:?}");
        }
        assert_eq!(size.length(), Some(96));
        for (width, height) in [(0, 1), (1, 0), (MAX_SIDE + 1, 1), (1, u32::MAX)] {
            assert_eq!(Size { width, height }.length(), None);
        }
    }
}
