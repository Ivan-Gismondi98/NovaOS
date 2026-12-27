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

/// Porte vuote all'avvio: per il controller USB e per la scheda audio.
pub(crate) const PORTS: [u32; 2] = [10, 11];
/// Uscita della scheda audio.
pub(crate) const SOUND: &str = "audio0";
/// Un disco trovato subito dopo l'avvio c'era già, e non ha un suono: vedere `services/nova-system`, `external.rs`.
const DISCOVERY: Duration = Duration::from_secs(5);
/// Più della durata del suono, che deve uscire per intero.
const SOUND_LENGTH: Duration = Duration::from_secs(2);
const SOUND_CARD: &str = "audio";

fn plug_card(qmp: &mut Qmp, name: &str, port: u32, properties: &str) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"device_add","arguments":{{"id":"{name}","bus":"port{port}",{properties}}}}}"#
    ))?;
    Ok(())
}

/// Come [`plug_card`], per il controller a cui poi si collegano gli altri.
fn plug_controller(qmp: &mut Qmp) -> Result<(), Error> {
    plug_card(qmp, usb::CONTROLLER, PORTS[0], r#""driver":"qemu-xhci""#)
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let wait = |message: &str| wait_for(log, message, end);
    let wait_count = |message: &str, count| wait_count(log, message, count, end);
    wait("Finestre pronte")?;
    let started = Instant::now();
    let mut user = User::connect("schede-a-caldo", directory, log, end)?;
    user.see("aperte")?;
    user.use_usb();

    let sound = format!(
        r#""driver":"virtio-sound-pci","disable-legacy":"on","iommu_platform":true,"audiodev":"{SOUND}","streams":1,"vectors":4"#
    );
    plug_card(&mut user.qmp, SOUND_CARD, PORTS[1], &sound)?;
    wait("Driver audio pronto")?;

    plug_controller(&mut user.qmp)?;
    wait_count("Driver usb pronto", 1)?;
    for device in usb::DEVICES {
        plug(&mut user.qmp, device)?;
    }
    wait_count("0627:0001, tastiera", 1)?;
    wait_count("0627:0001, mouse", 1)?;
    usb::wait_reading(&mut user.qmp, "QEMU HID Mouse", end)?;
    user.use_mouse()?;
    std::thread::sleep(DISCOVERY.saturating_sub(started.elapsed()));
    plug(&mut user.qmp, external::DEVICES[0])?;
    wait("Suono dispositivi.usb-collegato: Played")?;
    wait("Chiavetta: 1000003 byte, scritto da un altro sistema")?;
    std::thread::sleep(SOUND_LENGTH);

    // Con il controller se ne va ciò che vi è collegato.
    unplug(&mut user.qmp, (usb::CONTROLLER, ""))?;
    wait("Dispositivo tolto, driver: usb")?;
    wait_count(" libero", 1)?;
    wait("Chiavetta tolta")?;

    unplug(&mut user.qmp, (SOUND_CARD, ""))?;
    wait("Dispositivo tolto, driver: audio")?;
    wait_count(" libero", 2)?;

    // QEMU elimina il controller dopo che l'alloggiamento è stato spento.
    plug_controller(&mut user.qmp)?;
    wait_count("Driver usb pronto", 2)?;
    for device in usb::DEVICES {
        plug(&mut user.qmp, device)?;
    }
    wait_count("0627:0001, tastiera", 2)?;
    wait_count("0627:0001, mouse", 2)?;
    usb::wait_reading(&mut user.qmp, "QEMU HID Mouse", end)?;
    user.use_keyboard()?;
    user.finish()
}
