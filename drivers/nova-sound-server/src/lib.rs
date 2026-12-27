//! Base comune dei driver delle schede audio: client e porte di una scheda, secondo il protocollo di `nova-sound`.
//!
//! La scheda lavora solo con la memoria del driver: i periodi si copiano da e verso la porta del
//! client, che così non può raggiungere le code della scheda e si può sostituire senza ripristinarla.

#![no_std]

use nova_driver::{Error, MAX_MESSAGE, Reply, Request};
use nova_rt::CallError;
use nova_rt::ipc::Handle;
use nova_sound::{Broken, CLOSE, DESCRIBE, Description, Direction, IDENTIFY, Name, OPEN, reply};
use nova_sound_port::{Handles, Receiver, Sender};

/// L'errore interno è del client, che perde la porta. Quello esterno è della scheda, e termina il driver.
pub type Moved = Result<Result<(), Broken>, Error>;

/// Ciò che una scheda deve saper fare.
pub trait Card {
    /// Vero se la scheda ha un'uscita o un ingresso adatto.
    fn has(&self, direction: Direction) -> bool;

    /// Nome scelto dal produttore, se la scheda lo comunica.
    fn name(&self) -> Name {
        Name::EMPTY
    }

    /// Prepara una direzione. Falso se la scheda rifiuta.
    fn open(&mut self, direction: Direction) -> Result<bool, Error>;

    /// Interrompe il suono di una direzione preparata.
    fn close(&mut self, direction: Direction) -> Result<(), Error>;

    /// Affida alla scheda i periodi del client e conclude quelli suonati.
    fn play(&mut self, port: &mut Receiver) -> Moved;

    /// Consegna al client i periodi registrati.
    fn record(&mut self, port: &mut Sender) -> Moved;
}

/// Client di una scheda.
#[derive(Default)]
pub struct Server {
    /// Nell'ordine di [`Direction`].
    clients: [Option<Client>; 2],
}

/// Client che usa una direzione. Finché c'è, la scheda la tiene pronta.
struct Client {
    number: usize,
    port: Port,
}

/// Lato del driver di una porta.
enum Port {
    Playback(Receiver),
    Capture(Sender),
}

impl Port {
    fn create(direction: Direction) -> Result<(Self, Handles), CallError> {
        Ok(match direction {
            Direction::Playback => {
                let (port, handles) = Receiver::create()?;
                (Self::Playback(port), handles)
            }
            Direction::Capture => {
                let (port, handles) = Sender::create()?;
                (Self::Capture(port), handles)
            }
        })
    }

    fn event(&self) -> &Handle {
        match self {
            Self::Playback(port) => port.event(),
            Self::Capture(port) => port.event(),
        }
    }

    fn notify(&mut self) -> Result<(), CallError> {
        match self {
            Self::Playback(port) => port.notify(),
            Self::Capture(port) => port.notify(),
        }
    }
}

impl Server {
    pub fn handle(
        &mut self,
        card: &mut dyn Card,
        request: &Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let direction = Direction::decode(&buffer[..request.length]);
        match (request.kind, direction) {
            (DESCRIBE, _) if request.length == 0 => {
                let description = Description {
                    playback: card.has(Direction::Playback),
                    capture: card.has(Direction::Capture),
                };
                buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                Ok(Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                })
            }
            (IDENTIFY, _) if request.length == 0 => {
                let name = card.name();
                let name = name.as_str().as_bytes();
                buffer[..name.len()].copy_from_slice(name);
                Ok(Reply {
                    length: name.len(),
                    ..Reply::new(reply::NAME)
                })
            }
            (OPEN, Some(direction)) => self.open(card, request.client, direction),
            (CLOSE, Some(direction)) => {
                if self.belongs_to(direction, request.client) {
                    self.close(card, direction)?;
                }
                Ok(Reply::new(reply::CLOSED))
            }
            _ => Ok(Reply::new(reply::REFUSED)),
        }
    }

    pub fn disconnect(&mut self, card: &mut dyn Card, client: usize) -> Result<(), Error> {
        for direction in Direction::ALL {
            if self.belongs_to(direction, client) {
                self.close(card, direction)?;
            }
        }
        Ok(())
    }

    /// Segnalati quando un client aggiunge o legge periodi.
    pub fn events(&self) -> impl Iterator<Item = &Handle> {
        let clients = self.clients.iter().flatten();
        clients.map(|client| client.port.event())
    }

    /// Passa i periodi tra i client e la scheda, dopo ogni segnale.
    pub fn update(&mut self, card: &mut dyn Card) -> Result<(), Error> {
        for direction in Direction::ALL {
            self.move_sound(card, direction)?;
        }
        Ok(())
    }

    fn belongs_to(&self, direction: Direction, number: usize) -> bool {
        let client = self.clients[direction as usize].as_ref();
        client.is_some_and(|client| client.number == number)
    }

    fn open(
        &mut self,
        card: &mut dyn Card,
        number: usize,
        direction: Direction,
    ) -> Result<Reply, Error> {
        if self.clients[direction as usize].is_some() && !self.belongs_to(direction, number) {
            return Ok(Reply::new(reply::BUSY));
        }
        self.close(card, direction)?;
        if !card.has(direction) {
            return Ok(Reply::new(reply::REFUSED));
        }
        // La porta si crea prima di preparare la scheda: un errore non lascia nulla a metà.
        let Ok((port, handles)) = Port::create(direction) else {
            return Ok(Reply::new(reply::REFUSED));
        };
        if !card.open(direction)? {
            return Ok(Reply::new(reply::REFUSED));
        }
        self.clients[direction as usize] = Some(Client { number, port });
        // Una registrazione comincia senza aspettare il client.
        self.move_sound(card, direction)?;
        Ok(Reply {
            handles,
            ..Reply::new(reply::OPENED)
        })
    }

    /// Ferma il suono e libera la direzione.
    pub fn close(&mut self, card: &mut dyn Card, direction: Direction) -> Result<(), Error> {
        match self.clients[direction as usize].take() {
            Some(_) => card.close(direction),
            None => Ok(()),
        }
    }

    fn move_sound(&mut self, card: &mut dyn Card, direction: Direction) -> Result<(), Error> {
        let Some(client) = &mut self.clients[direction as usize] else {
            return Ok(());
        };
        let moved = match &mut client.port {
            Port::Playback(port) => card.play(port)?,
            Port::Capture(port) => card.record(port)?,
        };
        if moved.is_err() {
            // Chi non rispetta il protocollo perde la porta.
            return self.close(card, direction);
        }
        Ok(client.port.notify()?)
    }
}
