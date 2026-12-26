//! Scheda di rete VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-ethernet`.
//!
//! La scheda lavora solo con la memoria del driver: i pacchetti si copiano nella porta del client, che
//! così non può raggiungere le code della scheda e si può sostituire senza ripristinarla.

#![no_std]

mod buffers;

use nova_driver::virtio::transport;
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_ethernet::{
    Address, Broken, DESCRIBE, Description, HEADER, Link, MAX_PACKET, OPEN, PROTOCOL, SLOTS, reply,
};
use nova_ethernet_port::Port;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, Handle};
use nova_virtio::{FIRST_DEVICE, Registers, VENDOR, kind};

use crate::buffers::Buffers;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "rete",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::NETWORK,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    is_realtime: false,
    pages: 400,
    response_limit: 2000,
};

/// Funzioni VirtIO.
const HAS_ADDRESS: u64 = 1 << 5;
const HAS_STATUS: u64 = 1 << 16;

/// Registri propri della scheda.
const STATUS: usize = 6;
const CONNECTED: u16 = 1;
/// Interrupt per le modifiche ai registri, dopo quelli delle due code.
const CHANGES: u16 = 2;

/// Pacchetti per direzione dopo ogni attesa: le richieste non aspettano a lungo. Sono tutti quelli che
/// code e porta possono contenere, quindi per ciò che resta è già arrivato un altro segnale.
const BATCH: usize = SLOTS as usize;

const _: () = assert!(BATCH >= buffers::COUNT);

/// Client che usa la scheda.
struct Client {
    number: usize,
    port: Port,
}

pub struct EthernetDriver {
    incoming: Buffers,
    outgoing: Buffers,
    registers: Registers,
    has_status: bool,
    address: Address,
    link: Link,
    /// Segnalato quando cambiano i registri della scheda, e quindi il cavo.
    changes: Event,
    client: Option<Client>,
    packet: [u8; MAX_PACKET],
    // Finché esiste, la scheda resta del driver.
    _control: Control,
}

impl Driver for EthernetDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        let accepted = transport.start(HAS_ADDRESS | HAS_STATUS)?;
        if accepted & HAS_ADDRESS == 0 {
            return Err(nova_virtio::Error::Features.into());
        }
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= STATUS + 2)
            .ok_or(nova_virtio::Error::Layout)?;
        let address = Address(core::array::from_fn(|index| registers.read(index)));
        if !address.is_unicast() {
            return Err(nova_virtio::Error::Response.into());
        }
        let mut incoming = Buffers::new(&control, &transport, 0)?;
        let outgoing = Buffers::new(&control, &transport, 1)?;
        let changes = control.connect_interrupt(CHANGES)?;
        transport.connect_changes(CHANGES)?;
        incoming.offer()?;
        transport.finish();
        incoming.notify();
        let mut driver = Self {
            incoming,
            outgoing,
            registers,
            has_status: accepted & HAS_STATUS != 0,
            address,
            link: Link::default(),
            changes,
            client: None,
            packet: [0; MAX_PACKET],
            _control: control,
        };
        driver.link.is_connected = driver.is_connected();
        Ok(driver)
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
        [
            &self.changes.0,
            self.incoming.interrupt(),
            self.outgoing.interrupt(),
        ]
        .into_iter()
        .chain(port)
    }

    fn signaled(&mut self, event: usize) {
        if event != 0 {
            return;
        }
        self.link = self.link.next(self.is_connected());
        if let Some(client) = &mut self.client {
            client.port.set_link(self.link);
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

impl EthernetDriver {
    /// Senza [`HAS_STATUS`] il cavo si considera collegato, come prevede VirtIO.
    fn is_connected(&self) -> bool {
        !self.has_status || self.registers.read::<u16>(STATUS) & CONNECTED != 0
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
            && let Some(length) = self.incoming.take(Some(&mut self.packet))?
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
            self.incoming.offer()?;
            self.incoming.notify();
        }
        Ok(())
    }

    /// Affida alla scheda i pacchetti del client.
    fn send(&mut self) -> Result<(), Error> {
        while self.outgoing.take(None)?.is_some() {}
        let mut count = 0;
        // Senza posto si riprende quando la scheda conclude un invio, e lo segnala.
        while count < BATCH
            && self.outgoing.has_room()
            && let Some(client) = &mut self.client
        {
            let received = client.port.receive(&mut self.packet);
            let Some(Some(length)) = self.check(received) else {
                break;
            };
            self.outgoing.send(&self.packet[..length])?;
            count += 1;
        }
        if count > 0 {
            self.outgoing.notify();
        }
        Ok(())
    }
}
