//! Gestore dei dispositivi, con cui un programma iniziale raggiunge i driver.

use alloc::vec::Vec;
use core::time::Duration;

use nova_block::removable;
use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, ADDED, Addition, CONNECT, CONNECT_FIXED, CONNECTED,
    Identity, MAX_MANIFEST, MAX_NAME, Manifest, PROTOCOL, RELEASE, REMOVED, RESUME, SUSPEND,
    SUSPENDED, UNAVAILABLE,
};
use nova_input_client::Input;
use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Handle, Message, Received};
use nova_rt::process::Priority;
use nova_supervision::{GROUP, PROTOCOL as SUPERVISION};

use crate::{Child, Error, Owned, Resources};

/// Pagine del gestore, comprese quelle dei driver, a cui le cede quando partono. Bastano per un portatile con due schede
/// audio, due controller USB, rete con il cavo e Wi-Fi.
pub const DEVICE_PAGES: u64 = 6000;
/// Byte di un avviso del gestore.
pub const MAX_NEWS: usize = 8 + MAX_NAME;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Tempo concesso a un driver già pronto per consegnare un disco.
const TAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Attesa tra due richieste mentre un driver si prepara.
const RETRY: Duration = Duration::from_millis(20);
/// Tempo concesso a un driver già pronto per rispondere.
const WATCH_TIMEOUT: Option<Duration> = Some(Duration::from_secs(1));

