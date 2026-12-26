//! Uso dei dispositivi VirtIO con le risorse concesse dal kernel.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::device::Control;
use nova_rt::ipc::{Event, Handle, wait};
use nova_virtio::{Buffer, Completed, Layout, Notifier, QUEUE_BYTES, Queue, Registers, Transport};

use crate::Error;

/// Rende accessibili i registri del dispositivo.
pub fn transport(control: &Control) -> Result<Transport, Error> {
    let layout = Layout::find(|offset| control.read_configuration(offset))?;
    let layout = layout.ok_or(nova_virtio::Error::Layout)?;
    // Più gruppi di registri stanno di solito nella stessa regione: si mappa una volta sola.
    let mut known = [None; 6];
    let transport = Transport::new(&layout, |region| {
        let slot = known.get_mut(usize::from(region))?;
        if slot.is_none() {
            let (start, length) = control.map_registers(region).ok()?;
            // SAFETY: i registri restano accessibili fino alla fine del programma.
            *slot = Some(unsafe { Registers::new(start, length) });
        }
        *slot
    })?;
    Ok(transport)
}

/// Coda collegata al proprio interrupt.
pub struct InterruptQueue {
    queue: Queue,
    notifier: Notifier,
    interrupt: Event,
}

impl InterruptQueue {
    /// Attiva una coda dopo [`Transport::start`]. Usa l'interrupt con lo stesso numero.
    pub fn new(
        control: &Control,
        transport: &Transport,
        index: u16,
        size: u16,
    ) -> Result<Self, Error> {
        let memory = control.map_memory(QUEUE_BYTES)?;
        // SAFETY: la memoria resta accessibile fino alla fine del programma e nessun altro la usa.
        let registers = unsafe { Registers::new(memory.start, memory.length) };
        let queue = Queue::new(registers, memory.address, size);
        let interrupt = control.connect_interrupt(index)?;
        let notifier = transport.add_queue(index, &queue, index)?;
        Ok(Self {
            queue,
            notifier,
            interrupt,
        })
    }

    /// Invia una richiesta. Restituisce `None` se la coda è piena.
    ///
    /// # Safety
    ///
    /// Come per [`Queue::submit`].
    pub unsafe fn submit(&mut self, buffers: &[Buffer]) -> Option<u16> {
        // SAFETY: garantito da chi chiama.
        let token = unsafe { self.add(buffers) }?;
        self.notify();
        Some(token)
    }

    /// Prepara una richiesta, che il dispositivo leggerà dopo [`Self::notify`]. Così un solo avviso
    /// vale per molte richieste. Restituisce `None` se la coda è piena.
    ///
    /// # Safety
    ///
    /// Come per [`Queue::submit`].
    pub unsafe fn add(&mut self, buffers: &[Buffer]) -> Option<u16> {
        // SAFETY: garantito da chi chiama.
        unsafe { self.queue.submit(buffers) }
    }

    pub fn notify(&self) {
        self.notifier.notify();
    }

    /// Evento segnalato quando arrivano risposte.
    #[must_use]
    pub fn interrupt(&self) -> &Handle {
        &self.interrupt.0
    }

    /// Restituisce una risposta già arrivata.
    pub fn try_complete(&mut self) -> Result<Option<Completed>, Error> {
        Ok(self.queue.complete()?)
    }

    /// Attende la prossima risposta.
    pub fn complete(&mut self, timeout: Duration) -> Result<Completed, Error> {
        let end = nova_rt::now() + timeout;
        loop {
            if let Some(completed) = self.try_complete()? {
                return Ok(completed);
            }
            let left = end.saturating_sub(nova_rt::now());
            // Un interrupt può arrivare anche per una risposta già letta.
            match wait(&[&self.interrupt.0], Some(left)) {
                Ok(_) => {}
                Err(CallError::TimedOut) => return Err(Error::TimedOut),
                Err(error) => return Err(error.into()),
            }
        }
    }
}
