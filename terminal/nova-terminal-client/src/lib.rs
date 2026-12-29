//! Accesso di un programma al proprio terminale, e protocollo con chi lo offre.
//!
//! Le richieste passano dal canale. Ciò che il programma scrive passa invece da un flusso, e un secondo flusso, che
//! nessun programma deve leggere, contiene un byte finché ci sono tasti da leggere: così si attende come ogni altro.
//!
//! I processi che condividono un terminale si fidano l'uno dell'altro: ognuno può scrivere, leggere i tasti e inviare
//! segnali agli altri, come su ogni sistema di questo tipo. Non possono raggiungere altro.

#![no_std]
#![forbid(unsafe_code)]

use core::cell::Cell;
use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, Received};
use nova_rt::pipe::{Reader, Writer};
use nova_rt::process::Process;
use nova_rt::{CallError, MAX_DATA, Rights};

pub use nova_terminal::{Settings, Size};

/// Nome del servizio.
pub const SERVICE: &str = "terminale";
/// Un programma di NOVA OS riceve come servizi, con questi nomi, ciò che uno per Linux riceve tra i dati di avvio: i tre
/// handle di `nova_linux_signals::Ends`.
pub const SIGNALS: [&str; 3] = [
    "terminale-segnali",
    "terminale-avvisi",
    "terminale-risposte",
];

/// Richieste e risposte. I numeri sono di 8 byte.
pub mod protocol {
    pub const PROTOCOL: u32 = 0x5452_0001;

    /// Handle della risposta: flusso che indica i tasti da leggere, flusso in cui scrivere.
    pub const CONNECT: u32 = 1;
    /// Handle della risposta: un altro canale come questo.
    pub const SHARE: u32 = 2;
    /// Dati: numero del processo, byte da leggere, 1 se può attendere. Risposta: [`TYPED`], [`WAIT`] o [`BACKGROUND`].
    pub const READ: u32 = 3;
    /// Risposta: byte che si possono leggere.
    pub const AVAILABLE: u32 = 4;
    /// Risposta: [`super::Settings`].
    pub const SETTINGS: u32 = 5;
    /// Dati: 1 per dimenticare i tasti non letti, poi [`super::Settings`].
    pub const SET_SETTINGS: u32 = 6;
    /// Dimentica i tasti non letti.
    pub const DISCARD: u32 = 7;
    /// Risposta: [`super::Size`].
    pub const SIZE: u32 = 8;
    pub const SET_SIZE: u32 = 9;
    /// Risposta: gruppo in primo piano.
    pub const FOREGROUND: u32 = 10;
    pub const SET_FOREGROUND: u32 = 11;
    /// Dati: processo che ne avvia un altro, zero per un numero qualsiasi. Risposta: un numero mai usato.
    pub const NUMBER: u32 = 12;
    /// Dati: numero ottenuto con [`NUMBER`]. Handle: pagina ed evento di `nova-linux-signals`, processo.
    pub const ADD: u32 = 13;
    /// Il processo con questo numero non è mai partito.
    pub const REMOVE: u32 = 14;
    /// Dati: processo. Risposta: gruppo.
    pub const GROUP: u32 = 15;
    /// Dati: processo e gruppo.
    pub const SET_GROUP: u32 = 16;
    /// Dati: gruppo e segnale.
    pub const SIGNAL: u32 = 17;

    /// Fatto, con gli eventuali dati.
    pub const DONE: u32 = 100;
    /// Processo o gruppo inesistente.
    pub const NOT_FOUND: u32 = 101;
    /// Richiesta errata, o troppi processi.
    pub const REFUSED: u32 = 102;
    /// Tasti letti. Nessuno indica la fine dei dati.
    pub const TYPED: u32 = 103;
    /// Nulla da leggere. Dati: decimi di secondo da attendere, zero se senza limite.
    pub const WAIT: u32 = 104;
    /// Il processo non è in primo piano: il suo gruppo ha ricevuto un segnale.
    pub const BACKGROUND: u32 = 105;
}

use protocol::PROTOCOL;

