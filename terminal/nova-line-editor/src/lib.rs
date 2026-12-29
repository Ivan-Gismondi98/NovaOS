//! Riga che l'utente scrive in una shell: si corregge in ogni punto e si richiama dalla cronologia.
//!
//! Riceve i byte di un terminale che non elabora i tasti e produce quelli da mostrare. Non chiama il sistema: chi lo usa
//! legge, scrive e decide che cosa fare di ogni [`Event`].

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod keys;
#[cfg(test)]
mod tests;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use unicode_width::UnicodeWidthChar;

use keys::{Key, Keys};

/// Righe conservate nella cronologia.
pub const HISTORY: usize = 1000;
/// Byte di una riga, comprese quelle incollate.
const MAX_LENGTH: usize = 64 * 1024;

/// Ciò che chi usa la riga deve decidere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Invio: [`Editor::accept`] se la riga è completa, altrimenti [`Editor::continue_line`].
    Enter,
    /// Ctrl+C: la riga è già stata abbandonata.
    Interrupted,
    /// Ctrl+D su una riga vuota.
    End,
    /// Tab: [`Editor::replace`] con ciò che si può completare.
    Complete,
}

/// Una parte di ciò che si vede: riga e colonna dall'inizio del testo che precede la riga da scrivere.
type Place = (usize, usize);

pub struct Editor {
    columns: usize,
    prompt: String,
    text: Vec<char>,
    cursor: usize,
    /// Dov'è il cursore sullo schermo.
    place: Place,
    keys: Keys,
    history: Vec<String>,
    /// Riga della cronologia mostrata. Se è la lunghezza della cronologia, quella nuova.
    index: usize,
    /// La riga nuova, mentre se ne mostra una della cronologia.
    draft: Vec<char>,
    /// Ultimo testo tolto con Ctrl+K, Ctrl+U o Ctrl+W.
    removed: Vec<char>,
    output: String,
}

impl Editor {
    /// `history` va dalla riga più vecchia.
    #[must_use]
    pub fn new(columns: usize, history: Vec<String>) -> Self {
        let mut editor = Self {
            columns: columns.max(2),
            prompt: String::new(),
            text: Vec::new(),
            cursor: 0,
            place: (0, 0),
            keys: Keys::default(),
            history,
            index: 0,
            draft: Vec::new(),
            removed: Vec::new(),
            output: String::new(),
        };
        editor.limit_history();
        editor
    }

    /// Comincia una riga, dopo `prompt`. Se `follows_output` potrebbe esserci altro testo sulla riga del cursore: allora
    /// comincia da quella dopo.
    pub fn start(&mut self, prompt: &str, follows_output: bool) {
        // Tante celle quante ne ha una riga: se il cursore non è all'inizio va a capo, altrimenti resta dov'è.
        if follows_output {
            self.output.extend((0..self.columns).map(|_| ' '));
            self.output.push('\r');
        }
        // Il testo incollato si distingue da quello scritto: un Invio incollato non esegue nulla.
        self.output += "\x1b[?2004h";
        self.prompt = prompt.into();
        self.text.clear();
        self.cursor = 0;
        self.place = (0, 0);
        self.index = self.history.len();
        self.draft.clear();
        self.draw();
    }

    /// Byte da mostrare.
    pub fn take_output(&mut self) -> String {
        core::mem::take(&mut self.output)
    }

    /// La riga, e la posizione in byte del cursore.
    #[must_use]
    pub fn line(&self) -> (String, usize) {
        let before: String = self.text[..self.cursor].iter().collect();
        (self.text.iter().collect(), before.len())
    }

    #[must_use]
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// Un byte dei tasti.
    pub fn feed(&mut self, byte: u8) -> Option<Event> {
        let key = self.keys.feed(byte)?;
        self.press(key)
    }

    /// Conclude la riga e la restituisce.
    pub fn accept(&mut self) -> String {
        self.leave();
        self.text.iter().collect()
    }

    /// La riga è incompleta: va avanti nella successiva.
    pub fn continue_line(&mut self) {
        self.cursor = self.text.len();
        self.insert('\n');
        self.draw();
    }

