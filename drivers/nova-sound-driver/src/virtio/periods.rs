use nova_driver::Error;
use nova_driver::virtio::InterruptQueue;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_sound::{Direction, PERIOD_LENGTH, SLOTS};
use nova_virtio::{Buffer, Registers, Transport};

use super::commands::OK;

const COUNT: usize = SLOTS as usize;
/// Byte di un posto: numero del flusso, periodo ed esito, che comprende il ritardo in byte.
const SLOT: usize = 1024;
const HEADER: usize = 4;
const STATUS: usize = 8;

const _: () = assert!(HEADER + PERIOD_LENGTH + STATUS <= SLOT);

/// Coda dei periodi di una direzione, con la memoria per contenerli. Ogni periodo occupa due posti
/// della coda: uno che la scheda legge e uno che scrive.
pub(super) struct Periods {
    queue: InterruptQueue,
    direction: Direction,
    memory: Registers,
    /// Indirizzo di `memory` per la scheda.
    address: u64,
    /// Posto usato da ogni richiesta in corso.
    used: [u8; 2 * COUNT],
    free: [u8; COUNT],
    free_count: usize,
}

/// Periodo restituito dalla scheda.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Returned {
    /// Suonato o registrato per intero.
    Whole,
    /// Interrotto, oppure perso dalla scheda.
    Partial,
}

impl Periods {
    pub(super) fn new(
        control: &Control,
        transport: &Transport,
        direction: Direction,
    ) -> Result<Self, Error> {
        let index = match direction {
            Direction::Playback => 2,
            Direction::Capture => 3,
        };
        let memory = control.map_memory(COUNT * SLOT)?;
        Ok(Self {
            queue: InterruptQueue::new(control, transport, index, 2 * COUNT as u16)?,
            direction,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
            used: [0; 2 * COUNT],
            free: core::array::from_fn(|index| index as u8),
            free_count: COUNT,
        })
    }

    pub(super) fn interrupt(&self) -> &Handle {
        self.queue.interrupt()
    }

    pub(super) fn has_room(&self) -> bool {
        self.free_count > 0
    }

    /// Vero se la scheda non ha periodi in sospeso.
    pub(super) fn is_idle(&self) -> bool {
        self.free_count == COUNT
    }

    /// Affida alla scheda un periodo da suonare. Deve esserci posto.
    pub(super) fn play(&mut self, stream: u32, data: &[u8; PERIOD_LENGTH]) -> Result<(), Error> {
        let slot = self.next_slot()?;
        self.memory.write_bytes(slot + HEADER, data);
        self.submit(stream, HEADER + PERIOD_LENGTH)
    }

    /// Affida alla scheda tutti i posti liberi, in cui registrerà.
    pub(super) fn offer(&mut self, stream: u32) -> Result<(), Error> {
        while self.has_room() {
            self.submit(stream, HEADER)?;
        }
        Ok(())
    }

    fn next_slot(&self) -> Result<usize, Error> {
        let last = self.free_count.checked_sub(1);
        let last = last.ok_or(nova_virtio::Error::Queue)?;
        Ok(usize::from(self.free[last]) * SLOT)
    }

    /// `readable` sono i byte che la scheda legge, all'inizio del posto; scrive nei successivi.
    fn submit(&mut self, stream: u32, readable: usize) -> Result<(), Error> {
        let slot = self.next_slot()?;
        self.memory.write(slot, stream);
        let part = |start: usize, end: usize, writable| Buffer {
            address: self.address + (slot + start) as u64,
            length: (end - start) as u32,
            writable,
        };
        let buffers = [
            part(0, readable, false),
            part(readable, HEADER + PERIOD_LENGTH + STATUS, true),
        ];
        // SAFETY: nessun riferimento Rust indica mai questa memoria, e il posto non è libero fino alla
        // risposta. Se il driver termina prima, il kernel ripristina la scheda e poi libera la memoria.
        let token = unsafe { self.queue.add(&buffers) }.ok_or(nova_virtio::Error::Queue)?;
        self.free_count -= 1;
        self.used[usize::from(token)] = self.free[self.free_count];
        Ok(())
    }

    /// Avvisa la scheda dei posti che le sono stati affidati.
    pub(super) fn notify(&self) {
        self.queue.notify();
    }

    /// Riprende un posto che la scheda ha finito di usare. Per chi registra copia il periodo in
    /// `target`.
    pub(super) fn take(
        &mut self,
        target: &mut [u8; PERIOD_LENGTH],
    ) -> Result<Option<Returned>, Error> {
        let Some(completed) = self.queue.try_complete()? else {
            return Ok(None);
        };
        let index = self.used[usize::from(completed.token)];
        self.free[self.free_count] = index;
        self.free_count += 1;
        let slot = usize::from(index) * SLOT;
        let expected = match self.direction {
            Direction::Playback => STATUS,
            Direction::Capture => PERIOD_LENGTH + STATUS,
        };
        // Un periodo registrato in parte ha l'esito subito dopo i dati, e non serve leggerlo.
        let is_whole = completed.length as usize == expected
            && self.memory.read::<u32>(slot + HEADER + PERIOD_LENGTH) == OK;
        if !is_whole {
            return Ok(Some(Returned::Partial));
        }
        if self.direction == Direction::Capture {
            self.memory.read_bytes(slot + HEADER, target);
        }
        Ok(Some(Returned::Whole))
    }
}
