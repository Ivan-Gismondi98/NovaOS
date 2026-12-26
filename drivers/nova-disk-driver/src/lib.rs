//! Dischi NVMe e VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-block`.
//!
//! Ogni disco ha il proprio processo. Ciò che dipende dal tipo di disco è in `nvme` e `virtio`; il resto, cioè
//! client, memoria e parti, è comune.

#![no_std]

mod nvme;
mod virtio;

use core::time::Duration;

use nova_block::{Description, PROTOCOL, Part, Request, Transfer, reply};
use nova_driver::{Driver, Error, MAX_CLIENTS, MAX_MESSAGE, Reply};
use nova_driver_manifest::{FRAMEWORK, Identity, Manifest, Match, architecture};
use nova_nvme::{CLASS, SUBCLASS};
use nova_rt::device::Control;
use nova_rt::memory::SharedMemory;
use nova_rt::{CONTIGUOUS_MEMORY, CallError};
use nova_virtio::{FIRST_DEVICE, VENDOR, kind};

use crate::nvme::NvmeDisk;
use crate::virtio::VirtioDisk;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "disco",
    version: [0, 2, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::BLOCK,
        }),
        Some(Match::Class {
            class: CLASS,
            subclass: SUBCLASS,
        }),
        None,
        None,
    ],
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

/// Memoria di un client, raggiungibile dal disco.
struct Attached {
    address: u64,
    length: u64,
    /// Il disco la può scrivere.
    writable: bool,
}

pub struct DiskDriver {
    /// Prima di `control`: alla chiusura usa ancora i registri.
    disk: Disk,
    control: Control,
    description: Description,
    attached: [Option<Attached>; MAX_CLIENTS],
    /// Parte del disco che ogni client può raggiungere, se non è il disco intero.
    parts: [Option<Part>; MAX_CLIENTS],
    /// Client che possono solo leggere.
    protected: [bool; MAX_CLIENTS],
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
            description,
            attached: [const { None }; MAX_CLIENTS],
            parts: [None; MAX_CLIENTS],
            protected: [false; MAX_CLIENTS],
            control,
        })
    }

    fn handle(
        &mut self,
        request: nova_driver::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply, Error> {
        let client = request.client;
        let kind = match Request::decode(request.kind, &buffer[..request.length]) {
            Some(Request::Describe) => {
                buffer[..Description::LENGTH].copy_from_slice(&self.describe(client).encode());
                return Ok(Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                });
            }
            Some(Request::Attach) => {
                let [memory, ..] = request.handles;
                self.detach(client)?;
                match memory {
                    Some(memory) => self.attach(client, &SharedMemory(memory))?,
                    None => reply::REFUSED,
                }
            }
            Some(Request::Read(transfer)) => self.transfer(client, false, transfer)?,
            Some(Request::Write(transfer)) => self.transfer(client, true, transfer)?,
            Some(Request::Flush) => self.execute(Operation::Flush)?,
            Some(Request::Share(part)) => match (self.part(client).part(part), request.free) {
                (Some(part), Some(free)) => {
                    self.parts[free] = Some(part);
                    self.protected[free] = self.protected[client];
                    reply::SHARED
                }
                _ => reply::REFUSED,
            },
            Some(Request::Protect) => {
                self.protected[client] = true;
                reply::DONE
            }
            None => reply::REFUSED,
        };
        Ok(Reply {
            share: kind == reply::SHARED,
            ..Reply::new(kind)
        })
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.parts[client] = None;
        self.protected[client] = false;
        self.detach(client)
    }
}

impl DiskDriver {
    /// Parte del disco che il client può raggiungere.
    fn part(&self, client: usize) -> Part {
        self.parts[client].unwrap_or(Part {
            first: 0,
            sectors: self.description.sectors,
        })
    }

    /// Descrizione della parte raggiungibile, come se fosse un disco.
    fn describe(&self, client: usize) -> Description {
        Description {
            sectors: self.part(client).sectors,
            read_only: self.description.read_only || self.protected[client],
            ..self.description
        }
    }

    fn detach(&mut self, client: usize) -> Result<(), Error> {
        // Tra una richiesta e l'altra il disco non usa nessuna memoria dei client.
        if let Some(memory) = self.attached[client].take() {
            self.control.detach(memory.address)?;
        }
        Ok(())
    }

    /// Collega al disco la memoria di un client. Restituisce il tipo della risposta.
    fn attach(&mut self, client: usize, memory: &SharedMemory) -> Result<u32, Error> {
        // Renderla accessibile per un momento ne rivela lunghezza e diritti. Il disco va protetto da
        // richieste oltre la memoria o contrarie ai diritti: può reagire bloccandosi per tutti.
        let (mapping, writable) = match memory.map(true) {
            Err(CallError::Rights) => (memory.map(false), false),
            mapping => (mapping, true),
        };
        let Ok(mapping) = mapping else {
            return Ok(reply::REFUSED);
        };
        // Il disco riceve un solo indirizzo: oltre questa dimensione raggiungerebbe memoria altrui.
        if mapping.length() as u64 > CONTIGUOUS_MEMORY {
            return Ok(reply::REFUSED);
        }
        let address = match self.control.attach(memory) {
            Ok(address) => address,
            Err(CallError::Closed) => return Err(CallError::Closed.into()),
            // Già collegata per un altro client, oppure memoria del driver esaurita.
            Err(_) => return Ok(reply::REFUSED),
        };
        self.attached[client] = Some(Attached {
            address,
            length: mapping.length() as u64,
            writable,
        });
        Ok(reply::DONE)
    }

    fn transfer(
        &mut self,
        client: usize,
        is_write: bool,
        transfer: Transfer,
    ) -> Result<u32, Error> {
        let description = self.describe(client);
        let memory = match &self.attached[client] {
            Some(memory) if transfer.fits(&description, memory.length) => memory,
            _ => return Ok(reply::REFUSED),
        };
        if is_write && description.read_only || !is_write && !memory.writable {
            return Ok(reply::REFUSED);
        }
        let data = Data {
            address: memory.address + u64::from(transfer.offset),
            // `fits` limita la lunghezza a quella massima.
            length: transfer.length() as u32,
        };
        let sector = self.part(client).first + transfer.sector;
        self.execute(if is_write {
            Operation::Write { sector, data }
        } else {
            Operation::Read { sector, data }
        })
    }

    /// Esegue un'operazione e ne attende la fine. Restituisce il tipo della risposta.
    fn execute(&mut self, operation: Operation) -> Result<u32, Error> {
        let is_done = match &mut self.disk {
            Disk::Nvme(disk) => disk.execute(operation)?,
            Disk::Virtio(disk) => disk.execute(operation)?,
        };
        Ok(if is_done { reply::DONE } else { reply::FAILED })
    }
}
