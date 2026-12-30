//! Driver delle schede Wi-Fi Realtek RTL8821CE: memoria, avvisi e client. La scheda è in `nova-realtek-wifi`.
//! Vedere docs/network/wifi.md.

#![no_std]

mod registers;

use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_ethernet::{Broken, SLOTS};
use nova_ethernet_port::Port;
use nova_radio::{
    DESCRIBE, Description, Envelope, OPEN, PROTOCOL, SET_ADDRESS, TUNE, is_card, reply,
};
use nova_realtek_wifi::{
    CHANNELS, Card, DEVICE, Failure, Firmware, Interrupts, MAX_RECEIVED, MEMORY, REGISTERS, VENDOR,
};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, Handle};

use crate::registers::Direct;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "wifi-realtek",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: matches([Match::Model {
        vendor: VENDOR,
        device: DEVICE,
    }]),
    memory_access: true,
    is_realtime: false,
    // Metà è la memoria usata dalla scheda.
    pages: 900,
    response_limit: 5000,
};

/// Programma che lavora dentro la scheda, di Realtek. Vuoto se non è stato indicato durante la compilazione.
static FIRMWARE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rtw8821c_fw.bin"));

/// Regione dei registri.
const REGION: u8 = 2;
const BATCH: usize = SLOTS as usize;

/// Attesa tra due controlli di una scheda che non può avvisare: durante l'uso, e quando da un po' non passa niente.
const BUSY: Duration = Duration::from_millis(1);
const IDLE: Duration = Duration::from_millis(10);
/// Tempo dopo il quale la scheda è considerata a riposo.
const REST: Duration = Duration::from_millis(500);
/// Come sopra, se può avvisare: un avviso perso non deve fermare la rete.
const LOST: Duration = Duration::from_millis(100);

struct Client {
    number: usize,
    port: Port,
}

