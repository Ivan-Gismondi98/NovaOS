//! Gestore dei dispositivi e suoi driver.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_disk_driver::MANIFEST as DISK;
use nova_driver_manifest::{Identity, Manifest, removable};
use nova_ethernet_driver::MANIFEST as NETWORK;
use nova_gpu_manager::{Driver, GpuManager, Support};
use nova_input_client::Input;
use nova_input_driver::MANIFEST as INPUT;
use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, Event, Handle, Message};
use nova_sata_driver::MANIFEST as SATA;
use nova_screen_driver::MANIFEST as SCREEN;
use nova_service_declaration::Device as Kind;
use nova_sound::removable as removable_sound;
use nova_sound_driver::MANIFEST as AUDIO;
use nova_startup::{
    Child, MAX_NEWS, News, Owned, Resources, connect_all, connect_driver, identity, read_news,
    take_disks,
};

use nova_supervision::{GROUP, PROTOCOL as SUPERVISION};
use nova_usb_driver::MANIFEST as USB;

use crate::Problem;

/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso agli altri driver. Il servizio che li aspetta può riprovare.
const SERVICE_TIMEOUT: Duration = Duration::from_secs(2);

/// Tempo concesso a un driver già pronto per rispondere.
const ANSWER_TIMEOUT: Option<Duration> = Some(Duration::from_secs(1));

/// Driver degli schermi, dal preferito alla riserva.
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

