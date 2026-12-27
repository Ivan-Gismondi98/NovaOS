//! Tasti fisici, della pagina 7 delle tabelle USB HID, nei tasti dei terminali.

use nova_terminal_screen::keys::{Key, Modifiers};
use nova_ui::Shortcut;

pub(crate) const PAGE_UP: u16 = 0x4b;
pub(crate) const PAGE_DOWN: u16 = 0x4e;
pub(crate) const HOME: u16 = 0x4a;
pub(crate) const END: u16 = 0x4d;
pub(crate) const INSERT: u16 = 0x49;
pub(crate) const COPY: u16 = 0x06;
pub(crate) const PASTE: u16 = 0x19;

/// Assente per i tasti che arrivano come testo, e per quelli del sistema.
pub(crate) fn key(shortcut: Shortcut) -> Option<(Key, Modifiers)> {
    let Shortcut { code, modifiers } = shortcut;
    if modifiers.system {
        return None;
    }
    let has_character = modifiers.control || modifiers.alt;
    let key = match code {
        0x28 | 0x58 => Key::Enter,
        0x29 => Key::Escape,
        0x2a => Key::Backspace,
        0x2b => Key::Tab,
        0x3a..=0x45 => Key::Function((code - 0x39) as u8),
        INSERT => Key::Insert,
        HOME => Key::Home,
        PAGE_UP => Key::PageUp,
        0x4c => Key::Delete,
        END => Key::End,
        PAGE_DOWN => Key::PageDown,
        0x4f => Key::Right,
        0x50 => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        _ if has_character => Key::Character(character(code, modifiers.shift)?),
        _ => return None,
    };
    let modifiers = Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        control: modifiers.control,
    };
    Some((key, modifiers))
}

/// Carattere di un tasto della tastiera italiana, l'unica disponibile, quando è premuto con Ctrl o Alt.
fn character(code: u16, has_shift: bool) -> Option<char> {
    let (plain, shifted) = match code {
        0x04..=0x1d => {
            let letter = char::from(b'a' + (code - 0x04) as u8);
            (letter, letter.to_ascii_uppercase())
        }
        0x1e..=0x27 => {
            const SHIFTED: &[u8; 10] = b"!\"\xa3$%&/()=";
            let index = usize::from(code - 0x1e);
            (char::from(b"1234567890"[index]), char::from(SHIFTED[index]))
        }
        0x2c => (' ', ' '),
        0x2d => ('\'', '?'),
        0x35 => ('\\', '|'),
        0x36 => (',', ';'),
        0x37 => ('.', ':'),
        // Con Ctrl, i programmi conoscono solo il trattino basso.
        0x38 => ('-', '_'),
        0x64 => ('<', '>'),
        _ => return None,
    };
    Some(if has_shift { shifted } else { plain })
}
