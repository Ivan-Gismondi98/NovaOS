//! Accesso dei programmi al servizio grafico.
//!
//! Un programma riceve all'avvio un ingresso, [`Door`], da cui ottiene il proprio canale, [`Display`], e
//! apre le finestre, [`Window`]. Se il servizio grafico si interrompe il canale si chiude: dall'ingresso ne
//! ottiene un altro, e con [`Window::reopen`] ritrova le finestre.
//!
//! [`Control`] appartiene a chi avvia i programmi e crea i canali da consegnare loro. Dall'altra parte di ogni
//! ingresso c'è chi lo ha avviato, che risponde con [`answer_door`].

#![no_std]
#![forbid(unsafe_code)]

mod sharing;
mod window;

use core::time::Duration;

use nova_display_protocol::control::{self, CHOOSE_FILE, CHOOSE_PASSWORD, RENEW, SAVE_FILE, reply};
use nova_display_protocol::{EVENTS, Event, MAX_REQUEST_LENGTH, PROTOCOL, Request, decode_events};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};

pub use nova_display_protocol::control::{Access, Program, Rights as ProgramRights, Timing};
pub use nova_display_protocol::{
    Area, Button, Configuration, Cursor, Denial, EventKind, Image, MAX_CLIPBOARD, Margins,
    Modifiers, News, OpenWindow, Operation, Panel, Phase, Place, Point, SERVICE, Scale, Shortcut,
    Size, Title, WindowId,
};
pub use sharing::{Capture, Clipboard, draw_title};
pub use window::Window;

/// Un servizio bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Chi risponde a un ingresso può dover attendere il servizio.
const DOOR_TIMEOUT: Option<Duration> = Some(Duration::from_secs(90));
const NOW: Option<Duration> = Some(Duration::ZERO);
/// Byte di un messaggio di eventi, al massimo.
pub const EVENTS_LENGTH: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Il servizio non c'è più, oppure ha chiuso il canale dopo una richiesta errata: le finestre sono perse.
    Closed,
    TimedOut,
    /// Troppi canali aperti.
    Full,
    /// Memoria esaurita.
    Memory,
    /// Il servizio grafico non esiste o è stato abbandonato.
    Unavailable,
}

impl From<CallError> for Error {
    fn from(error: CallError) -> Self {
        match error {
            CallError::TimedOut => Self::TimedOut,
            _ => Self::Closed,
        }
    }
}

/// Canale di un programma verso il servizio grafico.
#[derive(Debug)]
pub struct Display(pub Channel);

impl Display {
    /// Invia una richiesta. `memory` accompagna solo [`Request::Attach`].
    pub fn send(&self, request: &Request, memory: Option<Handle>) -> Result<(), Error> {
        let mut data = [0; MAX_REQUEST_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [memory, None, None, None],
        };
        Ok(self.0.send(&mut message, TIMEOUT)?)
    }

    /// Attende i prossimi eventi, che riguardano tutte le finestre del programma. La scrivania che vuole anche le
    /// novità sulle finestre altrui usa [`Self::receive_all`]: qui si tralasciano.
    pub fn receive<'a>(
        &self,
        buffer: &'a mut [u8; EVENTS_LENGTH],
        timeout: Option<Duration>,
    ) -> Result<impl Iterator<Item = Event> + use<'a>, Error> {
        let length = loop {
            let received = self.0.receive(buffer, timeout)?;
            let data = &buffer[..received.length];
            match (received.protocol, received.kind) {
                (PROTOCOL, EVENTS) => break received.length,
                (PROTOCOL, kind) if News::decode(kind, data).is_some() => {}
                _ => return Err(Error::Closed),
            }
        };
        let events = decode_events(&buffer[..length]).ok_or(Error::Closed)?;
        // Quelli di una versione più recente si tralasciano.
        Ok(events.flatten())
    }

    /// Come [`Self::receive`], per la scrivania: arrivano anche le novità sulle finestre degli altri programmi.
    pub fn receive_all<'a>(
        &self,
        buffer: &'a mut [u8; EVENTS_LENGTH],
        timeout: Option<Duration>,
    ) -> Result<Incoming<impl Iterator<Item = Event> + use<'a>>, Error> {
        let received = self.0.receive(buffer, timeout)?;
        let data = &buffer[..received.length];
        match (received.protocol, received.kind) {
            (PROTOCOL, EVENTS) => {
                let events = decode_events(data).ok_or(Error::Closed)?;
                Ok(Incoming::Events(events.flatten()))
            }
            (PROTOCOL, kind) => News::decode(kind, data)
                .map(Incoming::News)
                .ok_or(Error::Closed),
            _ => Err(Error::Closed),
        }
    }
}

