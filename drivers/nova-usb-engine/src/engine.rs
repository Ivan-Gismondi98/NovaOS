//! Esecuzione di comandi e lavori al posto di un controller xHCI.

use core::time::Duration;

use nova_registers::Registers;
use nova_usb::Transfer;
use nova_xhci::{Command, Contexts, Error, Event, Outcome, Place, Reader, Ring, Speed, Work};

use crate::{Channel, Host, LISTS, Queue, Target};

/// Canali usati insieme, al massimo.
pub const MAX_CHANNELS: usize = 64;
/// I canali non attraversano le pagine.
const CHANNELS: usize = LISTS + 1024;

/// Byte della memoria da riservare, a un indirizzo multiplo di una pagina e sotto i 4 GiB.
#[must_use]
pub const fn memory_length<H: Host>() -> usize {
    const { assert!(H::LISTS <= LISTS && nova_xhci::PAGE.is_multiple_of(H::Queue::LENGTH)) };
    CHANNELS + MAX_CHANNELS * H::Queue::LENGTH
}

/// Dispositivi seguiti insieme.
const MAX_SLOTS: usize = 16;
const MAX_PORTS: usize = 16;
/// Avvisi non ancora letti, al massimo.
pub const MAX_EVENTS: usize = 128;

/// Durata del ripristino di una porta, indicata dalla specifica USB.
const PORT_RESET: Duration = Duration::from_millis(50);
/// Attesa per l'assegnazione di un indirizzo.
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(1);
/// Il controller non usa più un canale periodico dopo questo tempo.
const FRAME_END: Duration = Duration::from_millis(3);
/// Alcuni controller non avvisano mai di aver lasciato un canale.
const RELEASE_TIMEOUT: Duration = Duration::from_millis(20);

/// Attese tra due chiamate a [`Engine::update`]: trasferimenti in corso, dispositivi da interrogare, solo porte.
const BUSY: Duration = Duration::from_micros(500);
const LISTENING: Duration = Duration::from_millis(4);
const IDLE: Duration = Duration::from_millis(100);

/// Memoria con le code del driver e suo indirizzo per il controller.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub memory: Registers,
    pub address: u64,
}

impl Area {
    /// Vero se basta a un esecutore, e se il controller la raggiunge.
    #[must_use]
    pub fn is_usable<H: Host>(&self) -> bool {
        let length = memory_length::<H>();
        self.address + length as u64 <= 1 << 32
            && self.address.is_multiple_of(nova_xhci::PAGE as u64)
            && self.memory.length() >= length
    }

    /// Parte della memoria che comincia da questo indirizzo.
    fn from(&self, address: u64) -> Option<Registers> {
        let offset = usize::try_from(address.checked_sub(self.address)?).ok()?;
        let length = self.memory.length().checked_sub(offset)?;
        self.memory.part(offset, length)
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Il dispositivo sta ricevendo il proprio indirizzo.
    Address { end: Duration },
    /// I canali sono fermi, ma il controller potrebbe non averlo ancora visto.
    Stop { start: Duration },
    /// I canali non sono più negli elenchi, ma il controller potrebbe usarli ancora.
    Release { start: Duration },
}

/// Comando in corso.
#[derive(Clone, Copy, Debug)]
struct Pending {
    work: u64,
    slot: u8,
    step: Step,
}

#[derive(Clone, Copy, Debug)]
struct Device {
    target: Target,
    packet: u16,
}

/// Esegue comandi e lavori con un controller.
#[derive(Debug)]
pub struct Engine<H: Host> {
    host: H,
    memory: Area,
    commands: Reader,
    pending: Option<Pending>,
    /// Descrizioni dei dispositivi, scritte da chi invia i comandi.
    contexts: Contexts,
    shared: Area,
    /// Numeri assegnati, a partire da 1.
    slots: [bool; MAX_SLOTS],
    devices: [Option<Device>; MAX_SLOTS],
    channels: &'static mut [Option<Channel<H::Queue>>; MAX_CHANNELS],
    /// Quando finisce il ripristino di ogni porta, se è in corso.
    resets: [Option<Duration>; MAX_PORTS],
    /// Avvisi da consegnare.
    events: &'static mut [Option<Event>; MAX_EVENTS],
    first: usize,
    count: usize,
}

impl<H: Host> Engine<H> {
    /// Usa un controller già avviato. `channels` ed `events` sono vuoti; `memory` è lunga [`memory_length`] e comincia con
    /// gli elenchi del controller; `shared` contiene ogni coda e le descrizioni per i comandi. `commands` è nuova.
    pub fn new(
        host: H,
        memory: Area,
        shared: Area,
        commands: &Ring,
        contexts: Contexts,
        channels: &'static mut [Option<Channel<H::Queue>>; MAX_CHANNELS],
        events: &'static mut [Option<Event>; MAX_EVENTS],
    ) -> Result<Self, Error> {
        let Some(commands_memory) = shared.from(commands.address()) else {
            return Err(Error::Capabilities);
        };
        if !memory.is_usable::<H>() {
            return Err(Error::Capabilities);
        }
        Ok(Self {
            host,
            memory,
            commands: Reader::new(commands_memory, commands.address()),
            pending: None,
            contexts,
            shared,
            slots: [false; MAX_SLOTS],
            devices: [None; MAX_SLOTS],
            channels,
            resets: [None; MAX_PORTS],
            events,
            first: 0,
            count: 0,
        })
    }

