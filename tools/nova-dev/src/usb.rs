//! Aziona, collega e toglie i dispositivi USB della macchina virtuale, mentre è accesa.
//!
//! Ciò che deve arrivare a NOVA OS è in `userland/nova-test-program`, `usb.rs`: i due file vanno cambiati insieme.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::check::{wait_count, wait_for};
use crate::input::{MAXIMUM, axis, button, key, press_keys, send};
use crate::qmp::{self, Qmp};
use crate::{Error, disk};

/// Nome del controller nella macchina virtuale.
pub(crate) const CONTROLLER: &str = "usb";
const KEYBOARD: (&str, &str) = ("tastiera", "usb-kbd,port=1");
const MOUSE: (&str, &str) = ("mouse", "usb-mouse,port=2");
/// Dispositivi presenti all'avvio: nome e tipo. Senza una porta precisa QEMU aggiunge un concentratore prima di usare
/// l'ultima.
pub(crate) const DEVICES: [(&str, &str); 2] = [KEYBOARD, MOUSE];
/// Come sopra, per lo scenario con le chiavette.
pub(crate) const DISK_DEVICES: [(&str, &str); 2] =
    [KEYBOARD, ("chiavetta", "usb-storage,port=2,drive=disco0")];

/// Cuffie dello scenario `audio-usb`, le prime presenti all'avvio. Ognuna scrive ciò che suona in un file.
pub(crate) const HEADPHONES: [(&str, &str); 2] = [
    ("cuffie0", "usb-audio,audiodev=cuffie0"),
    ("cuffie1", "usb-audio,audiodev=cuffie1"),
];
pub(crate) const SOUND_DEVICES: [(&str, &str); 2] = [KEYBOARD, HEADPHONES[0]];

/// Chiavetta con il sistema.
pub(crate) const SYSTEM: (&str, &str) = ("sistema", "usb-storage,drive=disco0");

/// Controller USB 2.0 sulla scheda madre, come nei computer non recenti: non
/// invia interrupt utilizzabili e non si può ripristinare dall'esterno.
pub(crate) fn old_controller() -> String {
    format!("usb-ehci,id={CONTROLLER}")
}

/// Controller USB 1.1, che riconosce solo i dispositivi lenti.
pub(crate) fn oldest_controller() -> String {
    format!("pci-ohci,id={CONTROLLER},num-ports=4")
}

/// Controller USB 1.1 dei computer Intel, con due sole porte. I suoi registri non sono in memoria.
pub(crate) fn oldest_intel_controller() -> String {
    format!("piix3-usb-uhci,id={CONTROLLER}")
}

/// Dispositivo presente all'avvio.
pub(crate) fn attached((name, kind): (&str, &str)) -> String {
    format!("{kind},id={name},bus={CONTROLLER}.0")
}

/// Il tipo può essere seguito da altre proprietà, come "usb-hub,port=1".
pub(crate) fn plug(qmp: &mut Qmp, (name, kind): (&str, &str)) -> Result<(), Error> {
    let mut properties = kind.split(',');
    let driver = properties.next().unwrap_or_default();
    let mut others = String::new();
    for (property, value) in properties.filter_map(|property| property.split_once('=')) {
        others += &format!(r#","{property}":"{value}""#);
    }
    qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"driver":"{driver}","id":"{name}","bus":"{CONTROLLER}.0"{others}}}}}"#
    ))?;
    Ok(())
}

pub(crate) fn unplug(qmp: &mut Qmp, (name, _): (&str, &str)) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"device_del","arguments":{{"id":"{name}"}}}}"#
    ))?;
    Ok(())
}

