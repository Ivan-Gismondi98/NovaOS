//! Gestore dei dispositivi e suoi driver.

use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_disk_driver::MANIFEST as DISK;
use nova_driver_manifest::Manifest;
use nova_ethernet_driver::MANIFEST as NETWORK;
use nova_gpu_manager::{Driver, GpuManager, Support};
use nova_input_client::Input;
use nova_input_driver::MANIFEST as INPUT;
use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, Message};
use nova_sata_driver::MANIFEST as SATA;
use nova_screen_driver::MANIFEST as SCREEN;
use nova_service_declaration::Device as Kind;
use nova_sound_driver::MANIFEST as AUDIO;
use nova_startup::{
    Child, MAX_NEWS, Resources, abandoned_name, connect_all, connect_driver, identity, take_disks,
};

use nova_supervision::{GROUP, PROTOCOL as SUPERVISION};
use nova_usb_driver::MANIFEST as USB;

use crate::Problem;

/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso agli altri driver. Il servizio che li aspetta può riprovare.
const SERVICE_TIMEOUT: Duration = Duration::from_secs(2);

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

pub(crate) struct Devices {
    pub(crate) manager: Child,
    /// Ci sono una scheda di rete e una scheda audio con un driver.
    has_network: bool,
    has_audio: bool,
    disks: u8,
    /// Controller SATA, ciascuno con un numero qualsiasi di dischi.
    disk_controllers: u8,
    /// Tutti i dispositivi, con il driver che li usa.
    pub(crate) report: Vec<nova_diagnostics::Device>,
    /// Dispositivi di ogni driver di [`INPUTS`], tranne quelli il cui driver è stato abbandonato.
    inputs: [Cell<u8>; INPUTS.len()],
    cards: RefCell<GpuManager<{ SCREENS.len() }>>,
}

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        let mut devices = Self {
            manager: nova_startup::start_devices(resources)?,
            disks: 0,
            disk_controllers: 0,
            report: Vec::new(),
            has_network: false,
            has_audio: false,
            inputs: Default::default(),
            cards: RefCell::new(GpuManager::new(SCREENS)),
        };
        for device in &resources.devices {
            let identity = identity(device)?;
            let drivers = [DISK, SATA, NETWORK, AUDIO, INPUT, USB, SCREEN, BOOT_SCREEN];
            let driver = drivers
                .iter()
                .find(|driver| driver.suitability(identity).is_some());
            devices.report.push(nova_diagnostics::Device {
                vendor: identity.vendor,
                model: identity.device,
                class: [identity.class, identity.subclass],
                driver: driver.map(|driver| driver.name),
            });
            devices.disks += u8::from(DISK.suitability(identity).is_some());
            devices.disk_controllers += u8::from(SATA.suitability(identity).is_some());
            devices.has_network |= NETWORK.suitability(identity).is_some();
            devices.has_audio |= AUDIO.suitability(identity).is_some();
            for ((driver, _), count) in INPUTS.iter().zip(&devices.inputs) {
                if driver.suitability(identity).is_some() {
                    count.update(|count| count.saturating_add(1));
                }
            }
            if nova_gpu_manager::is_card(identity) {
                let support = devices.cards.borrow_mut().add(identity);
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
        devices.add_driver(resources, "driver-disco", &DISK)?;
        if devices.disk_controllers > 0 {
            devices.add_driver(resources, "driver-sata", &SATA)?;
        }
        if devices.has_network {
            devices.add_driver(resources, "driver-rete", &NETWORK)?;
        }
        if devices.has_audio {
            devices.add_driver(resources, "driver-audio", &AUDIO)?;
        }
        for ((driver, program), count) in INPUTS.iter().zip(&devices.inputs) {
            if count.get() > 0 {
                devices.add_driver(resources, program, driver)?;
            }
        }
        for driver in devices.cards.borrow().needed() {
            devices.add_driver(resources, driver.program, driver.manifest)?;
        }
        Ok(devices)
    }

    fn add_driver(
        &self,
        resources: &Resources,
        program: &'static str,
        manifest: &Manifest<'_>,
    ) -> Result<(), Problem> {
        nova_startup::add_driver(&self.manager, resources, program, manifest)?;
        Ok(())
    }

    /// Attende che i dischi siano pronti e restituisce un canale verso ognuno.
    pub(crate) fn connect_disks(&self) -> Result<Vec<Channel>, Problem> {
        connect_all(&self.manager, &DISK, self.disks, DISK_TIMEOUT, |name| {
            self.abandoned(name)
        })
    }

    /// Come [`Self::connect_disks`], per i dischi collegati a un controller che ne può avere più di uno.
    pub(crate) fn connect_controllers(&self) -> Result<Vec<Channel>, Problem> {
        let count = self.disk_controllers;
        let drivers = connect_all(&self.manager, &SATA, count, DISK_TIMEOUT, |name| {
            self.abandoned(name)
        })?;
        Ok(take_disks(&drivers))
    }

    /// Vero se c'è un dispositivo di questo tipo che il sistema sa usare.
    pub(crate) fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Network => self.has_network,
            Kind::Audio => self.has_audio,
            // Se ne può collegare uno in seguito, e ciò che si vede sullo schermo serve comunque.
            Kind::Input => true,
            Kind::Screen => self.cards.borrow().current().is_some(),
            // Non è un driver: le partizioni le trova `slots`.
            Kind::Versions => false,
        }
    }

    /// Canali verso i driver dei dispositivi di questo tipo. Il primo si attende, se `can_wait`; degli
    /// altri contano solo quelli già pronti.
    pub(crate) fn connect_service(
        &self,
        kind: Kind,
        can_wait: bool,
    ) -> Result<Vec<Channel>, Problem> {
        let (driver, count) = match kind {
            // Il servizio di rete usa una sola scheda.
            Kind::Network => (&NETWORK, 1),
            Kind::Audio => (&AUDIO, MAX_HANDLES as u8),
            Kind::Input => return Ok([self.inputs()?].into()),
            // Una scheda può avere più schermi.
            Kind::Screen => match self.screen_driver() {
                Some(driver) => (driver, 1),
                None => return Ok(Vec::new()),
            },
            Kind::Versions => return Ok(Vec::new()),
        };
        let mut channels = Vec::new();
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
        connect_driver(&self.manager, driver, skipped, timeout, |name| {
            self.abandoned(name)
        })
    }

    pub(crate) fn check(&self) -> Result<(), Problem> {
        let mut data = [0; MAX_NEWS];
        while let Some(received) = self.manager.news(&mut data)? {
            // È l'unico messaggio spontaneo.
            let name = abandoned_name(&received, &data)?.ok_or(Problem::Reply)?;
            self.abandoned(name)?;
        }
        Ok(())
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

    /// Il gestore ha rinunciato a un driver. Solo il disco è indispensabile.
    fn abandoned(&self, name: &[u8]) -> Result<(), Problem> {
        let name = str::from_utf8(name).unwrap_or_default();
        if name == DISK.name {
            return Err(Problem::NoDisk);
        }
        for ((driver, _), count) in INPUTS.iter().zip(&self.inputs) {
            if driver.name == name {
                count.update(|count| count.saturating_sub(1));
            }
        }
        log!("Driver abbandonato: {name}");
        if self.cards.borrow_mut().abandon(name) {
            // Il servizio grafico chiede di nuovo un driver finché non lo ottiene.
            let next = self.screen_driver().map_or("nessuno", |driver| driver.name);
            log!("Driver dello schermo: {next}");
        }
        Ok(())
    }
}

/// Limita all'input un canale nuovo. Chi riceve i tasti non deve raggiungere i dischi USB, che hanno lo stesso
/// driver: la prima richiesta decide a che cosa serve il canale. `None` se il driver non c'è più.
fn restrict(channel: Channel) -> Option<Channel> {
    let input = Input::new(channel);
    input.describe().ok()?;
    Some(input.into_channel())
}
