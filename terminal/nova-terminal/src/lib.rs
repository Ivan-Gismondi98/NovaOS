//! Regole di un terminale, tra i tasti premuti e il programma che li legge.
//!
//! Riga scritta e corretta, eco, segnali come Ctrl+C e trasformazione di ciò che il programma scrive. Sono quelle di
//! Linux, perché i programmi che usano un terminale ci contano nei dettagli. Il confronto con un terminale vero è in
//! `tests/linux.rs`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod columns;
mod settings;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use columns::Columns;
pub use settings::{Settings, Size, control, input, local, output};

/// Byte che il programma non ha ancora letto. Quelli in più si perdono, come su Linux.
pub const MAX_INPUT: usize = 4096;

/// Segnale da inviare al gruppo di processi in primo piano.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Interrupt,
    Quit,
    /// Il programma deve sospendersi.
    Stop,
}

/// Un byte scritto dall'utente.
#[derive(Clone, Copy, Debug)]
struct Typed {
    byte: u8,
    end: End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    No,
    /// Ultimo della riga.
    Line,
    /// Fine dei dati: conclude la riga, ma il programma non lo riceve.
    Data,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Erase {
    Character,
    Word,
    Line,
}

/// Stato di un terminale.
#[derive(Debug, Default)]
pub struct Terminal {
    settings: Settings,
    typed: VecDeque<Typed>,
    /// Quanti byte di `typed` appartengono a righe concluse.
    complete: usize,
    /// Il prossimo tasto vale per ciò che è, anche se ha un significato.
    is_literal: bool,
    /// Mostra i caratteri cancellati tra barre, per i terminali che stampano su carta.
    is_erasing: bool,
    /// Ctrl+S: l'uscita attende.
    is_paused: bool,
    columns: Columns,
    shown: Vec<u8>,
    /// Le colonne dopo l'ultimo [`Self::take_shown`].
    taken: Columns,
}

/// Come la tabella dei caratteri di Linux, che è quella di Latin-1.
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0xc0 && byte != 0xd7 && byte != 0xf7
}

/// Secondo byte, o uno dei successivi, di un carattere UTF-8.
fn is_continuation(byte: u8) -> bool {
    byte & 0xc0 == 0x80
}

impl Terminal {
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn set(&mut self, settings: Settings) {
        let was_canonical = self.settings.has(local::CANONICAL);
        self.settings = settings;
        if was_canonical != settings.has(local::CANONICAL) {
            // Ciò che era già scritto diventa una riga conclusa, oppure byte come gli altri.
            for typed in &mut self.typed {
                typed.end = End::No;
            }
            self.complete = 0;
            if !was_canonical && let Some(last) = self.typed.back_mut() {
                last.end = End::Line;
                self.complete = self.typed.len();
            }
            self.is_erasing = false;
            self.is_literal = false;
        }
        if !settings.has_input(input::FLOW) {
            self.is_paused = false;
        }
    }

    /// Dimentica ciò che l'utente ha scritto e il programma non ha letto.
    pub fn discard_input(&mut self) {
        self.typed.clear();
        self.complete = 0;
        self.is_erasing = false;
        self.is_literal = false;
    }

    /// Tasti premuti, come byte. `signal` riceve i segnali, nell'ordine.
    pub fn type_bytes(&mut self, bytes: &[u8], mut signal: impl FnMut(Signal)) {
        for byte in bytes {
            self.type_byte(*byte, &mut signal);
        }
    }

