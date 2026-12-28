//! Collega e toglie schede PCI Express mentre la macchina virtuale è accesa.
//!
//! Le finestre sono quelle di [`interaction`]: all'avvio il computer non ha tastiera, mouse, suono né controller USB.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::Error;
use crate::check::{wait_count, wait_for};
use crate::external;
use crate::interaction::User;
use crate::qmp::Qmp;
use crate::usb::{self, plug, unplug};

/// Porte vuote all'avvio: per il controller USB, la scheda audio e quella di rete.
pub(crate) const PORTS: [u32; 3] = [10, 11, 12];
/// Porte vuote dello scenario `impostazioni-schede`, in cui le altre sono occupate.
pub(crate) const CARD_PORTS: [u32; 2] = [20, 21];
/// Porta di un disco presente all'avvio che non contiene il sistema.
pub(crate) const OTHER_DISK: u32 = 13;
/// Rete della scheda.
pub(crate) const NETWORK: &str = "rete0";
/// Uscita della scheda audio.
pub(crate) const SOUND: &str = "audio0";
/// Un disco trovato subito dopo l'avvio c'era già, e non ha un suono: vedere `services/nova-system`, `external.rs`.
const DISCOVERY: Duration = Duration::from_secs(5);
/// Più della durata del suono, che deve uscire per intero.
const SOUND_LENGTH: Duration = Duration::from_secs(2);
const SOUND_CARD: &str = "audio";
const NETWORK_CARD: &str = "rete";
const DISK: &str = "disco";
const RANDOM: &str = "casuale";
/// Tempo senza scheda di rete: la connessione aperta deve riprendere.
const NETWORK_PAUSE: Duration = Duration::from_secs(2);

pub(crate) fn plug_card(
    qmp: &mut Qmp,
    name: &str,
    port: u32,
    properties: &str,
) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"id":"{name}","bus":"port{port}",{properties}}}}}"#
    ))?;
    Ok(())
}