/// Ciò che riceve la scrivania.
#[expect(
    clippy::large_enum_variant,
    reason = "si usa un valore alla volta, in una libreria senza memoria dinamica"
)]
pub enum Incoming<T> {
    Events(T),
    News(News),
}

/// Canale di chi avvia i programmi.
#[derive(Debug)]
pub struct Control(pub Channel);

impl Control {
    /// Chiede un canale da consegnare a un altro programma.
    pub fn share(&self, access: Access) -> Result<Channel, Error> {
        self.request_share(access, TIMEOUT)?;
        self.receive_share(TIMEOUT)?
    }

    /// Come [`Self::share`], per un'applicazione di cui si conosce il processo. L'handle deve permettere solo di essere
    /// inviato.
    pub fn share_application(
        &self,
        program: Program,
        process: Option<Handle>,
    ) -> Result<Channel, Error> {
        self.request_access(Access::Windows(program), process, TIMEOUT)?;
        self.receive_share(TIMEOUT)?
    }

    /// Prima metà di [`Self::share`], per chi intanto deve attendere anche altro.
    pub fn request_share(
        &self,
        access: Access,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        self.request_access(access, None, timeout)
    }

    fn request_access(
        &self,
        access: Access,
        process: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut data = [0; control::MAX_LENGTH];
        let (kind, length) = access.encode(&mut data);
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind,
            data: &data[..length],
            handles: [process, None, None, None],
        };
        self.0.send(&mut message, timeout)
    }

    /// Seconda metà di [`Self::share`]. L'errore esterno riguarda il canale verso il servizio.
    pub fn receive_share(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<Channel, Error>, CallError> {
        receive_channel(&self.0, timeout)
    }

    /// Chiede l'aspetto descritto da queste preferenze. Solo chi avvia il sistema può farlo.
    pub fn request_style(
        &self,
        preferences: &str,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        self.request_choices(control::STYLE, preferences, timeout)
    }

    /// Come [`Self::request_style`], per mouse, tasti e gesti. L'esito arriva con [`Self::receive_style`].
    pub fn request_gestures(
        &self,
        gestures: &str,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        self.request_choices(control::GESTURES, gestures, timeout)
    }

    /// Blocca lo schermo o mostra le finestre, vedere [`control::OPEN`]. Solo chi avvia il sistema può farlo. L'esito
    /// arriva con [`Self::receive_style`].
    pub fn request_lock(
        &self,
        is_locked: bool,
        news: Option<Handle>,
        machine: Option<Handle>,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind: if is_locked {
                control::LOCK
            } else {
                control::OPEN
            },
            handles: [news, machine, None, None],
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    /// Chiede ai programmi di liberare memoria, vedere [`control::FREE_MEMORY`]. Non c'è una risposta da attendere.
    pub fn free_memory(
        &self,
        is_for_all: bool,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind: control::FREE_MEMORY,
            data: &[u8::from(is_for_all)],
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    fn request_choices(
        &self,
        kind: u32,
        choices: &str,
        timeout: Option<Duration>,
    ) -> Result<(), CallError> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind,
            data: choices.as_bytes(),
            ..Message::default()
        };
        self.0.send(&mut message, timeout)
    }

    /// Esito di [`Self::request_style`] o [`Self::request_gestures`]. Falso se la richiesta non si può applicare. L'errore esterno riguarda il
    /// canale verso il servizio.
    pub fn receive_style(
        &self,
        timeout: Option<Duration>,
    ) -> Result<Result<bool, Error>, CallError> {
        let received = self.0.receive(&mut [], timeout)?;
        Ok(match (received.protocol, received.kind) {
            (control::PROTOCOL, reply::STYLED) => Ok(true),
            (control::PROTOCOL, reply::UNCHANGED) => Ok(false),
            _ => Err(Error::Closed),
        })
    }

    /// Tempi delle immagini mostrate dalla richiesta precedente.
    pub fn measure(&self) -> Result<Timing, Error> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind: control::MEASURE,
            ..Message::default()
        };
        self.0.send(&mut message, TIMEOUT)?;
        let mut data = [0; Timing::LENGTH];
        let received = self.0.receive(&mut data, TIMEOUT)?;
        if (received.protocol, received.kind) != (control::PROTOCOL, reply::MEASURED) {
            return Err(Error::Closed);
        }
        Timing::decode(&data[..received.length]).ok_or(Error::Closed)
    }
}

