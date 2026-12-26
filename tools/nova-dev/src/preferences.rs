//! Controlla che finestre, cornici e sfondo seguano le preferenze, e riavvia il computer durante un salvataggio.
//!
//! I messaggi sono di `graphics/nova-ui-test`, `program.rs`, e le immagini attese di `examples/preferenze.rs`. Vanno
//! cambiati insieme.

use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, thread};

use crate::check::{POLL_INTERVAL, wait_for};
use crate::qmp::{self, Qmp};
use crate::screen::{Place, save, screenshot};
use crate::windows::SCREEN;
use crate::{Error, volume};

/// Tempo concesso per mostrare l'immagine attesa: la prova prosegue dopo una breve pausa.
const LIMIT: Duration = Duration::from_secs(3);
/// Salvataggi già in corso quando il computer si riavvia.
const BUSY: Duration = Duration::from_millis(400);
/// Dopo questo messaggio il computer si riavvia senza preavviso.
const RESET: &str = "Salvataggi continui";
/// Messaggi e immagini attese.
const STEPS: [(&str, &str); 7] = [
    ("Aspetto iniziale", "iniziale"),
    ("Aspetto leggibile", "leggibile"),
    ("Cambiamenti rifiutati", "leggibile"),
    ("Servizio interrotto", "leggibile"),
    ("Aspetto scuro", "scuro"),
    ("Anna ha i valori iniziali", "iniziale"),
    ("Dopo il riavvio mario ritrova il suo aspetto", "scuro"),
];
const GUEST: (&str, &str) = ("L'ospite ha i valori iniziali", "iniziale");

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = directory.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_preferences(&["run", "--", path])
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, STEPS[0].0, end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    for (message, name) in STEPS.into_iter().chain([GUEST]) {
        wait_for(log, message, end)?;
        see(&mut qmp, directory, log, name)
            .map_err(|error| format!("dopo \"{}\": {error}", message))?;
        if name == "iniziale" && message.starts_with("Anna") {
            wait_for(log, RESET, end)?;
            thread::sleep(BUSY);
            qmp.ask(r#"{"execute":"system_reset"}"#)?;
        }
    }
    Ok(())
}

fn see(qmp: &mut Qmp, directory: &Path, log: &Path, name: &str) -> Result<(), Error> {
    let mut expected = fs::read(directory.join(format!("{name}.bgrx")))?;
    for pixel in expected.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let whole = Place {
        corner: (0, 0),
        size: SCREEN,
    };
    let end = Instant::now() + LIMIT;
    loop {
        let found = screenshot(qmp, directory, 0)?;
        let result = found.compare_part(&whole, 0, expected.as_chunks().0);
        if result.is_ok() || Instant::now() >= end {
            let label = if result.is_ok() { name } else { "errata" };
            save(
                &found,
                &log.with_file_name(format!("nova-preferenze-{label}.ppm")),
            )?;
            return result;
        }
        thread::sleep(POLL_INTERVAL);
    }
}