    /// Esegue ciò che è possibile ora. Gli avvisi si leggono con [`Self::next_event`].
    pub fn update(&mut self, now: Duration) {
        self.update_ports(now);
        for index in 0..MAX_CHANNELS {
            self.advance(index);
        }
        self.continue_command(now);
        while self.pending.is_none() {
            let Some((address, work)) = self.commands.next() else {
                break;
            };
            self.execute(address, work, now);
        }
    }

    /// Quando chiamare di nuovo [`Self::update`], se non arriva altro.
    #[must_use]
    pub fn deadline(&self, now: Duration) -> Duration {
        let mut channels = self.channels.iter().flatten();
        let is_busy = |channel: &Channel<H::Queue>| channel.is_busy();
        let is_urgent = |channel: &Channel<H::Queue>| channel.transfer != Transfer::Interrupt;
        let mut delay = IDLE;
        if self.count != 0 || self.pending.is_some() {
            delay = BUSY;
        } else {
            for channel in channels.by_ref().filter(|channel| is_busy(channel)) {
                delay = delay.min(if is_urgent(channel) { BUSY } else { LISTENING });
            }
        }
        if self.resets.iter().any(Option::is_some) {
            delay = delay.min(LISTENING);
        }
        now + delay
    }

    /// Prossimo avviso.
    pub fn next_event(&mut self) -> Option<Event> {
        if self.count == 0 {
            return None;
        }
        let event = self.events[self.first].take();
        (self.first, self.count) = ((self.first + 1) % MAX_EVENTS, self.count - 1);
        event
    }

    /// Posti liberi per gli avvisi.
    fn room(&self) -> usize {
        MAX_EVENTS - self.count
    }

    fn report(&mut self, event: Event) {
        // Chi aggiunge avvisi controlla prima che ci sia posto.
        if self.room() > 0 {
            self.events[(self.first + self.count) % MAX_EVENTS] = Some(event);
            self.count += 1;
        }
    }

    fn update_ports(&mut self, now: Duration) {
        for port in 1..=self.host.ports() {
            let state = self.host.port(port);
            let reset = &mut self.resets[usize::from(port - 1)];
            let is_known = self
                .events
                .iter()
                .flatten()
                .any(|event| *event == Event::Port(port));
            match *reset {
                None if !state.is_reset => *reset = Some(now + PORT_RESET),
                Some(end) if now >= end && !state.is_reset => {
                    self.host.finish_port_reset(port);
                }
                Some(_) if state.is_reset => {
                    *reset = None;
                    self.host.port_was_reset(port);
                    // L'attivazione può essere anch'essa un cambiamento: basta un avviso.
                    if !is_known && self.room() > 0 {
                        self.report(Event::Port(port));
                    }
                    continue;
                }
                _ => {}
            }
            if self.host.has_news(port) && !is_known && self.room() > 0 {
                self.report(Event::Port(port));
            }
        }
    }

    /// Conclude i lavori finiti di un canale e ne comincia altri.
    fn advance(&mut self, index: usize) {
        const MOST: usize = 2;
        // Un canale con molti lavori brevi non deve trattenere gli altri.
        for _ in 0..4 {
            if self.room() < MOST + 1 {
                return;
            }
            let Some(channel) = &mut self.channels[index] else {
                return;
            };
            let (slot, endpoint) = (channel.slot, channel.place);
            if let Some(results) = channel.finish() {
                for (work, outcome, left) in results.into_iter().flatten() {
                    self.report(Event::Transfer {
                        work,
                        slot,
                        endpoint,
                        outcome,
                        left,
                    });
                }
            }
            let Some(channel) = &mut self.channels[index] else {
                return;
            };
            let is_valid = channel.start();
            let started = channel.is_busy().then_some(channel.transfer);
            if !is_valid {
                let work = channel.reader.position() & !1;
                // I lavori non validi restano nella coda, come in uno xHCI.
                channel.is_halted = true;
                self.report(Event::Transfer {
                    work,
                    slot,
                    endpoint,
                    outcome: Outcome::Failed(5),
                    left: 0,
                });
                return;
            }
            if let Some(transfer) = started {
                self.host.notify(transfer);
                return;
            }
        }
    }

