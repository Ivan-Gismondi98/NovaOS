//! Una shell finta per RustyTerminal: scrive ciò che scriverebbero quella vera e i programmi che `tools/nova-dev` mette
//! nell'applicazione.

use rusty_terminal::{Ending, Program};

/// Chiede anche di distinguere il testo incollato, che la shell mette in evidenza fino al tasto successivo.
const PROMPT: &str = "\x1b[?2004hpronto> ";
/// Lo mostra il programma `colori`.
const COLORS: &str = include_str!("terminale/colori.txt");

#[derive(Default)]
pub(crate) struct Shell {
    has_started: bool,
    shown: String,
    line: String,
    /// Il testo incollato è ancora in evidenza.
    has_marks: bool,
    /// `attesa` ripete ogni riga finché non viene interrotto.
    is_waiting: bool,
    ending: Option<Ending>,
    /// L'utente ha concesso la rete all'applicazione.
    has_network: bool,
}

impl Shell {
    pub(crate) fn new(has_network: bool) -> Self {
        Self {
            has_network,
            ..Self::default()
        }
    }

    fn enter(&mut self) {
        if std::mem::take(&mut self.has_marks) {
            self.shown += &format!("\r{PROMPT}{}", self.line);
        }
        self.shown += "\x1b[?2004l\r\n";
        let line = std::mem::take(&mut self.line);
        if self.is_waiting {
            self.shown += &format!("{line}\r\n");
            return;
        }
        match line.as_str() {
            "colori" => self.shown += &COLORS.replace('\n', "\r\n"),
            "memoria" => self.shown += "300 MiB scritti\r\n",
            "versioni" => self.shown += "Prima nota\r\n",
            "rete" if self.has_network => self.shown += "Rete concessa: ciao\r\n",
            "rete" => self.shown += "Rete negata\r\n",
            "attesa" => {
                self.shown += "In attesa\r\n";
                self.is_waiting = true;
                return;
            }
            "exit" => {
                self.shown += "exit\r\n";
                self.ending = Some(Ending::Exited(0));
                return;
            }
            "exec errore" => {
                self.shown += "Qualcosa non va\r\n";
                self.ending = Some(Ending::Exited(3));
                return;
            }
            _ => {
                let word = line.split(' ').next().unwrap_or_default();
                self.shown += &format!("bash: {word}: command not found\r\n");
            }
        }
        self.shown += PROMPT;
    }
}

impl Program for Shell {
    fn take_shown(&mut self) -> Vec<u8> {
        if !self.has_started {
            self.has_started = true;
            self.shown += PROMPT;
        }
        std::mem::take(&mut self.shown).into_bytes()
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        if let Some(pasted) = text.strip_prefix("\x1b[200~") {
            let pasted = pasted.trim_end_matches("\x1b[201~");
            self.shown += &format!("\x1b[7m{pasted}\x1b[27m");
            self.line += pasted;
            self.has_marks = true;
            return;
        }
        for character in text.chars() {
            match character {
                '\r' => self.enter(),
                '\x03' => {
                    self.is_waiting = false;
                    self.line.clear();
                    self.shown += "^C\r\n";
                    self.shown += PROMPT;
                }
                _ => {
                    self.line.push(character);
                    self.shown.push(character);
                }
            }
        }
    }

    fn resize(&mut self, _rows: usize, _columns: usize, _pixels: (u16, u16)) {}

    fn ending(&mut self) -> Option<Ending> {
        self.ending
    }

    fn is_busy(&self) -> bool {
        self.is_waiting
    }

    fn hang_up(&mut self) {}
}