/// Driver di tastiere, mouse e schermi tattili, con il loro programma.
const INPUTS: [(&Manifest<'static>, &str); 2] = [(&INPUT, "driver-input"), (&USB, "driver-usb")];

/// È pronto il driver di un dispositivo collegato a computer acceso.
pub(crate) struct Added {
    pub(crate) driver: String,
    /// Falso se il driver era già pronto, e si è poi interrotto.
    pub(crate) is_new: bool,
}

pub(crate) struct Devices {
    pub(crate) manager: Child,
    /// Ci sono una scheda di rete e una scheda audio con un driver.
    has_network: bool,
    has_audio: bool,
    /// Se ne possono collegare altri a computer acceso.
    can_grow: bool,
    /// Dischi presenti all'avvio, tra cui quello del sistema.
    disks: u8,
    /// Controller SATA presenti all'avvio, ciascuno con un numero qualsiasi di dischi.
    disk_controllers: u8,
    has_controllers: bool,
    /// Tutti i dispositivi, con il driver che li usa.
    pub(crate) report: Vec<nova_diagnostics::Device>,
    /// Dispositivi di ogni driver di [`INPUTS`], tranne quelli il cui driver è stato abbandonato.
    inputs: [Cell<u8>; INPUTS.len()],
    cards: RefCell<GpuManager<{ SCREENS.len() }>>,
    /// Driver già consegnati al gestore.
    known: Vec<&'static str>,
    /// Avvisi non ancora restituiti da [`Self::check`].
    added: RefCell<Vec<Added>>,
    /// Dischi collegati a computer acceso, non ancora restituiti da [`Self::take_new_disks`].
    new_disks: RefCell<Vec<Channel>>,
    has_removed: Cell<bool>,
}

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        let mut devices = Self {
            manager: nova_startup::start_devices(resources)?,
            can_grow: resources.news().is_some(),
            disks: 0,
            disk_controllers: 0,
            has_controllers: false,
            report: Vec::new(),
            has_network: false,
            has_audio: false,
            inputs: Default::default(),
            cards: RefCell::new(GpuManager::new(SCREENS)),
            known: Vec::new(),
            added: RefCell::default(),
            new_disks: RefCell::default(),
            has_removed: Cell::new(false),
        };
        for Owned { device, is_late } in resources.devices().iter() {
            devices.register(identity(device)?, *is_late);
        }
        // I volumi del sistema cercano i dischi: il loro driver serve sempre.
        devices.add_driver(resources, "driver-disco", &DISK)?;
        devices.add_drivers(resources)?;
        Ok(devices)
    }

    /// Conta un dispositivo tra quelli del tipo che i driver sanno usare.
    fn register(&mut self, identity: Identity, is_late: bool) {
        let drivers = [DISK, SATA, NETWORK, AUDIO, INPUT, USB, SCREEN, BOOT_SCREEN];
        let driver = drivers
            .iter()
            .find(|driver| driver.suitability(identity).is_some());
        self.report.push(nova_diagnostics::Device {
            vendor: identity.vendor,
            model: identity.device,
            class: [identity.class, identity.subclass],
            driver: driver.map(|driver| driver.name),
        });
        let has_controller = SATA.suitability(identity).is_some();
        self.has_controllers |= has_controller;
        // Il sistema non può essere su un disco collegato dopo: chi lo cerca non deve nemmeno attenderlo.
        self.disks += u8::from(!is_late && DISK.suitability(identity).is_some());
        self.disk_controllers += u8::from(!is_late && has_controller);
        self.has_network |= NETWORK.suitability(identity).is_some();
        self.has_audio |= AUDIO.suitability(identity).is_some();
        for ((driver, _), count) in INPUTS.iter().zip(&self.inputs) {
            if driver.suitability(identity).is_some() {
                count.update(|count| count.saturating_add(1));
            }
        }
        if nova_gpu_manager::is_card(identity) {
            let support = self.cards.borrow_mut().add(identity);
            log!(
                "Scheda grafica {:04x}:{:04x}: {}",
                identity.vendor,
                identity.device,
                match support {
                    Some(Support::Native) => "driver proprio",
                    Some(Support::Firmware) => "schermo del firmware",
                    None => "non utilizzabile",
                }
            );
        }
    }

    /// Consegna al gestore i driver che servono ai dispositivi presenti, se non li ha già.
    fn add_drivers(&mut self, resources: &Resources) -> Result<(), Problem> {
        let mut needed: Vec<(&'static str, &Manifest<'static>)> = Vec::new();
        if self.has_controllers {
            needed.push(("driver-sata", &SATA));
        }
        if self.has_network {
            needed.push(("driver-rete", &NETWORK));
        }
        if self.has_audio {
            needed.push(("driver-audio", &AUDIO));
        }
        for ((driver, program), count) in INPUTS.iter().zip(&self.inputs) {
            if count.get() > 0 {
                needed.push((program, driver));
            }
        }
        for driver in self.cards.borrow().needed() {
            needed.push((driver.program, driver.manifest));
        }
        for (program, manifest) in needed {
            if !self.known.contains(&manifest.name) {
                self.add_driver(resources, program, manifest)?;
            }
        }
        Ok(())
    }

    /// Accoglie i dispositivi collegati a computer acceso.
    pub(crate) fn receive(&mut self, resources: &Resources) -> Result<(), Problem> {
        while resources.receive_device() {
            let devices = resources.devices();
            let Some(owned) = devices.last() else {
                break;
            };
            // Può essere già stato tolto.
            let Ok(identity) = identity(&owned.device) else {
                continue;
            };
            log!(
                "Dispositivo collegato: {:04x}:{:04x}",
                identity.vendor,
                identity.device
            );
            self.register(identity, owned.is_late);
            // Prima il dispositivo: il driver parte appena c'è.
            nova_startup::give(&self.manager, owned)?;
            self.add_drivers(resources)?;
        }
        Ok(())
    }

    fn add_driver(
        &mut self,
        resources: &Resources,
        program: &'static str,
        manifest: &Manifest<'static>,
    ) -> Result<(), Problem> {
        nova_startup::add_driver(&self.manager, resources, program, manifest)?;
        self.known.push(manifest.name);
        Ok(())
    }

    /// Attende che i dischi siano pronti e restituisce un canale verso ognuno.
    pub(crate) fn connect_disks(&self) -> Result<Vec<Channel>, Problem> {
        connect_all(&self.manager, &DISK, self.disks, DISK_TIMEOUT, |news| {
            self.note(news)
        })
    }

    /// Dischi arrivati a computer acceso dall'ultima chiamata. Non si usano mai come disco del sistema.
    pub(crate) fn take_new_disks(&self) -> Vec<Channel> {
        self.new_disks.take()
    }

    pub(crate) fn has_new_disks(&self) -> bool {
        !self.new_disks.borrow().is_empty()
    }

    /// Come [`Self::connect_disks`], per i dischi collegati a un controller che ne può avere più di uno.
    pub(crate) fn connect_controllers(&self) -> Result<Vec<Channel>, Problem> {
        let count = self.disk_controllers;
        let drivers = connect_all(&self.manager, &SATA, count, DISK_TIMEOUT, |news| {
            self.note(news)
        })?;
        Ok(take_disks(&drivers))
    }

    /// Vero se c'è un dispositivo di questo tipo che il sistema sa usare.
    pub(crate) fn has(&self, kind: Kind) -> bool {
        match kind {
            // Una scheda si può collegare in seguito.
            Kind::Network => self.has_network || self.can_grow,
            // Una scheda, o cuffie e casse USB, si possono collegare in seguito.
            Kind::Audio => self.has_audio || self.usb_controllers() > 0 || self.can_grow,
            // Se ne può collegare uno in seguito, e ciò che si vede sullo schermo serve comunque.
            Kind::Input => true,
            Kind::Screen => self.cards.borrow().current().is_some(),
            // Non sono driver: li consegna `Base`.
            Kind::Versions | Kind::Clock => false,
        }
    }

    /// Canali verso i driver dei dispositivi di questo tipo. Il primo si attende, se `can_wait`; degli
    /// altri contano solo quelli già pronti.
    pub(crate) fn connect_service(
        &self,
        kind: Kind,
        can_wait: bool,
    ) -> Result<Vec<Channel>, Problem> {
        let mut channels = Vec::new();
        let (driver, count) = match kind {
            Kind::Network => return Ok([self.network(can_wait)?].into()),
            // Il primo posto è dei driver USB.
            Kind::Audio => {
                channels.push(self.sound_sources()?);
                (&AUDIO, MAX_HANDLES as u8 - 1)
            }
            Kind::Input => return Ok([self.inputs()?].into()),
            // Una scheda può avere più schermi.
            Kind::Screen => match self.screen_driver() {
                Some(driver) => (driver, 1),
                None => return Ok(Vec::new()),
            },
            Kind::Versions | Kind::Clock => return Ok(Vec::new()),
        };
        for skipped in 0..count {
            let timeout = if can_wait && skipped == 0 {
                SERVICE_TIMEOUT
            } else {
                Duration::ZERO
            };
            match self.connect(driver, skipped, timeout)? {
                Some(channel) => channels.push(channel),
                None => break,
            }
        }
        Ok(channels)
    }

    /// Tipo di dispositivo che un driver serve, se un servizio li riceve.
    pub(crate) fn kinds(name: &str) -> &'static [Kind] {
        match name {
            name if name == NETWORK.name => &[Kind::Network],
            name if name == AUDIO.name => &[Kind::Audio],
            name if name == INPUT.name => &[Kind::Input],
            // Consegna anche le schede audio. I dischi li cerca il loro gestore.
            name if name == USB.name => &[Kind::Input, Kind::Audio],
            _ => &[],
        }
    }

    /// Controller USB con un driver, che può non essere ancora pronto.
    pub(crate) fn usb_controllers(&self) -> u8 {
        let mut inputs = INPUTS.iter().zip(&self.inputs);
        let usb = inputs.find(|((driver, _), _)| driver.name == USB.name);
        usb.map_or(0, |(_, count)| count.get())
    }

    /// Canale verso uno dei driver USB già pronti.
    pub(crate) fn connect_usb(&self, index: u8) -> Result<Option<Channel>, Problem> {
        self.connect(&USB, index, Duration::ZERO)
    }

    /// Dischi dei driver USB già pronti, tranne quelli già consegnati.
    pub(crate) fn take_usb_disks(&self) -> Result<Vec<Channel>, Problem> {
        let mut drivers = Vec::new();
        for index in 0..self.usb_controllers() {
            drivers.extend(self.connect_usb(index)?);
        }
        Ok(take_disks(&drivers))
    }

    fn screen_driver(&self) -> Option<&'static Manifest<'static>> {
        let cards = self.cards.borrow();
        cards.current().map(|driver| driver.manifest)
    }

    fn connect(
        &self,
        driver: &Manifest<'_>,
        skipped: u8,
        timeout: Duration,
    ) -> Result<Option<Channel>, Problem> {
        connect_driver(&self.manager, driver, skipped, timeout, |news| {
            self.note(news)
        })
    }

    /// Legge gli avvisi del gestore. Restituisce i driver pronti per dispositivi collegati a computer acceso, e vero se
    /// un dispositivo è stato tolto.
    pub(crate) fn check(&self) -> Result<(Vec<Added>, bool), Problem> {
        let mut data = [0; MAX_NEWS];
        while let Some(mut received) = self.manager.news(&mut data)? {
            let news = read_news(&mut received, &data)?.ok_or(Problem::Reply)?;
            self.note(news)?;
        }
        Ok((self.added.take(), self.has_removed.take()))
    }

    fn note(&self, news: News<'_>) -> Result<(), Problem> {
        match news {
            News::Abandoned(name) => {
                self.abandoned(name);
                Ok(())
            }
            News::Added {
                name,
                is_new,
                driver: channel,
            } => {
                let driver = String::from_utf8_lossy(name).into_owned();
                let mut disks = self.new_disks.borrow_mut();
                if driver == DISK.name {
                    disks.extend(channel);
                } else if driver == SATA.name {
                    disks.extend(take_disks(channel.as_slice()));
                }
                self.added.borrow_mut().push(Added { driver, is_new });
                Ok(())
            }
            // Se era un disco del sistema se ne accorge chi lo usa.
            News::Removed(name) => {
                log!(
                    "Dispositivo tolto, driver: {}",
                    str::from_utf8(name).unwrap_or_default()
                );
                self.forget(name);
                self.has_removed.set(true);
                Ok(())
            }
        }
    }

    /// Un dispositivo di input non risponderà più: chi li usa non deve attenderlo.
    fn forget(&self, name: &[u8]) {
        for ((driver, _), count) in INPUTS.iter().zip(&self.inputs) {
            if driver.name.as_bytes() == name {
                count.update(|count| count.saturating_sub(1));
            }
        }
    }

    /// Canale con i driver di input già pronti.
    fn inputs(&self) -> Result<Channel, Problem> {
        let mut channels = Vec::new();
        for ((driver, _), count) in INPUTS.iter().zip(&self.inputs) {
            for index in 0..count.get() {
                match self.connect(driver, index, Duration::ZERO)? {
                    Some(channel) => channels.extend(restrict(channel).map(|channel| channel.0)),
                    None => break,
                }
            }
        }
        // Un collegamento può scoprire che un driver è stato abbandonato.
        let count = self
            .inputs
            .iter()
            .map(Cell::get)
            .fold(0, u8::saturating_add);
        group(count, channels)
    }

    /// Canale con il driver della scheda di rete, se è pronto. Il servizio di rete ne usa una sola.
    fn network(&self, can_wait: bool) -> Result<Channel, Problem> {
        let timeout = if can_wait && self.has_network {
            SERVICE_TIMEOUT
        } else {
            Duration::ZERO
        };
        let driver = self.connect(&NETWORK, 0, timeout)?;
        let channels = driver.map(|driver| driver.0).into_iter().collect();
        group(self.has_network.into(), channels)
    }

    /// Canale con i driver USB pronti che possono consegnare schede audio, tranne quelli che il servizio audio ha già.
    fn sound_sources(&self) -> Result<Channel, Problem> {
        let mut channels = Vec::new();
        for index in 0..self.usb_controllers() {
            let Some(driver) = self.connect_usb(index)? else {
                break;
            };
            // Chi riceve il canale chiede di nuovo gli avvisi: la richiesta fatta qui serve a limitarlo.
            if watch(&driver, removable_sound::PROTOCOL).is_some() {
                channels.push(driver.0);
            }
        }
        group(self.usb_controllers(), channels)
    }

    /// Il gestore ha rinunciato a un driver. Se era del disco del sistema se ne accorge chi lo usa.
    fn abandoned(&self, name: &[u8]) {
        let name = str::from_utf8(name).unwrap_or_default();
        self.forget(name.as_bytes());
        log!("Driver abbandonato: {name}");
        if self.cards.borrow_mut().abandon(name) {
            // Il servizio grafico chiede di nuovo un driver finché non lo ottiene.
            let next = self.screen_driver().map_or("nessuno", |driver| driver.name);
            log!("Driver dello schermo: {next}");
        }
    }
}