    fn complete(&mut self, work: u64, slot: u8, is_done: bool) {
        /// Il comando non è valido per il dispositivo (`Context State Error`).
        const REFUSED: Outcome = Outcome::Failed(19);
        self.pending = None;
        self.report(Event::Command {
            work,
            slot,
            outcome: if is_done { Outcome::Done } else { REFUSED },
        });
    }

    fn execute(&mut self, address: u64, work: Work, now: Duration) {
        let Some(command) = Command::read(work) else {
            return self.complete(address, 0, false);
        };
        let (slot, is_done) = match command {
            Command::EnableSlot => match self.slots.iter().position(|is_used| !is_used) {
                Some(index) => {
                    self.slots[index] = true;
                    (index as u8 + 1, true)
                }
                None => (0, false),
            },
            Command::Address { slot, .. } => {
                if self.begin_address(slot) {
                    let end = now + ADDRESS_TIMEOUT;
                    let step = Step::Address { end };
                    self.pending = Some(Pending {
                        work: address,
                        slot,
                        step,
                    });
                    return;
                }
                (slot, false)
            }
            Command::DisableSlot { slot } => {
                if !self.is_known(slot) {
                    return self.complete(address, slot, false);
                }
                let mut must_wait = false;
                for channel in self.channels.iter().flatten() {
                    if channel.slot == slot {
                        must_wait |= self.host.stop(&channel.queue);
                    }
                }
                let step = if must_wait {
                    Step::Stop { start: now }
                } else {
                    self.remove_channels(slot, now)
                };
                self.pending = Some(Pending {
                    work: address,
                    slot,
                    step,
                });
                return;
            }
            Command::Configure { slot, .. } => (slot, self.configure(slot)),
            Command::Evaluate { slot, .. } => (slot, self.evaluate(slot)),
            Command::Restart { slot, endpoint } => {
                let channel = self.channel(slot, endpoint);
                (slot, channel.is_some_and(|channel| channel.is_halted))
            }
            Command::Skip {
                slot,
                endpoint,
                position,
            } => {
                let channel = self.channel(slot, endpoint);
                (
                    slot,
                    channel.is_some_and(|channel| channel.restart(position)),
                )
            }
        };
        self.complete(address, slot, is_done);
    }

    fn continue_command(&mut self, now: Duration) {
        let Some(Pending { work, slot, step }) = self.pending else {
            return;
        };
        match step {
            Step::Address { end } => {
                let Some(channel) = self.channel(slot, 1) else {
                    return self.complete(work, slot, false);
                };
                if let Some([_, last]) = channel.take_private() {
                    let is_done = last.is_some_and(|(_, outcome, _)| outcome == Outcome::Done);
                    if is_done {
                        self.finish_address(slot);
                    }
                    self.complete(work, slot, is_done);
                } else if now >= end {
                    self.complete(work, slot, false);
                }
            }
            Step::Stop { start } => {
                if now.saturating_sub(start) >= FRAME_END {
                    let step = self.remove_channels(slot, now);
                    self.pending = Some(Pending { work, slot, step });
                }
            }
            Step::Release { start } => {
                let elapsed = now.saturating_sub(start);
                let is_released = self.host.is_released() || elapsed >= RELEASE_TIMEOUT;
                if elapsed < FRAME_END || !is_released {
                    return;
                }
                for index in 0..MAX_CHANNELS {
                    if self.belongs(index, slot) {
                        self.channels[index] = None;
                    }
                }
                self.host.acknowledge_release();
                let index = usize::from(slot) - 1;
                (self.slots[index], self.devices[index]) = (false, None);
                self.complete(work, slot, true);
            }
        }
    }

    /// Toglie dagli elenchi i canali di un dispositivo.
    fn remove_channels(&mut self, slot: u8, now: Duration) -> Step {
        for index in 0..MAX_CHANNELS {
            if self.belongs(index, slot) {
                self.host.remove(self.channels, index);
            }
        }
        self.host.release();
        Step::Release { start: now }
    }

