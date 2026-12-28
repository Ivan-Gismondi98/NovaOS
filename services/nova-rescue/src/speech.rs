//! Il lettore dello schermo, per chi installa o ripara senza vedere.
//!
//! Voce e servizio audio sono quelli del sistema installato. Partono solo quando qualcuno accende il lettore, con la
//! stessa scorciatoia, e se si interrompono il resto continua.

use alloc::vec::Vec;
use core::time::Duration;

use nova_program::startup;
use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::process::{Launch, Limits, Priority};
use nova_sound::removable;
use nova_sound_driver::MANIFEST as CARD;
use nova_startup::{
    Child, Error, News, Owned, Resources, add_driver, connect_driver, group, identity, watch,
};
use nova_supervision::{
    CLIENT, CONNECT, CONNECTED, Failures, MAX_NAME, PROTOCOL, RENEW, RESOURCES, UNAVAILABLE, rescue,
};
use nova_usb_driver::MANIFEST as USB;

/// Le stesse delle dichiarazioni dei due servizi, `servizio.txt`.
const READER_PAGES: u64 = 8000;
const AUDIO_PAGES: u64 = 600;
pub(crate) const PAGES: u64 = READER_PAGES + AUDIO_PAGES;
/// Nome con cui il lettore riconosce il servizio grafico.
const DISPLAY: &str = "display";
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Un servizio in corso.
struct Running {
    process: Child,
    started: Duration,
}

pub(crate) struct Speech<'a> {
    resources: &'a Resources,
    devices: &'a Child,
    /// Schede audio del computer.
    cards: u8,
    /// Controller USB, a cui si possono collegare cuffie e casse.
    usb: u8,
    reader: Option<Running>,
    audio: Option<Running>,
    failures: Failures,
    is_abandoned: bool,
}

impl<'a> Speech<'a> {
    /// `None` se il supporto non contiene una voce.
    pub(crate) fn new(resources: &'a Resources, devices: &'a Child) -> Result<Option<Self>, Error> {
        if resources.program(rescue::READER).is_err() {
            return Ok(None);
        }
        let mut cards = 0;
        for Owned { device, .. } in resources.devices().iter() {
            cards += u8::from(CARD.suitability(identity(device)?).is_some());
        }
        if cards > 0 {
            add_driver(devices, resources, "driver-audio", &CARD)?;
        }
        Ok(Some(Self {
            resources,
            devices,
            cards,
            usb: 0,
            reader: None,
            audio: None,
            failures: Failures::default(),
            is_abandoned: false,
        }))
    }

    /// Canale verso il lettore per il servizio grafico, che lo chiede quando qualcuno lo accende e dopo ogni
    /// interruzione. `usb` conta i controller USB con un driver.
    pub(crate) fn connect(&mut self, usb: u8) -> Option<Channel> {
        self.usb = usb;
        // Un lettore appena interrotto può non essere ancora stato notato.
        self.turn();
        if self.is_abandoned {
            return None;
        }
        if self.reader.is_none() {
            let launch = Launch {
                pages: READER_PAGES,
                stack_pages: startup::STACK_PAGES,
                arguments: [startup::SERVICE, 0],
                ..Launch::ORDINARY
            };
            self.reader = self.start(rescue::READER, &launch);
        }
        introduce(self.reader.as_ref()?, DISPLAY)
    }

    fn start(&self, name: &'static str, launch: &Launch) -> Option<Running> {
        let start = || {
            let [near, far] = Channel::pair()?;
            let program = self.resources.program(name)?;
            let process = program.start_with(launch, Some(far.0))?;
            Ok::<_, Error>(Running {
                process: Child::adopt(name, process, near, PROTOCOL, CLOSE_TIMEOUT),
                started: nova_rt::now(),
            })
        };
        match start() {
            Ok(running) => Some(running),
            Err(error) => {
                log!("{name} non avviato: {error:?}");
                None
            }
        }
    }

