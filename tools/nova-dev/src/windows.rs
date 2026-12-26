//! Controllo delle finestre mostrate dal servizio grafico, mentre la macchina virtuale è accesa.
//!
//! Dopo ogni messaggio di `userland/nova-windows-test`, `session.rs`, lo schermo deve essere uguale a quello
//! che lo stesso codice disegna su Linux.

use std::path::Path;
use std::time::Instant;
use std::{fs, thread};

use crate::check::{POLL_INTERVAL, wait_for};
use crate::qmp::{self, Qmp};
use crate::screen::{Screenshot, Size, compare, save, screenshot};
use crate::{Error, volume};

pub(crate) const SCREEN: Size = (1280, 800);
/// Messaggi e immagini attese.
const STEPS: [(&str, &str); 6] = [
    ("Due finestre mostrate", "due"),
    ("Programma interrotto", "due"),
    ("Richieste errate rifiutate", "due"),
    ("Programmi invadenti chiusi", "due"),
    ("Zona aggiornata", "modificata"),
    ("Finestre chiuse", "vuoto"),
];

/// Immagine attesa, disegnata su Linux.
pub(crate) struct Expected(Vec<u8>);

impl Expected {
    pub(crate) fn read(directory: &Path, name: &str) -> Result<Self, Error> {
        Ok(Self(fs::read(directory.join(format!("{name}.bgrx")))?))
    }

    /// Somma dei pixel come la calcola `userland/nova-windows-test`, `sharing.rs`.
    pub(crate) fn sum(&self) -> u32 {
        let pixels = self.0.as_chunks().0.iter();
        pixels.fold(0, |sum: u32, [blue, green, red, _]| {
            let value = u32::from_le_bytes([*red, *green, *blue, 255]);
            sum.rotate_left(5).wrapping_add(value)
        })
    }

    pub(crate) fn compare(&self, found: &Screenshot) -> Result<(), Error> {
        self.compare_size(found, SCREEN)
    }

    /// Come [`Self::compare`], per uno schermo di altre dimensioni.
    pub(crate) fn compare_size(&self, found: &Screenshot, size: Size) -> Result<(), Error> {
        let pixels = self.0.as_chunks().0;
        if pixels.len() != (size.0 * size.1) as usize {
            return Err("immagine attesa di dimensioni diverse".into());
        }
        compare(found, size, &|x, y| pixels[(y * size.0 + x) as usize])
    }
}

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = directory.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_windows("schermate", &["run", "--", path])
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let mut qmp = None;
    for (message, name) in STEPS {
        wait_for(log, message, end)?;
        let qmp = match &mut qmp {
            Some(qmp) => qmp,
            None => qmp.insert(Qmp::connect(&qmp::path(directory))?),
        };
        let expected = Expected::read(directory, name)?;
        loop {
            let found = screenshot(qmp, directory, 0)?;
            let Err(error) = expected.compare(&found) else {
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
