//! Porta seriale VirtIO su cui passa il testo degli appunti, tra NOVA OS e il computer che lo ospita. Il protocollo è in
//! `nova-host-text`. Il driver non interpreta il testo e non lo conserva.

#![no_std]

use core::time::Duration;

use nova_driver::virtio::{InterruptQueue, transport};
use nova_driver::{Action, Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{FRAMEWORK, Manifest, Match, architecture, matches};
use nova_host_text::{
    Answer, COPY, Decoder, END, MAX_TEXT, MEMORY, PROTOCOL, SEEN, TEXT, ask, escape, reply, request,
};
use nova_rt::device::{Control, DeviceMemory};
use nova_rt::ipc::Handle;
use nova_rt::memory::{Mapping, SharedMemory};
use nova_virtio::{Buffer, FIRST_DEVICE, VENDOR, kind};

pub const MANIFEST: Manifest<'_> = Manifest {
    name: "appunti",
    version: [0, 1, 0],
    framework: FRAMEWORK,
    architectures: architecture::X86_64,
    devices: matches([Match::Model {
        vendor: VENDOR,
        device: FIRST_DEVICE + kind::CONSOLE,
    }]),
    memory_access: true,
    is_realtime: false,
    pages: 256,
    response_limit: 2000,
};

/// Zone in cui il dispositivo scrive ciò che arriva.
const BLOCKS: usize = 8;
const BLOCK: usize = 4096;
/// Attesa di una risposta. Il programma dell'altro computer può essere appena partito.
const PATIENCE: Duration = Duration::from_secs(10);

/// Ciò che resta da inviare.
enum Line {
    Short([u8; 24], usize),
    /// Il testo in memoria, dal byte indicato fino a questa lunghezza.
    Text(usize, usize),
}

/// L'unico programma che usa il driver.
struct Client {
    index: usize,
    memory: Mapping,
}

/// Richiesta a cui rispondere.
struct Pending {
    /// Numero della domanda, e quando smettere di attendere.
    question: Option<(u32, Duration)>,
    answer: Option<u32>,
}

pub struct HostTextDriver {
    incoming: InterruptQueue,
    outgoing: InterruptQueue,
    arrived: DeviceMemory,
    departing: DeviceMemory,
    /// Zona affidata al dispositivo con ogni richiesta.
    blocks: [u8; BLOCKS],
    line: Option<Line>,
    /// Il dispositivo sta ancora leggendo.
    is_sending: bool,
    decoder: Decoder,
    number: u32,
    client: Option<Client>,
    pending: Option<Pending>,
}

impl Driver for HostTextDriver {
    const PROTOCOL: u32 = PROTOCOL;

    fn start(control: Control) -> Result<Self, Error> {
        let transport = transport(&control)?;
        // Senza funzioni facoltative esiste una porta sola, con le prime due code.
        transport.start(0)?;
        let incoming = InterruptQueue::new(&control, &transport, 0, BLOCKS as u16)?;
        let outgoing = InterruptQueue::new(&control, &transport, 1, 8)?;
        transport.finish();
        let mut driver = Self {
            incoming,
            outgoing,
            arrived: control.map_memory(BLOCKS * BLOCK)?,
            departing: control.map_memory(BLOCK)?,
            blocks: [0; BLOCKS],
            line: None,
            is_sending: false,
            decoder: Decoder::new(),
            number: 0,
            client: None,
            pending: None,
        };
        for block in 0..BLOCKS {
            driver.offer(block)?;
        }
        Ok(driver)
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        let [memory, ..] = request.handles;
        if request.kind == request::OPEN {
            let memory = memory.and_then(|memory| SharedMemory(memory).map(true).ok());
            let memory = memory.filter(|memory| memory.length() >= MEMORY);
            let (Some(memory), None) = (memory, &self.client) else {
                return Ok(Reply::new(reply::REFUSED));
            };
            self.client = Some(Client {
                index: request.client,
                memory,
            });
            return Ok(Reply::new(reply::OPENED));
        }
        let client = self.client.as_ref();
        // Chi ha chiuso il canale può aver lasciato un invio in corso: la memoria era sua, ma non si usa più.
        if client.is_none_or(|client| client.index != request.client) || self.is_busy() {
            return Ok(Reply::new(reply::REFUSED));
        }
        let mut question = None;
        self.line = Some(match request.kind {
            request::COPY => {
                let length = buffer[..request.length].try_into().map(u32::from_le_bytes);
                let Some(length) = length.ok().filter(|length| *length as usize <= MAX_TEXT) else {
                    return Ok(Reply::new(reply::REFUSED));
                };
                Line::Text(0, length as usize)
            }
            request::SEEN => {
                let mut line = [0; 24];
                line[..SEEN.len()].copy_from_slice(SEEN);
                Line::Short(line, SEEN.len())
            }
            request::ASK => {
                self.number = self.number.wrapping_add(1);
                question = Some((self.number, nova_rt::now() + PATIENCE));
                let (line, length) = ask(self.number);
                Line::Short(line, length)
            }
            _ => return Ok(Reply::new(reply::REFUSED)),
        });
        self.pending = Some(Pending {
            answer: question.is_none().then_some(reply::DONE),
            question,
        });
        self.send()?;
        Ok(Reply::later())
    }

