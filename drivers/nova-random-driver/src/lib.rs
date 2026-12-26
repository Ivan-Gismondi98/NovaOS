//! Generatore di numeri casuali VirtIO: protocollo, dichiarazione e driver.

#![no_std]

use core::time::Duration;

use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_rt::device::{Control, DeviceMemory};
use nova_virtio::{Buffer, FIRST_DEVICE, VENDOR, kind};

/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x524e_0001;
/// Chiede numeri casuali. Dati: quantità di byte, da 1 a [`MAX_MESSAGE`], su 4 byte.
pub const GET: u32 = 1;
/// Risposta a [`GET`]. Dati: i byte richiesti.
pub const DATA: u32 = 2;
/// La richiesta non è valida.
pub const REFUSED: u32 = 3;

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "casuale",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::RANDOM,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    pages: 256,
    response_limit: 2000,
};

const PAGE: usize = 4096;
/// Tempo concesso al dispositivo, inferiore a quello del gestore.
const TIMEOUT: Duration = Duration::from_secs(1);

pub struct RandomDriver {
    queue: InterruptQueue,
    memory: DeviceMemory,
}

impl Driver for RandomDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        transport.start(0)?;
        let queue = InterruptQueue::new(&control, &transport, 0, 8)?;
        transport.finish();
        Ok(Self {
            queue,
            memory: control.map_memory(PAGE)?,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let wanted = match buffer[..request.length].try_into().map(u32::from_le_bytes) {
            Ok(wanted) => wanted as usize,
            Err(_) => 0,
        };
        if request.kind != GET || !(1..=MAX_MESSAGE).contains(&wanted) {
            return Ok(Reply {
                kind: REFUSED,
                length: 0,
                share: false,
            });
        }
        let mut done = 0;
        while done < wanted {
            // Il dispositivo può restituire meno byte di quelli richiesti.
            let count = self.fill(&mut buffer[done..wanted])?;
            if count == 0 {
                return Err(nova_virtio::Error::Response.into());
            }
            done += count;
        }
        Ok(Reply {
            kind: DATA,
            length: wanted,
            share: false,
        })
    }
}

impl RandomDriver {
    /// Chiede byte al dispositivo e ne restituisce il numero, al massimo la lunghezza di `target`.
    fn fill(&mut self, target: &mut [u8]) -> Result<usize, Error> {
        let request = Buffer {
            address: self.memory.address,
            length: target.len() as u32,
            writable: true,
        };
        // SAFETY: la memoria si legge solo dopo la risposta. Se la risposta non arriva il driver
        // termina senza più usarla.
        unsafe { self.queue.submit(&[request]) }.ok_or(nova_virtio::Error::Queue)?;
        let count = self.queue.complete(TIMEOUT)?.length as usize;
        for (index, byte) in target.iter_mut().enumerate().take(count) {
            // SAFETY: `target` non supera MAX_MESSAGE byte, che stanno nella pagina condivisa.
            *byte = unsafe { self.memory.start.add(index).read_volatile() };
        }
        Ok(count)
    }
}