/// Chi offre il terminale potrebbe essere occupato a disegnare.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(10));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Processo o gruppo inesistente.
    NotFound,
    Refused,
    /// Il terminale non c'è più o non risponde.
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// Byte letti. Zero indica la fine dei dati.
    Typed(usize),
    /// Occorre attendere [`Terminal::ready`], al massimo per questo tempo.
    Wait(Option<Duration>),
    /// Il processo non è in primo piano.
    Background,
}

pub struct Terminal {
    channel: Channel,
    /// Pronto quando ci sono tasti da leggere. Non va letto.
    pub ready: Reader,
    pub output: Writer,
    /// Una risposta è mancata: le successive potrebbero essere in ritardo.
    is_lost: Cell<bool>,
}

fn numbers<const COUNT: usize>(values: [u64; COUNT]) -> [[u8; 8]; COUNT] {
    values.map(u64::to_le_bytes)
}

impl Terminal {
    pub fn connect(channel: Channel) -> Result<Self, Error> {
        let received = exchange(
            &channel,
            protocol::CONNECT,
            &[],
            Default::default(),
            &mut [],
        )?;
        let [Some(ready), Some(output), ..] = received.handles else {
            return Err(Error::Closed);
        };
        Ok(Self {
            channel,
            ready: Reader(ready),
            output: Writer(output),
            is_lost: Cell::new(false),
        })
    }

    fn ask(&self, kind: u32, data: &[u8], target: &mut [u8]) -> Result<Received, Error> {
        self.ask_with(kind, data, Default::default(), target)
    }

    fn ask_with(
        &self,
        kind: u32,
        data: &[u8],
        handles: [Option<Handle>; 4],
        target: &mut [u8],
    ) -> Result<Received, Error> {
        if self.is_lost.get() {
            return Err(Error::Closed);
        }
        let result = exchange(&self.channel, kind, data, handles, target);
        if result.is_err() {
            self.is_lost.set(true);
        }
        let received = result?;
        match received.kind {
            protocol::NOT_FOUND => Err(Error::NotFound),
            protocol::REFUSED => Err(Error::Refused),
            _ => Ok(received),
        }
    }

    fn number(&self, kind: u32, data: &[u8]) -> Result<u64, Error> {
        let mut number = [0; 8];
        self.ask(kind, data, &mut number)?;
        Ok(u64::from_le_bytes(number))
    }

    /// Un altro canale, per un programma avviato da questo.
    pub fn share(&self) -> Result<Channel, Error> {
        let received = self.ask(protocol::SHARE, &[], &mut [])?;
        let [channel, ..] = received.handles;
        channel.map(Channel).ok_or(Error::Refused)
    }

    /// Legge ciò che c'è, per il processo `number`. `can_wait` se poi attende: allora può chiedere di farlo anche quando
    /// qualche byte c'è già.
    pub fn read(&self, number: u64, target: &mut [u8], can_wait: bool) -> Result<Read, Error> {
        let mut done = 0;
        loop {
            let length = (target.len() - done).min(MAX_DATA);
            let can_wait = can_wait && done == 0;
            let request = numbers([number, length as u64, can_wait.into()]);
            let mut data = [0; MAX_DATA];
            let received = self.ask(protocol::READ, request.as_flattened(), &mut data)?;
            match received.kind {
                protocol::TYPED => {
                    let count = received.length.min(length);
                    target[done..done + count].copy_from_slice(&data[..count]);
                    done += count;
                    // Una riga lunga arriva in più parti.
                    let is_complete = count < MAX_DATA || data[count - 1] == b'\n';
                    if is_complete || done == target.len() {
                        return Ok(Read::Typed(done));
                    }
                }
                _ if done > 0 => return Ok(Read::Typed(done)),
                protocol::BACKGROUND => return Ok(Read::Background),
                _ => {
                    let time = Some(data[0]).filter(|time| *time != 0);
                    return Ok(Read::Wait(
                        time.map(|time| Duration::from_millis(100) * u32::from(time)),
                    ));
                }
            }
        }
    }

    pub fn available(&self) -> Result<u64, Error> {
        self.number(protocol::AVAILABLE, &[])
    }

