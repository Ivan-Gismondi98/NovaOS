//! Schede audio: dichiarazione e driver. Il protocollo per i client è in `nova-sound`.
//!
//! La scheda lavora solo con la memoria del driver: i periodi si copiano da e verso la porta del
//! client, che così non può raggiungere le code della scheda e si può sostituire senza ripristinarla.

#![no_std]

mod card;
mod hda;
mod virtio;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::CallError;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{CLOSE, DESCRIBE, Description, Direction, OPEN, PROTOCOL, reply};
use nova_sound_port::{Handles, Receiver, Sender};
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

use crate::card::AnyCard;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "audio",
    version: [0, 2, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::SOUND,
        }),
        Some(Match::Class {
            class: nova_hda::CLASS[0],
            subclass: nova_hda::CLASS[1],
        }),
        None,
        None,
    ],
    memory_access: true,
    is_realtime: true,
    pages: 400,
    response_limit: 5000,
};

pub struct SoundDriver {
    card: AnyCard,
    /// Client di ogni direzione, nell'ordine di [`Direction`].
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

impl Driver for SoundDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        Ok(Self {
            card: AnyCard::start(control)?,
            clients: [None, None],
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let direction = Direction::decode(&buffer[..request.length]);
        match (request.kind, direction) {
            (DESCRIBE, _) if request.length == 0 => {
                let card = self.card.get();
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
            (OPEN, Some(direction)) => self.open(request.client, direction),
            (CLOSE, Some(direction)) => {
                if self.belongs_to(direction, request.client) {
                    self.close(direction)?;
                }
                Ok(Reply::new(reply::CLOSED))
            }
            _ => Ok(Reply::new(reply::REFUSED)),
        }
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        for direction in Direction::ALL {
            if self.belongs_to(direction, client) {
                self.close(direction)?;
            }
        }
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let ports = self.clients.iter().flatten();
        let ports = ports.map(|client| client.port.event());
        self.card.events().into_iter().flatten().chain(ports)
    }

    fn update(&mut self) -> Result<(), Error> {
        self.card.get().update()?;
        for direction in Direction::ALL {
            self.move_sound(direction)?;
        }
        Ok(())
    }
}

impl SoundDriver {
    fn belongs_to(&self, direction: Direction, number: usize) -> bool {
        let client = self.clients[direction as usize].as_ref();
        client.is_some_and(|client| client.number == number)
    }

    fn open(&mut self, number: usize, direction: Direction) -> Result<Reply, Error> {
        if self.clients[direction as usize].is_some() && !self.belongs_to(direction, number) {
            return Ok(Reply::new(reply::BUSY));
        }
        self.close(direction)?;
        if !self.card.get().has(direction) {
            return Ok(Reply::new(reply::REFUSED));
        }
        // La porta si crea prima di preparare la scheda: un errore non lascia nulla a metà.
        let Ok((port, handles)) = Port::create(direction) else {
            return Ok(Reply::new(reply::REFUSED));
        };
        if !self.card.get().open(direction)? {
            return Ok(Reply::new(reply::REFUSED));
        }
        self.clients[direction as usize] = Some(Client { number, port });
        // Una registrazione comincia senza aspettare il client.
        self.move_sound(direction)?;
        Ok(Reply {
            handles,
            ..Reply::new(reply::OPENED)
        })
    }

    /// Ferma il suono e libera la direzione.
    fn close(&mut self, direction: Direction) -> Result<(), Error> {
        match self.clients[direction as usize].take() {
            Some(_) => self.card.get().close(direction),
            None => Ok(()),
        }
    }

    /// Passa i periodi tra il client e la scheda.
    fn move_sound(&mut self, direction: Direction) -> Result<(), Error> {
        let Some(client) = &mut self.clients[direction as usize] else {
            return Ok(());
        };
        let card = self.card.get();
        let moved = match &mut client.port {
            Port::Playback(port) => card.play(port)?,
            Port::Capture(port) => card.record(port)?,
        };
        if moved.is_err() {
            // Chi non rispetta il protocollo perde la porta.
            return self.close(direction);
        }
        Ok(client.port.notify()?)
    }
}

impl Drop for SoundDriver {
    /// Riprende i periodi in sospeso: QEMU fino alla versione 10 non li abbandona quando una scheda VirtIO viene
    /// ripristinata, e più tardi ne scriverebbe l'esito in memoria ormai di altri.
    fn drop(&mut self) {
        for direction in Direction::ALL {
            // Il driver sta terminando: se la scheda non risponde non resta altro da fare.
            let _ = self.close(direction);
        }
    }
}
