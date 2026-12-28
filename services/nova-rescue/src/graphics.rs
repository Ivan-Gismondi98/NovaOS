//! Schermo, tastiera e mouse per l'assistente.
//!
//! Il servizio grafico è quello del sistema installato. Qui lo schermo resta sempre bloccato: si vede solo l'assistente,
//! che ha i diritti della schermata di accesso. Se il servizio si interrompe riparte, e l'assistente si collega di nuovo:
//! un'installazione in corso prosegue.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_display_client::{Control, Error as DisplayError, Wish, answer_door};
use nova_display_protocol::control::{Access, Program, Rights};
use nova_driver_manifest::Manifest;
use nova_gpu_manager::{Driver, GpuManager, Support};
use nova_input_driver::MANIFEST as INPUT;
use nova_program::startup::{self, Kind, send};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Launch, Priority};
use nova_screen_driver::MANIFEST as SCREEN;
use nova_startup::{
    Child, Error, News, Owned, Resources, add_driver, connect_driver, group, identity,
    restrict_to_input,
};
use nova_supervision::{
    CLIENT, CONNECT, CONNECTED, Failures, PROTOCOL, RENEW, RESOURCES, UNAVAILABLE, rescue,
};
use nova_usb_driver::MANIFEST as USB;

use crate::CLOSE_TIMEOUT;
use crate::speech::{self, Speech};

/// Uno schermo 4K con le sue cornici, e nessuno sfondo. Ciò che non serve resta all'assistente.
const PAGES: u64 = 40_000;
const STACK_PAGES: u32 = 256;
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
const DISPLAY_CLOSE: Duration = Duration::from_secs(5);

const SCREENS: [Driver; 2] = [
    Driver {
        manifest: &SCREEN,
        program: "driver-schermo",
        support: Support::Native,
    },
    Driver {
        manifest: &BOOT_SCREEN,
        program: "driver-schermo-avvio",
        support: Support::Firmware,
    },
];
/// Driver di tastiere e mouse. Quello USB lo avvia chi cerca i dischi.
const INPUTS: [&Manifest<'static>; 2] = [&INPUT, &USB];

struct Server {
    process: Child,
    control: Control,
    started: Duration,
}

pub(crate) struct Graphics<'a> {
    resources: &'a Resources,
    devices: &'a Child,
    cards: GpuManager<{ SCREENS.len() }>,
    /// Dispositivi di ogni driver di [`INPUTS`].
    inputs: [u8; INPUTS.len()],
    server: Option<Server>,
    failures: Failures,
    /// Quando avviare di nuovo il servizio.
    next: Option<Duration>,
    /// Ingresso allo schermo dell'assistente.
    door: Option<Channel>,
    /// Assente se il supporto non contiene una voce.
    speech: Option<Speech<'a>>,
}

impl<'a> Graphics<'a> {
    /// `None` se il supporto non contiene il servizio grafico.
    pub(crate) fn new(resources: &'a Resources, devices: &'a Child) -> Result<Option<Self>, Error> {
        if resources.program(rescue::GRAPHICS).is_err() {
            return Ok(None);
        }
        let mut cards = GpuManager::new(SCREENS);
        let mut inputs = [0; INPUTS.len()];
        for Owned { device, .. } in resources.devices().iter() {
            let identity = identity(device)?;
            if nova_gpu_manager::is_card(identity) {
                cards.add(identity);
            }
            for (driver, count) in INPUTS.iter().zip(&mut inputs) {
                *count += u8::from(driver.suitability(identity).is_some());
            }
        }
        for driver in cards.needed() {
            add_driver(devices, resources, driver.program, driver.manifest)?;
        }
        if inputs[0] > 0 {
            add_driver(devices, resources, "driver-input", &INPUT)?;
        }
        let mut graphics = Self {
            resources,
            devices,
            cards,
            inputs,
            server: None,
            failures: Failures::default(),
            next: None,
            door: None,
            speech: Speech::new(resources, devices)?,
        };
        graphics.start()?;
        Ok(Some(graphics))
    }