    pub fn settings(&self) -> Result<Settings, Error> {
        let mut data = [0; Settings::LENGTH];
        self.ask(protocol::SETTINGS, &[], &mut data)?;
        Ok(Settings::decode(&data))
    }

    /// Vale per ciò che si scrive da ora in poi. `discards` se vanno dimenticati i tasti non letti.
    pub fn set(&self, settings: &Settings, discards: bool) -> Result<(), Error> {
        let mut data = [u8::from(discards); 1 + Settings::LENGTH];
        data[1..].copy_from_slice(&settings.encode());
        self.ask(protocol::SET_SETTINGS, &data, &mut []).map(drop)
    }

    pub fn discard_input(&self) -> Result<(), Error> {
        self.ask(protocol::DISCARD, &[], &mut []).map(drop)
    }

    pub fn size(&self) -> Result<Size, Error> {
        let mut data = [0; Size::LENGTH];
        self.ask(protocol::SIZE, &[], &mut data)?;
        Ok(Size::decode(&data))
    }

    pub fn set_size(&self, size: Size) -> Result<(), Error> {
        self.ask(protocol::SET_SIZE, &size.encode(), &mut [])
            .map(drop)
    }

    /// Gruppo di processi che riceve i segnali da tastiera e può leggere.
    pub fn foreground(&self) -> Result<u64, Error> {
        self.number(protocol::FOREGROUND, &[])
    }

    pub fn set_foreground(&self, group: u64) -> Result<(), Error> {
        self.ask(protocol::SET_FOREGROUND, &group.to_le_bytes(), &mut [])
            .map(drop)
    }

    /// Numero per un processo che `parent` sta per avviare, nello stesso gruppo.
    pub fn reserve(&self, parent: u64) -> Result<u64, Error> {
        self.number(protocol::NUMBER, &parent.to_le_bytes())
    }

    /// Un numero che nessun processo avrà.
    pub fn unique_number(&self) -> Result<u64, Error> {
        self.reserve(0)
    }

    /// Da ora il processo riceve i segnali del terminale. `signals` è l'ultimo valore di `Link::new`.
    pub fn add(&self, number: u64, signals: [Handle; 2], process: &Process) -> Result<(), Error> {
        let rights = Rights::WAIT | Rights::STOP | Rights::TRANSFER;
        let process = process.0.duplicate(rights).map_err(|_| Error::Refused)?;
        let [memory, event] = signals.map(Some);
        let handles = [memory, event, Some(process), None];
        self.ask_with(protocol::ADD, &number.to_le_bytes(), handles, &mut [])
            .map(drop)
    }

    /// Il processo non è partito.
    pub fn remove(&self, number: u64) -> Result<(), Error> {
        self.ask(protocol::REMOVE, &number.to_le_bytes(), &mut [])
            .map(drop)
    }

    pub fn group(&self, number: u64) -> Result<u64, Error> {
        self.number(protocol::GROUP, &number.to_le_bytes())
    }

    pub fn set_group(&self, number: u64, group: u64) -> Result<(), Error> {
        let data = numbers([number, group]);
        self.ask(protocol::SET_GROUP, data.as_flattened(), &mut [])
            .map(drop)
    }

    /// Invia un segnale a un gruppo. Con zero controlla solo che esista.
    pub fn signal(&self, group: u64, signal: u64) -> Result<(), Error> {
        let data = numbers([group, signal]);
        self.ask(protocol::SIGNAL, data.as_flattened(), &mut [])
            .map(drop)
    }
}

fn exchange(
    channel: &Channel,
    kind: u32,
    data: &[u8],
    handles: [Option<Handle>; 4],
    target: &mut [u8],
) -> Result<Received, Error> {
    let closed = |_: CallError| Error::Closed;
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data,
        handles,
    };
    channel.send(&mut message, TIMEOUT).map_err(closed)?;
    let received = channel.receive(target, TIMEOUT).map_err(closed)?;
    if received.protocol == PROTOCOL {
        Ok(received)
    } else {
        Err(Error::Closed)
    }
}
