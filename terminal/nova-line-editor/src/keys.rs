//! Tasti nei byte di un terminale, come quelli di `xterm`.

use alloc::vec::Vec;

/// Byte di una sequenza: oltre non è un tasto.
const MAX_SEQUENCE: usize = 32;
const ESCAPE: u8 = 0x1b;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Character(char),
    /// Fa parte di un testo incollato.
    Pasted(char),
    PasteEnd,
    Enter,
    Complete,
    Interrupt,
    DeleteOrEnd,
    Delete,
    Backspace,
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    Previous,
    Next,
    RemoveToEnd,
    RemoveToStart,
    RemoveWord,
    PutBack,
    Clear,
}

#[derive(Default)]
pub(crate) struct Keys {
    /// Byte di un tasto non ancora completo.
    pending: Vec<u8>,
    is_pasting: bool,
}

impl Keys {
    pub(crate) fn feed(&mut self, byte: u8) -> Option<Key> {
        // Ctrl+C annulla anche una sequenza rimasta a metà.
        if byte == 3 && !self.is_pasting {
            self.pending.clear();
            return Some(Key::Interrupt);
        }
        self.pending.push(byte);
        let key = match self.pending[0] {
            ESCAPE => return self.sequence(),
            0x80.. => match core::str::from_utf8(&self.pending) {
                Ok(text) => text.chars().next().map(|character| self.wrap(character)),
                Err(error) if error.error_len().is_none() => return None,
                Err(_) => None,
            },
            _ if self.is_pasting => Some(Key::Pasted(byte.into())),
            _ => control(byte),
        };
        self.pending.clear();
        key
    }

    fn wrap(&self, character: char) -> Key {
        if self.is_pasting {
            Key::Pasted(character)
        } else {
            Key::Character(character)
        }
    }

    fn sequence(&mut self) -> Option<Key> {
        let sequence = &self.pending[1..];
        let key = match sequence {
            [] => return None,
            [b'[' | b'O'] => return None,
            [b'[', middle @ .., last] => {
                let is_over = matches!(last, 0x40..=0x7e);
                if !is_over && self.pending.len() < MAX_SEQUENCE {
                    return None;
                }
                match (middle, last) {
                    // Il testo incollato comincia e finisce così.
                    (b"200", b'~') => {
                        self.is_pasting = true;
                        None
                    }
                    (b"201", b'~') => {
                        self.is_pasting = false;
                        // Un tasto che non cambia nulla, per disegnare ciò che è arrivato.
                        Some(Key::PasteEnd)
                    }
                    (b"3", b'~') => Some(Key::Delete),
                    (b"1" | b"7", b'~') => Some(Key::Home),
                    (b"4" | b"8", b'~') => Some(Key::End),
                    (_, letter) => arrow(*letter, middle.ends_with(b"5") || middle.ends_with(b"3")),
                }
            }
            [b'O', letter] => arrow(*letter, false),
            [b'b'] => Some(Key::WordLeft),
            [b'f'] => Some(Key::WordRight),
            [0x7f | 8] => Some(Key::RemoveWord),
            _ => None,
        };
        self.pending.clear();
        key
    }
}

fn arrow(letter: u8, by_word: bool) -> Option<Key> {
    Some(match (letter, by_word) {
        (b'A', _) => Key::Previous,
        (b'B', _) => Key::Next,
        (b'C', false) => Key::Right,
        (b'C', true) => Key::WordRight,
        (b'D', false) => Key::Left,
        (b'D', true) => Key::WordLeft,
        (b'H', _) => Key::Home,
        (b'F', _) => Key::End,
        _ => return None,
    })
}

fn control(byte: u8) -> Option<Key> {
    const fn with_control(letter: u8) -> u8 {
        letter - b'A' + 1
    }
    const A: u8 = with_control(b'A');
    const B: u8 = with_control(b'B');
    const D: u8 = with_control(b'D');
    const E: u8 = with_control(b'E');
    const F: u8 = with_control(b'F');
    const K: u8 = with_control(b'K');
    const L: u8 = with_control(b'L');
    const N: u8 = with_control(b'N');
    const P: u8 = with_control(b'P');
    const U: u8 = with_control(b'U');
    const W: u8 = with_control(b'W');
    const Y: u8 = with_control(b'Y');
    Some(match byte {
        A => Key::Home,
        B => Key::Left,
        D => Key::DeleteOrEnd,
        E => Key::End,
        F => Key::Right,
        8 | 0x7f => Key::Backspace,
        b'\t' => Key::Complete,
        b'\r' | b'\n' => Key::Enter,
        K => Key::RemoveToEnd,
        L => Key::Clear,
        N => Key::Next,
        P => Key::Previous,
        U => Key::RemoveToStart,
        W => Key::RemoveWord,
        Y => Key::PutBack,
        b' '..=b'~' => Key::Character(byte.into()),
        _ => return None,
    })
}
