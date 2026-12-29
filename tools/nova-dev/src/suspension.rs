//! Sospensione del computer: verifica che QEMU la confermi, poi preme il pulsante che lo risveglia.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;
use crate::check::wait_count;
use crate::input;
use crate::qmp::{self, Qmp};

/// Quanto resta sospeso. La prova nel kernel ne attende almeno 3 secondi interi.
const ASLEEP: Duration = Duration::from_millis(4500);

/// Due sospensioni, chieste dalle prove nel kernel.
pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_count(log, SUSPENDING, 1, end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    for round in 1..=2 {
        wake(&mut qmp, log, round, end)?;
    }
    Ok(())
}

/// Tastiera e mouse PS/2 dopo una sospensione, che riporta il loro controller allo stato iniziale.
pub(crate) fn check_ps2(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_count(log, SUSPENDING, 1, end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    wake(&mut qmp, log, 1, end)?;
    drop(qmp);
    input::check_ps2(directory, log, end)
}

const SUSPENDING: &str = "Sospensione del computer";

/// Attende la sospensione numero `round`, controlla che il computer sia fermo e lo risveglia.
pub(crate) fn wake(qmp: &mut Qmp, log: &Path, round: usize, end: Instant) -> Result<(), Error> {
    wait_count(log, SUSPENDING, round, end)?;
    while !is_suspended(qmp)? {
        if Instant::now() > end {
            return Err("il computer non si è sospeso".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    let length = std::fs::metadata(log)?.len();
    thread::sleep(ASLEEP);
    if !is_suspended(qmp)? || std::fs::metadata(log)?.len() != length {
        return Err("il computer si è risvegliato da solo".into());
    }
    qmp.ask(r#"{"execute":"system_wakeup"}"#)?;
    wait_count(log, "Computer risvegliato", round, end)
}

fn is_suspended(qmp: &mut Qmp) -> Result<bool, Error> {
    let status = qmp.ask(r#"{"execute":"query-status"}"#)?;
    Ok(status.contains("\"suspended\""))
}
