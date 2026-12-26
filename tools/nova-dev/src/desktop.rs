//! Usa la scrivania come una persona, con mouse, tastiera e tocco, e controlla ciò che mostra.
//!
//! Le azioni e le immagini attese vengono dalla stessa scrivania eseguita su Linux: le scrive
//! `graphics/nova-desktop-test`, `examples/scrivania.rs`. I messaggi sono di `src/program.rs`. Vanno cambiati insieme.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

use crate::check::{POLL_INTERVAL, wait_for};
use crate::interaction::User;
use crate::screen::{Place, save};
use crate::windows::SCREEN;
use crate::{Error, components, volume};

/// L'ora parte dall'accensione, così la barra è prevedibile.
pub(crate) const CLOCK: &str = "base=2026-12-26T10:30:00,clock=vm";

type Pixels = Vec<[u8; 4]>;

/// Parte della barra che cambia ogni minuto.
struct Clock {
    left: usize,
    width: usize,
    /// Una per minuto.
    images: Vec<Pixels>,
}

fn expected(directory: &Path) -> PathBuf {
    directory.join("scrivania")
}

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = expected(directory);
    let path = path.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_desktop(&["run", "--", path])
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Dispositivi di input pronti: 3", end)?;
    let expected = expected(directory);
    let actions = fs::read_to_string(expected.join("azioni.txt"))?;
    let first = actions.lines().next().and_then(message);
    wait_for(log, first.ok_or("azioni assenti")?, end)?;
    let mut user = User::connect("scrivania", directory, log, end)?;
    let mut clock = None;
    for (number, line) in (1..).zip(actions.lines()) {
        run(&mut user, &expected, line, &mut clock)
            .map_err(|error| format!("azione {number}, \"{line}\": {error}"))?;
    }
    Ok(())
}

fn message(line: &str) -> Option<&str> {
    line.strip_prefix("attendi ")
}

fn run(
    user: &mut User<'_>,
    expected: &Path,
    line: &str,
    clock: &mut Option<Clock>,
) -> Result<(), Error> {
    if let Some(message) = message(line) {
        return user.wait(message);
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["orologio", name, count, left, "0", width, _] => {
            let count: usize = count.parse()?;
            let images = (0..count)
                .map(|minute| read(&expected.join(format!("orologio-{name}-{minute}.bgrx"))));
            *clock = Some(Clock {
                left: left.parse()?,
                width: width.parse()?,
                images: images.collect::<Result<_, _>>()?,
            });
            Ok(())
        }
        ["guarda", name] => {
            let clock = clock.as_ref().ok_or("orologio non indicato")?;
            see(user, expected, name, Some(clock))
        }
        // Mentre la scrivania non c'è manca anche la barra.
        ["guarda-senza-barra", name] => see(user, expected, name, None),
        words => components::act(user, words),
    }
}

/// Pixel nell'ordine rosso, verde e blu.
fn read(path: &Path) -> Result<Pixels, Error> {
    let mut pixels = fs::read(path)?.as_chunks().0.to_vec();
    for pixel in &mut pixels {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

/// Attende l'immagine indicata, con l'ora di uno dei minuti possibili se c'è l'orologio.
fn see(
    user: &mut User<'_>,
    expected: &Path,
    name: &str,
    clock: Option<&Clock>,
) -> Result<(), Error> {
    let picture = read(&expected.join(format!("{name}.bgrx")))?;
    let pictures: Vec<Pixels> = match clock {
        Some(clock) => {
            let minutes = clock.images.iter();
            minutes
                .map(|image| with_clock(&picture, clock, image))
                .collect()
        }
        None => vec![picture],
    };
    let whole = Place {
        corner: (0, 0),
        size: SCREEN,
    };
    let end = user.limit();
    loop {
        let found = user.photo()?;
        let mut results = pictures
            .iter()
            .map(|pixels| found.compare_part(&whole, 0, pixels));
        let mut result = results.next().ok_or("nessuna immagine")?;
        for other in results {
            if result.is_ok() {
                break;
            }
            result = other;
        }
        if result.is_ok() || Instant::now() >= end {
            let label = if result.is_ok() { name } else { "errata" };
            save(&found, &user.output(label))?;
            return result;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn with_clock(picture: &[[u8; 4]], clock: &Clock, image: &[[u8; 4]]) -> Pixels {
    let mut pixels = picture.to_vec();
    for (y, row) in image.chunks(clock.width).enumerate() {
        let start = y * SCREEN.0 as usize + clock.left;
        pixels[start..start + clock.width].copy_from_slice(row);
    }
    pixels
}
