//! Disco VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-block`.

#![no_std]

use core::time::Duration;

use nova_block::{Description, PROTOCOL, Part, Request, SECTOR, Transfer, reply};
use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Driver, Error, MAX_CLIENTS, MAX_MESSAGE, Reply};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::Control;
use nova_rt::memory::SharedMemory;
use nova_rt::{CONTIGUOUS_MEMORY, CallError};
use nova_virtio::{Buffer, FIRST_DEVICE, Registers, VENDOR, kind};

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "disco",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::BLOCK,
        }),
        None,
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

/// Byte di una richiesta. QEMU divide i dati in pagine e ne accetta al massimo 1024.
const MAX_TRANSFER: u32 = 1024 * 1024;

/// Funzioni VirtIO.
const LARGEST_BUFFER: u64 = 1 << 1;
const READ_ONLY: u64 = 1 << 5;
const FLUSH: u64 = 1 << 9;

/// Memoria del driver: intestazione della richiesta ed esito.
const HEADER_LENGTH: u32 = 16;
const STATUS: usize = 16;
const SHARED: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Operation {
    Read = 0,
    Write = 1,
    Flush = 4,
}

/// Memoria di un client, raggiungibile dal disco.
struct Attached {
    address: u64,
    length: u64,
    /// Il disco la può scrivere.
    writable: bool,
}

pub struct DiskDriver {
    control: Control,
    queue: InterruptQueue,
    memory: Registers,
    /// Indirizzo di `memory` per il dispositivo.
    address: u64,
    description: Description,
    can_flush: bool,
    attached: [Option<Attached>; MAX_CLIENTS],
    /// Parte del disco che ogni client può raggiungere, se non è il disco intero.
    parts: [Option<Part>; MAX_CLIENTS],
    /// Client che possono solo leggere.
    protected: [bool; MAX_CLIENTS],
}

impl Driver for DiskDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        let accepted = transport.start(READ_ONLY | FLUSH | LARGEST_BUFFER)?;
        let queue = InterruptQueue::new(&control, &transport, 0, 8)?;
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= 12)
            .ok_or(nova_virtio::Error::Layout)?;
        let mut largest = MAX_TRANSFER;
        if accepted & LARGEST_BUFFER != 0 {
            largest = largest.min(registers.read(8));
        }
        let largest = largest / SECTOR as u32;
        if largest == 0 {
            return Err(nova_virtio::Error::Layout.into());
        }
        let memory = control.map_memory(SHARED)?;
        transport.finish();
        Ok(Self {
            queue,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
            description: Description {
                sectors: read_sectors(&registers),
                largest,
                read_only: accepted & READ_ONLY != 0,
            },
            can_flush: accepted & FLUSH != 0,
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
            Some(Request::Read(transfer)) => self.transfer(client, Operation::Read, transfer)?,
            Some(Request::Write(transfer)) => self.transfer(client, Operation::Write, transfer)?,
            // Senza questa funzione il disco non conclude una scrittura prima di averla resa
            // permanente.
            Some(Request::Flush) if !self.can_flush => reply::DONE,
            Some(Request::Flush) => self.execute(Operation::Flush, 0, None)?,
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

/// La dimensione occupa due registri: si rilegge finché è stabile, perché può cambiare.
fn read_sectors(registers: &Registers) -> u64 {
    let read = || u64::from(registers.read::<u32>(0)) | u64::from(registers.read::<u32>(4)) << 32;
    let mut previous = read();
    loop {
        let current = read();
        if current == previous {
            return current;
        }
        previous = current;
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
        operation: Operation,
        transfer: Transfer,
    ) -> Result<u32, Error> {
        let reading = operation == Operation::Read;
        let memory = match &self.attached[client] {
            Some(memory) if transfer.fits(&self.describe(client), memory.length) => memory,
            _ => return Ok(reply::REFUSED),
        };
        if reading && !memory.writable || !reading && self.describe(client).read_only {
            return Ok(reply::REFUSED);
        }
        let data = Buffer {
            address: memory.address + u64::from(transfer.offset),
            // `fits` limita la lunghezza a quella massima.
            length: transfer.length() as u32,
            writable: reading,
        };
        let sector = self.part(client).first + transfer.sector;
        self.execute(operation, sector, Some(data))
    }

    /// Esegue un'operazione e ne attende la fine. Restituisce il tipo della risposta.
    fn execute(
        &mut self,
        operation: Operation,
        sector: u64,
        data: Option<Buffer>,
    ) -> Result<u32, Error> {
        const SUCCESS: u8 = 0;
        const FAILURE: u8 = 1;
        /// Nessun esito valido: rivela un dispositivo che non lo ha scritto.
        const MISSING: u8 = 0xff;
        self.memory.write(0, operation as u32);
        self.memory.write(4, 0_u32);
        self.memory.write_u64(8, sector);
        self.memory.write(STATUS, MISSING);

        let header = Buffer {
            address: self.address,
            length: HEADER_LENGTH,
            writable: false,
        };
        let status = Buffer {
            address: self.address + STATUS as u64,
            length: 1,
            writable: true,
        };
        let mut buffers = [header, status, status];
        let mut count = 2;
        let mut expected = status.length;
        if let Some(data) = data {
            buffers[1] = data;
            count = 3;
            if data.writable {
                expected += data.length;
            }
        }
        // SAFETY: nessun riferimento Rust indica mai la memoria usata, qui o nei client. Se la
        // risposta non arriva il driver termina e il kernel ripristina il disco prima di liberarla.
        unsafe { self.queue.submit(&buffers[..count]) }.ok_or(nova_virtio::Error::Queue)?;
        let completed = self.queue.complete(TIMEOUT)?;
        match self.memory.read(STATUS) {
            // Una lettura parziale lascerebbe nella memoria dati precedenti.
            SUCCESS if completed.length < expected => Err(nova_virtio::Error::Response.into()),
            SUCCESS => Ok(reply::DONE),
            FAILURE => Ok(reply::FAILED),
            _ => Err(nova_virtio::Error::Response.into()),
        }
    }
}
