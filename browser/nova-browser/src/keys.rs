//! Dai tasti fisici, della pagina 7 delle tabelle USB HID, a quelli per la pagina.

use nova_engine_client::{Key, Modifiers};

pub(crate) const C: u16 = 0x06;
pub(crate) const D: u16 = 0x07;
pub(crate) const F: u16 = 0x09;
pub(crate) const G: u16 = 0x0a;
pub(crate) const H: u16 = 0x0b;
pub(crate) const L: u16 = 0x0f;
pub(crate) const R: u16 = 0x15;
pub(crate) const T: u16 = 0x17;
pub(crate) const V: u16 = 0x19;
pub(crate) const W: u16 = 0x1a;
pub(crate) const X: u16 = 0x1b;
pub(crate) const ONE: u16 = 0x1e;
pub(crate) const NINE: u16 = 0x26;
pub(crate) const ESCAPE: u16 = 0x29;
pub(crate) const TAB: u16 = 0x2b;
pub(crate) const F3: u16 = 0x3c;
pub(crate) const F5: u16 = 0x3e;
pub(crate) const F6: u16 = 0x3f;
pub(crate) const PAGE_UP: u16 = 0x4b;
pub(crate) const PAGE_DOWN: u16 = 0x4e;
pub(crate) const RIGHT: u16 = 0x4f;
pub(crate) const LEFT: u16 = 0x50;

/// I tasti di + e − stanno in posti diversi sulle tastiere italiana e statunitense: valgono tutti, con quelli del
/// tastierino.
pub(crate) const PLUS: [u16; 3] = [0x30, 0x2e, 0x57];
pub(crate) const MINUS: [u16; 3] = [0x38, 0x2d, 0x56];
pub(crate) const ZERO: [u16; 2] = [0x27, 0x62];

/// Tasto che non scrive un carattere.
pub(crate) fn named(code: u16) -> Option<Key> {
    Some(match code {
        0x28 | 0x58 => Key::Enter,
        ESCAPE => Key::Escape,
        0x2a => Key::Backspace,
        TAB => Key::Tab,
        0x4a => Key::Home,
        PAGE_UP => Key::PageUp,
        0x4c => Key::Delete,
        0x4d => Key::End,
        PAGE_DOWN => Key::PageDown,
        RIGHT => Key::Right,
        LEFT => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        _ => return None,
    })
}

/// Lettera o cifra di una combinazione con Ctrl, che non produce un carattere. Queste stanno nello stesso posto sulle
/// tastiere italiana e statunitense.
pub(crate) fn letter(code: u16) -> Option<Key> {
    let index = u8::try_from(code).ok()?;
    Some(Key::Character(match index {
        0x04..=0x1d => char::from(b'a' + index - 0x04),
        0x1e..=0x26 => char::from(b'1' + index - 0x1e),
        0x27 => '0',
        _ => return None,
    }))
}

pub(crate) fn held(modifiers: nova_ui::Modifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        control: modifiers.control,
        alt: modifiers.alt,
    }
}