    fn is_known(&self, slot: u8) -> bool {
        let index = usize::from(slot).checked_sub(1);
        index.is_some_and(|index| self.slots.get(index) == Some(&true))
    }

    fn belongs(&self, index: usize, slot: u8) -> bool {
        let channel = self.channels[index].as_ref();
        channel.is_some_and(|channel| channel.slot == slot)
    }

    fn channel(&mut self, slot: u8, place: u8) -> Option<&mut Channel<H::Queue>> {
        let mut channels = self.channels.iter_mut().flatten();
        channels.find(|channel| channel.slot == slot && channel.place == place)
    }

    /// Aggiunge un canale descritto da [`Contexts`]. Falso se non si può usare.
    fn add_channel(&mut self, slot: u8, place: u8, target: &Target) -> bool {
        let Some(described) = self.contexts.channel(place) else {
            return false;
        };
        let index = self.channels.iter().position(Option::is_none);
        let (Some(index), Some(ring)) = (index, self.shared.from(described.ring)) else {
            return false;
        };
        // Il suono e il video richiedono un altro tipo di elenco.
        if described.transfer == Transfer::Isochronous || self.channel(slot, place).is_some() {
            return false;
        }
        let start = CHANNELS + index * H::Queue::LENGTH;
        let Some(memory) = self.memory.memory.part(start, H::Queue::LENGTH) else {
            return false;
        };
        let address = (self.memory.address + start as u64) as u32;
        let queue = H::Queue::new((memory, address), place, &described, target, index);
        self.host
            .insert(&queue, described.transfer, described.interval);
        let reader = Reader::new(ring, described.ring);
        let channel = Channel::new(slot, place, described.transfer, reader, queue);
        self.channels[index] = Some(channel);
        true
    }

    /// Crea il canale di controllo e chiede al dispositivo di usare il proprio numero come indirizzo.
    fn begin_address(&mut self, slot: u8) -> bool {
        let Some(place) = self.contexts.device().filter(|_| self.is_known(slot)) else {
            return false;
        };
        let Some(control) = self.contexts.channel(1) else {
            return false;
        };
        let target = Target {
            address: 0,
            speed: place.speed,
            translator: translator(&place),
        };
        if place.speed > Speed::High || !self.add_channel(slot, 1, &target) {
            return false;
        }
        self.devices[usize::from(slot) - 1] = Some(Device {
            target,
            packet: control.packet,
        });
        let Some(memory) = self.memory.memory.part(LISTS, CHANNELS - LISTS) else {
            return false;
        };
        let mut ring = Ring::new(memory, self.memory.address + LISTS as u64);
        let request = nova_usb::Request::set_address(slot);
        for work in Work::control(request, 0).into_iter().flatten() {
            // SAFETY: la richiesta non ha dati e la coda, nuova, contiene molti più posti.
            unsafe { ring.push(work) };
        }
        let reader = Reader::new(memory, ring.address());
        let channel = self.channel(slot, 1);
        let is_started = channel.is_some_and(|channel| channel.start_private(reader));
        self.host.notify(Transfer::Control);
        is_started
    }

    fn finish_address(&mut self, slot: u8) {
        if let Some(device) = &mut self.devices[usize::from(slot) - 1] {
            device.target.address = slot;
        }
        self.describe_control(slot);
    }

    fn describe_control(&mut self, slot: u8) {
        let device = self.devices[usize::from(slot) - 1];
        if let (Some(device), Some(channel)) = (device, self.channel(slot, 1)) {
            channel.queue.describe(&device.target, device.packet);
        }
    }

    fn evaluate(&mut self, slot: u8) -> bool {
        let (Some(control), true) = (self.contexts.channel(1), self.is_known(slot)) else {
            return false;
        };
        if self
            .channel(slot, 1)
            .is_none_or(|channel| channel.is_busy())
        {
            return false;
        }
        if let Some(device) = &mut self.devices[usize::from(slot) - 1] {
            device.packet = control.packet;
        }
        self.describe_control(slot);
        true
    }

    fn configure(&mut self, slot: u8) -> bool {
        if !self.is_known(slot) {
            return false;
        }
        let Some(device) = self.devices[usize::from(slot) - 1] else {
            return false;
        };
        // Se un canale non si può usare il dispositivo viene tolto, con quelli già aggiunti.
        (2..32).all(|place| {
            self.contexts.channel(place).is_none() || self.add_channel(slot, place, &device.target)
        })
    }
}

fn translator(place: &Place) -> (u8, u8) {
    place.translator.unwrap_or_default()
}
