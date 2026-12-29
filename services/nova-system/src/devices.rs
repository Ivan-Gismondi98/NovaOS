//! Gestore dei dispositivi e suoi driver.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_device_access_client::{Failure, State};
use nova_disk_driver::MANIFEST as DISK;
use nova_driver_manifest::{Identity, Manifest};
use nova_ethernet_driver::MANIFEST as NETWORK;
use nova_gpu_manager::{Driver, GpuManager, Support};
use nova_host_text_driver::MANIFEST as HOST_TEXT;
use nova_input_driver::MANIFEST as INPUT;
use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, wait};
use nova_sata_driver::MANIFEST as SATA;
use nova_screen_driver::MANIFEST as SCREEN;
use nova_service_declaration::Device as Kind;
use nova_simulated_radio::MANIFEST as SIMULATED_RADIO;
use nova_sound::removable as removable_sound;
use nova_sound_driver::MANIFEST as AUDIO;
use nova_startup::{
    Child, MAX_NEWS, News, Owned, Resources, connect_all, connect_driver, connect_ready, group,
    identity, read_news, restrict_to_input, take_disks, watch,
};
use nova_usb_driver::MANIFEST as USB;
use nova_wireless_driver::MANIFEST as WIRELESS;

use crate::Problem;
use crate::cards::Cards;

/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso agli altri driver. Il servizio che li aspetta può riprovare.
const SERVICE_TIMEOUT: Duration = Duration::from_secs(2);

