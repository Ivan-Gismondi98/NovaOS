//! Richieste al servizio dei file senza fermare gli altri thread.
//!
//! Un disco può far attendere anche secondi, e il blocco di [`crate::threads`] appartiene a tutto il processo. Perciò una
//! chiamata del programma che usa i file, invece di attendere la risposta, si interrompe, lascia il blocco e poi riprova da
//! capo. Ricorda i propri passi in un [`Turn`]: quelli già fatti danno subito la risposta di allora.
//!
//! Vale solo per le chiamate che cambiano lo stato del processo dopo l'ultima risposta, o che ricordano ciò che hanno
//! cambiato con [`Turn::remember`]. Le altre attendono con il blocco.

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::mem;
use core::time::Duration;

use nova_program::files::{self, Error, Line, Reply, Request};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Event, Handle};
use nova_rt::memory::Mapping;

use crate::files::Open;

/// Memoria per i contenuti di chi attende con il blocco, quindi uno solo.
const LARGE: usize = 256 * 1024;
/// Quella di ognuno degli altri.
const SMALL: usize = 128 * 1024;
const SEATS: usize = 2;
/// Memoria condivisa per ogni cartella concessa.
pub(crate) const TRANSFER: usize = LARGE + SEATS * SMALL;
/// Richieste in viaggio, senza contare chi attende con il blocco. Un canale contiene otto messaggi, e il servizio dei file
/// chiude quello di chi non ha posto per la risposta.
const MAX_REQUESTS: usize = 6;

type Answer = Result<(Reply, Option<Handle>), Error>;

/// I posti nella memoria condivisa di una cartella, e chi ne attende uno.
#[derive(Default)]
struct Room {
    taken: [Cell<bool>; SEATS],
    waiting: RefCell<Vec<Rc<Event>>>,
}

impl Room {
    fn take(self: &Rc<Self>) -> Option<Seat> {
        let index = self.taken.iter().position(|taken| !taken.get())?;
        self.taken[index].set(true);
        Some(Seat(Rc::clone(self), index))
    }

    /// Qualcosa si è liberato.
    fn announce(&self) {
        for event in self.waiting.take() {
            let _ = event.signal();
        }
    }
}

/// Un posto nella memoria condivisa, finché esiste.
struct Seat(Rc<Room>, usize);

impl Seat {
    fn offset(&self) -> usize {
        LARGE + self.1 * SMALL
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.taken[self.1].set(false);
        self.0.announce();
    }
}

/// Una richiesta in viaggio.
struct Ticket {
    answer: RefCell<Option<Answer>>,
    /// Avvisa chi la attende.
    waker: Option<Rc<Event>>,
    /// I suoi contenuti, se ne ha.
    seat: Option<Seat>,
}

/// Una cartella concessa.
pub(crate) struct Client {
    channel: Rc<Channel>,
    memory: Mapping,
    room: Rc<Room>,
    /// Richieste senza risposta: il servizio risponde nello stesso ordine.
    sent: VecDeque<Rc<Ticket>>,
    turn: Rc<RefCell<Turn>>,
}

/// Un passo di una chiamata.
enum Step {
    /// Un valore che va calcolato una volta sola.
    Value(u64),
    Request {
        channel: Rc<Channel>,
        request: Vec<u8>,
        state: State,
    },
}

enum State {
    Sent(Rc<Ticket>),
    /// La risposta e, se è l'elenco di una cartella, i suoi byte.
    Answered(Result<Reply, Error>, Vec<u8>),
}

/// Ciò che una chiamata ha già fatto. Vuoto quando comincia.
#[derive(Default)]
pub(crate) struct Turn {
    is_active: bool,
    steps: Vec<Step>,
    /// Il prossimo passo da fare o da ripetere.
    next: usize,
    /// La chiamata deve attendere, quindi il suo risultato non conta.
    is_waiting: bool,
    /// Che cosa attende.
    channel: Option<Rc<Channel>>,
    /// Sempre lo stesso per un thread.
    waker: Option<Rc<Event>>,
    /// File già tolto dalla tabella e non ancora chiuso.
    pub(crate) closing: Option<Rc<Open>>,
}

/// Che cosa può far riprendere una chiamata che attende il disco.
pub(crate) struct Expected {
    pub(crate) channel: Option<Rc<Channel>>,
    pub(crate) waker: Rc<Event>,
}

