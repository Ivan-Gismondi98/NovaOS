//! Tastiere, mouse, tavolette e schermi tattili VirtIO: dichiarazione e driver. Il protocollo per i client è in
//! `nova-input`, il significato dei cambiamenti in `nova-evdev`.

#![no_std]

use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_evdev::{ANSWER_LENGTH, Output, RAW_LENGTH, Translator};
use nova_input::PROTOCOL;
use nova_input_server::Server;
use nova_rt::device::Control;
use nova_rt::ipc::Handle;
use nova_virtio::{Buffer, FIRST_DEVICE, MAX_QUEUE_SIZE, Registers, VENDOR, kind};

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "input",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: [
        Some(Match::Model {
            vendor: VENDOR,
            device: FIRST_DEVICE + kind::INPUT,
        }),
        None,
        None,
        None,
    ],
    memory_access: true,
    is_realtime: false,
    pages: 200,
    response_limit: 2000,
};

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

pub struct InputDriver {
    queue: InterruptQueue,
    /// Un posto per ogni richiesta della coda.
    memory: Registers,
    address: u64,
    /// Posto di ogni richiesta in corso.
    slots: [u8; SLOTS],
    translator: Translator,
    server: Server,
    // Finché esiste, il dispositivo resta del driver.
    _control: Control,
}

impl Driver for InputDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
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
            server: Server::new()?,
            _control: control,
        };
        for slot in 0..SLOTS {
            driver.offer(slot as u8)?;
        }
        transport.finish();
        driver.queue.notify();
        Ok(driver)
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let description = self.translator.description();
        let reset = || self.translator.reset();
        Ok(self.server.handle(&request, buffer, description, reset))
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        self.server.disconnect(client);
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [self.queue.interrupt()].into_iter()
    }

    fn update(&mut self) -> Result<(), Error> {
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
                Output::Lost => self.server.lose(time)?,
                Output::Events(kinds) => self.server.push(time, kinds)?,
            }
        }
        if count == 0 {
            return Ok(());
        }
        self.queue.notify();
        if count > SLOTS - MIN_FREE {
            self.server.lose(time)?;
        }
        Ok(())
    }
}

impl InputDriver {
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
