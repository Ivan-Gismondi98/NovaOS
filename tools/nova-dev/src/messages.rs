//! Messaggi del kernel sullo schermo: quelli di avvio, poi il motivo di un blocco.
//!
//! Lo schermo si confronta con lo stesso testo disegnato qui da `kernel/nova-boot-screen`.

use std::path::Path;
use std::time::Instant;

use nova_boot_screen::ColorMask;
use nova_boot_screen::text::{MESSAGES, NORMAL, PROBLEM, STOPPED, TITLE, TextScreen};

use crate::Error;
use crate::check::wait_for;
use crate::qmp::{self, Qmp};
use crate::screen::{Screenshot, save, screenshot};

/// Un'immagine di QEMU ha tre byte per punto: qui diventano un numero con il rosso nella parte alta.
const COLORS: [ColorMask; 3] = [
    ColorMask { size: 8, shift: 16 },
    ColorMask { size: 8, shift: 8 },
    ColorMask { size: 8, shift: 0 },
];

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Messaggi sullo schermo", end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    let shown = screenshot(&mut qmp, directory, 0)?;
    save(&shown, &log.with_extension("messaggi.ppm"))?;
    expect(&shown, MESSAGES, TITLE, Some(0))?;
    expect(&shown, "Messaggi sullo schermo", NORMAL, None)?;

    wait_for(log, "motivo di prova", end)?;
    // Il testo compare sulla seriale poco prima che sullo schermo.
    loop {
        let shown = screenshot(&mut qmp, directory, 0)?;
        let result = expect(&shown, STOPPED, TITLE, Some(0))
            .and_then(|()| expect(&shown, "Messaggi sullo schermo", NORMAL, None))
            .and_then(|()| expect(&shown, "motivo di prova", PROBLEM, None));
        if result.is_ok() || Instant::now() >= end {
            save(&shown, &log.with_extension("blocco.ppm"))?;
            result?;
            break;
        }
    }
    // Il kernel è fermo e non può spegnere la macchina.
    qmp.ask(r#"{"execute":"quit"}"#)?;
    Ok(())
}

/// Cerca un testo all'inizio di una riga, o in qualunque riga.
fn expect(found: &Screenshot, text: &str, color: [u8; 3], row: Option<u32>) -> Result<(), Error> {
    let (width, height) = found.size;
    let grid = TextScreen::new(width, height, COLORS);
    let is_at = |row| {
        let mut is_equal = true;
        for (column, character) in (0..).zip(text.chars()) {
            grid.draw((column, row), character, color, |x, y, expected| {
                let start = (y * width + x) as usize * 3;
                let [red, green, blue] =
                    [0, 1, 2].map(|part| u32::from(found.pixels[start + part]));
                is_equal &= red << 16 | green << 8 | blue == expected;
            });
        }
        is_equal
    };
    let is_found = match row {
        Some(row) => is_at(row),
        None => (0..grid.rows).any(is_at),
    };
    if !is_found {
        return Err(format!("testo assente dallo schermo: {text}").into());
    }
    Ok(())
}
