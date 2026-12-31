//! I quattro tipi di controller, usati allo stesso modo dal resto del driver.
//!
//! I controller EHCI, OHCI e UHCI non leggono le code: lo fa [`nova_usb_engine::Engine`] al loro posto, a ogni
//! aggiornamento del driver.

use core::time::Duration;

use nova_driver::Error;
use nova_registers::Registers;
use nova_rt::device::{Control, DevicePorts};
use nova_rt::ipc::Event as Signal;
use nova_usb_engine::{Area, Engine, Host};
use nova_xhci::{Contexts, Event, EventRing, Port, Ring, Structures};

use crate::host::{
    COMMANDS, CONTEXTS, DEVICES, EVENTS, FIRMWARE_TIMEOUT, MAX_DEVICES, PAGES, SEGMENTS,
    START_TIMEOUT, Shared, allocate, reserve, unusable, wait_until,
};

/// Registri di un controller UHCI, che non sono in memoria.
#[derive(Clone, Copy)]
pub(crate) struct Ports(DevicePorts);

impl nova_uhci::Ports for Ports {
    fn read(&self, offset: u16) -> u16 {
        self.0
            .read(offset, 2)
            .map_or(u16::MAX, |value| value as u16)
    }

    fn write(&self, offset: u16, value: u16) {
        // Un controller tolto si riconosce alla prossima lettura.
        let _ = self.0.write(offset, 2, value.into());
    }

    fn write_long(&self, offset: u16, value: u32) {
        let _ = self.0.write(offset, 4, value);
    }
}

/// Registri del controller.
#[derive(Clone, Copy)]
pub(crate) enum Controller {
    Xhci(nova_xhci::Controller),
    Ehci(nova_ehci::Controller),
    Ohci(nova_ohci::Controller),
    Uhci(nova_uhci::Controller<Ports>),
}

impl Controller {
    /// Ci sono nuovi lavori per un canale di un dispositivo.
    pub(crate) fn notify(&self, slot: u8, endpoint: u8) {
        if let Self::Xhci(controller) = self {
            controller.notify(slot, endpoint);
        }
    }

    pub(crate) fn notify_commands(&self) {
        if let Self::Xhci(controller) = self {
            controller.notify_commands();
        }
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        match self {
            Self::Xhci(controller) => controller.check(),
            Self::Ehci(controller) => controller.check(),
            Self::Ohci(controller) => controller.check(),
            Self::Uhci(controller) => controller.check(),
        }
        .map_err(unusable)
    }

    pub(crate) fn ports(&self) -> u8 {
        match self {
            Self::Xhci(controller) => controller.ports(),
            Self::Ehci(controller) => controller.ports(),
            Self::Ohci(controller) => controller.ports(),
            Self::Uhci(controller) => controller.ports(),
        }
    }

    pub(crate) fn port(&self, port: u8) -> Port {
        match self {
            Self::Xhci(controller) => controller.port(port),
            Self::Ehci(controller) => controller.port(port),
            Self::Ohci(controller) => controller.port(port),
            Self::Uhci(controller) => controller.port(port),
        }
    }

    pub(crate) fn power_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.power_port(port),
            Self::Ehci(controller) => controller.power_port(port),
            Self::Ohci(controller) => controller.power_port(port),
            Self::Uhci(controller) => controller.power_port(port),
        }
    }

    pub(crate) fn reset_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.reset_port(port),
            Self::Ehci(controller) => controller.reset_port(port),
            Self::Ohci(controller) => controller.reset_port(port),
            Self::Uhci(controller) => controller.reset_port(port),
        }
    }

    pub(crate) fn acknowledge_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.acknowledge_port(port),
            Self::Ehci(controller) => controller.acknowledge_port(port),
            Self::Ohci(controller) => controller.acknowledge_port(port),
            Self::Uhci(controller) => controller.acknowledge_port(port),
        }
    }

    /// Perché un dispositivo collegato direttamente non ha una velocità utilizzabile.
    pub(crate) fn unknown_speed(&self) -> &'static str {
        match self {
            Self::Xhci(_) => "velocità sconosciuta",
            Self::Ehci(_) => "dispositivo lento, da collegare a un'altra porta",
            Self::Ohci(_) | Self::Uhci(_) => "la porta non si attiva",
        }
    }

    /// Può trasportare il suono.
    pub(crate) fn has_sound(&self) -> bool {
        matches!(self, Self::Xhci(_))
    }
}

