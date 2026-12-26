//! Base comune dei driver degli schermi: messaggi, proprietario e avvisi.

#![no_std]
#![forbid(unsafe_code)]

use nova_driver::{Error, MAX_MESSAGE, Reply};
use nova_rt::ipc::Event;
use nova_rt::memory::SharedMemory;
use nova_rt::{CallError, Rights};
use nova_screen::{Area, Description, Request, Size, reply};

/// Ciò che ogni scheda fa a modo suo.
///
/// Le funzioni che restituiscono `bool` rispondono `false` se la richiesta va rifiutata, senza aver cambiato
/// nulla. Un errore significa invece che la scheda non è più affidabile.
pub trait Card {
    /// Descrizioni degli schermi, anche scollegati.
    fn screens(&self) -> &[Description];

    fn attach(&mut self, screen: u32, size: Size, memory: &SharedMemory) -> Result<bool, Error>;

    fn detach(&mut self, screen: u32) -> Result<bool, Error>;

    fn show(&mut self, screen: u32, area: Area) -> Result<bool, Error>;

    fn set_cursor(&mut self, _spot: [u32; 2], _memory: &SharedMemory) -> Result<bool, Error> {
        Ok(false)
    }

    /// `position` contiene schermo e coordinate.
    fn move_cursor(&mut self, _position: [u32; 3]) -> Result<bool, Error> {
        Ok(false)
    }

    fn hide_cursor(&mut self) -> Result<bool, Error> {
        Ok(false)
    }

    /// Il proprietario non c'è più: gli schermi si spengono.
    fn release(&mut self) -> Result<(), Error>;
}

/// Client che possiede gli schermi e suo evento.
#[derive(Default)]
pub struct Owner(Option<(usize, Event)>);

impl Owner {
    /// Esegue una richiesta, se il client ne ha il diritto.
    pub fn handle(
        &mut self,
        card: &mut impl Card,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let client = request.client;
        let decoded = Request::decode(request.kind, &buffer[..request.length]);
        if let Some(Request::Describe(screen)) = decoded {
            let Some(description) = card.screens().get(screen as usize) else {
                return Ok(Reply::new(reply::REFUSED));
            };
            buffer[..Description::LENGTH].copy_from_slice(&description.encode());
            return Ok(Reply {
                length: Description::LENGTH,
                ..Reply::new(reply::DESCRIPTION)
            });
        }
        if self.0.as_ref().is_some_and(|(owner, _)| *owner != client) {
            return Ok(Reply::new(reply::BUSY));
        }
        if decoded == Some(Request::Open) {
            return Ok(self.open(client));
        }
        let (Some(request), Some(_), [memory, ..]) = (decoded, &self.0, request.handles) else {
            return Ok(Reply::new(reply::REFUSED));
        };
        let memory = memory.map(SharedMemory);
        let is_done = match (request, memory) {
            (Request::Attach { screen, size }, Some(memory)) => {
                card.attach(screen, size, &memory)?
            }
            (Request::Detach(screen), None) => card.detach(screen)?,
            (Request::Show { screen, area }, None) => card.show(screen, area)?,
            (Request::SetCursor { x, y }, Some(memory)) => card.set_cursor([x, y], &memory)?,
            (Request::MoveCursor { screen, x, y }, None) => card.move_cursor([screen, x, y])?,
            (Request::HideCursor, None) => card.hide_cursor()?,
            _ => false,
        };
        Ok(Reply::new(if is_done {
            reply::DONE
        } else {
            reply::REFUSED
        }))
    }

    /// Una nuova richiesta dello stesso client gli restituisce un nuovo evento, e il precedente non serve più.
    fn open(&mut self, client: usize) -> Reply {
        let event = Event::new().and_then(|event| {
            let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
            Ok((event, copy))
        });
        let Ok((event, copy)) = event else {
            return Reply::new(reply::REFUSED);
        };
        self.0 = Some((client, event));
        Reply {
            handles: [Some(copy), None, None, None],
            ..Reply::new(reply::OPENED)
        }
    }

    /// Il client si è scollegato.
    pub fn disconnect(&mut self, card: &mut impl Card, client: usize) -> Result<(), Error> {
        match self.0.take_if(|(owner, _)| *owner == client) {
            Some(_) => card.release(),
            None => Ok(()),
        }
    }

    /// Le descrizioni sono cambiate.
    pub fn notify(&self) -> Result<(), CallError> {
        match &self.0 {
            Some((_, event)) => event.signal(),
            None => Ok(()),
        }
    }
}
