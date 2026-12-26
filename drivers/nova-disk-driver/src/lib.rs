//! Disco VirtIO: dichiarazione e driver. Il protocollo per i client è in `nova-block`.

#![no_std]

use core::time::Duration;

use nova_block::{Description, PROTOCOL, Request, SECTOR, reply};
use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::Control;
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
    pages: 256,
    response_limit: 10_000,
};

/// Tempo concesso al disco, inferiore a quello del gestore. Uno svuotamento può essere lento.
const TIMEOUT: Duration = Duration::from_secs(5);

/// Funzioni VirtIO.
const READ_ONLY: u64 = 1 << 5;
const FLUSH: u64 = 1 << 9;

/// Memoria condivisa: intestazione della richiesta, esito e settore.
const HEADER_LENGTH: u32 = 16;
const STATUS: usize = 16;
const DATA: usize = 512;
const SHARED: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Operation {
    Read = 0,
    Write = 1,
    Flush = 4,
}

pub struct DiskDriver {
    queue: InterruptQueue,
    memory: Registers,
    /// Indirizzo di `memory` per il dispositivo.
    address: u64,
    description: Description,
    can_flush: bool,
}

impl Driver for DiskDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        let accepted = transport.start(READ_ONLY | FLUSH)?;
        let queue = InterruptQueue::new(&control, &transport, 0, 8)?;
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= 8)
            .ok_or(nova_virtio::Error::Layout)?;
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
                read_only: accepted & READ_ONLY != 0,
            },
            can_flush: accepted & FLUSH != 0,
        })
    }

    fn handle(
        &mut self,
        kind: u32,
        buffer: &mut [u8; MAX_MESSAGE],
        length: usize,
    ) -> Result<Reply, Error> {
        let Description { sectors, read_only } = self.description;
        let kind = match Request::decode(kind, &buffer[..length]) {
            Some(Request::Describe) => {
                buffer[..Description::LENGTH].copy_from_slice(&self.description.encode());
                return Ok(Reply {
                    kind: reply::DESCRIPTION,
                    length: Description::LENGTH,
                });
            }
            Some(Request::Read { sector }) if sector < sectors => {
                if self.execute(Operation::Read, sector)? {
                    for (index, byte) in buffer[..SECTOR].iter_mut().enumerate() {
                        *byte = self.memory.read(DATA + index);
                    }
                    return Ok(Reply {
                        kind: reply::DATA,
                        length: SECTOR,
                    });
                }
                reply::FAILED
            }
            Some(Request::Write { sector, data }) if sector < sectors && !read_only => {
                for (index, byte) in data.iter().enumerate() {
                    self.memory.write(DATA + index, *byte);
                }
                outcome(self.execute(Operation::Write, sector)?)
            }
            // Senza questa funzione il disco non conclude una scrittura prima di averla resa
            // permanente.
            Some(Request::Flush) if !self.can_flush => reply::DONE,
            Some(Request::Flush) => outcome(self.execute(Operation::Flush, 0)?),
            _ => reply::REFUSED,
        };
        Ok(Reply { kind, length: 0 })
    }
}

fn outcome(success: bool) -> u32 {
    if success { reply::DONE } else { reply::FAILED }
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
    /// Esegue un'operazione e ne attende la fine. Falso se il disco segnala un errore.
    fn execute(&mut self, operation: Operation, sector: u64) -> Result<bool, Error> {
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
        let data = Buffer {
            address: self.address + DATA as u64,
            length: SECTOR as u32,
            writable: operation == Operation::Read,
        };
        let status = Buffer {
            address: self.address + STATUS as u64,
            length: 1,
            writable: true,
        };
        let buffers = if operation == Operation::Flush {
            &[header, status][..]
        } else {
            &[header, data, status][..]
        };
        // SAFETY: nessun riferimento indica mai la memoria condivisa. Se la risposta non arriva il
        // driver termina senza più usarla.
        unsafe { self.queue.submit(buffers) }.ok_or(nova_virtio::Error::Queue)?;
        let completed = self.queue.complete(TIMEOUT)?;
        match self.memory.read(STATUS) {
            // Un settore letto solo in parte conterrebbe dati di una richiesta precedente.
            SUCCESS if operation == Operation::Read && completed.length <= SECTOR as u32 => {
                Err(nova_virtio::Error::Response.into())
            }
            SUCCESS => Ok(true),
            FAILURE => Ok(false),
            _ => Err(nova_virtio::Error::Response.into()),
        }
    }
}