    fn disconnect(&mut self, client: usize) -> Result<(), Error> {
        if self.client.take_if(|it| it.index == client).is_some() {
            self.pending = None;
            // Se il dispositivo legge ancora, la prossima riga comincia con un a capo e quella interrotta non vale.
            self.line = None;
        }
        Ok(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        [self.incoming.interrupt(), self.outgoing.interrupt()].into_iter()
    }

    fn deadline(&self) -> Option<Duration> {
        let (_, end) = self.pending.as_ref()?.question?;
        Some(end)
    }

    fn update(&mut self) -> Result<(), Error> {
        while self.outgoing.try_complete()?.is_some() {
            self.is_sending = false;
        }
        self.send()?;
        while let Some(completed) = self.incoming.try_complete()? {
            let block = self.blocks.get(usize::from(completed.token));
            let block = usize::from(*block.ok_or(nova_virtio::Error::Response)?);
            self.read(block, (completed.length as usize).min(BLOCK));
            self.offer(block)?;
        }
        if let Some(pending) = &mut self.pending
            && pending
                .question
                .is_some_and(|(_, end)| nova_rt::now() >= end)
        {
            pending.question = None;
            pending.answer = Some(reply::SAME);
        }
        Ok(())
    }

    fn next_action(&mut self) -> Option<Action> {
        if self.is_busy() {
            return None;
        }
        let client = self.client.as_ref()?.index;
        let answer = self.pending.as_ref()?.answer?;
        self.pending = None;
        Some(Action::Reply(client, Reply::new(answer)))
    }
}

impl HostTextDriver {
    fn is_busy(&self) -> bool {
        self.is_sending || self.line.is_some()
    }

    /// Affida al dispositivo una zona da riempire.
    fn offer(&mut self, block: usize) -> Result<(), Error> {
        let buffer = Buffer {
            address: self.arrived.address + (block * BLOCK) as u64,
            length: BLOCK as u32,
            writable: true,
        };
        // SAFETY: la zona si legge solo dopo la risposta e prima di affidarla di nuovo.
        let token = unsafe { self.incoming.submit(&[buffer]) };
        let slot = token.and_then(|token| self.blocks.get_mut(usize::from(token)));
        *slot.ok_or(nova_virtio::Error::Queue)? = block as u8;
        Ok(())
    }

    /// Interpreta ciò che è arrivato in una zona. Il testo atteso passa nella memoria del client.
    fn read(&mut self, block: usize, length: usize) {
        for index in 0..length {
            // SAFETY: la zona è nella memoria riservata da `start`, e il dispositivo l'ha restituita.
            let byte = unsafe {
                self.arrived
                    .start
                    .add(block * BLOCK + index)
                    .read_volatile()
            };
            let question = self.pending.as_ref().and_then(|pending| pending.question);
            let client = self.client.as_ref();
            let asked = question.filter(|_| client.is_some());
            let mut write = |at: usize, byte: u8| {
                if let Some(client) = client {
                    client.memory.write(TEXT + at, &[byte]);
                }
            };
            let answer = self
                .decoder
                .push(byte, asked.map(|(number, _)| number), &mut write);
            let (Some(answer), Some(client), Some(pending)) = (answer, client, &mut self.pending)
            else {
                continue;
            };
            pending.question = None;
            pending.answer = Some(match answer {
                Answer::Same => reply::SAME,
                Answer::Text(length) => {
                    client.memory.store(0, length as u32);
                    reply::TEXT
                }
            });
        }
    }

    /// Consegna al dispositivo la prossima parte della riga.
    fn send(&mut self) -> Result<(), Error> {
        if self.is_sending {
            return Ok(());
        }
        let (Some(line), Some(client)) = (&mut self.line, &self.client) else {
            return Ok(());
        };
        let mut count = 0;
        let mut add = |bytes: &[u8]| {
            for byte in bytes {
                // SAFETY: chi chiama controlla che ci sia posto, e il dispositivo non sta leggendo.
                unsafe { self.departing.start.add(count).write_volatile(*byte) };
                count += 1;
            }
        };
        let mut is_finished = true;
        match line {
            Line::Short(line, length) => add(&line[..*length]),
            Line::Text(next, length) => {
                if *next == 0 {
                    add(b"\n");
                    add(COPY);
                }
                // Un byte può occuparne due. Un blocco contiene almeno l'inizio, questa parte e la fine.
                const PART: usize = (BLOCK - 16) / 2;
                let mut part = [0; PART];
                let part = &mut part[..PART.min(*length - *next)];
                client.memory.read(TEXT + *next, part);
                for byte in &*part {
                    let (bytes, length) = escape(*byte);
                    add(&bytes[..length]);
                }
                // La prima parte non è mai vuota se ne segue un'altra, quindi l'inizio si scrive una volta sola.
                *next += part.len();
                is_finished = next == length;
                if is_finished {
                    add(END);
                }
            }
        }
        let buffer = Buffer {
            address: self.departing.address,
            length: count as u32,
            writable: false,
        };
        // SAFETY: la memoria si riscrive solo dopo la risposta.
        unsafe { self.outgoing.submit(&[buffer]) }.ok_or(nova_virtio::Error::Queue)?;
        self.is_sending = true;
        if is_finished {
            self.line = None;
        }
        Ok(())
    }
}
