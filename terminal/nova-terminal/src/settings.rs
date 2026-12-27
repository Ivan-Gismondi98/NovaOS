//! Impostazioni di un terminale, nel formato `termios` di Linux.

/// Trattamento dei tasti.
pub mod input {
    pub const STRIP: u32 = 0o40;
    pub const LINE_BECOMES_RETURN: u32 = 0o100;
    pub const IGNORES_RETURN: u32 = 0o200;
    pub const RETURN_ENDS_LINE: u32 = 0o400;
    /// Ctrl+S ferma l'uscita e Ctrl+Q la riprende.
    pub const FLOW: u32 = 0o2000;
    pub const ANY_RESTARTS: u32 = 0o4000;
    pub const UTF8: u32 = 0o40000;
}

/// Trattamento di ciò che il programma scrive.
pub mod output {
    /// Senza questa le altre non valgono.
    pub const CHANGES: u32 = 0o1;
    pub const ADDS_RETURN: u32 = 0o4;
    pub const RETURN_BECOMES_LINE: u32 = 0o10;
    pub const NO_RETURN_AT_START: u32 = 0o20;
    pub const LINE_RETURNS: u32 = 0o40;
    pub const EXPANDS_TABS: u32 = 0o14000;
}

/// Righe, eco e segnali.
pub mod local {
    pub const SIGNALS: u32 = 0o1;
    /// Il programma legge righe intere, che l'utente può correggere.
    pub const CANONICAL: u32 = 0o2;
    pub const ECHO: u32 = 0o10;
    pub const ERASES: u32 = 0o20;
    pub const SHOWS_KILL: u32 = 0o40;
    pub const ALWAYS_SHOWS_LINE: u32 = 0o100;
    pub const KEEPS_AFTER_SIGNAL: u32 = 0o200;
    /// Un programma che scrive da un gruppo non in primo piano si sospende.
    pub const STOPS_BACKGROUND: u32 = 0o400;
    pub const SHOWS_CONTROLS: u32 = 0o1000;
    pub const PRINTS_ERASED: u32 = 0o2000;
    pub const ERASES_LINE: u32 = 0o4000;
    pub const EXTENDED: u32 = 0o100_000;
}

/// Posizione di ogni tasto in [`Settings::keys`](super::Settings::keys).
pub mod control {
    pub const INTERRUPT: usize = 0;
    pub const QUIT: usize = 1;
    pub const ERASE: usize = 2;
    pub const KILL: usize = 3;
    pub const END: usize = 4;
    /// Attesa massima tra due byte, in decimi di secondo.
    pub const TIME: usize = 5;
    /// Byte da attendere, quando non si leggono righe.
    pub const LEAST: usize = 6;
    pub const START: usize = 8;
    pub const PAUSE: usize = 9;
    pub const STOP: usize = 10;
    pub const LINE_END: usize = 11;
    pub const REPRINT: usize = 12;
    pub const ERASE_WORD: usize = 14;
    pub const LITERAL: usize = 15;
    pub const OTHER_LINE_END: usize = 16;
}

/// Tasti di controllo.
const KEYS: usize = 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Opzioni di ingresso, di uscita, della linea e locali.
    pub options: [u32; 4],
    pub line: u8,
    /// Tasti con un significato. Zero se nessuno.
    pub keys: [u8; KEYS],
}

impl Default for Settings {
    /// Quelle di Linux, con i caratteri in UTF-8.
    fn default() -> Self {
        /// 38400 baud, 8 bit, ricezione attiva: un terminale simulato le ignora, ma i programmi le leggono.
        const LINE: u32 = 0o277;
        let local = local::SIGNALS
            | local::CANONICAL
            | local::ECHO
            | local::ERASES
            | local::SHOWS_KILL
            | local::SHOWS_CONTROLS
            | local::ERASES_LINE
            | local::EXTENDED;
        let mut keys = [0; KEYS];
        for (key, value) in [
            (control::INTERRUPT, 3),
            (control::QUIT, 28),
            (control::ERASE, 127),
            (control::KILL, 21),
            (control::END, 4),
            (control::LEAST, 1),
            (control::START, 17),
            (control::PAUSE, 19),
            (control::STOP, 26),
            (control::REPRINT, 18),
            (13, 15),
            (control::ERASE_WORD, 23),
            (control::LITERAL, 22),
        ] {
            keys[key] = value;
        }
        Self {
            options: [
                input::RETURN_ENDS_LINE | input::FLOW | input::UTF8,
                output::CHANGES | output::ADDS_RETURN,
                LINE,
                local,
            ],
            line: 0,
            keys,
        }
    }
}

impl Settings {
    /// Byte della struttura `termios`.
    pub const LENGTH: usize = 36;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        for (target, word) in data.as_chunks_mut().0.iter_mut().zip(self.options) {
            *target = word.to_le_bytes();
        }
        data[16] = self.line;
        data[17..].copy_from_slice(&self.keys);
        data
    }

    #[must_use]
    pub fn decode(data: &[u8; Self::LENGTH]) -> Self {
        let mut settings = Self {
            options: [0; 4],
            line: data[16],
            keys: [0; KEYS],
        };
        for (option, word) in settings.options.iter_mut().zip(data.as_chunks().0) {
            *option = u32::from_le_bytes(*word);
        }
        settings.keys.copy_from_slice(&data[17..]);
        settings
    }

    /// Opzioni di [`local`].
    #[must_use]
    pub fn has(&self, option: u32) -> bool {
        self.options[3] & option != 0
    }

    pub(crate) fn has_input(&self, option: u32) -> bool {
        self.options[0] & option != 0
    }

    pub(crate) fn has_output(&self, option: u32) -> bool {
        self.options[1] & option != 0
    }

    /// Vero se il tasto ha questo significato.
    pub(crate) fn is(&self, key: usize, byte: u8) -> bool {
        byte != 0 && self.keys[key] == byte
    }

    /// Byte che devono esserci perché una lettura non attenda.
    pub(crate) fn least(&self) -> usize {
        if self.has(local::CANONICAL) || self.keys[control::TIME] != 0 {
            1
        } else {
            self.keys[control::LEAST].max(1).into()
        }
    }

    /// Quando non si leggono righe: se una lettura senza dati deve attendere, e per quanti decimi di secondo. Zero
    /// indica senza limite.
    #[must_use]
    pub fn patience(&self) -> Option<u8> {
        if self.has(local::CANONICAL) || self.keys[control::LEAST] != 0 {
            return Some(0);
        }
        Some(self.keys[control::TIME]).filter(|time| *time != 0)
    }
}

/// Dimensione della finestra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
    /// Larghezza e altezza in pixel, zero se non note.
    pub pixels: [u16; 2],
}

impl Size {
    /// Byte della struttura `winsize`.
    pub const LENGTH: usize = 8;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        let words = [self.rows, self.columns, self.pixels[0], self.pixels[1]];
        for (target, word) in data.as_chunks_mut().0.iter_mut().zip(words) {
            *target = word.to_le_bytes();
        }
        data
    }

    #[must_use]
    pub fn decode(data: &[u8; Self::LENGTH]) -> Self {
        let [a, b, c, d, e, f, g, h] = *data;
        let [rows, columns, width, height] =
            [[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes);
        Self {
            rows,
            columns,
            pixels: [width, height],
        }
    }
}
