use alloc::string::String;

/// Modifica richiesta al campo di testo attivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditCommand {
    Insert(char),
    Backspace,
    Delete,
    Left,
    Right,
    Start,
    End,
    /// Posizione in byte, per esempio dove si preme. Va al confine di un carattere.
    MoveTo(usize),
}

/// Contenuto di un campo di testo a riga singola. Il cursore è un indice di byte che cade
/// sempre sul confine di un carattere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    caret: usize,
}

impl TextEdit {
    /// Campo già compilato, con il cursore alla fine.
    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let caret = text.len();
        Self { text, caret }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn before_caret(&self) -> &str {
        &self.text[..self.caret]
    }

    pub fn apply(&mut self, command: EditCommand) {
        let previous = self.text[..self.caret]
            .char_indices()
            .next_back()
            .map(|(index, _)| index);
        let next = self.text[self.caret..]
            .chars()
            .next()
            .map(|character| self.caret + character.len_utf8());
        match command {
            EditCommand::Insert(character) if character.is_control() => {}
            EditCommand::Insert(character) => {
                self.text.insert(self.caret, character);
                self.caret += character.len_utf8();
            }
            EditCommand::Backspace => {
                if let Some(index) = previous {
                    self.text.remove(index);
                    self.caret = index;
                }
            }
            EditCommand::Delete => {
                if next.is_some() {
                    self.text.remove(self.caret);
                }
            }
            EditCommand::Left => self.caret = previous.unwrap_or(0),
            EditCommand::Right => self.caret = next.unwrap_or(self.caret),
            EditCommand::MoveTo(position) => {
                self.caret = self.text.floor_char_boundary(position);
            }
            EditCommand::Start => self.caret = 0,
            EditCommand::End => self.caret = self.text.len(),
        }
    }
}