/// Come [`plug_card`], per il controller a cui poi si collegano gli altri.
fn plug_controller(qmp: &mut Qmp) -> Result<(), Error> {
    plug_card(qmp, usb::CONTROLLER, PORTS[0], r#""driver":"qemu-xhci""#)
}

/// Una delle schede dello scenario `impostazioni-schede`. Quella di rete ha un numero di serie, il disco no.
pub(crate) fn plug_named(qmp: &mut Qmp, name: &str) -> Result<(), Error> {
    match name {
        NETWORK_CARD => {
            let card = format!(
                r#""driver":"e1000e","netdev":"{NETWORK}","mac":"52:54:00:4e:4f:56","romfile":"""#
            );
            plug_card(qmp, name, CARD_PORTS[0], &card)
        }
        DISK => {
            let card = r#""driver":"nvme","serial":"esterno","drive":"esterno0""#;
            plug_card(qmp, name, CARD_PORTS[1], card)
        }
        _ => Err("scheda sconosciuta".into()),
    }
}

/// Un disco NVMe si usa come una chiavetta.
fn check_disk(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    let disk = r#""driver":"nvme","serial":"esterno","drive":"esterno0""#;
    plug_card(qmp, DISK, PORTS[2], disk)?;
    wait_for(log, "Driver disco pronto", end)?;
    wait_for(
        log,
        "Chiavetta: 1000003 byte, scritto da un altro sistema",
        end,
    )?;
    unplug(qmp, (DISK, ""))?;
    wait_for(log, "Dispositivo tolto, driver: disco", end)?;
    wait_for(log, "Chiavetta tolta", end)?;
    // QEMU deve aver lasciato l'immagine, che serve alla chiavetta.
    wait_count(log, " libero", 3, end)
}

/// Una connessione continua anche se la scheda viene tolta e ricollegata.
fn check_network(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    const EXCHANGE: &str = "Rete: scambio ";
    let card = format!(
        r#""driver":"virtio-net-pci","disable-legacy":"on","iommu_platform":true,"netdev":"{NETWORK}","mac":"52:54:00:4e:4f:56","romfile":"""#
    );
    plug_card(qmp, NETWORK_CARD, PORTS[2], &card)?;
    wait_count(log, EXCHANGE, 3, end)?;
    unplug(qmp, (NETWORK_CARD, ""))?;
    wait_for(log, "Dispositivo tolto, driver: rete", end)?;
    wait_for(log, "Suono rete.persa: Played", end)?;
    std::thread::sleep(NETWORK_PAUSE);
    let before = std::fs::read_to_string(log)?.matches(EXCHANGE).count();
    plug_card(qmp, NETWORK_CARD, PORTS[2], &card)?;
    // È uno dei suoni che si attivano dalle Impostazioni.
    wait_for(log, "Suono rete.ripristinata: Disabled", end)?;
    wait_count(log, EXCHANGE, before + 3, end)?;
    unplug(qmp, (NETWORK_CARD, ""))?;
    wait_count(log, "Dispositivo tolto, driver: rete", 2, end)?;
    // Un dispositivo collegato mentre l'alloggiamento si spegne QEMU lo elimina con il precedente.
    wait_count(log, " libero", 2, end)
}

/// Una scheda resta senza driver finché un amministratore non la autorizza.
fn check_waiting(log: &Path, end: Instant) -> Result<(), Error> {
    // Il programma lo scrive dopo una pausa in cui il driver partirebbe, e solo dopo autorizza.
    const REFUSED: &str = "Scheda rifiutata";
    wait_for(log, REFUSED, end)?;
    wait_for(log, "Driver audio pronto", end)?;
    let text = std::fs::read_to_string(log)?;
    let before = text.split(REFUSED).next().unwrap_or_default();
    if before.contains("Driver audio") {
        return Err("il driver audio è partito prima dell'autorizzazione".into());
    }
    Ok(())
}

/// Una scheda si può togliere anche mentre attende una decisione.
fn check_undecided(qmp: &mut Qmp, log: &Path, end: Instant) -> Result<(), Error> {
    let card = r#""driver":"virtio-rng-pci","disable-legacy":"on","iommu_platform":true"#;
    plug_card(qmp, RANDOM, PORTS[2], card)?;
    wait_for(log, "Scheda in attesa: 1044", end)?;
    unplug(qmp, (RANDOM, ""))?;
    wait_for(log, "Scheda tolta prima della decisione", end)?;
    wait_count(log, " libero", 6, end)
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    let wait_count = |message: &str, count| wait_count(log, message, count, end);
    wait("Finestre pronte")?;
    wait("Schede presenti all'avvio provate")?;
    let started = Instant::now();
    let mut user = User::connect("schede-a-caldo", directory, log, end)?;
    user.see("aperte")?;
    user.use_usb();

    let sound = format!(
        r#""driver":"virtio-sound-pci","disable-legacy":"on","iommu_platform":true,"audiodev":"{SOUND}","streams":1,"vectors":4"#
    );
    plug_card(&mut user.qmp, SOUND_CARD, PORTS[1], &sound)?;
    check_waiting(log, end)?;
    check_network(&mut user.qmp, log, end)?;

    std::thread::sleep(DISCOVERY.saturating_sub(started.elapsed()));
    check_disk(&mut user.qmp, log, end)?;

    plug_controller(&mut user.qmp)?;
    wait_count("Driver usb pronto", 1)?;
    for device in usb::DEVICES {
        plug(&mut user.qmp, device)?;
    }
    wait_count("0627:0001, tastiera", 1)?;
    wait_count("0627:0001, mouse", 1)?;
    usb::wait_reading(&mut user.qmp, "QEMU HID Mouse", end)?;
    user.use_mouse()?;
    plug(&mut user.qmp, external::DEVICES[0])?;
    wait_count("Suono dispositivi.usb-collegato: Played", 2)?;
    wait_count("Chiavetta: 1000003 byte, scritto da un altro sistema", 2)?;
    std::thread::sleep(SOUND_LENGTH);

    // Con il controller se ne va ciò che vi è collegato.
    unplug(&mut user.qmp, (usb::CONTROLLER, ""))?;
    wait("Dispositivo tolto, driver: usb")?;
    wait_count(" libero", 4)?;
    wait_count("Chiavetta tolta", 2)?;

    unplug(&mut user.qmp, (SOUND_CARD, ""))?;
    wait("Dispositivo tolto, driver: audio")?;
    wait_count(" libero", 5)?;

    // QEMU elimina il controller dopo che l'alloggiamento è stato spento.
    plug_controller(&mut user.qmp)?;
    wait_count("Driver usb pronto", 2)?;
    for device in usb::DEVICES {
        plug(&mut user.qmp, device)?;
    }
    wait_count("0627:0001, tastiera", 2)?;
    wait_count("0627:0001, mouse", 2)?;
    usb::wait_reading(&mut user.qmp, "QEMU HID Mouse", end)?;
    check_undecided(&mut user.qmp, log, end)?;
    user.use_keyboard()?;
    user.finish()
}
