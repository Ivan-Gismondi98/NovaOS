//! Tastiere, mouse, tavolette e schermi tattili VirtIO. Il significato dei cambiamenti è in `nova-evdev`.

use nova_driver::Error;
use nova_driver::virtio::{InterruptQueue, transport};
use nova_evdev::{ANSWER_LENGTH, Output, RAW_LENGTH, Translator};
use nova_input::Description;
use nova_input_server::Server;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_virtio::{Buffer, MAX_QUEUE_SIZE, Registers};

/// Registri: domanda, argomento, lunghezza della risposta e risposta.
const QUESTION: usize = 0;
const ARGUMENT: usize = 1;
const LENGTH: usize = 2;
const ANSWER: usize = 8;

/// Cambiamenti che il dispositivo può scrivere prima che il driver li legga.
const SLOTS: usize = MAX_QUEUE_SIZE as usize;
/// Se restano meno posti il dispositivo può aver tralasciato un gruppo, e non lo dice.
const MIN_FREE: usize = 16;
const PAGE: usize = 4096;

pub(crate) struct Virtio {
    queue: InterruptQueue,
    /// Un posto per ogni richiesta della coda.
    memory: Registers,
    address: u64,
    /// Posto di ogni richiesta in corso.
    slots: [u8; SLOTS],
    translator: Translator,
    // Finché esiste, il dispositivo resta del driver.
    _control: Control,
}

impl Virtio {
    pub(crate) fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        transport.start(0)?;
        let registers = transport
            .device_registers()
            .filter(|registers| registers.length() >= ANSWER + ANSWER_LENGTH)
            .ok_or(nova_virtio::Error::Layout)?;
        let translator = Translator::new(|question, argument, answer| {
            registers.write(QUESTION, question);
            registers.write(ARGUMENT, argument);
            let length = registers.read::<u8>(LENGTH);
            registers.read_bytes(ANSWER, answer);
            length.into()
        });
        let translator = translator.map_err(|_| nova_virtio::Error::Response)?;
        let queue = InterruptQueue::new(&control, &transport, 0, MAX_QUEUE_SIZE)?;
        let memory = control.map_memory(PAGE)?;
        let mut driver = Self {
            queue,
            // SAFETY: la memoria resta accessibile fino alla fine del programma e solo questo valore la usa.
            memory: unsafe { Registers::new(memory.start, memory.length) },
            address: memory.address,
            slots: [0; SLOTS],
            translator,
            _control: control,
        };
        for slot in 0..SLOTS {
            driver.offer(slot as u8)?;
        }
        transport.finish();
        driver.queue.notify();
        Ok(driver)
    }

    pub(crate) fn description(&self) -> Description {
        self.translator.description()
    }

    /// Da ora nulla risulta premuto.
    pub(crate) fn reset(&mut self) {
        self.translator.reset();
    }

    pub(crate) fn interrupt(&self) -> &Handle {
        self.queue.interrupt()
    }

    pub(crate) fn update(&mut self, server: &mut Server) -> Result<(), Error> {
        let time = nova_rt::now();
        let mut count = 0;
        // Ciò che arriva intanto produce un altro interrupt.
        while count < SLOTS
            && let Some(completed) = self.queue.try_complete()?
        {
            count += 1;
            let slot = self.slots[usize::from(completed.token)];
            if completed.length as usize != RAW_LENGTH {
                return Err(nova_virtio::Error::Response.into());
            }
            let mut raw = [0; RAW_LENGTH];
            self.memory
                .read_bytes(usize::from(slot) * RAW_LENGTH, &mut raw);
            self.offer(slot)?;
            match self.translator.add(raw) {
                Output::Nothing => {}
                Output::Lost => server.lose(time)?,
                Output::Events(kinds) => server.push(time, kinds)?,
            }
        }
        if count == 0 {
            return Ok(());
        }
        self.queue.notify();
        if count > SLOTS - MIN_FREE {
            server.lose(time)?;
        }
        Ok(())
    }

    /// Affida un posto al dispositivo.
    fn offer(&mut self, slot: u8) -> Result<(), Error> {
        let buffer = Buffer {
            address: self.address + u64::from(slot) * RAW_LENGTH as u64,
            length: RAW_LENGTH as u32,
            writable: true,
        };
        // SAFETY: nessun riferimento Rust indica mai questa memoria, che si legge solo a richiesta conclusa.
        let token = unsafe { self.queue.add(&[buffer]) }.ok_or(nova_virtio::Error::Queue)?;
        self.slots[usize::from(token)] = slot;
        Ok(())
    }
}
