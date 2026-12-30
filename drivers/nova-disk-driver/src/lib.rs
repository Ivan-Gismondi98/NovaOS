//! Dischi NVMe e VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-block`.
//!
//! Ogni disco ha il proprio processo. Ciò che dipende dal tipo di disco è in `nvme` e `virtio`; client, memoria e parti
//! sono in `nova-disk-server`.

#![no_std]

mod nvme;
mod virtio;

use core::time::Duration;

use nova_block::{Description, PROTOCOL, reply};
use nova_disk_server::{self as server, Direct, Server, Step};
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Saved};
use nova_driver_manifest::{FRAMEWORK, Identity, Manifest, Match, architecture, matches};
use nova_nvme::{CLASS, SUBCLASS};
use nova_rt::device::Control;
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

use crate::nvme::NvmeDisk;
use crate::virtio::VirtioDisk;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "disco",
    version: [0, 2, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64 | architecture::AARCH64,
    devices: matches([
        Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::BLOCK,
        },
        Match::Class {
            class: CLASS,
            subclass: SUBCLASS,
        },
    ]),
    memory_access: true,
    is_realtime: false,
    pages: 256,
    response_limit: 25_000,
};

/// Tempo concesso al disco: uno meccanico può doversi riavviare o rileggere più volte un settore. È inferiore
/// a quello del gestore, così chi aspetta riceve un errore.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Dati di una richiesta: memoria contigua, all'indirizzo che vale per il disco.
#[derive(Clone, Copy)]
struct Data {
    address: u64,
    /// Al massimo quella di [`Description::largest`].
    length: u32,
}

#[derive(Clone, Copy)]
enum Operation {
    Read { sector: u64, data: Data },
    Write { sector: u64, data: Data },
    Flush,
}

#[expect(clippy::large_enum_variant, reason = "ne esiste uno solo per processo")]
enum Disk {
    Nvme(NvmeDisk),
    Virtio(VirtioDisk),
}

pub struct DiskDriver {
    /// Prima di `server`, che contiene il dispositivo: alla chiusura usa ancora i registri.
    disk: Disk,
    server: Server<Direct>,
    description: Description,
}

impl Driver for DiskDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let configuration = |offset| control.read_configuration(offset);
        let identity = Identity::from_configuration(configuration(0)?, configuration(8)?);
        let (disk, description) = if (identity.class, identity.subclass) == (CLASS, SUBCLASS) {
            let (disk, description) = NvmeDisk::start(&control)?;
            (Disk::Nvme(disk), description)
        } else {
            let (disk, description) = VirtioDisk::start(&control)?;
            (Disk::Virtio(disk), description)
        };
        Ok(Self {
            disk,
            server: Server::new(Direct(control)),
            description,
        })
    }

    fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let client = request.client;
        let operation = match self.server.handle(request, buffer, self.description)? {
            Step::Reply(reply) => return Ok(reply),
            Step::Execute(operation) => operation,
        };
        let start = self.server.place(client).copied();
        let locate = |data: server::Data| Data {
            // Le operazioni con dati richiedono una memoria collegata.
            address: start.unwrap_or_default() + u64::from(data.offset),
            length: data.length,
        };
        let is_done = self.execute(match operation {
            server::Operation::Read { sector, data } => Operation::Read {
                sector,
                data: locate(data),
            },
            server::Operation::Write { sector, data } => Operation::Write {
                sector,
                data: locate(data),
            },
            server::Operation::Flush => Operation::Flush,
        })?;
        Ok(Reply::new(if is_done {
            reply::DONE
        } else {
            reply::FAILED
        }))
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.server.disconnect(client)
    }

    /// Ciò che è già scritto deve sopravvivere anche se la batteria si scarica.
    fn suspend(&mut self) -> Result<(), Error> {
        // Un disco che segnala un errore lo ripeterà a chi chiede di rendere permanenti i dati.
        self.execute(Operation::Flush).map(drop)
    }

    fn save(&mut self, client: usize) -> Option<Saved> {
        Some(self.server.save(client))
    }

    fn restore(&mut self, client: usize, saved: Saved) -> Result<bool, Error> {
        self.server.restore(client, saved, self.description)
    }
}

impl DiskDriver {
    /// Esegue un'operazione e ne attende la fine. Falso se il disco ha segnalato un errore.
    fn execute(&mut self, operation: Operation) -> Result<bool, Error> {
        match &mut self.disk {
            Disk::Nvme(disk) => disk.execute(operation),
            Disk::Virtio(disk) => disk.execute(operation),
        }
    }
}
