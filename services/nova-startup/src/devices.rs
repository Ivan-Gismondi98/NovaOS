//! Gestore dei dispositivi, con cui un programma iniziale raggiunge i driver.

use alloc::vec::Vec;
use core::time::Duration;

use nova_block::removable;
use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, CONNECT, CONNECTED, Identity, MAX_MANIFEST, MAX_NAME,
    Manifest, PROTOCOL, UNAVAILABLE,
};
use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Message, Received};
use nova_rt::process::Priority;

use crate::{Child, Error, Resources};

/// Pagine del gestore, comprese quelle dei driver.
pub const DEVICE_PAGES: u64 = 3100;
/// Byte di un avviso del gestore.
pub const MAX_NEWS: usize = 8 + MAX_NAME;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Tempo concesso a un driver già pronto per consegnare un disco.
const TAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Attesa tra due richieste mentre un driver si prepara.
const RETRY: Duration = Duration::from_millis(20);

/// Avvia il gestore e gli consegna tutti i dispositivi.
pub fn start_devices(resources: &Resources) -> Result<Child, Error> {
    let manager = Child::start(
        "gestore dei dispositivi",
        resources.program("dispositivi")?,
        (DEVICE_PAGES, 0),
        Priority::Supervisor,
        PROTOCOL,
        CLOSE_TIMEOUT,
    )?;
    for device in &resources.devices {
        // Ciò che resta dell'uso precedente non deve più raggiungere il dispositivo.
        device.0.revoke_derived()?;
        let rights = Rights::OPEN | Rights::USE_MEMORY | Rights::DUPLICATE | Rights::TRANSFER;
        manager.send(ADD_DEVICE, &[], Some(device.0.duplicate(rights)?))?;
    }
    Ok(manager)
}

pub fn identity(device: &Device) -> Result<Identity, Error> {
    let [identifiers, class] = [device.read_configuration(0)?, device.read_configuration(8)?];
    Ok(Identity::from_configuration(identifiers, class))
}

pub fn add_driver(
    manager: &Child,
    resources: &Resources,
    program: &'static str,
    manifest: &Manifest<'_>,
) -> Result<(), Error> {
    let mut buffer = [0; MAX_MANIFEST];
    let manifest = manifest.encode(&mut buffer).ok_or(Error::Reply)?;
    // I primi 16 byte sono argomenti che il driver non usa.
    let mut data = [0; 16 + MAX_MANIFEST];
    let length = 16 + manifest.len();
    data[16..length].copy_from_slice(manifest);
    let program = resources.share(program)?;
    manager.send(ADD_DRIVER, &data[..length], Some(program))
}

/// Canale verso un driver già pronto, dopo averne saltati `skipped` dello stesso tipo. Se non c'è, riprova
/// per il tempo indicato. `abandoned` riceve il nome dei driver a cui intanto il gestore rinuncia.
pub fn connect_driver<E: From<Error>>(
    manager: &Child,
    driver: &Manifest<'_>,
    skipped: u8,
    timeout: Duration,
    mut abandoned: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<Option<Channel>, E> {
    let end = nova_rt::now() + timeout;
    let mut request = [skipped; 1 + MAX_NAME];
    let length = 1 + driver.name.len();
    request[1..length].copy_from_slice(driver.name.as_bytes());
    loop {
        manager.send(CONNECT, &request[..length], None)?;
        let received = loop {
            let mut data = [0; MAX_NEWS];
            let received = manager.receive(&mut data)?;
            match abandoned_name(&received, &data)? {
                Some(name) => abandoned(name)?,
                None => break received,
            }
        };
        match (received.kind, received.handles) {
            (CONNECTED, [Some(channel), ..]) => return Ok(Some(Channel(channel))),
            (UNAVAILABLE, _) if nova_rt::now() >= end => return Ok(None),
            (UNAVAILABLE, _) => nova_rt::sleep(RETRY).map_err(Error::Call)?,
            _ => return Err(Error::Reply.into()),
        }
    }
}

/// Canali verso tutti i driver di un tipo, che dovrebbero essere `count`. Attende che siano pronti tutti: prima di
/// allora il loro ordine può cambiare. Allo scadere del tempo si accontenta di quelli che ci sono.
pub fn connect_all<E: From<Error>>(
    manager: &Child,
    driver: &Manifest<'_>,
    mut count: u8,
    timeout: Duration,
    mut abandoned: impl FnMut(&[u8]) -> Result<(), E>,
) -> Result<Vec<Channel>, E> {
    let end = nova_rt::now() + timeout;
    let mut connect = |skipped, lost: &mut u8| {
        connect_driver(manager, driver, skipped, Duration::ZERO, |name| {
            *lost += u8::from(name == driver.name.as_bytes());
            abandoned(name)
        })
    };
    while count > 0 {
        let mut lost = 0;
        if connect(count - 1, &mut lost)?.is_some() {
            break;
        }
        if lost == 0 && nova_rt::now() < end {
            nova_rt::sleep(RETRY).map_err(Error::Call)?;
        } else {
            count = count.saturating_sub(lost.max(1));
        }
    }
    let mut channels = Vec::new();
    for skipped in 0..count {
        channels.extend(connect(skipped, &mut 0)?);
    }
    Ok(channels)
}

/// Canali verso i dischi di driver che ne possono avere più di uno. Se un driver si interrompe, i suoi dischi mancano.
pub fn take_disks(drivers: &[Channel]) -> Vec<Channel> {
    let take = |driver: &Channel| {
        let mut message = Message {
            protocol: removable::PROTOCOL,
            kind: removable::TAKE,
            ..Message::default()
        };
        driver.send(&mut message, Some(TAKE_TIMEOUT)).ok()?;
        let received = driver.receive(&mut [], Some(TAKE_TIMEOUT)).ok()?;
        match (received.kind, received.handles) {
            (removable::DISK, [Some(disk), ..]) => Some(Channel(disk)),
            _ => None,
        }
    };
    // Un disco già preso non viene consegnato di nuovo finché il suo canale è aperto.
    let mut disks = Vec::new();
    for driver in drivers {
        while let Some(disk) = take(driver) {
            disks.push(disk);
        }
    }
    disks
}

/// Nome del driver a cui il gestore ha rinunciato, se il messaggio dice questo.
pub fn abandoned_name<'a>(
    received: &Received,
    data: &'a [u8; MAX_NEWS],
) -> Result<Option<&'a [u8]>, Error> {
    if received.kind != ABANDONED {
        return Ok(None);
    }
    let name = data[..received.length].get(8..);
    name.ok_or(Error::Reply).map(Some)
}
