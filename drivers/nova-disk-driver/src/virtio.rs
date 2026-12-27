//! Disco virtuale VirtIO.

use nova_block::{Description, SECTOR};
use nova_driver::Error;
use nova_driver::virtio::{InterruptQueue, transport};
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_virtio::Buffer;

use crate::{Data, Operation, TIMEOUT};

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

pub(crate) struct VirtioDisk {
    queue: InterruptQueue,
    memory: Registers,
    /// Indirizzo di `memory` per il dispositivo.
    address: u64,
    can_flush: bool,
}

impl VirtioDisk {
    pub(crate) fn start(control: &Control) -> Result<(Self, Description), Error> {
        let transport = transport(control)?;
        let accepted = transport.start(READ_ONLY | FLUSH | LARGEST_BUFFER)?;
        let queue = InterruptQueue::new(control, &transport, 0, 8)?;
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
        let disk = Self {
            queue,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
            can_flush: accepted & FLUSH != 0,
        };
        let description = Description {
            sectors: read_sectors(&registers),
            largest,
            read_only: accepted & READ_ONLY != 0,
            block: 1,
        };
        Ok((disk, description))
    }

    /// Esegue un'operazione e ne attende la fine. Falso se il disco ha segnalato un errore.
    pub(crate) fn execute(&mut self, operation: Operation) -> Result<bool, Error> {
        const SUCCESS: u8 = 0;
        const FAILURE: u8 = 1;
        /// Nessun esito valido: rivela un dispositivo che non lo ha scritto.
        const MISSING: u8 = 0xff;
        let buffer = |data: Data, writable| {
            Some(Buffer {
                address: data.address,
                length: data.length,
                writable,
            })
        };
        let (kind, sector, data) = match operation {
            Operation::Read { sector, data } => (0_u32, sector, buffer(data, true)),
            Operation::Write { sector, data } => (1, sector, buffer(data, false)),
            // Senza questa funzione il disco non conclude una scrittura prima di averla resa permanente.
            Operation::Flush if !self.can_flush => return Ok(true),
            Operation::Flush => (4, 0, None),
        };
        self.memory.write(0, kind);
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
            SUCCESS => Ok(true),
            FAILURE => Ok(false),
            _ => Err(nova_virtio::Error::Response.into()),
        }
    }
}

/// La dimensione occupa due registri: si rilegge finché è stabile, perché può cambiare.
fn read_sectors(registers: &Registers) -> u64 {
    let mut previous = registers.read_u64(0);
    loop {
        let current = registers.read_u64(0);
        if current == previous {
            return current;
        }
        previous = current;
    }
}
