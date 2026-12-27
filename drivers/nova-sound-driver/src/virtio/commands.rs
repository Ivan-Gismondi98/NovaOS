//! Messaggi di una scheda audio VirtIO.

use core::time::Duration;

use nova_driver::Error;
use nova_driver::virtio::InterruptQueue;
use nova_rt::device::Control;
use nova_sound::{CHANNELS, Direction, PERIOD_LENGTH, SLOTS};
use nova_virtio::{Buffer, Registers, Transport};

/// Tempo concesso alla scheda per un comando, inferiore a quello del gestore.
const TIMEOUT: Duration = Duration::from_secs(1);
const PAGE: usize = 4096;
/// Posizione della risposta nella pagina dei comandi.
const ANSWER: usize = 2048;

/// Comandi.
const INFO: u32 = 0x100;
const SET_PARAMETERS: u32 = 0x101;
const PREPARE: u32 = 0x102;
const RELEASE: u32 = 0x103;
const START: u32 = 0x104;
const STOP: u32 = 0x105;
pub(super) const OK: u32 = 0x8000;

/// Campioni di 16 bit con segno e 48000 campioni al secondo: numeri dei formati nella specifica VirtIO.
const FORMAT: u8 = 5;
const RATE: u8 = 7;

/// Descrizione di un flusso, cioè di un'uscita o di un ingresso della scheda.
const INFO_LENGTH: usize = 32;
const MAX_STREAMS: usize = 16;

const _: () = assert!(4 + MAX_STREAMS * INFO_LENGTH <= PAGE - ANSWER);

/// Coda dei comandi.
pub(super) struct Commands {
    queue: InterruptQueue,
    memory: Registers,
    address: u64,
}

impl Commands {
    pub(super) fn new(control: &Control, transport: &Transport) -> Result<Self, Error> {
        let memory = control.map_memory(PAGE)?;
        Ok(Self {
            queue: InterruptQueue::new(control, transport, 0, 8)?,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
        })
    }

    /// Esegue un comando e ne restituisce l'esito. `answer` è lo spazio per la risposta.
    fn run(&mut self, command: &[u8], answer: usize) -> Result<u32, Error> {
        self.memory.write_bytes(0, command);
        let request = Buffer {
            address: self.address,
            length: command.len() as u32,
            writable: false,
        };
        let response = Buffer {
            address: self.address + ANSWER as u64,
            length: answer as u32,
            writable: true,
        };
        // SAFETY: nessun riferimento Rust indica mai questa memoria. Se la risposta non arriva il
        // driver termina senza più usarla.
        unsafe { self.queue.submit(&[request, response]) }.ok_or(nova_virtio::Error::Queue)?;
        let length = self.queue.complete(TIMEOUT)?.length;
        if length < 4 {
            return Err(nova_virtio::Error::Response.into());
        }
        Ok(self.memory.read(ANSWER))
    }

    /// Primo flusso, tra i primi `count`, che nella direzione indicata accetta il formato usato qui.
    pub(super) fn find(&mut self, count: u32, direction: Direction) -> Result<Option<u32>, Error> {
        let count = (count as usize).min(MAX_STREAMS);
        if count == 0 {
            return Ok(None);
        }
        let command = words([INFO, 0, count as u32, INFO_LENGTH as u32]);
        if self.run(command.as_flattened(), 4 + count * INFO_LENGTH)? != OK {
            return Ok(None);
        }
        let is_suitable = |index: &usize| {
            let mut info = [0; INFO_LENGTH];
            self.memory
                .read_bytes(ANSWER + 4 + index * INFO_LENGTH, &mut info);
            // Dopo identificativo e funzioni: formati e frequenze, un bit ciascuno, poi direzione e
            // canali ammessi.
            let has = |offset: usize, bit: u8| info[offset + usize::from(bit / 8)] >> (bit % 8) & 1;
            let channels = info[25]..=info[26];
            has(8, FORMAT) == 1
                && has(16, RATE) == 1
                && info[24] == direction as u8
                && channels.contains(&(CHANNELS as u8))
        };
        Ok((0..count).find(is_suitable).map(|index| index as u32))
    }

    /// Prepara un flusso. Restituisce `false` se la scheda rifiuta.
    pub(super) fn prepare(&mut self, stream: u32) -> Result<bool, Error> {
        let period = PERIOD_LENGTH as u32;
        let mut command = [0; 24];
        let numbers = words([SET_PARAMETERS, stream, SLOTS * period, period, 0]);
        command[..20].copy_from_slice(numbers.as_flattened());
        command[20..23].copy_from_slice(&[CHANNELS as u8, FORMAT, RATE]);
        Ok(self.run(&command, 4)? == OK && self.control(PREPARE, stream)?)
    }

    pub(super) fn start(&mut self, stream: u32) -> Result<(), Error> {
        self.require(START, stream)
    }

    /// Ferma un flusso preparato. Alla fine la scheda ha restituito tutti i suoi periodi.
    pub(super) fn release(&mut self, stream: u32, is_started: bool) -> Result<(), Error> {
        if is_started {
            self.require(STOP, stream)?;
        }
        self.require(RELEASE, stream)
    }

    fn require(&mut self, command: u32, stream: u32) -> Result<(), Error> {
        if self.control(command, stream)? {
            Ok(())
        } else {
            Err(nova_virtio::Error::Response.into())
        }
    }

    fn control(&mut self, command: u32, stream: u32) -> Result<bool, Error> {
        Ok(self.run(words([command, stream]).as_flattened(), 4)? == OK)
    }
}

fn words<const N: usize>(values: [u32; N]) -> [[u8; 4]; N] {
    values.map(u32::to_le_bytes)
}