/// Attende che il driver abbia iniziato a leggere un mouse o una tavoletta. Fino ad allora QEMU può consegnare i pulsanti
/// a un altro dispositivo: arriverebbero separati dai movimenti.
pub(crate) fn wait_reading(qmp: &mut Qmp, name: &str, end: Instant) -> Result<(), Error> {
    let name = format!("\"{name}\"");
    let is_read = |device: &str| device.contains(&name) && device.contains("\"current\": true");
    while !qmp
        .ask(r#"{"execute":"query-mice"}"#)?
        .split('{')
        .any(is_read)
    {
        if Instant::now() > end {
            return Err(format!("{name} non ancora letto dal driver").into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Toglie la chiavetta da cui è partito il sistema e poi la ricollega.
pub(crate) fn replug_system(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let version = "Versione del sistema: 1.0.0";
    wait_for(log, version, end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    unplug(&mut qmp, SYSTEM)?;
    wait_for(log, "Sistema interrotto: ", end)?;
    plug(&mut qmp, SYSTEM)?;
    wait_count(log, version, 2, end)
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    wait("Tastiera e mouse USB da provare")?;
    // Il driver li riconosce uno alla volta.
    wait("0627:0001, tastiera")?;
    wait("0627:0001, mouse")?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    press_keys(&mut qmp, log, end)?;

    wait("Tastiera USB provata")?;
    wait_reading(&mut qmp, "QEMU HID Mouse", end)?;
    let moved = |x, y| [axis("rel", "x", x), axis("rel", "y", y)];
    let [x, y] = moved(5, -7);
    send(&mut qmp, &[button("left", true), x, y])?;
    send(&mut qmp, &[button("left", false)])?;
    for name in ["wheel-up", "wheel-down"] {
        // QEMU unisce due movimenti opposti che non sono ancora stati letti.
        wait(&format!("Pronto per {name}"))?;
        send(&mut qmp, &[button(name, true)])?;
        send(&mut qmp, &[button(name, false)])?;
    }
    wait("Mouse USB provato")?;
    // Un pulsante resta premuto quando il mouse viene tolto.
    send(&mut qmp, &[button("right", true)])?;
    wait("Mouse USB da togliere")?;
    unplug(&mut qmp, MOUSE)?;

    wait("Mouse USB tolto")?;
    plug(&mut qmp, ("tavoletta", "usb-tablet,port=2"))?;
    wait("0627:0001, tavoletta")?;
    wait_reading(&mut qmp, "QEMU HID Tablet", end)?;
    let position = |x, y| [axis("abs", "x", x), axis("abs", "y", y)];
    send(&mut qmp, &position(MAXIMUM.into(), 0))?;
    let [x, y] = position(0x4000, 0x2000);
    send(&mut qmp, &[x, y, button("left", true)])?;
    send(&mut qmp, &[button("left", false)])?;

    wait("Tavoletta USB provata")?;
    let wait_count = |message: &str, count| wait_count(log, message, count, end);
    // Il concentratore prende il posto della tastiera: alcuni controller hanno solo due porte.
    unplug(&mut qmp, KEYBOARD)?;
    wait_count("libera", 2)?;
    plug(&mut qmp, ("concentratore", "usb-hub,port=1"))?;
    wait_count("0409:55aa, concentratore", 1)?;
    let keyboard = (KEYBOARD.0, "usb-kbd,port=1.1");
    plug(&mut qmp, keyboard)?;
    wait(".1: 0627:0001, tastiera")?;
    send(&mut qmp, &[key("a", true)])?;
    send(&mut qmp, &[key("a", false)])?;

    wait("Tastiera provata dietro un concentratore")?;
    plug(&mut qmp, ("secondo", "usb-hub,port=1.2"))?;
    wait_count("0409:55aa, concentratore", 2)?;
    plug(&mut qmp, (MOUSE.0, "usb-mouse,port=1.2.3"))?;
    wait(".2.3: 0627:0001, mouse")?;
    wait_reading(&mut qmp, "QEMU HID Mouse", end)?;
    let [x, y] = moved(3, 4);
    send(&mut qmp, &[x, y, button("right", true)])?;
    wait("Mouse provato dietro due concentratori")?;
    unplug(&mut qmp, ("secondo", ""))?;

    wait("Concentratore tolto con il mouse")?;
    unplug(&mut qmp, keyboard)?;
    wait_count("libera", 5)?;
    plug(&mut qmp, keyboard)?;
    wait_count(".1: 0627:0001, tastiera", 2)?;
    send(&mut qmp, &[key("b", true)])?;
    send(&mut qmp, &[key("b", false)])?;

    wait("Driver USB da provare di nuovo")?;
    wait_count(".1: 0627:0001, tastiera", 3)?;
    send(&mut qmp, &[key("b", true)])?;
    // Dopo l'ultimo evento la macchina si spegne, a volte prima che QEMU risponda: conta il messaggio.
    let _ = send(&mut qmp, &[key("b", false)]);
    wait("Driver USB sostituito")
}

/// Usa una tastiera mentre la chiavetta è ferma, poi sostituisce la chiavetta.
/// Collega e toglie le cuffie. Un tasto dice al programma di prova che è accaduto.
pub(crate) fn check_sound(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait_count = |message: &str, count| wait_count(log, message, count, end);
    let [first, second] = HEADPHONES;
    wait_count("Cuffie USB da togliere", 1)?;
    wait_count("0627:0001, tastiera", 1)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    unplug(&mut qmp, first)?;
    wait_count("Cuffie USB da collegare", 1)?;
    plug(&mut qmp, second)?;
    wait_count(", audio", 2)?;
    send(&mut qmp, &[key("a", true)])?;
    send(&mut qmp, &[key("a", false)])?;
    wait_count("Suono passato alle cuffie USB", 1)?;
    // Il servizio ha preso tutto il brano, ma la fine è ancora nelle code del driver e di QEMU: togliendo subito le cuffie
    // andrebbe persa.
    std::thread::sleep(Duration::from_millis(500));
    unplug(&mut qmp, second)?;
    wait_count("libera", 2)?;
    send(&mut qmp, &[key("b", true)])?;
    send(&mut qmp, &[key("b", false)])
}

pub(crate) fn check_disks(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    replace_disk(directory, log, end, (true, 1))
}

/// Come [`check_disks`], con un controller OHCI. Il driver rinuncia al disco dopo 20 secondi, e per annullare la lettura
/// QEMU ne attende la fine: qui i suoi 32 KiB durano circa 33 secondi.
pub(crate) fn check_slow_disks(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    replace_disk(directory, log, end, (true, 1000))
}

/// Come [`check_disks`], ma la seconda chiavetta è collegata al controller: il concentratore di QEMU non è veloce.
pub(crate) fn check_disks_directly(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    replace_disk(directory, log, end, (false, 1))
}

/// `speed` è in byte al secondo.
fn replace_disk(
    directory: &Path,
    log: &Path,
    end: Instant,
    (has_hub, speed): (bool, u32),
) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    wait("Chiavetta da rallentare")?;
    // Il driver riconosce un dispositivo alla volta: un tasto premuto prima del ripristino della tastiera si perde.
    wait("0627:0001, tastiera")?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    let disk = "/machine/peripheral/chiavetta/chiavetta.0/legacy[0]";
    disk::set_speed(&mut qmp, disk, speed)?;
    for is_pressed in [true, false] {
        send(&mut qmp, &[key("b", is_pressed)])?;
    }
    wait("Chiavetta ferma")?;
    for is_pressed in [true, false] {
        send(&mut qmp, &[key("a", is_pressed)])?;
    }
    wait("Tastiera provata con la chiavetta ferma")?;
    disk::set_speed(&mut qmp, disk, 0)?;

    wait("Chiavetta da togliere")?;
    unplug(&mut qmp, DISK_DEVICES[1])?;
    wait("Chiavetta tolta")?;
    if has_hub {
        plug(&mut qmp, ("concentratore", "usb-hub,port=2"))?;
        wait("0409:55aa, concentratore")?;
        plug(&mut qmp, ("seconda", "usb-storage,port=2.1,drive=disco1"))?;
    } else {
        plug(&mut qmp, ("seconda", "usb-storage,drive=disco1"))?;
    }
    wait("Seconda chiavetta provata")
}