/// Riunisce più canali in una sola risorsa, vedere [`GROUP`].
fn group(count: u8, channels: Vec<Handle>) -> Result<Channel, Problem> {
    let [near, far] = Channel::pair()?;
    let mut channels = channels.into_iter().peekable();
    loop {
        let mut message = Message {
            protocol: SUPERVISION,
            kind: GROUP,
            data: &[count],
            handles: core::array::from_fn(|_| channels.next()),
        };
        near.send(&mut message, Some(Duration::ZERO))?;
        if channels.peek().is_none() {
            return Ok(far);
        }
    }
}

/// Chiede a un driver USB di essere avvisati delle unità di un tipo, dischi o schede audio. Limita anche il canale: chi
/// lo riceve non raggiunge i tasti né le unità di altri tipi, che hanno lo stesso driver. `None` se il driver avvisa già
/// un altro programma, o se non risponde.
pub(crate) fn watch(driver: &Channel, protocol: u32) -> Option<Event> {
    let mut message = Message {
        protocol,
        kind: removable::WATCH,
        ..Message::default()
    };
    driver.send(&mut message, ANSWER_TIMEOUT).ok()?;
    let received = driver.receive(&mut [], ANSWER_TIMEOUT).ok()?;
    let [event, ..] = received.handles;
    let event = event.filter(|_| received.kind == removable::WATCHING)?;
    Some(Event(event))
}

/// Limita all'input un canale nuovo. Chi riceve i tasti non deve raggiungere i dischi USB, che hanno lo stesso
/// driver: la prima richiesta decide a che cosa serve il canale. `None` se il driver non c'è più.
fn restrict(channel: Channel) -> Option<Channel> {
    let input = Input::new(channel);
    input.describe().ok()?;
    Some(input.into_channel())
}
