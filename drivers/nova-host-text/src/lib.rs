//! Testo scambiato con il computer che ospita NOVA OS in una macchina virtuale, per condividere gli appunti.
//!
//! Sulla porta seriale passa una riga per messaggio. Un testo ha `\n` al posto degli a capo e `\\` al posto delle barre
//! inverse, quindi dopo dati errati o un riavvio si riparte dalla riga successiva. NOVA OS invia:
//!
//! - `copia TESTO\.`: l'utente ha copiato qualcosa in NOVA OS;
//! - `visto`: ha copiato una password, che non esce. Ciò che l'altro computer aveva negli appunti è più vecchio;
//! - `chiedi NUMERO`: l'utente sta incollando.
//!
//! All'ultimo l'altro computer risponde `testo NUMERO TESTO`, se nei suoi appunti c'è un testo che NOVA OS non conosce,
//! oppure `uguale NUMERO`.

#![no_std]
#![forbid(unsafe_code)]

/// Protocollo tra il driver e il servizio grafico; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4854_0001;
/// Byte di un testo, uguali a quelli degli appunti di NOVA OS.
pub const MAX_TEXT: usize = 1 << 20;
/// Byte della memoria condivisa con il driver: la lunghezza del testo, su 4 byte, poi il testo da [`TEXT`].
pub const MEMORY: usize = MAX_TEXT + 4096;
/// Posizione del testo nella memoria condivisa.
pub const TEXT: usize = 4096;

/// Richieste al driver, una alla volta: la risposta arriva quando ha finito.
pub mod request {
    /// Consegna la memoria condivisa, come primo handle.
    pub const OPEN: u32 = 1;
    /// Invia il testo che si trova nella memoria.
    pub const COPY: u32 = 2;
    /// L'utente ha copiato qualcosa che non esce.
    pub const SEEN: u32 = 3;
    /// Chiede il testo dell'altro computer.
    pub const ASK: u32 = 4;
}

pub mod reply {
    pub const DONE: u32 = 1;
    /// La memoria è adatta, e il driver è di questo programma.
    pub const OPENED: u32 = 5;
    /// Il testo chiesto è nella memoria.
    pub const TEXT: u32 = 2;
    /// L'altro computer non ha un testo nuovo, o non risponde.
    pub const SAME: u32 = 3;
    pub const REFUSED: u32 = 4;
}

pub const COPY: &[u8] = b"copia ";
/// Dopo il testo di [`COPY`]: senza, il testo è incompleto.
pub const END: &[u8] = b"\\.\n";
/// La prima riga vuota chiude quella che un driver precedente può aver lasciato a metà.
pub const SEEN: &[u8] = b"\nvisto\n";

const ESCAPE: u8 = b'\\';

/// Un byte del testo come passa sulla porta.
#[must_use]
pub fn escape(byte: u8) -> ([u8; 2], usize) {
    match byte {
        b'\n' => ([ESCAPE, b'n'], 2),
        ESCAPE => ([ESCAPE, ESCAPE], 2),
        _ => ([byte, 0], 1),
    }
}

/// Riga con cui NOVA OS chiede il testo, e la sua lunghezza.
#[must_use]
pub fn ask(number: u32) -> ([u8; 24], usize) {
    let mut line = [0; 24];
    let mut length = 0;
    let mut add = |bytes: &[u8]| {
        line[length..length + bytes.len()].copy_from_slice(bytes);
        length += bytes.len();
    };
    add(b"\nchiedi ");
    let mut divisor = 1_000_000_000;
    while divisor > 1 && number < divisor {
        divisor /= 10;
    }
    while divisor > 0 {
        add(&[b'0' + (number / divisor % 10) as u8]);
        divisor /= 10;
    }
    add(b"\n");
    (line, length)
}

/// Risposta dell'altro computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Byte del testo, già scritti.
    Text(usize),
    Same,
}

#[derive(Clone, Copy, Debug)]
enum State {
    /// Prima parola.
    Word,
    /// `has_digits` distingue un numero assente da zero.
    Number {
        value: u32,
        has_digits: bool,
    },
    Text {
        is_escaped: bool,
    },
    /// La riga non è valida, o non risponde all'ultima domanda.
    Skipped,
}

const LONGEST_WORD: usize = 6;

/// Legge le righe dell'altro computer, un byte alla volta. Di quelle errate non resta nulla.
#[derive(Debug)]
pub struct Decoder {
    state: State,
    word: [u8; LONGEST_WORD],
    length: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: State::Word,
            word: [0; LONGEST_WORD],
            length: 0,
        }
    }

    /// `asked` è il numero dell'ultima domanda, se attende ancora. I byte del suo testo passano a `write`, con la loro
    /// posizione: valgono solo dopo [`Answer::Text`].
    pub fn push(
        &mut self,
        byte: u8,
        asked: Option<u32>,
        write: &mut impl FnMut(usize, u8),
    ) -> Option<Answer> {
        if byte == b'\n' {
            let answer = match self.state {
                State::Text { is_escaped: false } => Some(Answer::Text(self.length)),
                State::Number {
                    value,
                    has_digits: true,
                } if asked == Some(value) => (self.word == *b"uguale").then_some(Answer::Same),
                _ => None,
            };
            *self = Self::new();
            // La domanda può essere scaduta mentre la risposta arrivava.
            return answer.filter(|_| asked.is_some());
        }
        self.state = match self.state {
            State::Word if byte == b' ' => match &self.word[..self.length] {
                b"testo" | b"uguale" => State::Number {
                    value: 0,
                    has_digits: false,
                },
                _ => State::Skipped,
            },
            State::Word if self.length < LONGEST_WORD => {
                self.word[self.length] = byte;
                self.length += 1;
                State::Word
            }
            State::Number { value, .. } if byte.is_ascii_digit() => {
                let next = value.checked_mul(10);
                match next.and_then(|value| value.checked_add(u32::from(byte - b'0'))) {
                    Some(value) => State::Number {
                        value,
                        has_digits: true,
                    },
                    None => State::Skipped,
                }
            }
            State::Number {
                value,
                has_digits: true,
            } if byte == b' ' && self.word[..5] == *b"testo" && asked == Some(value) => {
                self.length = 0;
                State::Text { is_escaped: false }
            }
            State::Text { is_escaped: false } if byte == ESCAPE => State::Text { is_escaped: true },
            State::Text { is_escaped } if self.length < MAX_TEXT => {
                let found = match (is_escaped, byte) {
                    (false, byte) | (true, byte @ ESCAPE) => Some(byte),
                    (true, b'n') => Some(b'\n'),
                    (true, _) => None,
                };
                match found {
                    Some(byte) => {
                        write(self.length, byte);
                        self.length += 1;
                        State::Text { is_escaped: false }
                    }
                    None => State::Skipped,
                }
            }
            _ => State::Skipped,
        };
        None
    }
}

#[cfg(test)]
mod tests;