    fn start(&mut self) -> Result<(), Error> {
        let process = Child::start(
            rescue::GRAPHICS,
            self.resources.program(rescue::GRAPHICS)?,
            (PAGES, STACK_PAGES),
            Priority::Inherited,
            PROTOCOL,
            DISPLAY_CLOSE,
        )?;
        self.give(&process)?;
        let [near, far] = Channel::pair()?;
        // Senza nome è chi ha avviato il servizio, l'unico che può creare altri canali.
        process.send(CLIENT, &[], Some(far.0))?;
        self.server = Some(Server {
            process,
            control: Control(near),
            started: nova_rt::now(),
        });
        Ok(())
    }

    /// Consegna i driver già pronti. Gli altri il servizio li chiede di nuovo.
    fn give(&mut self, process: &Child) -> Result<(), Error> {
        let screen = self.cards.current().map(|driver| driver.manifest);
        let screen = match screen {
            Some(driver) => self.connect(driver, 0)?,
            None => None,
        };
        let mut inputs = Vec::new();
        for (driver, count) in INPUTS.into_iter().zip(self.inputs) {
            for index in 0..count {
                let Some(channel) = self.connect(driver, index)? else {
                    break;
                };
                inputs.extend(restrict_to_input(channel).map(|channel| channel.0));
            }
        }
        let count = self
            .inputs
            .iter()
            .fold(0, |sum: u8, n| sum.saturating_add(*n));
        let inputs = group(count, inputs)?;
        process.send_all(&mut Message {
            protocol: PROTOCOL,
            kind: RESOURCES,
            data: &[],
            handles: [screen.map(|driver| driver.0), Some(inputs.0), None, None],
        })
    }

    /// Controller USB con un driver.
    fn usb(&self) -> u8 {
        let mut inputs = INPUTS.iter().zip(self.inputs);
        let usb = inputs.find(|(driver, _)| driver.name == USB.name);
        usb.map_or(0, |(_, count)| count)
    }

    fn connect(&mut self, driver: &Manifest<'_>, index: u8) -> Result<Option<Channel>, Error> {
        let lost = RefCell::new(Vec::new());
        let channel = connect_driver(self.devices, driver, index, Duration::ZERO, |news| {
            if let News::Abandoned(name) | News::Removed { name, .. } = news {
                lost.borrow_mut()
                    .push(String::from_utf8_lossy(name).into_owned());
            }
            Ok::<_, Error>(())
        });
        for name in lost.into_inner() {
            self.forget(&name);
        }
        channel
    }

    /// Avviso del gestore dei dispositivi.
    pub(crate) fn note(&mut self, news: &News<'_>) {
        if let News::Abandoned(name) | News::Removed { name, .. } = news {
            self.forget(&String::from_utf8_lossy(name));
        }
    }

    /// Questo driver non risponderà più: non lo si attende, e per lo schermo si passa a quello di riserva.
    fn forget(&mut self, name: &str) {
        self.cards.abandon(name);
        if let Some(speech) = &mut self.speech {
            speech.forget(name);
        }
        for (driver, count) in INPUTS.iter().zip(&mut self.inputs) {
            if driver.name == name {
                *count = count.saturating_sub(1);
            }
        }
    }

    /// Avvia l'assistente, che con il suo canale riceve anche l'ingresso allo schermo.
    pub(crate) fn start_assistant(&mut self, pages: u64) -> Result<Child, Error> {
        let program = self.resources.program(rescue::MODULE)?;
        let reserved = self.speech.as_ref().map_or(0, |_| speech::PAGES);
        let launch = Launch {
            pages: pages.saturating_sub(PAGES + reserved),
            stack_pages: startup::STACK_PAGES,
            ..Launch::ORDINARY
        };
        let [near, far] = Channel::pair()?;
        let process = program.start_with(&launch, Some(far.0))?;
        let [door, assistant_door] = Channel::pair()?;
        let [owner, assistant_owner] = Channel::pair()?;
        let give = |kind, data: &str, handle: Option<Handle>| {
            send(&near, kind, data.as_bytes(), handle, TIMEOUT)
        };
        give(Kind::Argument, rescue::MODULE, None)?;
        let display = nova_display_client::SERVICE;
        give(Kind::Service, display, Some(assistant_door.0))?;
        give(Kind::Service, rescue::MODULE, Some(assistant_owner.0))?;
        give(Kind::End, "", None)?;
        self.door = Some(door);
        Ok(Child::adopt(
            rescue::MODULE,
            process,
            owner,
            rescue::PROTOCOL,
            CLOSE_TIMEOUT,
        ))
    }