/// Avviso spontaneo del gestore, con il nome di un driver.
#[derive(Debug)]
pub enum News<'a> {
    /// Il gestore ha rinunciato al driver.
    Abandoned(&'a [u8]),
    /// È pronto il driver di un dispositivo collegato a computer acceso. `is_new` è falso dopo un'interruzione. Il
    /// canale verso il driver può mancare.
    Added {
        name: &'a [u8],
        /// Vedere [`Owned::number`].
        number: u32,
        is_new: bool,
        driver: Option<Channel>,
    },
    /// Un dispositivo è stato tolto, o restituito con [`release`]. Il nome è vuoto se non aveva un driver.
    Removed { name: &'a [u8], number: u32 },
}

/// Avvia il gestore e gli consegna tutti i dispositivi.
pub fn start_devices(resources: &Resources) -> Result<Child, Error> {
    start_some_devices(resources, |_| true)
}

/// Avvia il gestore e gli consegna solo i dispositivi scelti da `accept`. Gli altri restano fermi, senza driver.
pub fn start_some_devices(
    resources: &Resources,
    accept: impl Fn(&Owned) -> bool,
) -> Result<Child, Error> {
    let manager = Child::start(
        "gestore dei dispositivi",
        resources.program("dispositivi")?,
        (DEVICE_PAGES, 0),
        Priority::Supervisor,
        PROTOCOL,
        CLOSE_TIMEOUT,
    )?;
    for owned in resources.devices().iter() {
        // Ciò che resta dell'uso precedente non deve più raggiungere il dispositivo.
        owned.device.0.revoke_derived()?;
        if accept(owned) {
            give(&manager, owned, owned.is_late)?;
        }
    }
    Ok(manager)
}

/// Consegna un dispositivo al gestore, che con `is_late` avvisa quando il suo driver è pronto.
pub fn give(manager: &Child, owned: &Owned, is_late: bool) -> Result<(), Error> {
    let addition = Addition {
        number: owned.number,
        is_late,
    };
    let rights =
        Rights::OPEN | Rights::USE_MEMORY | Rights::DUPLICATE | Rights::TRANSFER | Rights::WAIT;
    let device = owned.device.0.duplicate(rights)?;
    manager.send(ADD_DEVICE, &addition.encode(), Some(device))
}

/// Chiede al gestore di lasciare un dispositivo, che resta a chi lo ha affidato. Alla fine arriva [`News::Removed`].
pub fn release(manager: &Child, number: u32) -> Result<(), Error> {
    manager.send(RELEASE, &number.to_le_bytes(), None)
}

/// Tempo entro cui il gestore ferma tutti i driver, anche quelli che non rispondono.
const SUSPEND_TIMEOUT: Duration = Duration::from_secs(20);

/// Ferma tutti i driver prima della sospensione e ne attende la fine. Fino a [`resume`] nessuno ripartirà. I client dei
/// dischi interni restano collegati, e attendono. `on_news` riceve gli avvisi che intanto arrivano dal gestore.
pub fn suspend<E: From<Error>>(
    manager: &Child,
    mut on_news: impl FnMut(News<'_>) -> Result<(), E>,
) -> Result<(), E> {
    manager.send(SUSPEND, &[], None)?;
    let end = nova_rt::now() + SUSPEND_TIMEOUT;
    loop {
        let mut data = [0; MAX_NEWS];
        match manager.news(&mut data)? {
            Some(received) if received.kind == SUSPENDED => return Ok(()),
            Some(mut received) => {
                on_news(read_news(&mut received, &data)?.ok_or(Error::Reply)?)?;
            }
            None => {
                let left = end.saturating_sub(nova_rt::now());
                nova_rt::ipc::wait(&manager.handles(), Some(left)).map_err(Error::Call)?;
            }
        }
    }
}

/// Dopo [`suspend`] fa ripartire i driver, che il computer sia stato sospeso o no.
pub fn resume(manager: &Child) -> Result<(), Error> {
    manager.send(RESUME, &[], None)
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
/// per il tempo indicato. `on_news` riceve gli avvisi che intanto arrivano dal gestore.
pub fn connect_driver<E: From<Error>>(
    manager: &Child,
    driver: &Manifest<'_>,
    skipped: u8,
    timeout: Duration,
    on_news: impl FnMut(News<'_>) -> Result<(), E>,
) -> Result<Option<Channel>, E> {
    let found = connect(manager, CONNECT, driver, skipped, timeout, on_news)?;
    Ok(found.map(|(_, channel)| channel))
}

/// Come [`connect_driver`] senza attesa, con il numero del dispositivo che il driver usa: vedere [`Owned::number`].
pub fn connect_ready<E: From<Error>>(
    manager: &Child,
    driver: &Manifest<'_>,
    skipped: u8,
    on_news: impl FnMut(News<'_>) -> Result<(), E>,
) -> Result<Option<(u32, Channel)>, E> {
    connect(manager, CONNECT, driver, skipped, Duration::ZERO, on_news)
}

/// `kind` è [`CONNECT`] o [`CONNECT_FIXED`].
fn connect<E: From<Error>>(
    manager: &Child,
    kind: u32,
    driver: &Manifest<'_>,
    skipped: u8,
    timeout: Duration,
    mut on_news: impl FnMut(News<'_>) -> Result<(), E>,
) -> Result<Option<(u32, Channel)>, E> {
    let end = nova_rt::now() + timeout;
    let mut request = [skipped; 1 + MAX_NAME];
    let length = 1 + driver.name.len();
    request[1..length].copy_from_slice(driver.name.as_bytes());
    loop {
        manager.send(kind, &request[..length], None)?;
        let (received, number) = loop {
            let mut data = [0; MAX_NEWS];
            let mut received = manager.receive(&mut data)?;
            match read_news(&mut received, &data)? {
                Some(news) => on_news(news)?,
                None => break (received, data.first_chunk().copied().unwrap_or_default()),
            }
        };
        match (received.kind, received.handles) {
            (CONNECTED, [Some(channel), ..]) => {
                return Ok(Some((u32::from_le_bytes(number), Channel(channel))));
            }
            (UNAVAILABLE, _) if nova_rt::now() >= end => return Ok(None),
            (UNAVAILABLE, _) => nova_rt::sleep(RETRY).map_err(Error::Call)?,
            _ => return Err(Error::Reply.into()),
        }
    }
}

/// Canali verso i driver di un tipo per i dispositivi presenti all'avvio, che dovrebbero essere `count`. Attende che siano pronti tutti: prima di
/// allora il loro ordine può cambiare. Allo scadere del tempo si accontenta di quelli che ci sono.
pub fn connect_all<E: From<Error>>(
    manager: &Child,
    driver: &Manifest<'_>,
    mut count: u8,
    timeout: Duration,
    mut on_news: impl FnMut(News<'_>) -> Result<(), E>,
) -> Result<Vec<Channel>, E> {
    let end = nova_rt::now() + timeout;
    let mut connect = |skipped, lost: &mut u8| {
        connect(
            manager,
            CONNECT_FIXED,
            driver,
            skipped,
            Duration::ZERO,
            |news| {
                if let News::Abandoned(name) | News::Removed { name, .. } = news {
                    *lost += u8::from(name == driver.name.as_bytes());
                }
                on_news(news)
            },
        )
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
        channels.extend(connect(skipped, &mut 0)?.map(|(_, channel)| channel));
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

/// Avviso contenuto in un messaggio del gestore. `None` se è una risposta.
pub fn read_news<'a>(
    received: &mut Received,
    data: &'a [u8; MAX_NEWS],
) -> Result<Option<News<'a>>, Error> {
    if !matches!(received.kind, ABANDONED | ADDED | REMOVED) {
        return Ok(None);
    }
    let data = &data[..received.length];
    let (first, rest) = data.split_first_chunk::<4>().ok_or(Error::Reply)?;
    let (number, name) = rest.split_first_chunk().ok_or(Error::Reply)?;
    let number = u32::from_le_bytes(*number);
    Ok(Some(match received.kind {
        ABANDONED => News::Abandoned(name),
        ADDED => News::Added {
            name,
            number,
            is_new: *first == [0; 4],
            driver: received.handles[0].take().map(Channel),
        },
        _ => News::Removed { name, number },
    }))
}

/// Riunisce più canali in una sola risorsa, vedere [`GROUP`].
pub fn group(count: u8, channels: Vec<Handle>) -> Result<Channel, Error> {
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

/// Limita all'input un canale nuovo. Chi riceve i tasti non deve raggiungere i dischi USB, che hanno lo stesso
/// driver: la prima richiesta decide a che cosa serve il canale. `None` se il driver non c'è più.
pub fn restrict_to_input(channel: Channel) -> Option<Channel> {
    let input = Input::new(channel);
    input.describe().ok()?;
    Some(input.into_channel())
}

/// Chiede a un driver USB di essere avvisati delle unità di un tipo, dischi o schede audio. Limita anche il canale: chi
/// lo riceve non raggiunge i tasti né le unità di altri tipi, che hanno lo stesso driver. `None` se il driver avvisa già
/// un altro programma, o se non risponde.
pub fn watch(driver: &Channel, protocol: u32) -> Option<Event> {
    let mut message = Message {
        protocol,
        kind: removable::WATCH,
        ..Message::default()
    };
    driver.send(&mut message, WATCH_TIMEOUT).ok()?;
    let received = driver.receive(&mut [], WATCH_TIMEOUT).ok()?;
    let [event, ..] = received.handles;
    let event = event.filter(|_| received.kind == removable::WATCHING)?;
    Some(Event(event))
}
