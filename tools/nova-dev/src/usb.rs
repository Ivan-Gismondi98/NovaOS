//! Aziona, collega e toglie i dispositivi USB della macchina virtuale, mentre è accesa.
//!
//! Ciò che deve arrivare a NOVA OS è in `userland/nova-test-program`, `usb.rs`: i due file vanno cambiati insieme.

use std::path::Path;
use std::time::Instant;

use crate::check::{wait_count, wait_for};
use crate::input::{MAXIMUM, axis, button, key, press_keys, send};
use crate::qmp::{self, Qmp};
use crate::{Error, disk};

/// Nome del controller nella macchina virtuale.
pub(crate) const CONTROLLER: &str = "usb";
const KEYBOARD: (&str, &str) = ("tastiera", "usb-kbd");
const MOUSE: (&str, &str) = ("mouse", "usb-mouse");
/// Dispositivi presenti all'avvio: nome e tipo.
pub(crate) const DEVICES: [(&str, &str); 2] = [KEYBOARD, MOUSE];
/// Come sopra, per lo scenario con le chiavette.
pub(crate) const DISK_DEVICES: [(&str, &str); 2] =
    [KEYBOARD, ("chiavetta", "usb-storage,drive=disco0")];

fn plug(qmp: &mut Qmp, (name, kind): (&str, &str)) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"driver":"{kind}","id":"{name}","bus":"{CONTROLLER}.0"}}}}"#
    ))?;
    Ok(())
}

fn unplug(qmp: &mut Qmp, (name, _): (&str, &str)) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"device_del","arguments":{{"id":"{name}"}}}}"#
    ))?;
    Ok(())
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
    plug(&mut qmp, ("tavoletta", "usb-tablet"))?;
    wait("0627:0001, tavoletta")?;
    let position = |x, y| [axis("abs", "x", x), axis("abs", "y", y)];
    send(&mut qmp, &position(MAXIMUM.into(), 0))?;
    let [x, y] = position(0x4000, 0x2000);
    send(&mut qmp, &[x, y, button("left", true)])?;
    send(&mut qmp, &[button("left", false)])?;

    wait("Tavoletta USB provata")?;
    plug(&mut qmp, ("concentratore", "usb-hub"))?;
    wait("concentratore non supportato")?;
    unplug(&mut qmp, KEYBOARD)?;
    let wait_count = |message: &str, count| wait_count(log, message, count, end);
    wait_count("libera", 2)?;
    plug(&mut qmp, KEYBOARD)?;
    wait_count("0627:0001, tastiera", 2)?;
    send(&mut qmp, &[key("a", true)])?;
    send(&mut qmp, &[key("a", false)])?;

    wait("Driver USB da provare di nuovo")?;
    wait_count("0627:0001, tastiera", 3)?;
    send(&mut qmp, &[key("b", true)])?;
    // Dopo l'ultimo evento la macchina si spegne, a volte prima che QEMU risponda: conta il messaggio.
    let _ = send(&mut qmp, &[key("b", false)]);
    wait("Driver USB sostituito")
}

/// Usa una tastiera mentre la chiavetta è ferma, poi sostituisce la chiavetta.
pub(crate) fn check_disks(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    wait("Chiavetta da rallentare")?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    let disk = "/machine/peripheral/chiavetta/chiavetta.0/legacy[0]";
    disk::set_speed(&mut qmp, disk, 1)?;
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
    qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"driver":"usb-storage","id":"seconda","bus":"{CONTROLLER}.0","drive":"disco1"}}}}"#
    ))?;
    wait("Seconda chiavetta provata")
}