pub struct WirelessCard {
    card: Card<Direct>,
    /// Assente se la scheda non può avvisare: va controllata spesso.
    interrupt: Option<Event>,
    /// Ultimo messaggio passato.
    used: Duration,
    client: Option<Client>,
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

impl Driver for WirelessCard {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        if FIRMWARE.is_empty() {
            return Err(Error::Unusable("il programma della scheda Wi-Fi manca"));
        }
        let firmware = Firmware::decode(FIRMWARE)
            .ok_or(Error::Unusable("programma della scheda Wi-Fi non valido"))?;
        let (start, length) = control.map_registers(REGION)?;
        if length < REGISTERS {
            return Err(Error::Unusable("registri della scheda Wi-Fi mancanti"));
        }
        // SAFETY: i registri restano accessibili fino alla fine del programma.
        let mut bus = Direct(unsafe { Registers::new(start, length) });
        // Prima di concedere memoria alla scheda, che può ancora usare quella di un driver precedente.
        nova_realtek_wifi::silence(&mut bus);
        let memory = control.map_memory(MEMORY)?;
        // SAFETY: la memoria resta accessibile fino alla fine del programma e la usa solo la scheda.
        let shared = unsafe { Registers::new(memory.start, memory.length) };
        let interrupt = control.connect_interrupt(0).ok();
        let started = nova_rt::now();
        let card =
            Card::start(bus, shared, memory.address, &firmware, started).map_err(unusable)?;
        let now = nova_rt::now();
        let [version, minor, patch] = firmware.version;
        // Su un computer vero dice in una fotografia dello schermo fin dove si è arrivati.
        let _ = nova_rt::log_format(format_args!(
            "Wi-Fi Realtek pronto in {} ms: programma {version}.{minor}.{patch}, variante {}, {}",
            now.saturating_sub(started).as_millis(),
            card.variant(),
            if interrupt.is_some() {
                "con interrupt"
            } else {
                "senza interrupt"
            },
        ));
        Ok(Self {
            card,
            interrupt,
            used: now,
            client: None,
            _control: control,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        Ok(match (request.kind, &buffer[..request.length]) {
            (DESCRIBE, []) => {
                let description = Description {
                    address: self.card.address(),
                    // Il driver non usa ancora 802.11n, e non è mai stato provato su una scheda vera.
                    high_rates: None,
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
                // Ciò che è già arrivato o in coda appartiene al canale di prima.
                self.receive()?;
                self.send()?;
                self.card.tune(channel);
                Reply::new(reply::TUNED)
            }
            (SET_ADDRESS, data)
                if self.is_used_by(request.client)
                    && let Ok(address) = data.try_into()
                    && is_card(address) =>
            {
                self.receive()?;
                self.send()?;
                self.card.set_address(address);
                Reply::new(reply::MOVED)
            }
            _ => Reply::new(reply::REFUSED),
        })
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.client.take_if(|current| current.number == client);
        Ok(())
    }

    fn suspend(&mut self) -> Result<(), Error> {
        self.card.stop().map_err(unusable)
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        let interrupt = self.interrupt.as_ref().map(|interrupt| &interrupt.0);
        let port = self.client.as_ref().map(|client| client.port.event());
        interrupt.into_iter().chain(port)
    }

    fn deadline(&self) -> Option<Duration> {
        let now = nova_rt::now();
        let pause = if self.interrupt.is_some() {
            LOST
        } else if now.saturating_sub(self.used) > REST {
            IDLE
        } else {
            BUSY
        };
        // Senza client nessuno aspetta i messaggi, ma la scheda li riceve comunque.
        Some((now + pause).min(self.card.deadline()))
    }

    fn update(&mut self) -> Result<(), Error> {
        if self.card.acknowledge() == Interrupts::Lost {
            return Err(Error::Unusable("la scheda Wi-Fi non risponde più"));
        }
        self.receive()?;
        self.send()?;
        self.card.adapt(nova_rt::now());
        if let Some(client) = &mut self.client {
            client.port.notify()?;
        }
        Ok(())
    }
}

impl WirelessCard {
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
        self.card.set_address(self.card.address());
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

    fn receive(&mut self) -> Result<(), Error> {
        let mut buffer = [0; MAX_RECEIVED];
        let now = nova_rt::now();
        for _ in 0..BATCH {
            let received = self.card.receive(&mut buffer, now).map_err(unusable)?;
            let Some(received) = received else {
                break;
            };
            self.used = now;
            let (Some((frame, signal)), Some(client)) = (received, &mut self.client) else {
                continue;
            };
            let envelope = Envelope {
                channel: self.card.channel(),
                signal,
            };
            let mut data = [0; Envelope::MAX_LENGTH];
            let end = Envelope::LENGTH + frame.len();
            data[..Envelope::LENGTH].copy_from_slice(&envelope.encode());
            data[Envelope::LENGTH..end].copy_from_slice(frame);
            // Un messaggio più corto di un'intestazione non serve a nessuno.
            if end >= nova_ethernet::HEADER && client.port.send(&data[..end]).is_err() {
                self.client = None;
            }
        }
        Ok(())
    }

    fn send(&mut self) -> Result<(), Error> {
        let mut data = [0; Envelope::MAX_LENGTH];
        for _ in 0..BATCH {
            if !self.card.has_room().map_err(unusable)? {
                break;
            }
            let Some(client) = &mut self.client else {
                break;
            };
            let length = match client.port.receive(&mut data) {
                Ok(Some(length)) => length,
                Ok(None) => break,
                Err(Broken) => {
                    self.client = None;
                    break;
                }
            };
            let Some((envelope, frame)) = Envelope::decode(&data[..length]) else {
                continue;
            };
            if envelope.channel == self.card.channel() {
                let now = nova_rt::now();
                self.used = now;
                // Ciò che non si può trasmettere va perso, come in ogni radio disturbata.
                self.card.send(frame, now).map_err(unusable)?;
            }
        }
        Ok(())
    }
}

fn unusable(failure: Failure) -> Error {
    Error::Unusable(failure.0)
}
