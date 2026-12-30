//! Prese collegate tra loro, come quelle di `socketpair`, che possono finire in processi diversi.
//!
//! Ogni verso è una coda di pacchetti del kernel: conserva i confini tra i messaggi e porta con sé i file aperti. Accanto
//! ai byte viaggia una nota con chi li ha inviati e con ciò che serve per riaprire ogni file dall'altra parte.

use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_linux_abi::Errno;
use nova_rt::CallError;
use nova_rt::ipc::{Handle, wait};
use nova_rt::queue::{self, MAX_NOTE, MAX_RECORD, MAX_RECORD_HANDLES, Reading, Sender, Taker};

use crate::files::{ENDED, HUNG_UP, INPUT, OUTPUT};

/// Byte che un flusso invia al massimo in un pacchetto: chi legge poco alla volta non li copia troppe volte.
pub(crate) const PART: usize = 64 * 1024;
/// Mittente e opzioni, all'inizio della nota.
const HEAD: usize = 8;
/// Opzione: chi ha inviato non invierà altro.
const END: u32 = 1;

/// Tipi di presa, con i valori di `socket`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkKind {
    /// Un flusso di byte, senza confini.
    Stream = 1,
    Messages = 2,
    /// Come i messaggi, ma l'altra parte può finire.
    Packets = 5,
}

impl LinkKind {
    pub(crate) fn from_number(number: u64) -> Option<Self> {
        [Self::Stream, Self::Messages, Self::Packets]
            .into_iter()
            .find(|kind| *kind as u64 == number)
    }
}

pub(crate) struct Link {
    pub(crate) taker: Taker,
    pub(crate) sender: Sender,
    pub(crate) kind: LinkKind,
    /// Il processo che ha creato la coppia.
    pub(crate) peer: u64,
    /// Non riceve più, e non invia più.
    closed: [Cell<bool>; 2],
    /// Attese massime scelte dal programma, in lettura e in scrittura.
    pub(crate) timeouts: [Cell<Option<Duration>>; 2],
    /// Vuole sapere chi invia ogni messaggio.
    pub(crate) wants_sender: Cell<bool>,
}

/// Un file aperto pronto per un altro processo.
#[derive(Default)]
pub(crate) struct Carried {
    /// Descrizione, vedere `Files::export`.
    pub(crate) data: Vec<u8>,
    pub(crate) handles: Vec<Handle>,
}

#[derive(Default)]
pub(crate) struct Received {
    pub(crate) length: usize,
    /// Byte del messaggio, anche oltre lo spazio.
    pub(crate) whole: usize,
    pub(crate) sender: u64,
    pub(crate) files: Vec<Carried>,
}

/// Due prese collegate, create dal processo `peer`.
pub(crate) fn pair(kind: LinkKind, peer: u64) -> Result<[Link; 2], Errno> {
    let create = || queue::create().map_err(|_| Errno::TooManyFiles);
    let ((first, second_sender), (second, first_sender)) = (create()?, create()?);
    Ok([
        Link::new(first, first_sender, kind, peer),
        Link::new(second, second_sender, kind, peer),
    ])
}

/// Il punto da cui una presa con un nome riceve chi si collega, e ciò che serve per raggiungerlo.
pub(crate) fn door(number: u64) -> Result<(Link, Sender), Errno> {
    let failed = |_| Errno::TooManyFiles;
    let (taker, sender) = queue::create().map_err(failed)?;
    let copy = sender.try_clone().map_err(failed)?;
    Ok((Link::new(taker, sender, LinkKind::Packets, number), copy))
}

/// Si presenta a chi ha dato un nome alla propria presa, e gli consegna l'altra parte del collegamento.
pub(crate) fn knock(sender: &Sender, file: Carried, number: u64) -> Result<(), Errno> {
    let result = send_record(sender, &[0], vec![file], number, 0);
    result.map_err(|error| match error {
        Errno::Pipe => Errno::Refused,
        error => error,
    })
}

/// Invia un pacchetto con la sua nota.
fn send_record(
    sender: &Sender,
    source: &[u8],
    files: Vec<Carried>,
    number: u64,
    options: u32,
) -> Result<(), Errno> {
    let mut note = Vec::new();
    note.extend((number as u32).to_le_bytes());
    note.extend(options.to_le_bytes());
    let mut handles = Vec::new();
    for file in files {
        for count in [file.data.len(), file.handles.len()] {
            note.extend((count as u32).to_le_bytes());
        }
        note.extend(file.data);
        handles.extend(file.handles.into_iter().map(Some));
    }
    if note.len() > MAX_NOTE || handles.len() > MAX_RECORD_HANDLES {
        return Err(Errno::Invalid);
    }
    let result = sender.try_send(source, &note, &mut handles);
    result.map_err(|error| match error {
        CallError::Busy => Errno::TryAgain,
        CallError::Closed => Errno::Pipe,
        CallError::Memory | CallError::Limit => Errno::NoMemory,
        _ => Errno::Io,
    })
}

impl Link {
    pub(crate) fn new(taker: Taker, sender: Sender, kind: LinkKind, peer: u64) -> Self {
        Self {
            taker,
            sender,
            kind,
            peer,
            closed: Default::default(),
            timeouts: Default::default(),
            wants_sender: Cell::new(false),
        }
    }

    /// Parti chiuse e scelte del programma, come un numero solo. Le legge [`Self::set_state`].
    pub(crate) fn state(&self) -> u64 {
        let [receives, sends] = self.closed.each_ref().map(Cell::get);
        u64::from(receives) | u64::from(sends) << 1 | u64::from(self.wants_sender.get()) << 2
    }

    pub(crate) fn set_state(&self, state: u64) {
        self.closed[0].set(state & 1 != 0);
        self.closed[1].set(state & 2 != 0);
        self.wants_sender.set(state & 4 != 0);
    }