impl Turn {
    /// Comincia o ripete una chiamata, che da qui non attende più con il blocco. Se il sistema non può creare un evento
    /// attende come le altre.
    pub(crate) fn begin(&mut self) {
        if self.waker.is_none() {
            self.waker = Event::new().ok().map(Rc::new);
        }
        self.is_active = self.waker.is_some();
        self.next = 0;
        self.is_waiting = false;
    }

    /// La chiamata è finita, oppure deve attendere e poi ripetersi.
    pub(crate) fn end(&mut self) -> Option<Expected> {
        self.is_active = false;
        if !mem::take(&mut self.is_waiting) {
            // Ne avanzano solo se un altro thread ha cambiato un file mentre questo lo usava.
            self.steps.clear();
            return None;
        }
        Some(Expected {
            channel: self.channel.take(),
            waker: Rc::clone(self.waker.as_ref()?),
        })
    }

    /// Una parte della chiamata è già fatta, e ora va ripetuta.
    pub(crate) fn has_begun(&self) -> bool {
        !self.steps.is_empty() || self.closing.is_some()
    }

    /// Nessun'altra richiesta avrà risposta prima di ripetere la chiamata: chi la esegue deve finire senza cambiare nulla.
    pub(crate) fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    /// Il risultato di `compute`, che si calcola solo la prima volta. Se la chiamata deve attendere non si calcola: non
    /// sarebbe ricordato, e ripetendola cambierebbe lo stato una seconda volta. Il valore restituito allora non conta.
    pub(crate) fn remember(&mut self, compute: impl FnOnce() -> u64) -> u64 {
        if self.is_waiting {
            return 0;
        }
        if !self.is_active {
            return compute();
        }
        let value = match self.steps.get(self.next) {
            Some(Step::Value(value)) => *value,
            _ => {
                let value = compute();
                self.steps.truncate(self.next);
                self.steps.push(Step::Value(value));
                value
            }
        };
        self.next += 1;
        value
    }

    fn wait(&mut self, channel: &Rc<Channel>) -> Answer {
        self.is_waiting = true;
        self.channel = Some(Rc::clone(channel));
        Err(Error::Call(CallError::Busy))
    }
}

impl Client {
    pub(crate) fn new(channel: Channel, turn: Rc<RefCell<Turn>>) -> Result<Self, Error> {
        Ok(Self {
            memory: files::attach(&channel, TRANSFER)?,
            channel: Rc::new(channel),
            room: Rc::default(),
            sent: VecDeque::new(),
            turn,
        })
    }

    /// Consegna la prossima risposta a chi l'ha chiesta. Restituisce falso se non è arrivata entro `timeout`.
    /// `own` è l'evento del thread attuale, che non va avvisato.
    fn deliver(&mut self, timeout: Option<Duration>, own: Option<&Rc<Event>>) -> bool {
        let answer = files::receive(&self.channel, timeout);
        match answer {
            Err(Error::Call(CallError::TimedOut)) => return false,
            // Il servizio non c'è più: nessuna avrà risposta.
            Err(Error::Call(error)) => {
                for ticket in self.sent.drain(..) {
                    ticket.put(Err(Error::Call(error)), own);
                }
            }
            answer => {
                if let Some(ticket) = self.sent.pop_front() {
                    ticket.put(answer, own);
                }
            }
        }
        self.room.announce();
        true
    }

    fn submit(
        &mut self,
        request: Request<'_>,
        source: &[u8],
        seat: Option<Seat>,
        waker: Option<Rc<Event>>,
    ) -> Result<Rc<Ticket>, Error> {
        let offset = seat.as_ref().map_or(0, Seat::offset);
        self.memory.write(offset, source);
        files::send(&self.channel, at(request, offset), None)?;
        let ticket = Rc::new(Ticket {
            answer: RefCell::new(None),
            waker,
            seat,
        });
        self.sent.push_back(Rc::clone(&ticket));
        Ok(ticket)
    }

    /// Copia i contenuti arrivati con una risposta.
    fn copy(&self, offset: usize, reply: &Reply, target: &mut [u8]) -> Result<(), Error> {
        if !target.is_empty() {
            let count = files::transferred(reply);
            let target = target.get_mut(..count).ok_or(Error::Reply)?;
            self.memory.read(offset, target);
        }
        Ok(())
    }

