//! Schede di rete: dichiarazione e driver. Il protocollo per i client è in `nova-ethernet`.
//!
//! La scheda lavora solo con la memoria del driver: i pacchetti si copiano nella porta del client, che
//! così non può raggiungere le code della scheda e si può sostituire senza ripristinarla. `card` elenca ciò che
//! ogni scheda deve saper fare; il resto non dipende dal modello.

#![no_std]

mod card;
mod intel;
mod realtek;
mod virtio;

use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_ethernet::{
    Address, Broken, DESCRIBE, Description, HEADER, Link, MAX_PACKET, OPEN, PROTOCOL, SLOTS, reply,
};
use nova_ethernet_port::Port;
use nova_intel_ethernet::Model;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

pub use crate::card::{AnyCard, Card, Events};

const fn intel(index: usize) -> Match {
    Match::Model {
        vendor: nova_intel_ethernet::VENDOR,
        device: Model::DEVICES[index].0,
    }
}

const fn realtek(index: usize) -> Match {
    Match::Model {
        vendor: nova_realtek_ethernet::VENDOR,
        device: nova_realtek_ethernet::DEVICES[index],
    }
}

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "rete",
    version: [0, 3, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64 | architecture::AARCH64,
    devices: matches([
        Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::NETWORK,
        },
        intel(0),
        intel(1),
        realtek(0),
        realtek(1),
        realtek(2),
        realtek(3),
        realtek(4),
        realtek(5),
    ]),
    memory_access: true,
    is_realtime: false,
    pages: 400,
    // Comprende l'avvio di una scheda fisica.
    response_limit: 5000,
};

/// Pacchetti per direzione dopo ogni attesa: le richieste non aspettano a lungo. Sono tutti quelli che
/// code e porta possono contenere, quindi per ciò che resta è già arrivato un altro segnale.
const BATCH: usize = SLOTS as usize;

const _: () = assert!(BATCH >= card::COUNT);

/// Client che usa la scheda.
struct Client {
    number: usize,
    port: Port,
}

pub struct EthernetDriver {
    card: AnyCard,
    address: Address,
    link: Link,
    client: Option<Client>,
    packet: [u8; MAX_PACKET],
}

impl Driver for EthernetDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let mut card = AnyCard::start(control)?;
        let address = Address(card.get().address());
        if !address.is_unicast() {
            return Err(Error::Unusable("scheda di rete senza indirizzo"));
        }
        let link = Link {
            is_connected: card.get().is_connected(),
            ..Link::default()
        };
        Ok(Self {
            card,
            address,
            link,
            client: None,
            packet: [0; MAX_PACKET],
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        Ok(match request.kind {
            DESCRIBE if request.length == 0 => {
                let description = Description {
                    address: self.address,
                    connected: self.link.is_connected,
                };
                buffer[..Description::LENGTH].copy_from_slice(&description.encode());
                Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                }
            }
            OPEN if request.length == 0 => self.open(request.client),
            _ => Reply::new(reply::REFUSED),
        })
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.client.take_if(|current| current.number == client);
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let port = self.client.as_ref().map(|client| client.port.event());
        self.card.events().into_iter().flatten().chain(port)
    }

    fn deadline(&self) -> Option<Duration> {
        self.card.deadline()
    }

    fn signaled(&mut self, event: usize) {
        // Quello dopo è della porta.
        if event >= self.card.events().iter().flatten().count() {
            return;
        }
        if self.card.get().signaled(event) {
            self.update_link();
        }
    }

    fn update(&mut self) -> Result<(), Error> {
        // Una scheda che non può avvisare va controllata ogni volta.
        if self.card.deadline().is_some() && self.card.get().signaled(0) {
            self.update_link();
        }
        self.receive()?;
        self.send()?;
        if let Some(client) = &mut self.client {
            client.port.notify()?;
        }
        Ok(())
    }
}

impl EthernetDriver {
    fn update_link(&mut self) {
        self.link = self.link.next(self.card.get().is_connected());
        if let Some(client) = &mut self.client {
            client.port.set_link(self.link);
        }
    }

    fn open(&mut self, number: usize) -> Reply {
        if let Some(client) = &self.client
            && client.number != number
        {
            return Reply::new(reply::BUSY);
        }
        // La vecchia porta libera la sua memoria prima che ne serva altra.
        self.client = None;
        match Port::create() {
            Ok((mut port, handles)) => {
                port.set_link(self.link);
                self.client = Some(Client { number, port });
                Reply {
                    handles,
                    ..Reply::new(reply::OPENED)
                }
            }
            Err(_) => Reply::new(reply::REFUSED),
        }
    }

    /// Chiude la porta di chi non rispetta il protocollo.
    fn check<T>(&mut self, result: Result<T, Broken>) -> Option<T> {
        if result.is_err() {
            self.client = None;
        }
        result.ok()
    }

    /// Consegna i pacchetti ricevuti.
    fn receive(&mut self) -> Result<(), Error> {
        let mut count = 0;
        while count < BATCH
            && let Some(length) = self.card.get().receive(&mut self.packet)?
        {
            count += 1;
            // Senza un client, o se non legge abbastanza in fretta, il pacchetto va perso.
            if (HEADER..=MAX_PACKET).contains(&length)
                && let Some(client) = &mut self.client
            {
                let sent = client.port.send(&self.packet[..length]);
                self.check(sent);
            }
        }
        if count > 0 {
            self.card.get().finish_receiving()?;
        }
        Ok(())
    }

    /// Affida alla scheda i pacchetti del client.
    fn send(&mut self) -> Result<(), Error> {
        let mut count = 0;
        // Senza posto si riprende quando la scheda conclude un invio, e lo segnala.
        while count < BATCH
            && self.card.get().has_room()?
            && let Some(client) = &mut self.client
        {
            let received = client.port.receive(&mut self.packet);
            let Some(Some(length)) = self.check(received) else {
                break;
            };
            self.card.get().send(&self.packet[..length])?;
            count += 1;
        }
        if count > 0 {
            self.card.get().finish_sending();
        }
        Ok(())
    }
}