    /// Canale verso il servizio audio per il lettore.
    fn open_audio(&mut self) -> Option<Channel> {
        if self.audio.is_none() {
            let launch = Launch {
                pages: AUDIO_PAGES,
                limits: Limits {
                    priority: Priority::Realtime,
                    ..Limits::NONE
                },
                ..Launch::ORDINARY
            };
            let audio = self.start(rescue::AUDIO, &launch)?;
            if let Err(error) = self.give(&audio) {
                log!("Schede audio non consegnate: {error:?}");
                return None;
            }
            self.audio = Some(audio);
        }
        introduce(self.audio.as_ref()?, rescue::READER)
    }

    /// Consegna le schede già pronte. Le altre il servizio le chiede di nuovo.
    fn give(&self, audio: &Running) -> Result<(), Error> {
        let mut sources = Vec::new();
        for index in 0..self.usb {
            let Some(driver) = self.driver(&USB, index)? else {
                break;
            };
            if watch(&driver, removable::PROTOCOL).is_some() {
                sources.push(driver.0);
            }
        }
        let mut handles = [const { None }; MAX_HANDLES];
        let [first, cards @ ..] = &mut handles;
        *first = Some(group(self.usb, sources)?.0);
        for (index, place) in (0..self.cards).zip(cards) {
            let Some(card) = self.driver(&CARD, index)? else {
                break;
            };
            *place = Some(card.0);
        }
        audio.process.send_all(&mut Message {
            protocol: PROTOCOL,
            kind: RESOURCES,
            data: &[],
            handles,
        })
    }

    fn driver(
        &self,
        driver: &nova_driver_manifest::Manifest<'_>,
        index: u8,
    ) -> Result<Option<Channel>, Error> {
        // Di un driver abbandonato qui si fa a meno: il servizio audio riceve gli altri.
        let ignore = |_: News<'_>| Ok(());
        connect_driver(self.devices, driver, index, Duration::ZERO, ignore)
    }

    /// Questo driver non risponderà più.
    pub(crate) fn forget(&mut self, name: &str) {
        if name == CARD.name {
            self.cards = self.cards.saturating_sub(1);
        }
    }

    /// Risponde al lettore e al servizio audio.
    pub(crate) fn turn(&mut self) {
        if let Some(audio) = self.audio.take() {
            self.audio = match self.serve_audio(&audio) {
                Ok(()) => Some(audio),
                Err(error) => {
                    // Il lettore se ne accorge dal suo canale, e ne chiede un altro.
                    log!("Servizio audio interrotto: {error:?}");
                    None
                }
            };
        }
        if let Some(reader) = self.reader.take() {
            match self.serve_reader(&reader) {
                Ok(()) => self.reader = Some(reader),
                Err(error) => {
                    log!("Voce interrotta: {error:?}");
                    let active = nova_rt::now().saturating_sub(reader.started);
                    // Il servizio grafico attende già prima di riprovare.
                    self.is_abandoned = self.failures.record(active).is_none();
                }
            }
        }
    }

    fn serve_audio(&self, audio: &Running) -> Result<(), Error> {
        while let Some(received) = audio.process.news(&mut [])? {
            if received.kind == RENEW {
                self.give(audio)?;
            }
        }
        Ok(())
    }

    fn serve_reader(&mut self, reader: &Running) -> Result<(), Error> {
        let mut name = [0; MAX_NAME];
        while let Some(received) = reader.process.news(&mut name)? {
            if received.kind != CONNECT {
                continue;
            }
            let is_audio = name[..received.length] == *rescue::AUDIO.as_bytes();
            let audio = is_audio.then(|| self.open_audio()).flatten();
            match audio {
                Some(audio) => reader.process.send(CONNECTED, &[], Some(audio.0))?,
                None => reader.process.send(UNAVAILABLE, &[], None)?,
            }
        }
        Ok(())
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let running = self.reader.iter().chain(&self.audio);
        running.flat_map(|running| running.process.handles())
    }
}

/// Collega un client, con il suo nome, a un servizio.
fn introduce(service: &Running, name: &str) -> Option<Channel> {
    let [near, far] = Channel::pair().ok()?;
    let sent = service
        .process
        .send(CLIENT, name.as_bytes(), Some(far.0))
        .ok();
    sent.map(|()| near)
}
