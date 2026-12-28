//! Messaggi tra NOVA Browser e il motore che disegna le pagine.
//!
//! Il motore è un programma per Linux in un processo isolato: riceve i messaggi dal proprio ingresso e risponde sulla
//! propria uscita. Contiene codice di terzi che legge pagine scritte da chiunque, quindi il browser tratta ciò che
//! arriva da lui come non affidabile: ogni campo ha un limite, e un messaggio che non lo rispetta chiude il motore.
//!
//! Le immagini passano da una memoria condivisa, una alla volta. Il motore la scrive e manda [`Event::Image`]; poi non la
//! tocca finché non riceve [`Command::Taken`].

#![forbid(unsafe_code)]

mod wire;

pub use wire::{Fault, Message, receive, send};

/// Memoria condivisa in cui il motore scrive le immagini, come la vede lui. Vedere `SHARED_PATH` in
/// `compat/nova-linux-abi`.
pub const MEMORY: &str = "/dev/nova/memoria";
/// Lati dell'immagine di una pagina, in pixel.
pub const MAX_SIDE: u16 = 4096;
/// Byte per pixel: rosso, verde, blu e uno senza significato.
pub const PIXEL: usize = 4;
/// Byte di un indirizzo. Comprende anche quelli che contengono la pagina stessa.
pub const MAX_ADDRESS: usize = 64 << 10;
/// Byte di un titolo o di un altro testo breve.
pub const MAX_TEXT: usize = 1 << 10;
/// Byte di una parte di una risorsa.
pub const MAX_PART: usize = 64 << 10;
/// Intestazioni di una richiesta o di una risposta.
pub const MAX_HEADERS: usize = 64;
/// Byte di un'intestazione, con il suo nome.
pub const MAX_HEADER: usize = 16 << 10;
/// Byte del contenuto di un messaggio.
pub const MAX_LENGTH: usize = 256 << 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub width: u16,
    pub height: u16,
}

impl Size {
    /// `None` se un lato è zero o troppo lungo.
    #[must_use]
    pub fn new(width: u16, height: u16) -> Option<Self> {
        let is_valid = |side| (1..=MAX_SIDE).contains(&side);
        (is_valid(width) && is_valid(height)).then_some(Self { width, height })
    }

    /// Byte dell'immagine.
    #[must_use]
    pub fn length(self) -> usize {
        usize::from(self.width) * usize::from(self.height) * PIXEL
    }
}

/// Punto della pagina visibile, in pixel dall'angolo in alto a sinistra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Nome e valore.
pub type Header = (String, Vec<u8>);

/// Dal browser al motore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Open(String),
    /// Torna alla pagina precedente, o va alla successiva.
    Back,
    Forward,
    /// Dimensione della pagina visibile. Non deve superare quella della memoria condivisa.
    Resize(Size),
    Move(Point),
    Press(Button, Point),
    Release(Button, Point),
    /// Rotellina in pixel: positivi verso l'alto e verso sinistra.
    Scroll(Point, Point),
    KeyDown(Key),
    KeyUp(Key),
    /// Il motore risponde con [`Event::Alive`] e lo stesso numero, appena finisce ciò che sta facendo.
    Ping(u32),
    /// L'immagine è stata copiata: il motore può scrivere la successiva.
    Taken,
    /// Comincia a rispondere a [`Event::Request`].
    Respond {
        request: u32,
        status: u16,
        headers: Vec<Header>,
    },
    /// Parte successiva di una risposta, al massimo [`MAX_PART`] byte.
    Part(u32, Vec<u8>),
    /// La risposta è completa.
    Complete(u32),
    /// La risorsa non si può avere, o la risposta si è interrotta.
    Refuse(u32),
}

/// Dal motore al browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Il motore è pronto per la prima pagina.
    Ready,
    Alive(u32),
    /// La memoria condivisa contiene un'immagine di questa dimensione.
    Image(Size),
    Title(String),
    /// Indirizzo della pagina mostrata, e se si può tornare indietro o andare avanti.
    Address {
        address: String,
        has_back: bool,
        has_forward: bool,
    },
    /// La pagina e le sue risorse sono arrivate.
    Loaded,
    /// Una risorsa da scaricare. Il motore non può farlo da sé.
    Request {
        request: u32,
        method: String,
        address: String,
        headers: Vec<Header>,
    },
    /// La risposta a questa richiesta non serve più.
    Cancel(u32),
    /// La pagina si è interrotta. Il motore può aprirne un'altra.
    Crashed(String),
}

#[cfg(test)]
mod tests;
