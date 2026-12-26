//! Dagli eventi di una finestra a quelli dei componenti.

use nova_display_protocol::Modifiers;
use nova_ui_core::Key;

/// Tasti della pagina 7 delle tabelle USB HID.
const ENTER: u16 = 0x28;
const ESCAPE: u16 = 0x29;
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

/// Tasto che non scrive: i caratteri arrivano a parte. Con Ctrl, Alt o il tasto del logo è una scorciatoia.
pub(crate) fn key(code: u16, modifiers: Modifiers) -> Option<Key> {
    if modifiers.control || modifiers.alt || modifiers.system {
        return None;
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
