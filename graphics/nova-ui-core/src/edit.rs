use alloc::string::String;
use core::ops::Range;

use crate::text::is_rtl;

/// Dove va il cursore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    /// Inizio della parola a sinistra. In un testo da destra a sinistra, la fine di quella dopo.
    PreviousWord,
    /// Fine della parola a destra. In un testo da destra a sinistra, l'inizio di quella prima.
    NextWord,
    Start,
    End,
    /// Posizione in byte, per esempio dove si preme. Va al confine di un carattere.
    To(usize),
}

/// Modifica richiesta al campo di testo attivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    /// Sostituisce ciò che è selezionato.
    Insert(char),
    /// Senza una selezione elimina il carattere prima del cursore.
    Backspace,
    /// Senza una selezione elimina il carattere dopo il cursore.
    Delete,
    Move(Motion),
    /// Sposta solo il cursore: la selezione comincia dov'era.
    Select(Motion),
    /// La parola in questa posizione.
    SelectWord(usize),
    SelectAll,
}

/// Contenuto di un campo di testo a riga singola. Il cursore è un indice di byte che cade
/// sempre sul confine di un carattere.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    caret: usize,
    /// Altro estremo della selezione. Senza selezione coincide con il cursore.
    anchor: usize,
    is_secret: bool,
}

/// Disegnato al posto di ogni carattere di un campo segreto.
const HIDDEN: char = '•';

impl core::fmt::Debug for TextEdit {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("TextEdit")
            .field("text", &self.shown())
            .field("caret", &self.caret)
            .finish_non_exhaustive()
    }
}

impl TextEdit {
    /// Campo già compilato, con il cursore alla fine.
    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let caret = text.len();
        Self {
            text,
            caret,
            anchor: caret,
            is_secret: false,
        }
    }

    /// Campo per una password: sullo schermo e nella descrizione per le tecnologie assistive ogni carattere è un punto.
    pub fn secret() -> Self {
        Self {
            is_secret: true,
            ..Self::default()
        }
    }

    pub fn is_secret(&self) -> bool {
        self.is_secret
    }

    /// Ciò che si vede.
    pub fn shown(&self) -> String {
        self.show(&self.text)
    }

    /// Dove cadono il cursore e l'altro estremo della selezione in ciò che si vede.
    pub(crate) fn shown_ends(&self) -> [usize; 2] {
        [self.caret, self.anchor].map(|end| self.show(&self.text[..end]).len())
    }

    /// Ciò che si vede si scrive da destra a sinistra.
    pub(crate) fn is_rtl(&self) -> bool {
        !self.is_secret && is_rtl(&self.text)
    }

    fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Testo selezionato, vuoto se non ce n'è.
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    fn show(&self, text: &str) -> String {
        if self.is_secret {
            text.chars().map(|_| HIDDEN).collect()
        } else {
            text.into()
        }
    }

    /// Posizione nel testo di una posizione in ciò che si vede.
    pub(crate) fn actual_position(&self, position: usize) -> usize {
        if !self.is_secret {
            return position;
        }
        let count = position / HIDDEN.len_utf8();
        let mut characters = self.text.char_indices();
        characters
            .nth(count)
            .map_or(self.text.len(), |(index, _)| index)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn before_caret(&self) -> &str {
        &self.text[..self.caret]
    }

    /// Le frecce seguono ciò che si vede: in un testo da destra a sinistra quella a sinistra va avanti.
    fn target(&self, motion: Motion) -> usize {
        self.logical(match motion {
            _ if !self.is_rtl() => motion,
            Motion::Left => Motion::Right,
            Motion::Right => Motion::Left,
            Motion::PreviousWord => Motion::NextWord,
            Motion::NextWord => Motion::PreviousWord,
            other => other,
        })
    }

    /// Come [`Self::target`], ma sinistra vuol dire prima nel testo e destra dopo.
    fn logical(&self, motion: Motion) -> usize {
        let (before, after) = self.text.split_at(self.caret);
        // In un campo segreto gli spazi non si vedono, e fermarsi lì li rivelerebbe.
        let is_word = |character: char| character.is_alphanumeric() || self.is_secret;
        match motion {
            Motion::Left => before.char_indices().next_back().map_or(0, |(i, _)| i),
            Motion::Right => self.caret + after.chars().next().map_or(0, char::len_utf8),
            Motion::PreviousWord => {
                let word = before.trim_end_matches(|character| !is_word(character));
                word.trim_end_matches(is_word).len()
            }
            Motion::NextWord => {
                let word = after.trim_start_matches(|character| !is_word(character));
                self.text.len() - word.trim_start_matches(is_word).len()
            }
            Motion::Start => 0,
            Motion::End => self.text.len(),
            Motion::To(position) => self.text.floor_char_boundary(position),
        }
    }

    pub fn apply(&mut self, command: EditCommand) {
        let selection = self.selection();
        match command {
            EditCommand::Insert(character) if character.is_control() => {}
            EditCommand::Insert(character) => {
                let start = selection.start;
                self.text.replace_range(selection, "");
                self.text.insert(start, character);
                self.place(start + character.len_utf8());
            }
            EditCommand::Backspace | EditCommand::Delete => {
                let range = if !selection.is_empty() {
                    selection
                } else if command == EditCommand::Backspace {
                    self.logical(Motion::Left)..self.caret
                } else {
                    self.caret..self.logical(Motion::Right)
                };
                let start = range.start;
                self.text.replace_range(range, "");
                self.place(start);
            }
            // Con una selezione le frecce portano al suo estremo.
            EditCommand::Move(motion @ (Motion::Left | Motion::Right)) if !selection.is_empty() => {
                let is_start = (motion == Motion::Left) != self.is_rtl();
                self.place(if is_start {
                    selection.start
                } else {
                    selection.end
                });
            }
            EditCommand::Move(motion) => self.place(self.target(motion)),
            EditCommand::Select(motion) => self.caret = self.target(motion),
            EditCommand::SelectWord(position) => {
                self.place(self.text.floor_char_boundary(position));
                self.place(self.logical(Motion::NextWord));
                self.caret = self.logical(Motion::PreviousWord);
                core::mem::swap(&mut self.caret, &mut self.anchor);
            }
            EditCommand::SelectAll => {
                self.anchor = 0;
                self.caret = self.text.len();
            }
        }
    }

    /// Cursore senza selezione.
    fn place(&mut self, position: usize) {
        self.caret = position;
        self.anchor = position;
    }
}