    /// Invia un messaggio intero, o i primi byte di un flusso. Senza posto l'errore è [`Errno::TryAgain`].
    pub(crate) fn send(
        &self,
        source: &[u8],
        files: Vec<Carried>,
        number: u64,
    ) -> Result<usize, Errno> {
        if self.closed[1].get() {
            return Err(Errno::Pipe);
        }
        let source = match self.kind {
            LinkKind::Stream if source.is_empty() => return Ok(0),
            LinkKind::Stream => &source[..source.len().min(PART)],
            _ if source.len() > MAX_RECORD => return Err(Errno::MessageSize),
            _ => source,
        };
        self.send_record(source, files, number, 0)?;
        Ok(source.len())
    }

    fn send_record(
        &self,
        source: &[u8],
        files: Vec<Carried>,
        number: u64,
        options: u32,
    ) -> Result<(), Errno> {
        send_record(&self.sender, source, files, number, options)
    }

    /// Riceve un messaggio, o ciò che c'è di un flusso. Niente alla fine. Con `peeks` resta tutto dov'è, e i file non si
    /// vedono.
    pub(crate) fn receive(&self, target: &mut [u8], peeks: bool) -> Result<Received, Errno> {
        if self.closed[0].get() || target.is_empty() && self.kind == LinkKind::Stream {
            return Ok(Received::default());
        }
        let reading = match self.kind {
            _ if peeks => Reading::Peek,
            LinkKind::Stream => Reading::Partial,
            _ => Reading::Whole,
        };
        // Quasi mai ci sono file.
        let mut short = [0; HEAD];
        match self.take(target, &mut short, 0, reading) {
            Err(CallError::Size) => {
                let mut note = vec![0; MAX_NOTE];
                self.take(target, &mut note, MAX_RECORD_HANDLES, reading)
            }
            result => result,
        }
        .or_else(|error| match error {
            CallError::Busy => Err(Errno::TryAgain),
            CallError::Closed => Ok(Received::default()),
            _ => Err(Errno::Io),
        })
    }

    fn take(
        &self,
        target: &mut [u8],
        note: &mut [u8],
        room: usize,
        reading: Reading,
    ) -> Result<Received, CallError> {
        let mut handles: Vec<Option<Handle>> = (0..room).map(|_| None).collect();
        let taken = self.taker.try_take(target, note, &mut handles, reading)?;
        let mut received = Received {
            length: taken.length,
            whole: taken.whole,
            ..Received::default()
        };
        // Il resto di un messaggio già letto in parte non ha più la nota.
        let Some((head, mut rest)) = note[..taken.note].split_first_chunk::<HEAD>() else {
            return Ok(received);
        };
        let [sender, options] = numbers(head);
        received.sender = sender.into();
        if options & END != 0 {
            self.closed[0].set(true);
        }
        let mut handles = handles.into_iter().flatten();
        while let Some((head, others)) = rest.split_first_chunk::<HEAD>() {
            let [length, count] = numbers(head).map(|number| number as usize);
            // Scrive la nota solo questo traduttore, in un processo della stessa applicazione.
            let Some((data, others)) = others.split_at_checked(length) else {
                break;
            };
            received.files.push(Carried {
                data: data.to_vec(),
                handles: handles.by_ref().take(count).collect(),
            });
            rest = others;
        }
        Ok(received)
    }

    /// Byte che la prossima lettura può trovare.
    pub(crate) fn available(&self) -> usize {
        self.receive(&mut [0], true)
            .map_or(0, |received| received.whole)
    }

    /// Smette di ricevere o di inviare. L'altra parte trova la fine dopo ciò che è già partito.
    pub(crate) fn shut_down(&self, receives: bool, sends: bool, number: u64) -> Result<(), Errno> {
        if sends && !self.closed[1].get() {
            match self.send_record(&[], Vec::new(), number, END) {
                Ok(()) | Err(Errno::Pipe) => self.closed[1].set(true),
                Err(error) => return Err(error),
            }
        }
        if receives {
            self.closed[0].set(true);
        }
        Ok(())
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, wanted: u16) -> u16 {
        let is_ready = |handle: &Handle| wait(&[handle], Some(Duration::ZERO)).is_ok();
        let is_silent = self.closed[1].get();
        let mut events = 0;
        if self.closed[0].get() {
            events |= INPUT | ENDED | if is_silent { HUNG_UP } else { 0 };
        } else if is_ready(&self.taker.0) {
            events |= INPUT;
            let first = self
                .taker
                .try_take(&mut [], &mut [], &mut [], Reading::Peek);
            if first == Err(CallError::Closed) {
                events |= ENDED | HUNG_UP;
            }
        }
        if wanted & OUTPUT != 0 && (is_silent || is_ready(&self.sender.0)) {
            events |= OUTPUT;
        }
        events
    }

    /// Oggetti da attendere perché accadano gli eventi.
    pub(crate) fn handles(&self, wanted: u16) -> [Option<&Handle>; 2] {
        [
            (wanted & INPUT != 0).then_some(&self.taker.0),
            (wanted & OUTPUT != 0).then_some(&self.sender.0),
        ]
    }

    /// C'è posto per qualunque messaggio: se l'invio non riesce, il motivo sono i file.
    pub(crate) fn has_room(&self) -> bool {
        wait(&[&self.sender.0], Some(Duration::ZERO)).is_ok()
    }
}

fn numbers(bytes: &[u8; HEAD]) -> [u32; 2] {
    let [first, second] = [0, 4].map(|start| {
        let part = bytes[start..].first_chunk().copied();
        u32::from_le_bytes(part.unwrap_or_default())
    });
    [first, second]
}
