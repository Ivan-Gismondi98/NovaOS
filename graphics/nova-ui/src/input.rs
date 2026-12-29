//! Dagli eventi di una finestra a quelli dei componenti.

use nova_display_protocol::Modifiers;
use nova_ui_core::{EditCommand, Key, Motion};

/// Tasti della pagina 7 delle tabelle USB HID.
const ENTER: u16 = 0x28;
pub(crate) const ESCAPE: u16 = 0x29;
const BACKSPACE: u16 = 0x2a;
const TAB: u16 = 0x2b;
const HOME: u16 = 0x4a;
const PAGE_UP: u16 = 0x4b;
const DELETE: u16 = 0x4c;
const END: u16 = 0x4d;
const PAGE_DOWN: u16 = 0x4e;
const RIGHT: u16 = 0x4f;
const LEFT: u16 = 0x50;
const DOWN: u16 = 0x51;
const UP: u16 = 0x52;
const KEYPAD_ENTER: u16 = 0x58;

/// Lettere delle scorciatoie, nello stesso posto sulle tastiere italiana e statunitense.
const A: u16 = 0x04;
const C: u16 = 0x06;
const V: u16 = 0x19;
const X: u16 = 0x1b;
const Y: u16 = 0x1c;
const Z: u16 = 0x1d;

/// Operazione sugli appunti chiesta con la tastiera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transfer {
    Copy,
    Cut,
    Paste,
}

pub(crate) fn transfer(code: u16, modifiers: Modifiers) -> Option<Transfer> {
    if !modifiers.control || modifiers.shift || modifiers.alt || modifiers.system {
        return None;
    }
    match code {
        C => Some(Transfer::Copy),
        X => Some(Transfer::Cut),
        V => Some(Transfer::Paste),
        _ => None,
    }
}

/// Tasto che non scrive: i caratteri arrivano a parte. Con Alt o il tasto del logo è una scorciatoia, e anche con Ctrl
/// se in un campo di testo non ha un significato.
pub(crate) fn key(code: u16, modifiers: Modifiers) -> Option<Key> {
    if modifiers.alt || modifiers.system {
        return None;
    }
    let motion = match (code, modifiers.control) {
        (LEFT, true) => Some(Motion::PreviousWord),
        (RIGHT, true) => Some(Motion::NextWord),
        (LEFT, false) => Some(Motion::Left),
        (RIGHT, false) => Some(Motion::Right),
        (HOME, _) => Some(Motion::Start),
        (END, _) => Some(Motion::End),
        _ => None,
    };
    match motion {
        Some(motion) if modifiers.shift => return Some(Key::Edit(EditCommand::Select(motion))),
        Some(motion) if modifiers.control => return Some(Key::Edit(EditCommand::Move(motion))),
        _ if modifiers.control && !modifiers.shift && code == A => {
            return Some(Key::Edit(EditCommand::SelectAll));
        }
        _ if modifiers.control => {
            return match (code, modifiers.shift) {
                (Z, false) => Some(Key::Edit(EditCommand::Undo)),
                (Z, true) | (Y, false) => Some(Key::Edit(EditCommand::Redo)),
                _ => None,
            };
        }
        _ => {}
    }
    Some(match code {
        TAB if modifiers.shift => Key::BackTab,
        TAB => Key::Tab,
        ENTER | KEYPAD_ENTER => Key::Enter,
        ESCAPE => Key::Escape,
        BACKSPACE => Key::Backspace,
        DELETE => Key::Delete,
        HOME => Key::Home,
        END => Key::End,
        PAGE_UP => Key::PageUp,
        PAGE_DOWN => Key::PageDown,
        LEFT => Key::Left,
        RIGHT => Key::Right,
        UP => Key::Up,
        DOWN => Key::Down,
        _ => return None,
    })
}