    /// Aggiunge una riga alla cronologia. Falso se è vuota, uguale alla precedente o comincia con uno spazio, che serve a
    /// non conservarla.
    pub fn remember(&mut self, line: &str) -> bool {
        let is_last = self.history.last().is_some_and(|last| last == line);
        if line.trim().is_empty() || line.starts_with(' ') || is_last {
            return false;
        }
        self.history.push(line.into());
        self.limit_history();
        true
    }

    /// Sostituisce i byte da `start` al cursore, per completare una parola.
    pub fn replace(&mut self, start: usize, text: &str) {
        let mut bytes = 0;
        let first = self.text.iter().position(|character| {
            let is_first = bytes >= start;
            bytes += character.len_utf8();
            is_first
        });
        let first = first.unwrap_or(self.text.len()).min(self.cursor);
        let new: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        let count = new.len();
        self.text.splice(first..self.cursor, new);
        self.cursor = first + count;
        self.draw();
    }

    /// Mostra delle proposte sotto alla riga, che poi ricompare.
    pub fn propose<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        let names: Vec<String> = names
            .map(|name| name.chars().filter(|c| !c.is_control()).collect())
            .collect();
        self.move_to_end();
        self.output += "\r\n";
        let widest = names.iter().map(|name| width(name)).max().unwrap_or(0) + 2;
        let count = (self.columns / widest).max(1);
        for row in names.chunks(count) {
            for (index, name) in row.iter().enumerate() {
                self.output += name;
                if index + 1 < row.len() {
                    let space = widest - width(name);
                    self.output.extend((0..space).map(|_| ' '));
                }
            }
            self.output += "\r\n";
        }
        self.place = (0, 0);
        self.draw();
    }

    /// La finestra ha un'altra larghezza.
    pub fn resize(&mut self, columns: usize) {
        let columns = columns.max(2);
        if columns != self.columns {
            self.columns = columns;
            self.draw();
        }
    }

    fn limit_history(&mut self) {
        let extra = self.history.len().saturating_sub(HISTORY);
        self.history.drain(..extra);
    }

    fn press(&mut self, key: Key) -> Option<Event> {
        match key {
            Key::Character(character) => self.insert(character),
            // Un Invio incollato va a capo, senza eseguire.
            Key::Pasted('\r' | '\n') => self.insert('\n'),
            Key::Pasted(character) => self.insert(character),
            Key::PasteEnd => {}
            Key::Enter => return Some(Event::Enter),
            Key::Complete => return Some(Event::Complete),
            Key::Interrupt => {
                self.move_to_end();
                self.output += "^C";
                self.text.clear();
                self.cursor = 0;
                self.output += "\x1b[?2004l\r\n";
                return Some(Event::Interrupted);
            }
            Key::DeleteOrEnd if self.text.is_empty() => {
                self.leave();
                return Some(Event::End);
            }
            Key::DeleteOrEnd | Key::Delete => {
                if self.cursor < self.text.len() {
                    self.text.remove(self.cursor);
                }
            }
            Key::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.cursor);
                }
            }
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(self.text.len()),
            Key::WordLeft => self.cursor = self.word_start(),
            Key::WordRight => self.cursor = self.word_end(),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Previous => self.recall(self.index.checked_sub(1)),
            Key::Next => self.recall(Some(self.index + 1)),
            Key::RemoveToEnd => self.remove(self.cursor, self.text.len()),
            Key::RemoveToStart => self.remove(0, self.cursor),
            Key::RemoveWord => self.remove(self.word_start(), self.cursor),
            Key::PutBack => {
                for character in self.removed.clone() {
                    self.insert(character);
                }
            }
            Key::Clear => {
                self.output += "\x1b[H\x1b[2J";
                self.place = (0, 0);
            }
        }
        // Mentre arriva un testo incollato si disegna una volta sola, alla fine.
        if !matches!(key, Key::Pasted(_)) {
            self.draw();
        }
        None
    }

    fn insert(&mut self, character: char) {
        // Un carattere di controllo cambierebbe ciò che si vede.
        let is_shown = !character.is_control() || character == '\n';
        if is_shown && self.text.len() < MAX_LENGTH {
            self.text.insert(self.cursor, character);
            self.cursor += 1;
        }
    }

    fn remove(&mut self, start: usize, end: usize) {
        if start < end {
            self.removed = self.text.drain(start..end).collect();
            self.cursor = start;
        }
    }

    fn word_start(&self) -> usize {
        let before = &self.text[..self.cursor];
        let is_space = |character: &char| character.is_whitespace();
        let last = before.iter().rposition(|character| !is_space(character));
        let Some(last) = last else { return 0 };
        before[..last]
            .iter()
            .rposition(is_space)
            .map_or(0, |space| space + 1)
    }

    fn word_end(&self) -> usize {
        let after = self.text[self.cursor..].iter();
        let spaces = after.clone().take_while(|c| c.is_whitespace()).count();
        let word = after.skip(spaces).take_while(|c| !c.is_whitespace());
        self.cursor + spaces + word.count()
    }

    fn recall(&mut self, index: Option<usize>) {
        let Some(index) = index.filter(|index| *index <= self.history.len()) else {
            return;
        };
        if self.index == self.history.len() {
            self.draft = core::mem::take(&mut self.text);
        }
        self.text = match self.history.get(index) {
            Some(line) => line.chars().collect(),
            None => core::mem::take(&mut self.draft),
        };
        self.index = index;
        self.cursor = self.text.len();
    }

    /// Porta il cursore dopo l'ultimo carattere.
    fn move_to_end(&mut self) {
        if self.cursor != self.text.len() {
            self.cursor = self.text.len();
            self.draw();
        }
    }

    /// Lascia la riga sullo schermo e va a capo.
    fn leave(&mut self) {
        self.move_to_end();
        self.output += "\x1b[?2004l\r\n";
    }

    /// Ridisegna tutto: una riga è breve, e così ciò che si vede è sempre giusto.
    fn draw(&mut self) {
        if self.place.0 > 0 {
            self.output += &format!("\x1b[{}A", self.place.0);
        }
        self.output += "\r\x1b[J";
        self.output += &self.prompt;
        let mut place = self.prompt_end();
        let mut cursor = place;
        for (index, character) in self.text.iter().enumerate() {
            if index == self.cursor {
                cursor = place;
            }
            if *character == '\n' {
                self.output += "\r\n";
            } else {
                self.output.push(*character);
            }
            place = self.after(place, *character);
        }
        if self.cursor == self.text.len() {
            cursor = place;
        }
        // Una riga piena: il terminale va a capo solo con il carattere successivo.
        let full = |(row, column): Place| {
            if column == self.columns {
                (row + 1, 0)
            } else {
                (row, column)
            }
        };
        if place.1 == self.columns {
            self.output += "\r\n";
        }
        let (last, cursor) = (full(place), full(cursor));
        if last.0 > cursor.0 {
            self.output += &format!("\x1b[{}A", last.0 - cursor.0);
        }
        self.output.push('\r');
        if cursor.1 > 0 {
            self.output += &format!("\x1b[{}C", cursor.1);
        }
        self.place = cursor;
    }

    fn prompt_end(&self) -> Place {
        let mut place = (0, 0);
        let mut characters = self.prompt.chars();
        while let Some(character) = characters.next() {
            match character {
                // Un colore: finisce con una lettera e non occupa spazio.
                '\x1b' => {
                    let _ = characters
                        .by_ref()
                        .find(|character| character.is_ascii_alphabetic());
                }
                _ => place = self.after(place, character),
            }
        }
        place
    }

    /// Dove si trova il cursore dopo un carattere.
    fn after(&self, (row, column): Place, character: char) -> Place {
        let width = character.width().unwrap_or(0);
        match character {
            '\n' => (row + 1, 0),
            _ if column + width > self.columns => (row + 1, width),
            _ => (row, column + width),
        }
    }
}

fn width(text: &str) -> usize {
    text.chars().filter_map(UnicodeWidthChar::width).sum()
}
