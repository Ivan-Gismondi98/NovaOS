//! Controllo delle finestre mostrate dal servizio grafico, mentre la macchina virtuale è accesa.
//!
//! Dopo ogni messaggio di `userland/nova-windows-test`, `session.rs`, lo schermo deve essere uguale a quello
//! che lo stesso codice disegna su Linux.

use std::path::Path;
use std::time::Instant;
use std::{fs, thread};

use crate::check::{POLL_INTERVAL, wait_for};
use crate::qmp::{self, Qmp};
use crate::screen::{Size, compare, save, screenshot};
use crate::{Error, volume};

const SCREEN: Size = (1280, 800);
/// Messaggi e immagini attese.
const STEPS: [(&str, &str); 6] = [
    ("Due finestre mostrate", "due"),
    ("Programma interrotto", "due"),
    ("Richieste errate rifiutate", "due"),
    ("Programmi invadenti chiusi", "due"),
    ("Zona aggiornata", "modificata"),
    ("Finestre chiuse", "vuoto"),
];

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = directory.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_windows(&["run", "--", path])
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let mut qmp = None;
    for (message, name) in STEPS {
        wait_for(log, message, end)?;
        let qmp = match &mut qmp {
            Some(qmp) => qmp,
            None => qmp.insert(Qmp::connect(&qmp::path(directory))?),
        };
        let expected = fs::read(directory.join(format!("{name}.bgrx")))?;
        let pixels = expected.as_chunks().0;
        let expected = |x: u32, y: u32| pixels[(y * SCREEN.0 + x) as usize];
        loop {
            let found = screenshot(qmp, directory, 0)?;
            let Err(error) = compare(&found, SCREEN, &expected) else {
                save(
                    &found,
                    &log.with_file_name(format!("nova-finestre-{name}.ppm")),
                )?;
                break;
            };
            // Il servizio può non aver ancora mostrato l'ultima immagine. Se i passi proseguono è un errore.
            let next = STEPS
                .iter()
                .skip_while(|(other, _)| *other != message)
                .nth(1);
            let output = fs::read(log)?;
            let output = String::from_utf8_lossy(&output);
            if Instant::now() >= end
                || output.contains("Finestre provate")
                || next.is_some_and(|(next, _)| output.contains(next))
            {
                save(&found, &log.with_file_name("nova-finestre-errata.ppm"))?;
                return Err(format!("dopo \"{message}\": {error}").into());
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
    Ok(())
}