/// Da dove arrivano gli avvisi.
pub(crate) enum Events {
    Ring(nova_xhci::Controller, EventRing),
    Ehci(&'static mut nova_ehci::Engine),
    Ohci(&'static mut nova_ohci::Engine),
    Uhci(&'static mut nova_uhci::Engine<Ports>),
}

/// Controller avviato.
pub(crate) struct Started {
    pub(crate) controller: Controller,
    pub(crate) commands: Ring,
    pub(crate) events: Events,
    pub(crate) contexts: Contexts,
    pub(crate) shared: Shared,
    pub(crate) interrupt: Signal,
}

impl Events {
    /// Prima di leggere gli avvisi.
    pub(crate) fn start(&mut self) {
        match self {
            Self::Ring(controller, _) => controller.start_events(),
            Self::Ehci(engine) => engine.update(nova_rt::now()),
            Self::Ohci(engine) => engine.update(nova_rt::now()),
            Self::Uhci(engine) => engine.update(nova_rt::now()),
        }
    }

    /// Dopo averli letti.
    pub(crate) fn finish(&self) {
        if let Self::Ring(controller, events) = self {
            controller.finish_events(events);
        }
    }

    /// Fa partire subito i lavori appena aggiunti.
    pub(crate) fn push(&mut self) {
        match self {
            Self::Ring(..) => {}
            Self::Ehci(engine) => engine.update(nova_rt::now()),
            Self::Ohci(engine) => engine.update(nova_rt::now()),
            Self::Uhci(engine) => engine.update(nova_rt::now()),
        }
    }

    /// Quando controllare di nuovo un controller che non avvisa.
    pub(crate) fn deadline(&self) -> Option<Duration> {
        match self {
            Self::Ring(..) => None,
            Self::Ehci(engine) => Some(engine.deadline(nova_rt::now())),
            Self::Ohci(engine) => Some(engine.deadline(nova_rt::now())),
            Self::Uhci(engine) => Some(engine.deadline(nova_rt::now())),
        }
    }
}

impl Iterator for Events {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        match self {
            Self::Ring(_, events) => events.next(),
            Self::Ehci(engine) => engine.next_event(),
            Self::Ohci(engine) => engine.next_event(),
            Self::Uhci(engine) => engine.next_event(),
        }
    }
}

/// Avvia un controller xHCI.
pub(crate) fn start_xhci(control: &Control, registers: Registers) -> Result<Started, Error> {
    let controller = nova_xhci::Controller::new(registers).map_err(unusable)?;
    controller.request_ownership();
    // Un firmware che non risponde non deve impedire l'uso dell'USB.
    let _ = wait_until(FIRMWARE_TIMEOUT, || controller.is_owned());
    controller.exclude_firmware();
    controller.stop();
    wait_until(START_TIMEOUT, || controller.is_stopped())?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;

    let shared = shared_memory(control)?;
    let (devices, devices_address) = shared.page(DEVICES)?;
    devices.write_u64(0, reserve(control, controller.scratch_pages())?);
    let (events, events_address) = shared.page(EVENTS)?;
    let events = EventRing::new(events, events_address);
    let (segments, segments_address) = shared.page(SEGMENTS)?;
    nova_xhci::Controller::write_segment(&segments, &events);
    let commands = commands(&shared)?;
    let interrupt = control.connect_interrupt(0)?;
    let structures = Structures {
        devices: devices_address,
        commands: commands.address(),
        segments: segments_address,
    };
    let slots = controller.slots().min(MAX_DEVICES as u8);
    controller.start(&structures, slots, &events);
    wait_until(START_TIMEOUT, || controller.check().is_ok())?;
    Ok(Started {
        controller: Controller::Xhci(controller),
        commands,
        events: Events::Ring(controller, events),
        contexts: Contexts::new(&controller, shared.page(CONTEXTS)?.0),
        shared,
        interrupt,
    })
}

/// Avvia un controller EHCI, che il kernel ha già chiesto al firmware.
pub(crate) fn start_ehci(control: &Control, registers: Registers) -> Result<Started, Error> {
    let controller = nova_ehci::Controller::new(registers).map_err(unusable)?;
    controller.stop();
    wait_until(START_TIMEOUT, || controller.is_stopped())?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;

    let shared = shared_memory(control)?;
    let memory = engine_memory(control, nova_ehci::MEMORY)?;
    let host = nova_ehci::Ehci::start(controller, memory).map_err(unusable)?;
    start_engine(
        shared,
        host,
        memory,
        Controller::Ehci(controller),
        Events::Ehci,
    )
}

/// Avvia un controller OHCI.
pub(crate) fn start_ohci(control: &Control, registers: Registers) -> Result<Started, Error> {
    let controller = nova_ohci::Controller::new(registers).map_err(unusable)?;
    controller.request_ownership();
    // Un firmware che non risponde non deve impedire l'uso dell'USB.
    let _ = wait_until(FIRMWARE_TIMEOUT, || controller.is_owned());
    controller.stop();
    // Dopo il ripristino i tempi sono stretti: la memoria si prepara prima.
    let shared = shared_memory(control)?;
    let memory = engine_memory(control, nova_ohci::MEMORY)?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;
    let host = nova_ohci::Ohci::start(controller, memory).map_err(unusable)?;
    start_engine(
        shared,
        host,
        memory,
        Controller::Ohci(controller),
        Events::Ohci,
    )
}

/// Avvia un controller UHCI. Il kernel ha già impedito al firmware di usarlo.
pub(crate) fn start_uhci(control: &Control) -> Result<Started, Error> {
    /// Regione con i registri, in ogni controller.
    const REGISTERS: u8 = 4;
    let ports = Ports(control.ports(REGISTERS));
    let controller = nova_uhci::Controller::new(ports).map_err(unusable)?;
    controller.stop();
    wait_until(START_TIMEOUT, || controller.is_stopped())?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;
    let shared = shared_memory(control)?;
    let memory = engine_memory(control, nova_uhci::MEMORY)?;
    let host = nova_uhci::Uhci::start(controller, memory).map_err(unusable)?;
    start_engine(
        shared,
        host,
        memory,
        Controller::Uhci(controller),
        Events::Uhci,
    )
}

/// Memoria per comandi, avvisi e dati. Chiederla permette al controller di raggiungere la memoria: prima va fermato, perché
/// può eseguire ancora i lavori del firmware o di un driver precedente.
fn shared_memory(control: &Control) -> Result<Shared, Error> {
    Ok(Shared::new(control.map_memory(PAGES * nova_xhci::PAGE)?))
}

fn engine_memory(control: &Control, length: usize) -> Result<Area, Error> {
    let memory = control.map_memory(length.next_multiple_of(nova_xhci::PAGE))?;
    Ok(Shared::new(memory).area())
}

/// Affida un controller avviato a un esecutore, che legge le code al suo posto.
fn start_engine<H: Host + 'static>(
    shared: Shared,
    host: H,
    memory: Area,
    controller: Controller,
    events: fn(&'static mut Engine<H>) -> Events,
) -> Result<Started, Error> {
    let commands = commands(&shared)?;
    let contexts = Contexts::for_program(shared.page(CONTEXTS)?.0);
    let [engine] = allocate()?;
    let started = Engine::new(
        host,
        memory,
        shared.area(),
        &commands,
        contexts,
        allocate()?,
        allocate()?,
    );
    let engine = engine.insert(started.map_err(unusable)?);
    wait_until(START_TIMEOUT, || controller.check().is_ok())?;
    Ok(Started {
        controller,
        commands,
        events: events(engine),
        contexts,
        shared,
        // Quasi nessuno di questi controller può inviare gli interrupt usati da NOVA OS: nessuno la segnala.
        interrupt: Signal::new()?,
    })
}

fn commands(shared: &Shared) -> Result<Ring, Error> {
    let (commands, address) = shared.page(COMMANDS)?;
    Ok(Ring::new(commands, address))
}
