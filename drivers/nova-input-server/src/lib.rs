//! Base comune dei driver di input: conserva gli eventi e li consegna all'unico client che li riceve, secondo il
//! protocollo di `nova-input`.

#![no_std]

use core::ptr::NonNull;
use core::time::Duration;

use nova_driver::{Error, MAX_MESSAGE, Reply, Request};
use nova_input::{DESCRIBE, Description, Event, EventKind, MAX_EVENTS, OPEN, Queue, READ, reply};
use nova_rt::Rights;
use nova_rt::ipc;

/// Eventi conservati per un client che tarda a leggere.
const QUEUE_LENGTH: usize = 512;

pub struct Server {
    events: Queue<'static>,
    /// Client che riceve gli eventi e suo avviso.
    owner: Option<(usize, ipc::Event)>,
}

impl Server {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            events: Queue::new(allocate_events()?),
            owner: None,
        })
    }

    /// Esegue una richiesta. Se chi riceve gli eventi è cambiato o ne ha persi chiama `reset`, dopo il quale nulla
    /// deve risultare premuto.
    pub fn handle(
        &mut self,
        request: &Request,
        buffer: &mut [u8; MAX_MESSAGE],
        description: Description,
        reset: impl FnMut(),
    ) -> Reply {
        let owner = self.owner.as_ref().map(|(owner, _)| *owner);
        match request.kind {
            _ if request.length != 0 => Reply::new(reply::REFUSED),
            DESCRIBE => {
                buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                }
            }
            _ if owner.is_some_and(|owner| owner != request.client) => Reply::new(reply::BUSY),
            OPEN => self.open(request.client, reset),
            READ if owner.is_some() => Reply {
                length: self.read(buffer, reset),
                ..Reply::new(reply::EVENTS)
            },
            _ => Reply::new(reply::REFUSED),
        }
    }

    pub fn disconnect(&mut self, client: usize) {
        if self.owner.take_if(|(owner, _)| *owner == client).is_some() {
            self.events.clear();
        }
    }

    /// Aggiunge eventi avvenuti insieme, se qualcuno li riceve.
    pub fn push(&mut self, time: Duration, kinds: &[EventKind]) -> Result<(), Error> {
        self.change(|events| events.push(time, kinds))
    }

    /// Ricorda che alcuni eventi mancano.
    pub fn lose(&mut self, time: Duration) -> Result<(), Error> {
        self.change(|events| events.lose(time))
    }

    /// Modifica gli eventi in attesa e avvisa il client quando ce ne sono di nuovo.
    fn change(&mut self, change: impl FnOnce(&mut Queue<'static>)) -> Result<(), Error> {
        let Some((_, event)) = &self.owner else {
            return Ok(());
        };
        let was_empty = self.events.is_empty();
        change(&mut self.events);
        if was_empty && !self.events.is_empty() {
            event.signal()?;
        }
        Ok(())
    }

    /// Una nuova richiesta dello stesso client gli restituisce un nuovo avviso, e il precedente non serve più.
    fn open(&mut self, client: usize, mut reset: impl FnMut()) -> Reply {
        let event = ipc::Event::new().and_then(|event| {
            let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
            Ok((event, copy))
        });
        let Ok((event, copy)) = event else {
            return Reply::new(reply::REFUSED);
        };
        self.owner = Some((client, event));
        self.events.clear();
        reset();
        Reply {
            handles: [Some(copy), None, None, None],
            ..Reply::new(reply::OPENED)
        }
    }

    /// Copia gli eventi in attesa e restituisce i byte usati.
    fn read(&mut self, buffer: &mut [u8; MAX_MESSAGE], mut reset: impl FnMut()) -> usize {
        let (targets, _) = buffer.as_chunks_mut::<{ Event::LENGTH }>();
        let mut count = 0;
        for (target, event) in targets[..MAX_EVENTS].iter_mut().zip(&mut self.events) {
            if event.kind == EventKind::Lost {
                reset();
            }
            *target = event.encode();
            count += 1;
        }
        count * Event::LENGTH
    }
}

/// Spazio per gli eventi in attesa, troppo grande per lo stack.
fn allocate_events() -> Result<&'static mut [Event], Error> {
    let start = nova_rt::map(size_of::<[Event; QUEUE_LENGTH]>())?.cast::<Event>();
    let empty = Event {
        time: Duration::ZERO,
        is_last: true,
        kind: EventKind::Lost,
    };
    for index in 0..QUEUE_LENGTH {
        // SAFETY: la memoria appena ottenuta contiene tutti gli eventi, comincia da una pagina e nessun
        // altro la usa.
        unsafe { start.add(index).write(empty) };
    }
    // SAFETY: ora ogni evento è valido, e la memoria resta accessibile fino alla fine del programma.
    Ok(unsafe { NonNull::slice_from_raw_parts(start, QUEUE_LENGTH).as_mut() })
}
