//! Schermi raggiunti tramite il loro driver.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_rt::Rights;
use nova_rt::ipc::{Channel, Event, Handle, Message};
use nova_rt::memory::SharedMemory;
use nova_screen::{Area, Description, MAX_LENGTH, PROTOCOL, Request, Size, reply};

/// Un driver bloccato viene sostituito prima, e il canale si chiude.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenError {
    /// Gli schermi sono di un altro client.
    Busy,
    /// Il driver ha rifiutato la richiesta. Nulla è cambiato.
    Refused,
    /// Il driver non c'è più: serve un nuovo collegamento.
    Closed,
}

/// Canale verso il driver di una scheda grafica.
pub struct Card(Channel);

impl Card {
    #[must_use]
    pub fn new(channel: Channel) -> Self {
        Self(channel)
    }

    /// Canale su cui il driver avvisa quando termina, chiudendolo.
    #[must_use]
    pub fn channel(&self) -> &Channel {
        &self.0
    }

    pub fn describe(&self, screen: u32) -> Result<Description, ScreenError> {
        let mut answer = [0; Description::LENGTH];
        let (length, _) = self.ask(
            Request::Describe(screen),
            None,
            reply::DESCRIPTION,
            &mut answer,
        )?;
        Description::decode(&answer[..length]).ok_or(ScreenError::Closed)
    }

    /// Ottiene tutti gli schermi, finché il canale resta aperto. Restituisce l'evento segnalato quando
    /// cambia la descrizione di uno di essi.
    pub fn open(&self) -> Result<Event, ScreenError> {
        let (_, event) = self.ask(Request::Open, None, reply::OPENED, &mut [])?;
        event.map(Event).ok_or(ScreenError::Closed)
    }

    /// Mostra per intero l'immagine nella memoria, al posto della precedente.
    pub fn attach(
        &self,
        screen: u32,
        size: Size,
        memory: &SharedMemory,
    ) -> Result<(), ScreenError> {
        self.give(Request::Attach { screen, size }, memory)
    }

    pub fn detach(&self, screen: u32) -> Result<(), ScreenError> {
        self.request(Request::Detach(screen))
    }

    /// Aggiorna una zona. Al ritorno la memoria si può di nuovo modificare.
    pub fn show(&self, screen: u32, area: Area) -> Result<(), ScreenError> {
        self.request(Request::Show { screen, area })
    }

    /// Cambia l'immagine del puntatore. `x` e `y` ne indicano il punto attivo.
    pub fn set_cursor(&self, memory: &SharedMemory, x: u32, y: u32) -> Result<(), ScreenError> {
        self.give(Request::SetCursor { x, y }, memory)
    }

    pub fn move_cursor(&self, screen: u32, x: u32, y: u32) -> Result<(), ScreenError> {
        self.request(Request::MoveCursor { screen, x, y })
    }

    pub fn hide_cursor(&self) -> Result<(), ScreenError> {
        self.request(Request::HideCursor)
    }

    fn give(&self, request: Request, memory: &SharedMemory) -> Result<(), ScreenError> {
        // Il driver non ha motivo di scrivere nell'immagine.
        let copy = memory.0.duplicate(Rights::READ | Rights::TRANSFER);
        let copy = copy.map_err(|_| ScreenError::Refused)?;
        self.ask(request, Some(copy), reply::DONE, &mut [])
            .map(drop)
    }

    fn request(&self, request: Request) -> Result<(), ScreenError> {
        self.ask(request, None, reply::DONE, &mut []).map(drop)
    }

    /// Restituisce la lunghezza dei dati e il primo handle della risposta.
    fn ask(
        &self,
        request: Request,
        handle: Option<Handle>,
        expected: u32,
        answer: &mut [u8],
    ) -> Result<(usize, Option<Handle>), ScreenError> {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        let received = self
            .0
            .send(&mut message, TIMEOUT)
            .and_then(|()| self.0.receive(answer, TIMEOUT))
            .map_err(|_| ScreenError::Closed)?;
        let [first, ..] = received.handles;
        match (received.protocol, received.kind) {
            (PROTOCOL, kind) if kind == expected => Ok((received.length, first)),
            (PROTOCOL, reply::BUSY) => Err(ScreenError::Busy),
            (PROTOCOL, reply::REFUSED) => Err(ScreenError::Refused),
            _ => Err(ScreenError::Closed),
        }
    }
}
