//! I due tipi di controller, usati allo stesso modo dal resto del driver.
//!
//! Un controller EHCI non legge le code: lo fa [`nova_ehci::Engine`] al suo posto, a ogni aggiornamento del driver.

use core::time::Duration;

use nova_driver::Error;
use nova_registers::Registers;
use nova_rt::device::Control;
use nova_rt::ipc::Event as Signal;
use nova_xhci::{Contexts, Event, EventRing, Port, Ring, Structures};

use crate::host::{
    COMMANDS, CONTEXTS, DEVICES, EVENTS, FIRMWARE_TIMEOUT, MAX_DEVICES, SEGMENTS, START_TIMEOUT,
    Shared, allocate, reserve, unusable, wait_until,
};

/// Registri del controller.
#[derive(Clone, Copy)]
pub(crate) enum Controller {
    Xhci(nova_xhci::Controller),
    Ehci(nova_ehci::Controller),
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
        }
        .map_err(unusable)
    }

    pub(crate) fn ports(&self) -> u8 {
        match self {
            Self::Xhci(controller) => controller.ports(),
            Self::Ehci(controller) => controller.ports(),
        }
    }

    pub(crate) fn port(&self, port: u8) -> Port {
        match self {
            Self::Xhci(controller) => controller.port(port),
            Self::Ehci(controller) => controller.port(port),
        }
    }

    pub(crate) fn power_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.power_port(port),
            Self::Ehci(controller) => controller.power_port(port),
        }
    }

    pub(crate) fn reset_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.reset_port(port),
            Self::Ehci(controller) => controller.reset_port(port),
        }
    }

    pub(crate) fn acknowledge_port(&self, port: u8) {
        match self {
            Self::Xhci(controller) => controller.acknowledge_port(port),
            Self::Ehci(controller) => controller.acknowledge_port(port),
        }
    }

    /// Perché un dispositivo collegato direttamente non ha una velocità utilizzabile.
    pub(crate) fn unknown_speed(&self) -> &'static str {
        match self {
            Self::Xhci(_) => "velocità sconosciuta",
            Self::Ehci(_) => "dispositivo lento, da collegare a un'altra porta",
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
    Engine(&'static mut nova_ehci::Engine),
}

/// Controller avviato.
pub(crate) struct Started {
    pub(crate) controller: Controller,
    pub(crate) commands: Ring,
    pub(crate) events: Events,
    pub(crate) contexts: Contexts,
    pub(crate) interrupt: Signal,
}

impl Events {
    /// Prima di leggere gli avvisi.
    pub(crate) fn start(&mut self) {
        match self {
            Self::Ring(controller, _) => controller.start_events(),
            Self::Engine(engine) => engine.update(nova_rt::now()),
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
        if let Self::Engine(engine) = self {
            engine.update(nova_rt::now());
        }
    }

    /// Quando controllare di nuovo un controller che non avvisa.
    pub(crate) fn deadline(&self) -> Option<Duration> {
        match self {
            Self::Ring(..) => None,
            Self::Engine(engine) => Some(engine.deadline(nova_rt::now())),
        }
    }
}

impl Iterator for Events {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        match self {
            Self::Ring(_, events) => events.next(),
            Self::Engine(engine) => engine.next_event(),
        }
    }
}

/// Avvia un controller xHCI.
pub(crate) fn start_xhci(
    control: &Control,
    shared: &Shared,
    registers: Registers,
) -> Result<Started, Error> {
    let controller = nova_xhci::Controller::new(registers).map_err(unusable)?;
    controller.request_ownership();
    // Un firmware che non risponde non deve impedire l'uso dell'USB.
    let _ = wait_until(FIRMWARE_TIMEOUT, || controller.is_owned());
    controller.exclude_firmware();
    controller.stop();
    wait_until(START_TIMEOUT, || controller.is_stopped())?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;

    let (devices, devices_address) = shared.page(DEVICES)?;
    devices.write_u64(0, reserve(control, controller.scratch_pages())?);
    let (events, events_address) = shared.page(EVENTS)?;
    let events = EventRing::new(events, events_address);
    let (segments, segments_address) = shared.page(SEGMENTS)?;
    nova_xhci::Controller::write_segment(&segments, &events);
    let commands = commands(shared)?;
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
        interrupt,
    })
}

/// Avvia un controller EHCI, che il kernel ha già chiesto al firmware.
pub(crate) fn start_ehci(
    control: &Control,
    shared: &Shared,
    registers: Registers,
) -> Result<Started, Error> {
    let controller = nova_ehci::Controller::new(registers).map_err(unusable)?;
    controller.stop();
    wait_until(START_TIMEOUT, || controller.is_stopped())?;
    controller.reset();
    wait_until(START_TIMEOUT, || controller.is_ready())?;

    let memory = control.map_memory(nova_ehci::MEMORY.next_multiple_of(nova_xhci::PAGE))?;
    let commands = commands(shared)?;
    let contexts = Contexts::for_program(shared.page(CONTEXTS)?.0);
    let [engine] = allocate()?;
    let started = nova_ehci::Engine::start(
        controller,
        Shared::new(memory).area(),
        shared.area(),
        &commands,
        contexts,
        allocate()?,
        allocate()?,
    );
    let engine = engine.insert(started.map_err(unusable)?);
    wait_until(START_TIMEOUT, || controller.check().is_ok())?;
    Ok(Started {
        controller: Controller::Ehci(controller),
        commands,
        events: Events::Engine(engine),
        contexts,
        // Quasi nessuno di questi controller può inviare gli interrupt usati da NOVA OS: nessuno la segnala.
        interrupt: Signal::new()?,
    })
}

fn commands(shared: &Shared) -> Result<Ring, Error> {
    let (commands, address) = shared.page(COMMANDS)?;
    Ok(Ring::new(commands, address))
}
