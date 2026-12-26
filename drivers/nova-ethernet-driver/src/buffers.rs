use nova_driver::Error;
use nova_driver::virtio::InterruptQueue;
use nova_ethernet::MAX_PACKET;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_virtio::{Buffer, Registers, Transport};

pub(crate) const COUNT: usize = 64;
/// Byte di un posto: intestazione VirtIO e pacchetto.
const SLOT: usize = 2048;
/// Intestazione prima di ogni pacchetto. Azzerata significa che non si usano funzioni aggiuntive.
pub(crate) const PREFIX: usize = 12;

const _: () = assert!(PREFIX + MAX_PACKET <= SLOT);

/// Coda di una direzione, con la memoria per i suoi pacchetti.
pub(crate) struct Buffers {
    queue: InterruptQueue,
    memory: Registers,
    /// Indirizzo di `memory` per la scheda.
    address: u64,
    /// Posto usato da ogni richiesta in corso.
    used: [u8; COUNT],
    free: [u8; COUNT],
    free_count: usize,
}

impl Buffers {
    pub(crate) fn new(control: &Control, transport: &Transport, index: u16) -> Result<Self, Error> {
        let memory = control.map_memory(COUNT * SLOT)?;
        Ok(Self {
            queue: InterruptQueue::new(control, transport, index, COUNT as u16)?,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore
            // la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
            used: [0; COUNT],
            free: core::array::from_fn(|index| index as u8),
            free_count: COUNT,
        })
    }

    pub(crate) fn interrupt(&self) -> &Handle {
        self.queue.interrupt()
    }

    pub(crate) fn has_room(&self) -> bool {
        self.free_count > 0
    }

    /// Affida alla scheda tutti i posti liberi, in cui scriverà i pacchetti ricevuti.
    pub(crate) fn offer(&mut self) -> Result<(), Error> {
        while self.has_room() {
            self.submit(PREFIX + MAX_PACKET, true)?;
        }
        Ok(())
    }

    /// Affida alla scheda un pacchetto da inviare. Deve esserci posto.
    pub(crate) fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        let slot = self.next_slot()?;
        self.memory.write_bytes(slot, &[0; PREFIX]);
        self.memory.write_bytes(slot + PREFIX, packet);
        self.submit(PREFIX + packet.len(), false)
    }

    fn next_slot(&self) -> Result<usize, Error> {
        let last = self.free_count.checked_sub(1);
        let last = last.ok_or(nova_virtio::Error::Queue)?;
        Ok(usize::from(self.free[last]) * SLOT)
    }

    fn submit(&mut self, length: usize, writable: bool) -> Result<(), Error> {
        let slot = self.next_slot()?;
        let buffer = Buffer {
            address: self.address + slot as u64,
            length: length as u32,
            writable,
        };
        // SAFETY: nessun riferimento Rust indica mai questa memoria, e il posto non è libero fino alla
        // risposta. Se il driver termina prima, il kernel ripristina la scheda e poi libera la memoria.
        let token = unsafe { self.queue.add(&[buffer]) }.ok_or(nova_virtio::Error::Queue)?;
        self.free_count -= 1;
        self.used[usize::from(token)] = self.free[self.free_count];
        Ok(())
    }

    /// Avvisa la scheda dei posti che le sono stati affidati.
    pub(crate) fn notify(&self) {
        self.queue.notify();
    }

    /// Riprende un posto che la scheda ha finito di usare. Se c'è `target` vi copia il pacchetto e ne
    /// restituisce la lunghezza, che la scheda può aver scelto a caso.
    pub(crate) fn take(
        &mut self,
        target: Option<&mut [u8; MAX_PACKET]>,
    ) -> Result<Option<usize>, Error> {
        let Some(completed) = self.queue.try_complete()? else {
            return Ok(None);
        };
        let slot = self.used[usize::from(completed.token)];
        self.free[self.free_count] = slot;
        self.free_count += 1;
        let length = (completed.length as usize).saturating_sub(PREFIX);
        if let Some(target) = target
            && let Some(target) = target.get_mut(..length)
        {
            let start = usize::from(slot) * SLOT + PREFIX;
            self.memory.read_bytes(start, target);
        }
        Ok(Some(length))
    }
}
