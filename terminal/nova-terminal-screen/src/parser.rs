//! Riconosce testo, controlli e sequenze in un flusso di byte, che si può interrompere in ogni punto.
//!
//! Gli stati sono quelli del VT500, descritti da Paul Williams. Nessuna sequenza occupa memoria senza limite.

use alloc::vec::Vec;

/// Numeri di una sequenza. Quelli in più si ignorano.
const MAX_PARAMETERS: usize = 32;
const MAX_INTERMEDIATES: usize = 2;
/// Byte di un testo come il titolo. Una sequenza più lunga si ignora.
const MAX_TEXT: usize = 1024;

const CANCEL: u8 = 0x18;
const SUBSTITUTE: u8 = 0x1a;
const ESCAPE: u8 = 0x1b;
const BELL: u8 = 0x07;
const DELETE: u8 = 0x7f;

/// Che cosa fare di ciò che si riconosce.
pub(crate) trait Actions {
    fn print(&mut self, character: char);
    /// Carattere di controllo.
    fn control(&mut self, byte: u8);
    fn escape(&mut self, intermediates: &[u8], end: u8);
    fn sequence(&mut self, sequence: &Sequence, end: u8);
    /// Comando con un testo, come il titolo.
    fn command(&mut self, text: &[u8]);
}

/// Sequenza che inizia con `ESC [`.
#[derive(Debug, Default)]
pub(crate) struct Sequence {
    values: [u16; MAX_PARAMETERS],
    /// Quanti valori ci sono, compreso quello in corso.
    count: usize,
    /// Un bit per ogni valore che completa il precedente, separato da `:`.
    details: u32,
    /// `?`, `>`, `=` o `<` prima dei valori.
    pub(crate) mark: Option<u8>,
    intermediates: Texts,
    is_too_long: bool,
}

#[derive(Debug, Default)]
struct Texts {
    bytes: [u8; MAX_INTERMEDIATES],
    count: usize,
    is_too_long: bool,
}

impl Texts {
    fn push(&mut self, byte: u8) {
        match self.bytes.get_mut(self.count) {
            Some(target) => {
                *target = byte;
                self.count += 1;
            }
            None => self.is_too_long = true,
        }
    }

    fn get(&self) -> &[u8] {
        &self.bytes[..self.count]
    }
}

impl Sequence {
    fn start() -> Self {
        Self {
            count: 1,
            ..Self::default()
        }
    }

    fn digit(&mut self, digit: u8) {
        if !self.is_too_long {
            let value = &mut self.values[self.count - 1];
            *value = value.saturating_mul(10).saturating_add(digit.into());
        }
    }

    fn next(&mut self, is_detail: bool) {
        if self.count == MAX_PARAMETERS {
            self.is_too_long = true;
            return;
        }
        self.details |= u32::from(is_detail) << self.count;
        self.count += 1;
    }

    pub(crate) fn intermediates(&self) -> &[u8] {
        self.intermediates.get()
    }

    /// Il valore indicato, zero se manca.
    pub(crate) fn value(&self, index: usize) -> usize {
        self.values[..self.count]
            .get(index)
            .copied()
            .unwrap_or(0)
            .into()
    }

    /// Una quantità: zero e un valore assente valgono uno.
    pub(crate) fn amount(&self, index: usize) -> usize {
        self.value(index).max(1)
    }

    /// Ogni valore con quelli che lo completano.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &[u16]> {
        let mut start = 0;
        core::iter::from_fn(move || {
            if start >= self.count {
                return None;
            }
            let first = start;
            start += 1;
            while start < self.count && self.details & 1 << start != 0 {
                start += 1;
            }
            Some(&self.values[first..start])
        })
    }
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Text,
    Escape(Texts),
    Sequence(Sequence),
    /// Una sequenza errata: finisce come le altre, senza effetto.
    IgnoredSequence,
    Command,
    /// Testo per funzioni che non ci sono.
    IgnoredText,
}

#[derive(Debug, Default)]
pub(crate) struct Parser {
    state: State,
    text: Vec<u8>,
    is_text_too_long: bool,
    character: Decoder,
}

impl Parser {
    pub(crate) fn advance(&mut self, bytes: &[u8], actions: &mut impl Actions) {
        for &byte in bytes {
            self.receive(byte, actions);
        }
    }

