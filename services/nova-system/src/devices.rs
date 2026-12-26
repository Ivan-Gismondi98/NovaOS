//! Gestore dei dispositivi e suoi driver.

use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_disk_driver::MANIFEST as DISK;
use nova_driver_manifest::Manifest;
use nova_ethernet_driver::MANIFEST as NETWORK;
use nova_input_driver::MANIFEST as INPUT;
use nova_rt::MAX_HANDLES;
use nova_rt::ipc::{Channel, Message};
use nova_screen_driver::MANIFEST as SCREEN;
use nova_service_declaration::Device as Kind;
use nova_sound_driver::MANIFEST as AUDIO;
use nova_startup::{
    Child, MAX_NEWS, Resources, abandoned_name, connect_all, connect_driver, identity,
};

use nova_supervision::{GROUP, PROTOCOL as SUPERVISION};

use crate::Problem;

/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso agli altri driver. Il servizio che li aspetta può riprovare.
const SERVICE_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Devices {
    pub(crate) manager: Child,
    /// Ci sono una scheda di rete e una scheda audio con un driver.
    has_network: bool,
    has_audio: bool,
    disks: u8,
    /// Tutti i dispositivi, con il driver che li usa.
    pub(crate) report: Vec<nova_diagnostics::Device>,
    /// Tastiere, mouse e schermi tattili, tranne quelli il cui driver è stato abbandonato.
    inputs: Cell<u8>,
    /// Driver della scheda grafica, se c'è.
    screen: Option<&'static Manifest<'static>>,
}

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        let mut devices = Self {
            manager: nova_startup::start_devices(resources)?,
            disks: 0,
            report: Vec::new(),
            has_network: false,
            has_audio: false,
            inputs: Cell::new(0),
            screen: None,
        };
        for device in &resources.devices {
            let identity = identity(device)?;
            let drivers = [DISK, NETWORK, AUDIO, INPUT, SCREEN, BOOT_SCREEN];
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
            devices.has_network |= NETWORK.suitability(identity).is_some();
            devices.has_audio |= AUDIO.suitability(identity).is_some();
            if INPUT.suitability(identity).is_some() {
                devices.inputs.update(|count| count.saturating_add(1));
            }
            if SCREEN.suitability(identity).is_some() {
                devices.screen = Some(&SCREEN);
            } else if BOOT_SCREEN.suitability(identity).is_some() {
                // Riserva, per una scheda senza un driver proprio: lo schermo preparato dal firmware.
                devices.screen.get_or_insert(&BOOT_SCREEN);
            }
        }
        devices.add_driver(resources, "driver-disco", &DISK)?;
        if devices.has_network {
            devices.add_driver(resources, "driver-rete", &NETWORK)?;
        }
        if devices.has_audio {
            devices.add_driver(resources, "driver-audio", &AUDIO)?;
        }
        if devices.inputs.get() > 0 {
            devices.add_driver(resources, "driver-input", &INPUT)?;
        }
        if let Some(screen) = devices.screen {
            let program = if screen.name == SCREEN.name {
                "driver-schermo"
            } else {
                "driver-schermo-avvio"
            };
            devices.add_driver(resources, program, screen)?;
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

    /// Vero se c'è un dispositivo di questo tipo che il sistema sa usare.
    pub(crate) fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Network => self.has_network,
            Kind::Audio => self.has_audio,
            // Se ne può collegare uno in seguito, e ciò che si vede sullo schermo serve comunque.
            Kind::Input => true,
            Kind::Screen => self.screen.is_some(),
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
            Kind::Screen => match self.screen {
                Some(screen) => (screen, 1),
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
        let count = self.inputs.get();
        let mut channels = Vec::new();
        for index in 0..count {
            match self.connect(&INPUT, index, Duration::ZERO)? {
                Some(channel) => channels.push(channel.0),
                None => break,
            }
        }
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
        if name == DISK.name.as_bytes() {
            return Err(Problem::NoDisk);
        }
        if name == INPUT.name.as_bytes() {
            self.inputs.update(|count| count.saturating_sub(1));
        }
        log!(
            "Driver abbandonato: {}",
            str::from_utf8(name).unwrap_or_default()
        );
        Ok(())
    }
}
