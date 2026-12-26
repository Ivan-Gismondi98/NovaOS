//! Tastiere, mouse, tavolette e schermi tattili VirtIO: dichiarazione e driver. Il protocollo per i client è in
//! `nova-input`, il significato dei cambiamenti in `nova-evdev`.

#![no_std]

use core::ptr::NonNull;
use core::time::Duration;

use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture};
use nova_evdev::{ANSWER_LENGTH, Output, RAW_LENGTH, Translator};
use nova_input::{
    DESCRIBE, Description, Event, EventKind, MAX_EVENTS, OPEN, PROTOCOL, Queue, READ, reply,
};
use nova_rt::Rights;
use nova_rt::device::Control;
use nova_rt::ipc::{self, Handle};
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
/// Eventi conservati per un client che tarda a leggere.
const QUEUE_LENGTH: usize = 512;
const PAGE: usize = 4096;

pub struct InputDriver {
    queue: InterruptQueue,
    /// Un posto per ogni richiesta della coda.
    memory: Registers,
    address: u64,
    /// Posto di ogni richiesta in corso.
    slots: [u8; SLOTS],
    translator: Translator,
    events: Queue<'static>,
    /// Client che riceve gli eventi e suo avviso.
    owner: Option<(usize, ipc::Event)>,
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
            events: Queue::new(allocate_events()?),
            owner: None,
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
        let owner = self.owner.as_ref().map(|(owner, _)| *owner);
        Ok(match request.kind {
            _ if request.length != 0 => Reply::new(reply::REFUSED),
            DESCRIBE => {
                let description = self.translator.description().encode();
                buffer[..Description::LENGTH].copy_from_slice(&description);
                Reply {
                    length: Description::LENGTH,
                    ..Reply::new(reply::DESCRIPTION)
                }
            }
            _ if owner.is_some_and(|owner| owner != request.client) => Reply::new(reply::BUSY),
            OPEN => self.open(request.client),
            READ if owner.is_some() => Reply {
                length: self.read(buffer),
                ..Reply::new(reply::EVENTS)
            },
            _ => Reply::new(reply::REFUSED),
        })
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        if self.owner.take_if(|(owner, _)| *owner == client).is_some() {
            self.events.clear();
        }
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [self.queue.interrupt()].into_iter()
    }

    fn update(&mut self) -> Result<(), Error> {
        let time = nova_rt::now();
        let was_empty = self.events.is_empty();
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
            let output = self.translator.add(raw);
            if self.owner.is_none() {
                continue;
            }
            match output {
                Output::Nothing => {}
                Output::Lost => self.events.lose(time),
                Output::Events(kinds) => self.events.push(time, kinds),
            }
        }
        if count == 0 {
            return Ok(());
        }
        self.queue.notify();
        if let Some((_, event)) = &self.owner {
            if count > SLOTS - MIN_FREE {
                self.events.lose(time);
            }
            if was_empty && !self.events.is_empty() {
                event.signal()?;
            }
        }
        Ok(())
    }
}

/// Spazio per gli eventi in attesa, troppo grande per lo stack.
fn allocate_events() -> Result<&'static mut [Event], Error> {
    let start = nova_rt::map(size_of::<[Event; QUEUE_LENGTH]>())?.cast::<Event>();
    let empty = Event {
        time: Duration::ZERO,
        is_last: true,
        kind: EventKind::Lost,
    };
    for index in 0..QUEUE_LENGTH {
        // SAFETY: la memoria appena ottenuta contiene tutti gli eventi, comincia da una pagina e nessun
        // altro la usa.
        unsafe { start.add(index).write(empty) };
    }
    // SAFETY: ora ogni evento è valido, e la memoria resta accessibile fino alla fine del programma.
    Ok(unsafe { NonNull::slice_from_raw_parts(start, QUEUE_LENGTH).as_mut() })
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

    /// Una nuova richiesta dello stesso client gli restituisce un nuovo avviso, e il precedente non serve più.
    fn open(&mut self, client: usize) -> Reply {
        let event = ipc::Event::new().and_then(|event| {
            let copy = event.0.duplicate(Rights::WAIT | Rights::TRANSFER)?;
            Ok((event, copy))
        });
        let Ok((event, copy)) = event else {
            return Reply::new(reply::REFUSED);
        };
        self.owner = Some((client, event));
        self.events.clear();
        self.translator.reset();
        Reply {
            handles: [Some(copy), None, None, None],
            ..Reply::new(reply::OPENED)
        }
    }

    /// Copia gli eventi in attesa e restituisce i byte usati.
    fn read(&mut self, buffer: &mut [u8; MAX_MESSAGE]) -> usize {
        let (targets, _) = buffer.as_chunks_mut::<{ Event::LENGTH }>();
        let mut count = 0;
        for (target, event) in targets[..MAX_EVENTS].iter_mut().zip(&mut self.events) {
            if event.kind == EventKind::Lost {
                self.translator.reset();
            }
            *target = event.encode();
            count += 1;
        }
        count * Event::LENGTH
    }
}