/// Tempo concesso al gestore per restituire un dispositivo: il driver può non rispondere.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Driver delle schede Wi-Fi, con il loro programma. Un'immagine ne contiene uno solo: quello della radio simulata, che
/// userebbe una scheda con il cavo, è nelle sole prove.
const WIFIS: [(&Manifest<'static>, &str); 2] = [
    (&WIRELESS, "driver-wifi"),
    (&SIMULATED_RADIO, "driver-radio-simulata"),
];
/// Presente solo dove il computer che ospita la macchina condivide gli appunti.
const HOST_TEXT_PROGRAM: &str = "driver-appunti";

/// Un disco, con la scheda che lo contiene: zero se non si può togliere.
pub(crate) struct CardDisk {
    pub(crate) card: u32,
    pub(crate) channel: Channel,
}

pub(crate) struct Devices {
    pub(crate) manager: Child,
    /// Ci sono una scheda di rete e una scheda audio con un driver.
    has_network: bool,
    has_audio: bool,
    has_wifi: bool,
    /// Quale di [`WIFIS`] è in questa immagine.
    wifi: Option<(&'static Manifest<'static>, &'static str)>,
    has_host_text: Cell<bool>,
    /// C'è il driver degli appunti in comune con un altro computer.
    knows_host_text: bool,
    /// Se ne possono collegare altri a computer acceso.
    can_grow: bool,
    /// Dischi presenti all'avvio, tra cui quello del sistema.
    disks: u8,
    /// Controller SATA presenti all'avvio, ciascuno con un numero qualsiasi di dischi.
    disk_controllers: u8,
    has_controllers: bool,
    /// Dispositivi consegnati al gestore, con il driver che li usa.
    report: Vec<nova_diagnostics::Device>,
    /// Schede che si possono togliere a computer acceso.
    pub(crate) cards: Cards,
    /// Scheda in cui si sta cercando il disco del sistema.
    searched: Option<u32>,
    /// Dispositivi di ogni driver di [`INPUTS`], tranne quelli il cui driver è stato abbandonato.
    inputs: [Cell<u8>; INPUTS.len()],
    screens: RefCell<GpuManager<{ SCREENS.len() }>>,
    /// Driver già consegnati al gestore.
    known: Vec<&'static str>,
    /// Avvisi non ancora restituiti da [`Self::check`].
    added: RefCell<Vec<Added>>,
    /// Dischi collegati a computer acceso, non ancora restituiti da [`Self::take_new_disks`].
    new_disks: RefCell<Vec<CardDisk>>,
    /// Dispositivi che il gestore sta restituendo senza che nessuno li abbia tolti dal computer.
    returning: RefCell<Vec<u32>>,
    has_removed: Cell<bool>,
}

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        resources.forget_removed();
        // Senza la scheda grafica con cui il computer è partito nessuno vedrebbe che cosa autorizzare.
        let mut screens = Vec::new();
        for owned in resources.devices().iter().filter(|owned| !owned.is_late) {
            if nova_gpu_manager::is_card(identity(&owned.device)?) {
                screens.push(owned.bay);
            }
        }
        let is_free =
            |owned: &Owned| owned.bay == 0 || !owned.is_late && screens.contains(&owned.bay);
        let mut devices = Self {
            manager: nova_startup::start_some_devices(resources, is_free)?,
            can_grow: resources.news().is_some(),
            disks: 0,
            disk_controllers: 0,
            has_controllers: false,
            report: Vec::new(),
            cards: Cards::default(),
            searched: None,
            has_network: false,
            has_audio: false,
            has_wifi: false,
            wifi: WIFIS
                .into_iter()
                .find(|(_, program)| resources.program(program).is_ok()),
            has_host_text: Cell::new(false),
            knows_host_text: resources.program(HOST_TEXT_PROGRAM).is_ok(),
            inputs: Default::default(),
            screens: RefCell::new(GpuManager::new(SCREENS)),
            known: Vec::new(),
            added: RefCell::default(),
            new_disks: RefCell::default(),
            returning: RefCell::default(),
            has_removed: Cell::new(false),
        };
        for owned in resources.devices().iter() {
            let identity = identity(&owned.device)?;
            if is_free(owned) {
                devices.register(identity, owned.is_late);
            } else {
                devices.hold(owned, identity);
            }
        }
        // Una scheda in attesa potrà avere un driver, anche se il computer non sa accoglierne altre.
        devices.can_grow |= !devices.cards.is_empty();
        // I volumi del sistema cercano i dischi: il loro driver serve sempre.
        devices.add_driver(resources, "driver-disco", &DISK)?;
        devices.add_drivers(resources)?;
        Ok(devices)
    }

    /// Lascia fermo un dispositivo, che non ha ancora un'autorizzazione.
    fn hold(&mut self, owned: &Owned, identity: Identity) {
        log!(
            "Scheda ferma: {:04x}:{:04x}{}",
            identity.vendor,
            identity.device,
            if owned.is_isolated {
                ", in attesa di autorizzazione"
            } else {
                ", il computer non può limitarne la memoria"
            }
        );
        self.cards.add(owned, identity);
    }

    /// Consegna al gestore una scheda. Falso se non c'è più.
    fn give(&mut self, resources: &Resources, card: u32, is_late: bool) -> Result<bool, Problem> {
        let Some(card) = self.cards.find(card) else {
            return Ok(false);
        };
        let functions = card.functions.clone();
        let mut functions = functions.iter();
        if !functions
            .clone()
            .all(|(number, _)| resources.is_present(*number))
        {
            return Ok(false);
        }
        functions.try_for_each(|(number, identity)| {
            self.register(*identity, is_late);
            let devices = resources.devices();
            let owned = devices.iter().find(|owned| owned.number == *number);
            owned.map_or(Ok(()), |owned| {
                nova_startup::give(&self.manager, owned, is_late)
            })
        })?;
        self.add_drivers(resources)?;
        Ok(true)
    }

    /// Autorizza una scheda finché viene tolta o il computer si spegne.
    pub(crate) fn allow(
        &mut self,
        resources: &Resources,
        id: u32,
    ) -> Result<Result<(), Failure>, Problem> {
        match self.cards.find(id).map(|card| card.state) {
            None => return Ok(Err(Failure::NotFound)),
            Some(State::NotIsolated) => return Ok(Err(Failure::NotIsolated)),
            Some(State::Allowed) => return Ok(Ok(())),
            Some(State::Closing | State::Stuck) => return Ok(Err(Failure::State)),
            Some(State::Waiting | State::Refused) => {}
        }
        if !self.give(resources, id, true)? {
            return Ok(Err(Failure::NotFound));
        }
        if let Some(card) = self.cards.find(id) {
            card.state = State::Allowed;
        }
        Ok(Ok(()))
    }

    /// Lascia ferma una scheda, anche se nessuno aveva ancora deciso.
    pub(crate) fn refuse(&mut self, id: u32) -> Result<(), Failure> {
        let card = self.cards.find(id).ok_or(Failure::NotFound)?;
        match card.state {
            State::Waiting | State::Refused => {
                card.state = State::Refused;
                Ok(())
            }
            State::NotIsolated => Ok(()),
            State::Allowed | State::Closing | State::Stuck => Err(Failure::State),
        }
    }

    /// Consegna al gestore la prossima scheda presente all'avvio che può contenere il disco del sistema, dopo essersi
    /// ripreso la precedente. Falso se non ce ne sono altre.
    pub(crate) fn search_next(
        &mut self,
        resources: &Resources,
        is_usb: bool,
    ) -> Result<bool, Problem> {
        if let Some(card) = self.searched.take() {
            self.take_back(card)?;
        }
        let drivers: &[&Manifest<'_>] = if is_usb { &[&USB] } else { &[&DISK, &SATA] };
        while let Some(card) = self.cards.next_searched(drivers) {
            if self.give(resources, card, false)? {
                log!("Il disco del sistema si cerca su una scheda che si può togliere");
                self.searched = Some(card);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Il disco del sistema è stato trovato: se è sulla scheda appena consegnata, quella resta attiva.
    pub(crate) fn end_search(&mut self) {
        let card = self.searched.take();
        if let Some(card) = card.and_then(|card| self.cards.find(card)) {
            card.state = State::Allowed;
            card.is_system = true;
        }
    }

    /// Chiede al gestore di fermare i driver di una scheda e di restituirla. Finisce con [`Self::end_releases`].
    pub(crate) fn release(&mut self, card: u32) -> Result<(), Problem> {
        let Some(card) = self.cards.find(card).filter(|card| !card.is_released) else {
            return Ok(());
        };
        card.is_released = true;
        for (number, _) in &card.functions {
            self.returning.borrow_mut().push(*number);
            nova_startup::release(&self.manager, *number)?;
        }
        Ok(())
    }

    /// Le schede restituite dal gestore restano ferme. Falso se non ce ne sono.
    pub(crate) fn end_releases(&mut self) -> bool {
        let returning = self.returning.get_mut();
        let mut has_ended = false;
        for card in self.cards.iter_mut().filter(|card| card.is_released) {
            let mut functions = card.functions.iter();
            if !functions.any(|(number, _)| returning.contains(number)) {
                card.is_released = false;
                card.state = State::Refused;
                has_ended = true;
            }
        }
        has_ended
    }

    /// Dimentica le schede che non sono più nel computer, e dice se ce n'erano.
    pub(crate) fn forget_removed(&mut self, resources: &Resources) -> bool {
        let has_lost = self.cards.forget_removed(resources);
        let returning = self.returning.get_mut();
        returning.retain(|number| self.cards.of(*number) != 0);
        has_lost
    }

    /// Ferma i driver di una scheda e attende che il gestore la restituisca.
    fn take_back(&mut self, card: u32) -> Result<(), Problem> {
        let Some(card) = self.cards.find(card) else {
            return Ok(());
        };
        let functions = card.functions.clone();
        for (number, identity) in &functions {
            self.returning.borrow_mut().push(*number);
            nova_startup::release(&self.manager, *number)?;
            let is_disk = |driver: &Manifest<'_>| driver.suitability(*identity).is_some();
            self.disks -= u8::from(is_disk(&DISK));
            self.disk_controllers -= u8::from(is_disk(&SATA));
        }
        let end = nova_rt::now() + RELEASE_TIMEOUT;
        while !self.returning.borrow().is_empty() {
            let mut data = [0; MAX_NEWS];
            if let Some(mut received) = self.manager.news(&mut data)? {
                let news = read_news(&mut received, &data)?.ok_or(Problem::Reply)?;
                self.note(news)?;
            } else {
                let time = end.saturating_sub(nova_rt::now());
                wait(&self.manager.handles(), Some(time))?;
            }
        }
        Ok(())
    }

    /// Tutti i dispositivi del computer, con il driver che li usa.
    pub(crate) fn report(&self) -> Vec<nova_diagnostics::Device> {
        let mut report = self.report.clone();
        report.extend(
            self.cards
                .idle()
                .map(|(_, identity)| nova_diagnostics::Device {
                    vendor: identity.vendor,
                    model: identity.device,
                    class: [identity.class, identity.subclass],
                    driver: None,
                }),
        );
        report
    }

    /// Vero se possono arrivare altri dispositivi, o se qualcuno di quelli presenti è fermo.
    pub(crate) fn can_grow(&self) -> bool {
        self.can_grow
    }

    /// Conta un dispositivo tra quelli del tipo che i driver sanno usare.
    fn register(&mut self, identity: Identity, is_late: bool) {
        let wifi = self.wifi.map(|(driver, _)| driver);
        let wifi = wifi.filter(|driver| driver.suitability(identity).is_some());
        let is_wifi = wifi.is_some();
        let drivers = [DISK, SATA, NETWORK, AUDIO, INPUT, USB, SCREEN, BOOT_SCREEN];
        let is_host_text = self.knows_host_text && HOST_TEXT.suitability(identity).is_some();
        let driver = wifi
            .into_iter()
            .chain(is_host_text.then_some(&HOST_TEXT))
            .chain(&drivers)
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
        self.has_wifi |= is_wifi;
        self.has_network |= !is_wifi && NETWORK.suitability(identity).is_some();
        self.has_audio |= AUDIO.suitability(identity).is_some();
        if is_host_text {
            self.has_host_text.set(true);
        }
        for ((driver, _), count) in INPUTS.iter().zip(&self.inputs) {
            if driver.suitability(identity).is_some() {
                count.update(|count| count.saturating_add(1));
            }
        }
        if nova_gpu_manager::is_card(identity) {
            let support = self.screens.borrow_mut().add(identity);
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
        // A parità di dispositivo vale il primo driver aggiunto.
        if let Some((driver, program)) = self.wifi.filter(|_| self.has_wifi) {
            needed.push((program, driver));
        }
        if self.has_network {
            needed.push(("driver-rete", &NETWORK));
        }
        if self.has_audio {
            needed.push(("driver-audio", &AUDIO));
        }
        if self.has_host_text.get() {
            needed.push((HOST_TEXT_PROGRAM, &HOST_TEXT));
        }
        for ((driver, program), count) in INPUTS.iter().zip(&self.inputs) {
            if count.get() > 0 {
                needed.push((program, driver));
            }
        }
        for driver in self.screens.borrow().needed() {
            needed.push((driver.program, driver.manifest));
        }
        for (program, manifest) in needed {
            if !self.known.contains(&manifest.name) {
                self.add_driver(resources, program, manifest)?;
            }
        }
        Ok(())
    }

    /// Accoglie i dispositivi collegati a computer acceso, che restano fermi. Falso se non ce ne sono.
    pub(crate) fn receive(&mut self, resources: &Resources) -> bool {
        let mut has_new = false;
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
            self.hold(owned, identity);
            has_new = true;
        }
        has_new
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
    pub(crate) fn take_new_disks(&self) -> Vec<CardDisk> {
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
            Kind::Network => self.has_network || self.has_wifi || self.can_grow,
            Kind::Wifi => self.has_wifi,
            // Una scheda, o cuffie e casse USB, si possono collegare in seguito.
            Kind::Audio => self.has_audio || self.usb_controllers() > 0 || self.can_grow,
            // Se ne può collegare uno in seguito, e ciò che si vede sullo schermo serve comunque.
            Kind::Input | Kind::HostText => true,
            Kind::Screen => self.screens.borrow().current().is_some(),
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
            Kind::Network => {
                return Ok([self.card(&NETWORK, self.has_network, can_wait)?].into());
            }
            Kind::Wifi => {
                let driver = self.wifi.map_or(&WIRELESS, |(driver, _)| driver);
                return Ok([self.card(driver, self.has_wifi, can_wait)?].into());
            }
            // Senza, lo schermo deve comparire subito lo stesso.
            Kind::HostText => {
                return Ok([self.card(&HOST_TEXT, self.has_host_text.get(), false)?].into());
            }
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
            name if WIFIS.iter().any(|(driver, _)| driver.name == name) => &[Kind::Wifi],
            name if name == AUDIO.name => &[Kind::Audio],
            name if name == HOST_TEXT.name => &[Kind::HostText],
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
    fn connect_usb(&self, index: u8) -> Result<Option<Channel>, Problem> {
        Ok(self.connect_usb_card(index)?.map(|disk| disk.channel))
    }

    /// Come [`Self::connect_usb`], con la scheda che contiene il controller.
    pub(crate) fn connect_usb_card(&self, index: u8) -> Result<Option<CardDisk>, Problem> {
        let found = connect_ready(&self.manager, &USB, index, |news| self.note(news))?;
        Ok(found.map(|(number, channel)| CardDisk {
            card: self.cards.of(number),
            channel,
        }))
    }

    /// Dischi dei driver USB già pronti, tranne quelli già consegnati.
    pub(crate) fn take_usb_disks(&self) -> Result<Vec<Channel>, Problem> {
        let mut drivers = Vec::new();
        for index in 0..self.usb_controllers() {
            drivers.extend(self.connect_usb(index)?);
        }
        Ok(take_disks(&drivers))
    }

    /// Vero se dopo una sospensione gli schermi tornano utilizzabili: quello preparato dal firmware non lo sarebbe.
    pub(crate) fn can_suspend(&self) -> bool {
        let screens = self.screens.borrow();
        let driver = screens.current();
        driver.is_none_or(|driver| driver.support == Support::Native)
    }

    /// Ferma tutti i driver, perché il computer sta per sospendersi.
    pub(crate) fn suspend(&self) -> Result<(), Problem> {
        nova_startup::suspend(&self.manager, |news| self.note(news))
    }

    /// Fa ripartire i driver dopo [`Self::suspend`].
    pub(crate) fn resume(&self) -> Result<(), Problem> {
        Ok(nova_startup::resume(&self.manager)?)
    }

    fn screen_driver(&self) -> Option<&'static Manifest<'static>> {
        let cards = self.screens.borrow();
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
                number,
                is_new,
                driver: channel,
            } => {
                let card = self.cards.of(number);
                let with_card = |channel| CardDisk { card, channel };
                let driver = String::from_utf8_lossy(name).into_owned();
                let mut disks = self.new_disks.borrow_mut();
                if driver == DISK.name {
                    disks.extend(channel.map(with_card));
                } else if driver == SATA.name {
                    disks.extend(take_disks(channel.as_slice()).into_iter().map(with_card));
                }
                self.added.borrow_mut().push(Added { driver, is_new });
                Ok(())
            }
            // Se era un disco del sistema se ne accorge chi lo usa.
            News::Removed { name, number } => {
                self.forget(name);
                let name = str::from_utf8(name).unwrap_or_default();
                let mut returning = self.returning.borrow_mut();
                if let Some(index) = returning.iter().position(|other| *other == number) {
                    returning.remove(index);
                    log!("Dispositivo restituito, driver: {name}");
                } else {
                    log!("Dispositivo tolto, driver: {name}");
                    self.has_removed.set(true);
                }
                Ok(())
            }
        }
    }

    /// Un dispositivo di input non risponderà più: chi li usa non deve attenderlo.
    fn forget(&self, name: &[u8]) {
        if HOST_TEXT.name.as_bytes() == name {
            self.has_host_text.set(false);
        }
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
                    Some(channel) => {
                        channels.extend(restrict_to_input(channel).map(|channel| channel.0))
                    }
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
        Ok(group(count, channels)?)
    }

    /// Canale con il driver di una scheda di rete o Wi-Fi, se è pronto. Il suo servizio ne usa una sola.
    fn card(
        &self,
        driver: &Manifest<'_>,
        exists: bool,
        can_wait: bool,
    ) -> Result<Channel, Problem> {
        let timeout = if can_wait && exists {
            SERVICE_TIMEOUT
        } else {
            Duration::ZERO
        };
        let driver = self.connect(driver, 0, timeout)?;
        let channels = driver.map(|driver| driver.0).into_iter().collect();
        Ok(group(exists.into(), channels)?)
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
        Ok(group(self.usb_controllers(), channels)?)
    }

    /// Il gestore ha rinunciato a un driver. Se era del disco del sistema se ne accorge chi lo usa.
    fn abandoned(&self, name: &[u8]) {
        let name = str::from_utf8(name).unwrap_or_default();
        self.forget(name.as_bytes());
        log!("Driver abbandonato: {name}");
        if self.screens.borrow_mut().abandon(name) {
            // Il servizio grafico chiede di nuovo un driver finché non lo ottiene.
            let next = self.screen_driver().map_or("nessuno", |driver| driver.name);
            log!("Driver dello schermo: {next}");
        }
    }
}
