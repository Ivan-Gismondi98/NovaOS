//! Codici dei tasti, nella prima versione, quella che il controller produce per ogni tastiera.

use nova_input::EventKind;

/// Un bit per ogni codice della pagina 7 delle tabelle USB HID.
type Keys = [u64; 4];

const RELEASED: u8 = 0x80;
/// Tasti aggiunti dopo i primi 83.
const EXTENDED: u8 = 0xe0;
/// Solo il tasto Pausa.
const PAUSE: u8 = 0xe1;
/// La tastiera non ha più posto per i codici.
const OVERFLOW: [u8; 2] = [0x00, 0xff];

/// Usage della pagina 7.
const PAUSE_KEY: u8 = 0x48;
const PRINT_SCREEN: u8 = 0x46;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Prefix {
    #[default]
    None,
    Extended,
    /// Restano due byte.
    Pause,
    /// Resta un byte: vero se è un rilascio.
    PauseEnd(bool),
}

#[derive(Default)]
pub struct Keyboard {
    prefix: Prefix,
    pressed: Keys,
    /// Premuti prima che qualcuno ricevesse gli eventi: anche il rilascio va taciuto.
    hidden: Keys,
}

impl Keyboard {
    /// Aggiunge un byte. Un tasto tenuto premuto si ripete, ma produce un solo evento.
    pub fn add(&mut self, byte: u8) -> Option<EventKind> {
        let prefix = core::mem::take(&mut self.prefix);
        let is_released = byte & RELEASED != 0;
        let code = match prefix {
            Prefix::Pause => {
                self.prefix = Prefix::PauseEnd(is_released);
                return None;
            }
            Prefix::PauseEnd(is_released) => return self.change(PAUSE_KEY, !is_released),
            _ if byte == EXTENDED => {
                self.prefix = Prefix::Extended;
                return None;
            }
            _ if byte == PAUSE => {
                self.prefix = Prefix::Pause;
                return None;
            }
            Prefix::None if OVERFLOW.contains(&byte) => {
                self.lose();
                return Some(EventKind::Lost);
            }
            Prefix::None => plain(byte & !RELEASED),
            Prefix::Extended => extended(byte & !RELEASED),
        };
        self.change(code?, !is_released)
    }

    /// Chi riceve gli eventi è cambiato: per lui nessun tasto è premuto.
    pub fn reset(&mut self) {
        for (hidden, pressed) in self.hidden.iter_mut().zip(self.pressed) {
            *hidden |= pressed;
        }
    }

    /// Alcuni byte sono andati persi, forse anche dei rilasci.
    pub fn lose(&mut self) {
        *self = Self::default();
    }

    fn change(&mut self, key: u8, is_pressed: bool) -> Option<EventKind> {
        let (index, bit) = (usize::from(key / 64), 1 << (key % 64));
        let was_pressed = self.pressed[index] & bit != 0;
        if was_pressed == is_pressed {
            return None;
        }
        self.pressed[index] ^= bit;
        let is_hidden = self.hidden[index] & bit != 0;
        self.hidden[index] &= !bit;
        (!is_hidden).then_some(EventKind::Key {
            code: key.into(),
            is_pressed,
        })
    }
}

/// Codice della pagina 7 per un tasto senza prefisso.
fn plain(code: u8) -> Option<u8> {
    Some(match code {
        // Linux numera i propri tasti allo stesso modo.
        0x01..=0x53 | 0x56..=0x58 => return nova_evdev::usage(code.into()),
        // Stamp insieme ad Alt.
        0x54 => PRINT_SCREEN,
        0x59 => 0x67,
        // Da F13 a F23, poi F24.
        0x64..=0x6e => 0x68 + (code - 0x64),
        0x76 => 0x73,
        // Tasti giapponesi e brasiliani.
        0x70 => 0x88,
        0x73 => 0x87,
        0x79 => 0x8a,
        0x7b => 0x8b,
        0x7d => 0x89,
        0x7e => 0x85,
        _ => return None,
    })
}

/// Codice della pagina 7 per un tasto dopo [`EXTENDED`]. I finti Maiusc che accompagnano alcuni tasti mancano.
fn extended(code: u8) -> Option<u8> {
    Some(match code {
        0x1c => 0x58,
        0x1d => 0xe4,
        0x20 => 0x7f,
        0x2e => 0x81,
        0x30 => 0x80,
        0x35 => 0x54,
        0x37 => PRINT_SCREEN,
        0x38 => 0xe6,
        // Pausa insieme a Ctrl.
        0x46 => PAUSE_KEY,
        0x47 => 0x4a,
        0x48 => 0x52,
        0x49 => 0x4b,
        0x4b => 0x50,
        0x4d => 0x4f,
        0x4f => 0x4d,
        0x50 => 0x51,
        0x51 => 0x4e,
        0x52 => 0x49,
        0x53 => 0x4c,
        0x5b => 0xe3,
        0x5c => 0xe7,
        0x5d => 0x65,
        0x5e => 0x66,
        _ => return None,
    })
}
