//! Gestore dei dispositivi e suoi driver.

use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_boot_screen_driver::MANIFEST as BOOT_SCREEN;
use nova_disk_driver::MANIFEST as DISK;
use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, CONNECT, CONNECTED, Identity, MAX_MANIFEST, MAX_NAME,
    Manifest, PROTOCOL, UNAVAILABLE,
};
use nova_ethernet_driver::MANIFEST as NETWORK;
use nova_input_driver::MANIFEST as INPUT;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Message, Received};
use nova_rt::process::Priority;
use nova_rt::{MAX_HANDLES, Rights};
use nova_screen_driver::MANIFEST as SCREEN;
use nova_service_declaration::Device as Kind;
use nova_sound_driver::MANIFEST as AUDIO;

use nova_supervision::{GROUP, PROTOCOL as SUPERVISION};

use crate::Problem;
use crate::child::Child;
use crate::resources::Resources;

/// Pagine del gestore, comprese quelle dei driver.
pub(crate) const PAGES: u64 = 2800;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Attesa tra due richieste mentre un driver si prepara.
const RETRY: Duration = Duration::from_millis(20);
/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);
/// Tempo concesso agli altri driver. Il servizio che li aspetta può riprovare.
const SERVICE_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Devices {
    pub(crate) manager: Child,
    /// Ci sono una scheda di rete e una scheda audio con un driver.
    has_network: bool,
    has_audio: bool,
    /// Tastiere, mouse e schermi tattili, tranne quelli il cui driver è stato abbandonato.
    inputs: Cell<u8>,
    /// Driver della scheda grafica, se c'è.
    screen: Option<&'static Manifest<'static>>,
}

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        let manager = Child::start(
            "gestore dei dispositivi",
            resources.program("dispositivi")?,
            (PAGES, 0),
            Priority::Supervisor,
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        let mut devices = Self {
            manager,
            has_network: false,
            has_audio: false,
            inputs: Cell::new(0),
            screen: None,
        };
        for device in &resources.devices {
            // Ciò che resta dell'uso precedente non deve più raggiungere il dispositivo.
            device.0.revoke_derived()?;
            let identity = identity(device)?;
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
            let rights = Rights::OPEN | Rights::USE_MEMORY | Rights::DUPLICATE | Rights::TRANSFER;
            let device = device.0.duplicate(rights)?;
            devices.manager.send(ADD_DEVICE, &[], Some(device))?;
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
        let mut buffer = [0; MAX_MANIFEST];
        let manifest = manifest.encode(&mut buffer).ok_or(Problem::Reply)?;
        // I primi 16 byte sono argomenti che il driver non usa.
        let mut data = [0; 16 + MAX_MANIFEST];
        let length = 16 + manifest.len();
        data[16..length].copy_from_slice(manifest);
        let program = resources.share(program)?;
        self.manager
            .send(ADD_DRIVER, &data[..length], Some(program))
    }

    /// Attende che il disco sia pronto e restituisce un canale verso il suo driver.
    pub(crate) fn connect_disk(&self) -> Result<Channel, Problem> {
        self.connect(&DISK, 0, DISK_TIMEOUT)?.ok_or(Problem::NoDisk)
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
        let end = nova_rt::now() + timeout;
        let mut request = [skipped; 1 + MAX_NAME];
        let length = 1 + driver.name.len();
        request[1..length].copy_from_slice(driver.name.as_bytes());
        loop {
            self.manager.send(CONNECT, &request[..length], None)?;
            let received = loop {
                let mut data = [0; 8 + MAX_NAME];
                let received = self.manager.receive(&mut data)?;
                if received.kind != ABANDONED {
                    break received;
                }
                self.abandoned(&received, &data)?;
            };
            match (received.kind, received.handles) {
                (CONNECTED, [Some(channel), ..]) => return Ok(Some(Channel(channel))),
                (UNAVAILABLE, _) if nova_rt::now() >= end => return Ok(None),
                (UNAVAILABLE, _) => nova_rt::sleep(RETRY)?,
                _ => return Err(Problem::Reply),
            }
        }
    }

    pub(crate) fn check(&self) -> Result<(), Problem> {
        let mut data = [0; 8 + MAX_NAME];
        while let Some(received) = self.manager.news(&mut data)? {
            // È l'unico messaggio spontaneo.
            if received.kind != ABANDONED {
                return Err(Problem::Reply);
            }
            self.abandoned(&received, &data)?;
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
    fn abandoned(&self, received: &Received, data: &[u8]) -> Result<(), Problem> {
        let name = data[..received.length].get(8..).ok_or(Problem::Reply)?;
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

fn identity(device: &Device) -> Result<Identity, Problem> {
    let [identifiers, class] = [device.read_configuration(0)?, device.read_configuration(8)?];
    Ok(Identity::from_configuration(identifiers, class))
}
