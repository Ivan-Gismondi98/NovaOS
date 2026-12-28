//! Schede autorizzate in modo permanente: riconosciute all'avvio e quando si ricollegano, revocate anche mentre un disco
//! si sta usando.
//!
//! Il programma che le autorizza è `userland/nova-windows-test`, `known_cards.rs`.

use std::path::Path;
use std::time::Instant;

use crate::Error;
use crate::check::{wait_count, wait_for};
use crate::hotplug::plug_card;
use crate::qmp::{self, Qmp};
use crate::usb::{self, unplug};
use crate::{disk, external};

/// Porta della scheda di rete, poi una vuota.
pub(crate) const PORTS: [u32; 2] = [10, 11];
pub(crate) const NETWORK: &str = "rete0";
const CARD: &str = "rete";
const DISK: &str = "disco";
/// Ultimo byte degli indirizzi di due schede uguali.
const FIRST: u8 = 0x56;
const SECOND: u8 = 0x57;

/// Elenco trovato all'avvio: la scheda di rete, e una che non è collegata.
pub(crate) const LIST: &str = "nova-schede 1\n\
                               525400ffff4e4f56 1766000000 8086:10d3:02.00\n\
                               0000000000000007 0 1af4:1041:02.00\n";

/// Scheda di rete presente all'avvio. QEMU ne ricava il numero di serie dall'indirizzo.
pub(crate) fn network_card() -> String {
    let port = PORTS[0];
    format!(
        "e1000e,id={CARD},bus=port{port},netdev={NETWORK},mac=52:54:00:4e:4f:{FIRST:02x},romfile="
    )
}

fn plug_network(qmp: &mut Qmp, last: u8) -> Result<(), Error> {
    let card = format!(
        r#""driver":"e1000e","netdev":"{NETWORK}","mac":"52:54:00:4e:4f:{last:02x}","romfile":"""#
    );
    plug_card(qmp, CARD, PORTS[0], &card)
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Schede presenti all'avvio riconosciute", end)?;
    wait_for(log, "Scheda autorizzata sempre", end)?;
    // Presente all'avvio, dopo la revoca e la nuova autorizzazione.
    wait_count(log, "Driver rete pronto", 2, end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    unplug(&mut qmp, (CARD, ""))?;
    wait_count(log, " libero", 1, end)?;
    plug_network(&mut qmp, FIRST)?;
    wait_for(log, "Scheda ricollegata riconosciuta", end)?;
    wait_count(log, "Driver rete pronto", 3, end)?;
    unplug(&mut qmp, (CARD, ""))?;
    wait_count(log, " libero", 2, end)?;
    plug_network(&mut qmp, SECOND)?;
    wait_for(log, "Scheda diversa in attesa", end)?;

    let card = r#""driver":"nvme","serial":"esterno","drive":"esterno0""#;
    plug_card(&mut qmp, DISK, PORTS[1], card)?;
    wait_for(log, "Disco da rallentare", end)?;
    disk::set_speed(&mut qmp, DISK, 1)?;
    wait_for(log, "Scheda fermata", end)?;
    disk::set_speed(&mut qmp, DISK, 0)?;

    unplug(&mut qmp, (DISK, ""))?;
    wait_count(log, " libero", 3, end)?;
    plug_card(
        &mut qmp,
        usb::CONTROLLER,
        PORTS[1],
        r#""driver":"qemu-xhci""#,
    )?;
    wait_for(log, "Controller autorizzato", end)?;
    // Un altro disco: QEMU lascia quello di prima solo più tardi.
    usb::plug(&mut qmp, ("chiavetta", "usb-storage,drive=esterno2"))?;
    wait_for(log, "Schede ricordate provate", end)
}

/// Contenuto lasciato sul disco e nell'elenco.
pub(crate) fn check_result(directory: &Path) -> Result<(), Error> {
    external::check_interrupted(directory)?;
    crate::volume::check_known_cards(directory)
}