    /// Risponde al servizio grafico e all'assistente. Restituisce il tempo massimo prima della prossima chiamata.
    pub(crate) fn turn(&mut self) -> Option<Duration> {
        if let Some(mut server) = self.server.take() {
            match self.serve(&mut server) {
                Ok(()) => self.server = Some(server),
                Err(error) => {
                    log!("Servizio grafico interrotto: {error:?}");
                    let active = nova_rt::now().saturating_sub(server.started);
                    let delay = self.failures.record(active);
                    self.next = delay.map(|delay| nova_rt::now() + delay);
                    if delay.is_none() {
                        log!("Servizio grafico abbandonato");
                    }
                }
            }
        }
        if self.next.is_some_and(|next| nova_rt::now() >= next) {
            self.next = None;
            if let Err(error) = self.start() {
                log!("Servizio grafico non avviato: {error:?}");
            }
        }
        if let Some(speech) = &mut self.speech {
            speech.turn();
        }
        if let Some(door) = self.door.take() {
            let mut server = self.server.take();
            let is_open = answer_door(&door, |wish| match (wish, &mut server) {
                (Wish::Display, Some(server)) => self.share(server),
                _ => Err(DisplayError::Unavailable),
            });
            self.server = server;
            self.door = is_open.then_some(door);
        }
        self.next.map(|next| next.saturating_sub(nova_rt::now()))
    }

    /// Canale con cui l'assistente apre la propria finestra. Appena avviato il servizio può attendere a sua volta una
    /// risposta da qui: le due richieste non si devono bloccare a vicenda.
    fn share(&mut self, server: &mut Server) -> Result<Channel, DisplayError> {
        let program = Program {
            rights: Rights {
                is_guard: true,
                ..Rights::default()
            },
            ..Program::new("Installazione")
        };
        let end = nova_rt::now() + DISPLAY_CLOSE;
        server
            .control
            .request_share(Access::Windows(program), TIMEOUT)?;
        loop {
            match server.control.receive_share(Some(Duration::ZERO)) {
                Err(CallError::TimedOut) => {}
                result => return result?,
            }
            self.serve(server).map_err(|_| DisplayError::Unavailable)?;
            let left = end.saturating_sub(nova_rt::now());
            if left.is_zero() {
                return Err(DisplayError::Unavailable);
            }
            let control = [&server.control.0.0];
            let handles: Vec<&Handle> = control
                .into_iter()
                .chain(server.process.handles())
                .collect();
            match wait(&handles, Some(left)) {
                Ok(_) | Err(CallError::TimedOut) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn serve(&mut self, server: &mut Server) -> Result<(), Error> {
        let mut name = [0; nova_supervision::MAX_NAME];
        while let Some(received) = server.process.news(&mut name)? {
            match received.kind {
                RENEW => self.give(&server.process)?,
                CONNECT => {
                    // Il riconoscimento dei gesti non è sul supporto.
                    let is_reader = name[..received.length] == *rescue::READER.as_bytes();
                    let usb = self.usb();
                    let speech = self.speech.as_mut().filter(|_| is_reader);
                    match speech.and_then(|speech| speech.connect(usb)) {
                        Some(reader) => server.process.send(CONNECTED, &[], Some(reader.0))?,
                        None => server.process.send(UNAVAILABLE, &[], None)?,
                    }
                }
                _ => {}
            }
        }
        match server.process.outcome()? {
            Some(outcome) => Err(Error::Ended(rescue::GRAPHICS, outcome)),
            None => Ok(()),
        }
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let server = self
            .server
            .iter()
            .flat_map(|server| server.process.handles());
        server
            .chain(self.door.iter().map(|door| &door.0))
            .chain(self.speech.iter().flat_map(Speech::handles))
    }
}
