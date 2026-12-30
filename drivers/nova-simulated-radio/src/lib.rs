//! Radio Wi-Fi simulata, solo per le prove: una scheda di rete con il cavo, dall'altra parte del quale un programma
//! consegna i messaggi a un router vero. Vedere docs/network/wifi.md.
//!
//! Il sistema vero non la contiene. Ai client risponde come una scheda Wi-Fi: sente solo il canale e l'indirizzo scelti.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_ethernet::{Broken, MAX_PACKET, SLOTS};
use nova_ethernet_driver::AnyCard;
use nova_ethernet_port::Port;
use nova_intel_ethernet::{Model, VENDOR};
use nova_radio::simulated::{Joiner, split};
use nova_radio::{
    DESCRIBE, Description, Envelope, HighRates, OPEN, PROTOCOL, SET_ADDRESS, TUNE, is_card, reply,
};
use nova_rt::device::Control;
use nova_rt::ipc::Handle;

/// La scheda di QEMU chiamata `igb`: dove c'è questo driver non serve come scheda con il cavo.
pub const MANIFEST: Manifest<'_> = Manifest {
    name: "wifi",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: matches([Match::Model {
        vendor: VENDOR,
        device: Model::DEVICES[1].0,
    }]),
    memory_access: true,
    is_realtime: false,
    pages: 400,
    response_limit: 5000,
};

/// Quelli ammessi in Europa a 2,4 GHz.
const CHANNELS: [u8; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
/// Come una scheda economica: un flusso, gruppi fino a 64 KB. La velocità la sceglie il router e qui non cambia nulla: i
/// messaggi viaggiano comunque sul cavo.
const HIGH_RATES: HighRates = HighRates {
    streams: 1,
    has_short_interval: true,
    aggregation: 3,
};
const BATCH: usize = SLOTS as usize;
/// Pacchetti di un messaggio, al massimo.
const PARTS: usize = 2;

struct Client {
    number: usize,
    port: Port,
}

pub struct SimulatedRadio {
    card: AnyCard,
    /// Assegnato dal costruttore, e quello a cui risponde.
    address: [u8; 6],
    own: [u8; 6],
    channel: u8,
    client: Option<Client>,
    joiner: Joiner,
}

impl Driver for SimulatedRadio {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let mut card = AnyCard::start(control)?;
        Ok(Self {
            address: card.get().address(),
            own: card.get().address(),
            card,
            channel: CHANNELS[0],
            client: None,
            joiner: Joiner::default(),
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        Ok(match (request.kind, &buffer[..request.length]) {
            (DESCRIBE, []) => {
                let description = Description {
                    address: self.address,
                    high_rates: Some(HIGH_RATES),
                    channels: &CHANNELS,
                };
                match description.encode(buffer) {
                    Some(length) => Reply {
                        length,
                        ..Reply::new(reply::DESCRIPTION)
                    },
                    None => Reply::new(reply::REFUSED),
                }
            }
            (OPEN, []) => self.open(request.client),
            (TUNE, &[channel])
                if self.is_used_by(request.client) && CHANNELS.contains(&channel) =>
            {
                // Ciò che è già in coda parte prima, sul canale di prima.
                self.send()?;
                self.channel = channel;
                Reply::new(reply::TUNED)
            }
            (SET_ADDRESS, data)
                if self.is_used_by(request.client)
                    && let Ok(address) = data.try_into()
                    && is_card(address) =>
            {
                self.send()?;
                self.own = address;
                Reply::new(reply::MOVED)
            }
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
        if event < self.card.events().iter().flatten().count() {
            // Il cavo simulato non si scollega.
            self.card.get().signaled(event);
        }
    }

    fn update(&mut self) -> Result<(), Error> {
        self.receive()?;
        self.send()?;
        if let Some(client) = &mut self.client {
            client.port.notify()?;
        }
        Ok(())
    }
}

impl SimulatedRadio {
    fn is_used_by(&self, number: usize) -> bool {
        self.client
            .as_ref()
            .is_some_and(|client| client.number == number)
    }

    fn open(&mut self, number: usize) -> Reply {
        if self.client.is_some() && !self.is_used_by(number) {
            return Reply::new(reply::BUSY);
        }
        // La vecchia porta libera la sua memoria prima che ne serva altra.
        self.client = None;
        self.own = self.address;
        match Port::create() {
            Ok((port, handles)) => {
                self.client = Some(Client { number, port });
                Reply {
                    handles,
                    ..Reply::new(reply::OPENED)
                }
            }
            Err(_) => Reply::new(reply::REFUSED),
        }
    }

    /// Consegna i messaggi ricevuti sul canale in ascolto.
    fn receive(&mut self) -> Result<(), Error> {
        let mut packet = [0; MAX_PACKET];
        let mut count = 0;
        while count < BATCH
            && let Some(length) = self.card.get().receive(&mut packet)?
        {
            count += 1;
            let packet = packet.get(..length).unwrap_or_default();
            if let Some((envelope, frame)) = self.joiner.add(packet)
                && envelope.channel == self.channel
                // Come ogni scheda, sente solo i messaggi per il proprio indirizzo o per tutti.
                && let Some(receiver) = frame.get(4..10)
                && (receiver[0] & 1 != 0 || receiver == self.own)
                && let Some(client) = &mut self.client
            {
                let mut data = [0; Envelope::MAX_LENGTH];
                let end = Envelope::LENGTH + frame.len();
                data[..Envelope::LENGTH].copy_from_slice(&envelope.encode());
                data[Envelope::LENGTH..end].copy_from_slice(frame);
                // Un messaggio più corto di un'intestazione non serve a nessuno.
                if end >= nova_ethernet::HEADER && client.port.send(&data[..end]).is_err() {
                    self.client = None;
                }
            }
        }
        if count > 0 {
            self.card.get().finish_receiving()?;
        }
        Ok(())
    }

    fn send(&mut self) -> Result<(), Error> {
        let mut data = [0; Envelope::MAX_LENGTH];
        let mut count = 0;
        while count < BATCH / PARTS
            && self.card.get().has_room()?
            && let Some(client) = &mut self.client
        {
            let length = match client.port.receive(&mut data) {
                Ok(Some(length)) => length,
                Ok(None) => break,
                Err(Broken) => {
                    self.client = None;
                    break;
                }
            };
            count += 1;
            let Some((envelope, frame)) = Envelope::decode(&data[..length]) else {
                continue;
            };
            if envelope.channel != self.channel {
                continue;
            }
            let card = self.card.get();
            let mut result = Ok(());
            split(envelope, frame, |packet| {
                // Senza posto il messaggio va perso, come in ogni radio disturbata.
                if result.is_ok() && matches!(card.has_room(), Ok(true)) {
                    result = card.send(packet);
                }
            });
            result?;
        }
        if count > 0 {
            self.card.get().finish_sending();
        }
        Ok(())
    }
}