    /// Attende la risposta con il blocco.
    fn wait(&mut self, request: Request<'_>, source: &[u8], target: &mut [u8]) -> Answer {
        let ticket = self.submit(request, source, None, None)?;
        loop {
            if let Some(answer) = ticket.answer.take() {
                let (reply, handle) = answer?;
                self.copy(0, &reply, target)?;
                return Ok((reply, handle));
            }
            self.deliver(None, None);
        }
    }

    /// Ripete il passo di una chiamata, se è lo stesso.
    fn repeat(&self, turn: &mut Turn, request: &[u8], target: &mut [u8]) -> Option<Answer> {
        let Some(Step::Request {
            channel,
            request: old,
            state,
        }) = turn.steps.get_mut(turn.next)
        else {
            return None;
        };
        if !Rc::ptr_eq(channel, &self.channel) || old != request {
            return None;
        }
        if let State::Sent(ticket) = state {
            let Some(answer) = ticket.answer.take() else {
                return Some(turn.wait(&self.channel));
            };
            let mut result = answer.map(|(reply, _)| reply);
            let mut content = Vec::new();
            if let (Ok(reply), Some(seat)) = (&result, &ticket.seat) {
                match self.copy(seat.offset(), reply, target) {
                    // Chi riceve l'elenco di una cartella non lo conserva per la volta successiva.
                    Ok(()) if matches!(reply, Reply::Listed { .. }) => {
                        content = target[..files::transferred(reply)].to_vec();
                    }
                    Ok(()) => {}
                    Err(error) => result = Err(error),
                }
            }
            *state = State::Answered(result, content);
        } else if let State::Answered(_, content) = state {
            target[..content.len()].copy_from_slice(content);
        }
        turn.next += 1;
        match state {
            State::Answered(result, _) => Some(result.map(|reply| (reply, None))),
            State::Sent(_) => None,
        }
    }
}

impl Ticket {
    fn put(&self, answer: Answer, own: Option<&Rc<Event>>) {
        self.answer.replace(Some(answer));
        if let Some(waker) = &self.waker
            && own.is_none_or(|own| !Rc::ptr_eq(own, waker))
        {
            let _ = waker.signal();
        }
    }
}

impl Line for Client {
    fn room(&self) -> usize {
        if self.turn.borrow().is_active {
            SMALL
        } else {
            LARGE
        }
    }

    fn exchange(
        &mut self,
        request: Request<'_>,
        source: &[u8],
        target: &mut [u8],
    ) -> Result<(Reply, Option<Handle>), Error> {
        let turn = Rc::clone(&self.turn);
        let turn = &mut *turn.borrow_mut();
        if !turn.is_active {
            return self.wait(request, source, target);
        }
        if turn.is_waiting {
            return Err(Error::Call(CallError::Busy));
        }
        while !self.sent.is_empty() && self.deliver(Some(Duration::ZERO), turn.waker.as_ref()) {}
        let mut data = [0; files::MAX_REQUEST];
        let Some((kind, length)) = request.encode(&mut data) else {
            return Err(Error::Refused(files::FileError::Invalid.into()));
        };
        let mut key = kind.to_le_bytes().to_vec();
        key.extend_from_slice(&data[..length]);
        if let Some(answer) = self.repeat(turn, &key, target) {
            return answer;
        }
        turn.steps.truncate(turn.next);
        let has_content = !source.is_empty() || !target.is_empty();
        let seat = if has_content { self.room.take() } else { None };
        if self.sent.len() >= MAX_REQUESTS || has_content && seat.is_none() {
            self.room.waiting.borrow_mut().extend(turn.waker.clone());
            return turn.wait(&self.channel);
        }
        let ticket = self.submit(request, source, seat, turn.waker.clone())?;
        turn.steps.push(Step::Request {
            channel: Rc::clone(&self.channel),
            request: key,
            state: State::Sent(ticket),
        });
        turn.wait(&self.channel)
    }
}

/// La stessa richiesta, con i contenuti in un altro punto della memoria condivisa.
fn at(mut request: Request<'_>, start: usize) -> Request<'_> {
    match &mut request {
        Request::Read(transfer) | Request::Write(transfer) => transfer.offset = start as u32,
        Request::List { offset, .. } => *offset = start as u32,
        _ => {}
    }
    request
}