fn receive_channel(
    channel: &Channel,
    timeout: Option<Duration>,
) -> Result<Result<Channel, Error>, CallError> {
    let received = channel.receive(&mut [], timeout)?;
    let [channel, ..] = received.handles;
    Ok(match (received.protocol, received.kind, channel) {
        (control::PROTOCOL, reply::SHARED, Some(channel)) => Ok(Channel(channel)),
        (control::PROTOCOL, reply::FULL, _) => Err(Error::Full),
        (control::PROTOCOL, reply::UNAVAILABLE, _) => Err(Error::Unavailable),
        _ => Err(Error::Closed),
    })
}

/// Ingresso al servizio grafico, valido anche dopo una sua interruzione.
#[derive(Debug)]
pub struct Door(pub Channel);

impl Door {
    /// Ottiene un nuovo canale, con i diritti stabiliti da chi ha avviato il programma. Il servizio può dover
    /// ripartire, quindi l'attesa può durare qualche secondo.
    pub fn open(&self) -> Result<Channel, Error> {
        self.ask(RENEW)
    }

    /// Apre la finestra di sistema con cui l'utente sceglie un file, e restituisce un canale verso di lei:
    /// `applications/nova-file-choice` lo usa. L'errore è [`Error::Full`] se ce n'è già una aperta.
    pub fn choose_file(&self) -> Result<Channel, Error> {
        self.ask(CHOOSE_FILE)
    }

    /// Come [`Self::choose_file`], ma l'utente sceglie dove salvare un file.
    pub fn save_file(&self) -> Result<Channel, Error> {
        self.ask(SAVE_FILE)
    }

    /// Come [`Self::choose_file`], ma l'utente consegna una password per il sito di una pagina:
    /// `applications/nova-password-choice` usa il canale. Solo un browser può chiederlo.
    pub fn choose_password(&self) -> Result<Channel, Error> {
        self.ask(CHOOSE_PASSWORD)
    }

    fn ask(&self, kind: u32) -> Result<Channel, Error> {
        let mut message = Message {
            protocol: control::PROTOCOL,
            kind,
            ..Message::default()
        };
        self.0.send(&mut message, DOOR_TIMEOUT)?;
        receive_channel(&self.0, DOOR_TIMEOUT)?
    }
}

/// Che cosa chiede un programma dal suo ingresso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Vedere [`Door::open`].
    Display,
    /// Vedere [`Door::choose_file`].
    File,
    /// Vedere [`Door::save_file`].
    Place,
    /// Vedere [`Door::choose_password`].
    Password,
}

/// Risponde a una richiesta già arrivata da una [`Door`], con ciò che restituisce `open`. Falso se l'ingresso non serve
/// più: il programma lo ha chiuso o non segue il protocollo.
pub fn answer_door(door: &Channel, open: impl FnOnce(Wish) -> Result<Channel, Error>) -> bool {
    let wish = match door.receive(&mut [], NOW) {
        Err(CallError::TimedOut) => return true,
        Ok(received) => match (received.protocol, received.kind) {
            (control::PROTOCOL, RENEW) => Wish::Display,
            (control::PROTOCOL, CHOOSE_FILE) => Wish::File,
            (control::PROTOCOL, SAVE_FILE) => Wish::Place,
            (control::PROTOCOL, CHOOSE_PASSWORD) => Wish::Password,
            _ => return false,
        },
        Err(_) => return false,
    };
    let (kind, channel) = match open(wish) {
        Ok(channel) => (reply::SHARED, Some(channel.0)),
        Err(Error::Full) => (reply::FULL, None),
        Err(_) => (reply::UNAVAILABLE, None),
    };
    let mut message = Message {
        protocol: control::PROTOCOL,
        kind,
        data: &[],
        handles: [channel, None, None, None],
    };
    door.send(&mut message, NOW).is_ok()
}