    fn receive(&mut self, byte: u8, actions: &mut impl Actions) {
        if matches!(self.state, State::Text) {
            if self.character.is_empty() && byte.is_ascii_graphic() {
                actions.print(byte.into());
                return;
            }
            let is_taken = self.character.receive(byte, |character| {
                if !character.is_control() {
                    actions.print(character);
                }
            });
            if is_taken {
                return;
            }
        }
        match byte {
            CANCEL | SUBSTITUTE => {
                self.state = State::Text;
                return;
            }
            ESCAPE => {
                if matches!(self.state, State::Command) {
                    self.finish_command(actions);
                }
                self.state = State::Escape(Texts::default());
                return;
            }
            _ => {}
        }
        match &mut self.state {
            State::Text => match byte {
                0..=0x1f => actions.control(byte),
                DELETE => {}
                _ => actions.print(byte.into()),
            },
            State::Escape(intermediates) => match byte {
                0..=0x1f => actions.control(byte),
                0x20..=0x2f => intermediates.push(byte),
                b'[' if intermediates.count == 0 => self.state = State::Sequence(Sequence::start()),
                b']' if intermediates.count == 0 => {
                    self.text.clear();
                    self.is_text_too_long = false;
                    self.state = State::Command;
                }
                b'P' | b'X' | b'^' | b'_' if intermediates.count == 0 => {
                    self.state = State::IgnoredText;
                }
                0x30..=0x7e => {
                    if !intermediates.is_too_long {
                        actions.escape(intermediates.get(), byte);
                    }
                    self.state = State::Text;
                }
                _ => {}
            },
            State::Sequence(sequence) => {
                let has_intermediates = sequence.intermediates.count > 0;
                let is_empty = sequence.count == 1 && sequence.values[0] == 0;
                match byte {
                    0..=0x1f => actions.control(byte),
                    0x20..=0x2f => sequence.intermediates.push(byte),
                    b'0'..=b'9' if !has_intermediates => sequence.digit(byte - b'0'),
                    b';' | b':' if !has_intermediates => sequence.next(byte == b':'),
                    b'<'..=b'?' if !has_intermediates && is_empty && sequence.mark.is_none() => {
                        sequence.mark = Some(byte);
                    }
                    0x30..=0x3f => self.state = State::IgnoredSequence,
                    0x40..=0x7e => {
                        if !sequence.intermediates.is_too_long {
                            actions.sequence(sequence, byte);
                        }
                        self.state = State::Text;
                    }
                    _ => {}
                }
            }
            State::IgnoredSequence => match byte {
                0..=0x1f => actions.control(byte),
                0x40..=0x7e => self.state = State::Text,
                _ => {}
            },
            State::Command => match byte {
                BELL => {
                    self.finish_command(actions);
                    self.state = State::Text;
                }
                0..=0x1f => {}
                _ if self.text.len() < MAX_TEXT => self.text.push(byte),
                _ => self.is_text_too_long = true,
            },
            State::IgnoredText => {}
        }
    }

    fn finish_command(&mut self, actions: &mut impl Actions) {
        if !self.is_text_too_long {
            actions.command(&self.text);
        }
    }
}

/// Caratteri UTF-8, un byte alla volta.
#[derive(Debug, Default)]
struct Decoder {
    bytes: [u8; 4],
    count: usize,
}

impl Decoder {
    fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Falso se il byte non fa parte di un carattere di più byte: allora va trattato da solo.
    fn receive(&mut self, byte: u8, mut print: impl FnMut(char)) -> bool {
        if self.is_empty() && byte < 0x80 {
            return false;
        }
        self.bytes[self.count] = byte;
        self.count += 1;
        match core::str::from_utf8(&self.bytes[..self.count]) {
            Ok(text) => {
                text.chars().for_each(print);
                self.count = 0;
                true
            }
            // Mancano altri byte.
            Err(error) if error.error_len().is_none() => true,
            Err(_) => {
                print(char::REPLACEMENT_CHARACTER);
                let is_first = self.count == 1;
                self.count = 0;
                // Il byte che non continua il carattere precedente può iniziarne un altro.
                is_first || self.receive(byte, print)
            }
        }
    }
}
