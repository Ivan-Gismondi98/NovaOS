//! Byte che un programma riceve per tasti, mouse e testo incollato.

use alloc::format;
use alloc::vec::Vec;

use crate::{Modes, Mouse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Con le maiuscole già applicate.
    Character(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// Da 1 a 12.
    Function(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

impl Modifiers {
    /// Nelle sequenze di `xterm`.
    fn number(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.control)
    }
}

/// Byte di un tasto. Vuoto se non ne ha.
#[must_use]
pub fn key(key: Key, modifiers: Modifiers, modes: Modes) -> Vec<u8> {
    let number = modifiers.number();
    let letter = |letter: char| match number {
        1 if modes.application_arrows => format!("\x1bO{letter}"),
        1 => format!("\x1b[{letter}"),
        _ => format!("\x1b[1;{number}{letter}"),
    };
    let tilde = |code: u8| match number {
        1 => format!("\x1b[{code}~"),
        _ => format!("\x1b[{code};{number}~"),
    };
    let text = match key {
        Key::Character(character) => return self::character(character, modifiers),
        Key::Enter => return with_alt(modifiers, b"\r"),
        Key::Escape => return with_alt(modifiers, b"\x1b"),
        Key::Backspace if modifiers.control => return with_alt(modifiers, b"\x08"),
        Key::Backspace => return with_alt(modifiers, b"\x7f"),
        Key::Tab if modifiers.shift => return with_alt(modifiers, b"\x1b[Z"),
        Key::Tab => return with_alt(modifiers, b"\t"),
        Key::Up => letter('A'),
        Key::Down => letter('B'),
        Key::Right => letter('C'),
        Key::Left => letter('D'),
        Key::Home => letter('H'),
        Key::End => letter('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Function(index @ 1..=4) => {
            let letter = char::from(b'P' + index - 1);
            match number {
                1 => format!("\x1bO{letter}"),
                _ => format!("\x1b[1;{number}{letter}"),
            }
        }
        Key::Function(index @ 5..=12) => {
            tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(index) - 5])
        }
        Key::Function(_) => return Vec::new(),
    };
    text.into_bytes()
}

fn with_alt(modifiers: Modifiers, bytes: &[u8]) -> Vec<u8> {
    let prefix: &[u8] = if modifiers.alt { b"\x1b" } else { b"" };
    [prefix, bytes].concat()
}

fn character(character: char, modifiers: Modifiers) -> Vec<u8> {
    if modifiers.control {
        let control = match character.to_ascii_uppercase() {
            letter @ '@'..='_' => Some(letter as u8 - b'@'),
            ' ' | '2' => Some(0),
            digit @ '3'..='7' => Some(digit as u8 - b'3' + 0x1b),
            '/' => Some(0x1f),
            '8' | '?' => Some(0x7f),
            _ => None,
        };
        if let Some(control) = control {
            return with_alt(modifiers, &[control]);
        }
    }
    let mut buffer = [0; 4];
    with_alt(modifiers, character.encode_utf8(&mut buffer).as_bytes())
}

/// Testo incollato, senza i controlli che potrebbero farlo sembrare scritto. Se il programma non lo distingue, ogni riga
/// verrebbe eseguita subito: con [`Modes::marked_paste`] falso conviene chiedere conferma per un testo di più righe.
#[must_use]
pub fn paste(text: &str, modes: Modes) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + 12);
    if modes.marked_paste {
        bytes.extend(b"\x1b[200~");
    }
    let mut previous = ' ';
    for character in text.chars() {
        match character {
            '\n' if previous == '\r' => {}
            '\n' | '\r' => bytes.push(b'\r'),
            '\t' => bytes.push(b'\t'),
            _ if character.is_control() => {}
            _ => bytes.extend(character.encode_utf8(&mut [0; 4]).as_bytes()),
        }
        previous = character;
    }
    if modes.marked_paste {
        bytes.extend(b"\x1b[201~");
    }
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Press(Button),
    Release(Button),
    /// Movimento in un'altra cella, con il pulsante premuto.
    Move(Option<Button>),
}

/// Azione del mouse in una cella, contata da zero. `None` se il programma non la vuole: allora serve alla finestra, per
/// esempio per selezionare il testo.
#[must_use]
pub fn mouse(
    action: Action,
    (row, column): (usize, usize),
    modifiers: Modifiers,
    modes: Modes,
) -> Option<Vec<u8>> {
    /// Oltre, la forma più vecchia non può indicare una posizione.
    const FARTHEST: usize = 222;
    if matches!(
        (modes.mouse, action),
        (Mouse::Nothing, _)
            | (Mouse::Buttons, Action::Move(_))
            | (Mouse::Drags, Action::Move(None))
    ) {
        return None;
    }
    let code = |button| match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::WheelUp => 64,
        Button::WheelDown => 65,
    };
    let (button, is_release) = match action {
        Action::Press(button) => (code(button), false),
        Action::Release(button) => (code(button), true),
        Action::Move(button) => (32 + button.map_or(3, code), false),
    };
    let modifiers = 4 * u8::from(modifiers.shift)
        + 8 * u8::from(modifiers.alt)
        + 16 * u8::from(modifiers.control);
    if modes.wide_mouse {
        let end = if is_release { 'm' } else { 'M' };
        let (row, column) = (row + 1, column + 1);
        let button = button + modifiers;
        return Some(format!("\x1b[<{button};{column};{row}{end}").into_bytes());
    }
    if row > FARTHEST || column > FARTHEST {
        return None;
    }
    let button = if is_release { 3 } else { button };
    let position = |index: usize| 33 + index as u8;
    let bytes = [32 + button + modifiers, position(column), position(row)];
    Some([b"\x1b[M", &bytes[..]].concat())
}

/// La finestra diventa attiva, o smette di esserlo.
#[must_use]
pub fn focus(is_active: bool, modes: Modes) -> Option<&'static [u8]> {
    modes
        .focus
        .then_some(if is_active { b"\x1b[I" } else { b"\x1b[O" })
}