    /// Ciò che il programma scrive. Vedere [`Self::take_shown`].
    pub fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.columns.write(*byte, &self.settings, &mut self.shown);
        }
    }

    /// L'utente ha chiesto di fermare l'uscita: ciò che il programma scrive deve attendere.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// Byte da mostrare: eco e uscita del programma, già trasformati.
    pub fn take_shown(&mut self) -> Vec<u8> {
        self.taken = self.columns;
        core::mem::take(&mut self.shown)
    }

    /// Byte che il programma può leggere.
    #[must_use]
    pub fn available(&self) -> usize {
        let ready = self.typed.iter().take(self.ready());
        ready.filter(|typed| typed.end != End::Data).count()
    }

    fn ready(&self) -> usize {
        if self.settings.has(local::CANONICAL) {
            self.complete
        } else {
            self.typed.len()
        }
    }

    /// Byte che si possono ancora scrivere senza perderli: per un testo lungo conviene attendere. In una riga già troppo
    /// lunga non se ne libererebbero, e non c'è un limite.
    #[must_use]
    pub fn room(&self) -> usize {
        if self.settings.has(local::CANONICAL) && self.complete == 0 {
            return usize::MAX;
        }
        (MAX_INPUT - 1).saturating_sub(self.typed.len())
    }

    /// Una lettura di `length` byte non deve attendere.
    #[must_use]
    pub fn is_readable(&self, length: usize) -> bool {
        self.ready() >= self.settings.least().min(length)
    }

    /// Legge come `read`: una riga alla volta, oppure ciò che c'è, anche se il programma ne attende di più. Zero byte
    /// indicano la fine dei dati, `None` che non c'è nulla.
    pub fn read(&mut self, target: &mut [u8]) -> Option<usize> {
        if !self.settings.has(local::CANONICAL) {
            if self.typed.is_empty() {
                return None;
            }
            let count = self.typed.len().min(target.len());
            for (target, typed) in target.iter_mut().zip(self.typed.drain(..count)) {
                *target = typed.byte;
            }
            return Some(count);
        }
        if self.complete == 0 {
            return None;
        }
        let mut count = 0;
        while count < target.len() {
            let Some(typed) = self.next() else {
                break;
            };
            if typed.end == End::Data {
                return Some(count);
            }
            target[count] = typed.byte;
            count += 1;
            if typed.end == End::Line {
                return Some(count);
            }
        }
        // La fine dei dati subito dopo l'ultimo byte richiesto non deve sembrare un'altra lettura vuota.
        if self.complete > 0 && (self.typed.front()).is_some_and(|typed| typed.end == End::Data) {
            self.next();
        }
        Some(count)
    }

    fn next(&mut self) -> Option<Typed> {
        self.complete = self.complete.checked_sub(1)?;
        self.typed.pop_front()
    }

    /// Byte della riga che l'utente sta scrivendo.
    fn line_length(&self) -> usize {
        self.typed.len() - self.complete
    }

    fn has(&self, option: u32) -> bool {
        self.settings.has(option)
    }

    fn type_byte(&mut self, mut byte: u8, signal: &mut impl FnMut(Signal)) {
        let settings = self.settings;
        if settings.has_input(input::STRIP) {
            byte &= 0x7f;
        }
        if core::mem::take(&mut self.is_literal) {
            self.add_shown(byte);
            return;
        }
        let is_extended = settings.has(local::EXTENDED);
        if settings.has_input(input::FLOW) {
            if settings.is(control::START, byte) {
                self.is_paused = false;
                return;
            }
            if settings.is(control::PAUSE, byte) {
                self.is_paused = true;
                return;
            }
            if settings.has_input(input::ANY_RESTARTS) {
                self.is_paused = false;
            }
        }
        if settings.has(local::SIGNALS) {
            let signals = [
                (control::INTERRUPT, Signal::Interrupt),
                (control::QUIT, Signal::Quit),
                (control::STOP, Signal::Stop),
            ];
            let found = signals.into_iter().find(|(key, _)| settings.is(*key, byte));
            if let Some((_, found)) = found {
                if !settings.has(local::KEEPS_AFTER_SIGNAL) {
                    self.discard_input();
                    // L'eco non ancora mostrata si perde.
                    self.shown.clear();
                    self.columns = self.taken;
                }
                signal(found);
                if settings.has_input(input::FLOW) {
                    self.is_paused = false;
                }
                if settings.has(local::ECHO) {
                    self.show(byte);
                }
                return;
            }
        }
        match byte {
            b'\r' if settings.has_input(input::IGNORES_RETURN) => return,
            b'\r' if settings.has_input(input::RETURN_ENDS_LINE) => {
                byte = b'\n';
                if !settings.has(local::CANONICAL) {
                    // Il tasto Invio, a differenza di Ctrl+J, si vede sempre come una nuova riga.
                    if settings.has(local::ECHO) {
                        self.finish_erasing();
                        self.show_raw(b"\n");
                    }
                    self.add(byte);
                    return;
                }
            }
            b'\n' if settings.has_input(input::LINE_BECOMES_RETURN) => byte = b'\r',
            _ => {}
        }
        if !settings.has(local::CANONICAL) {
            self.add_shown(byte);
            return;
        }
        if settings.is(control::ERASE, byte) {
            self.erase(Erase::Character);
        } else if settings.is(control::KILL, byte) {
            self.erase(Erase::Line);
        } else if is_extended && settings.is(control::ERASE_WORD, byte) {
            self.erase(Erase::Word);
        } else if is_extended && settings.is(control::LITERAL, byte) {
            self.is_literal = true;
            if settings.has(local::ECHO) {
                self.finish_erasing();
                if settings.has(local::SHOWS_CONTROLS) {
                    self.show_raw(b"^\x08");
                }
            }
        } else if is_extended && settings.has(local::ECHO) && settings.is(control::REPRINT, byte) {
            self.finish_erasing();
            self.show(byte);
            self.show_raw(b"\n");
            for index in self.complete..self.typed.len() {
                self.show(self.typed[index].byte);
            }
        } else if byte == b'\n' {
            if settings.has(local::ECHO) || settings.has(local::ALWAYS_SHOWS_LINE) {
                self.show_raw(b"\n");
            }
            self.end_line(byte, End::Line);
        } else if settings.is(control::END, byte) {
            self.end_line(0, End::Data);
        } else if settings.is(control::LINE_END, byte)
            || is_extended && settings.is(control::OTHER_LINE_END, byte)
        {
            if settings.has(local::ECHO) {
                self.start_line();
                self.show(byte);
            }
            self.end_line(byte, End::Line);
        } else {
            self.add_shown(byte);
        }
    }

    fn end_line(&mut self, byte: u8, end: End) {
        // Il programma non legge: anche le righe vuote occupano posto.
        if self.typed.len() >= MAX_INPUT {
            return;
        }
        self.typed.push_back(Typed { byte, end });
        self.complete = self.typed.len();
    }

    /// Un byte senza significati, con la sua eco.
    fn add_shown(&mut self, byte: u8) {
        if self.has(local::ECHO) {
            self.finish_erasing();
            self.start_line();
            self.show(byte);
        }
        self.add(byte);
    }

    fn add(&mut self, byte: u8) {
        // Resta il posto per concludere la riga.
        if self.typed.len() < MAX_INPUT - 1 {
            self.typed.push_back(Typed { byte, end: End::No });
        }
    }

    /// Ricorda dove inizia la riga sullo schermo: serve a cancellare le tabulazioni.
    fn start_line(&mut self) {
        if self.line_length() == 0 {
            self.columns.start_line();
        }
    }

    fn show_raw(&mut self, bytes: &[u8]) {
        self.write(bytes);
    }

    /// Eco di un tasto. Quelli di controllo compaiono come `^C`.
    fn show(&mut self, byte: u8) {
        if self.has(local::SHOWS_CONTROLS) && byte.is_ascii_control() && byte != b'\t' {
            self.columns.show_control(byte, &mut self.shown);
        } else {
            self.show_raw(&[byte]);
        }
    }

    fn finish_erasing(&mut self) {
        if core::mem::take(&mut self.is_erasing) {
            self.show_raw(b"/");
        }
    }

    fn erase(&mut self, kind: Erase) {
        if self.line_length() == 0 {
            return;
        }
        let shows = self.has(local::ECHO);
        if kind == Erase::Line {
            let is_visual = [local::ERASES, local::SHOWS_KILL, local::ERASES_LINE]
                .into_iter()
                .all(|option| self.has(option));
            if !(shows && is_visual) {
                self.typed.truncate(self.complete);
                if shows {
                    self.finish_erasing();
                    self.show(self.settings.keys[control::KILL]);
                    if self.has(local::SHOWS_KILL) {
                        self.show_raw(b"\n");
                    }
                }
                return;
            }
        }
        let mut has_word = false;
        while self.line_length() > 0 {
            let mut start = self.typed.len();
            let first = loop {
                start -= 1;
                let byte = self.typed[start].byte;
                let continues = self.settings.has_input(input::UTF8) && is_continuation(byte);
                if !continues {
                    break Some(byte);
                }
                if start == self.complete {
                    break None;
                }
            };
            // Mai solo una parte di un carattere.
            let Some(first) = first else {
                break;
            };
            if kind == Erase::Word {
                if is_word(first) {
                    has_word = true;
                } else if has_word {
                    break;
                }
            }
            let erased: Vec<u8> = self.typed.drain(start..).map(|typed| typed.byte).collect();
            if shows {
                self.show_erased(kind, first, &erased[1..]);
            }
            if kind == Erase::Character {
                break;
            }
        }
        if shows && self.line_length() == 0 {
            self.finish_erasing();
        }
    }

    fn show_erased(&mut self, kind: Erase, first: u8, others: &[u8]) {
        let shows_controls = self.has(local::SHOWS_CONTROLS);
        if self.has(local::PRINTS_ERASED) {
            if !self.is_erasing {
                self.show_raw(b"\\");
                self.is_erasing = true;
            }
            self.show(first);
            for byte in others {
                self.show_raw(&[*byte]);
                self.columns.move_back();
            }
        } else if kind == Erase::Character && !self.has(local::ERASES) {
            self.show(self.settings.keys[control::ERASE]);
        } else if first == b'\t' {
            let mut width = 0;
            let mut follows_tab = false;
            for index in (self.complete..self.typed.len()).rev() {
                let byte = self.typed[index].byte;
                if byte == b'\t' {
                    follows_tab = true;
                    break;
                } else if byte.is_ascii_control() {
                    width += if shows_controls { 2 } else { 0 };
                } else if !(self.settings.has_input(input::UTF8) && is_continuation(byte)) {
                    width += 1;
                }
            }
            self.columns.erase_tab(width, follows_tab, &mut self.shown);
        } else {
            let is_control = first.is_ascii_control();
            for _ in 0..usize::from(!is_control || shows_controls)
                + usize::from(is_control && shows_controls)
            {
                self.show_raw(b"\x08 \x08");
            }
        }
    }
}
