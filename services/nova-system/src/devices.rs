//! Gestore dei dispositivi e suoi driver.

use core::time::Duration;

use nova_disk_driver::MANIFEST;
use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, CONNECT, CONNECTED, MAX_MANIFEST, MAX_NAME, PROTOCOL,
    UNAVAILABLE,
};
use nova_rt::Rights;
use nova_rt::ipc::Channel;

use crate::Problem;
use crate::child::Child;
use crate::resources::Resources;

/// Pagine del gestore, comprese quelle dei driver.
pub(crate) const PAGES: u64 = 2000;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Attesa tra due richieste mentre un driver si prepara.
const RETRY: Duration = Duration::from_millis(20);
/// Tempo concesso al driver del disco, che può dover ripartire.
const DISK_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct Devices(pub(crate) Child);

impl Devices {
    pub(crate) fn start(resources: &Resources) -> Result<Self, Problem> {
        let manager = Child::start(
            "gestore dei dispositivi",
            resources.program("dispositivi")?,
            (PAGES, 0),
            PROTOCOL,
            CLOSE_TIMEOUT,
        )?;
        for device in &resources.devices {
            // Ciò che resta dell'uso precedente non deve più raggiungere il dispositivo.
            device.0.revoke_derived()?;
            let rights = Rights::OPEN | Rights::USE_MEMORY | Rights::DUPLICATE | Rights::TRANSFER;
            manager.send(ADD_DEVICE, &[], Some(device.0.duplicate(rights)?))?;
        }
        let mut manifest = [0; MAX_MANIFEST];
        let manifest = MANIFEST.encode(&mut manifest).ok_or(Problem::Reply)?;
        // I primi 16 byte sono argomenti che il driver non usa.
        let mut data = [0; 16 + MAX_MANIFEST];
        let length = 16 + manifest.len();
        data[16..length].copy_from_slice(manifest);
        let driver = resources.share("driver-disco")?;
        manager.send(ADD_DRIVER, &data[..length], Some(driver))?;
        Ok(Self(manager))
    }

    /// Attende che il disco sia pronto e restituisce un canale verso il suo driver.
    pub(crate) fn connect_disk(&self) -> Result<Channel, Problem> {
        let end = nova_rt::now() + DISK_TIMEOUT;
        while nova_rt::now() < end {
            self.0.send(CONNECT, MANIFEST.name.as_bytes(), None)?;
            let received = self.0.receive(&mut [0; 8 + MAX_NAME])?;
            match (received.kind, received.handles) {
                (CONNECTED, [Some(disk), ..]) => return Ok(Channel(disk)),
                (UNAVAILABLE, _) => nova_rt::sleep(RETRY)?,
                (ABANDONED, _) => return Err(Problem::NoDisk),
                _ => return Err(Problem::Reply),
            }
        }
        Err(Problem::NoDisk)
    }

    pub(crate) fn check(&self) -> Result<(), Problem> {
        // L'unico messaggio spontaneo è la rinuncia a un driver, e oggi c'è solo quello del disco.
        match self.0.news(&mut [0; 8 + MAX_NAME])? {
            Some(_) => Err(Problem::NoDisk),
            None => Ok(()),
        }
    }
}
