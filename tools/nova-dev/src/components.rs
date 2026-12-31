//! Usa i componenti di un'applicazione con mouse, sola tastiera e tocco, nei tre temi, e controlla ciò che mostra.
//!
//! Le azioni e le immagini attese vengono dalla stessa applicazione eseguita su Linux: le scrive
//! `graphics/nova-ui-test`, `script.rs`. Il guasto è in `userland/nova-test-program`, `faulty_screen.rs`. Vanno
//! cambiati insieme.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::check::{POLL_INTERVAL, wait_for};
use crate::interaction::User;
use crate::screen::{Place, save};
use crate::{Error, volume};

/// Angoli arrotondati della finestra, dove si vede ciò che sta dietro.
const CORNER: u32 = 16;
/// Pausa tra due movimenti di un dito, come su uno schermo vero.
const STEP: Duration = Duration::from_millis(20);
/// Pausa tra due tasti: la tastiera virtuale scarta quelli che il driver non ha ancora fatto in tempo a leggere.
const KEY_STEP: Duration = Duration::from_millis(10);

fn expected(directory: &Path) -> PathBuf {
    directory.join("componenti")
}

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = expected(directory);
    let path = path.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_components(&["run", "--", path])
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Componenti pronti", end)?;
    wait_for(log, "Dispositivi di input pronti: 3", end)?;
    let mut user = User::connect("componenti", directory, log, end)?;
    let expected = expected(directory);
    let script = fs::read_to_string(expected.join("azioni.txt"))?;
    let mut window = None;
    for (number, line) in (1..).zip(script.lines()) {
        run(&mut user, &expected, line, &mut window)
            .map_err(|error| format!("azione {number}, \"{line}\": {error}"))?;
    }
    // La macchina può spegnersi prima che QEMU risponda: conta il messaggio.
    let _ = user.keys(&["alt", "f4"]);
    user.wait("Componenti chiusi con 27 voci")
}

fn run(
    user: &mut User<'_>,
    expected: &Path,
    line: &str,
    window: &mut Option<Place>,
) -> Result<(), Error> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["finestra", x, y, width, height] => {
            *window = Some(Place {
                corner: (x.parse()?, y.parse()?),
                size: (width.parse()?, height.parse()?),
            });
            Ok(())
        }
        ["guasto", x, y] => {
            user.point(x.parse()?, y.parse()?)?;
            user.wait_after("Servizio grafico interrotto", "Servizio grafico pronto")
        }
        ["guarda", name] => {
            let place = window.as_ref().ok_or("finestra non indicata")?;
            see(user, expected, name, place)
        }
        words => act(user, words),
    }
}

/// Usa mouse, tastiera e schermo tattile.
pub(crate) fn act(user: &mut User<'_>, words: &[&str]) -> Result<(), Error> {
    match words {
        ["punta", x, y] => user.point(x.parse()?, y.parse()?),
        ["premi"] => user.press(true),
        ["rilascia"] => user.press(false),
        ["premi-destro"] => user.button("right", true),
        ["rilascia-destro"] => user.button("right", false),
        // Verso l'alto per chi ha lo scorrimento naturale.
        [wheel @ ("rotella" | "rotella-su")] => {
            let button = if *wheel == "rotella" {
                "wheel-down"
            } else {
                "wheel-up"
            };
            // Molti scatti insieme riempiono la coda del dispositivo, e QEMU scarta quelli in più.
            thread::sleep(STEP);
            user.button(button, true)?;
            user.button(button, false)
        }
        ["tasti", keys @ ..] => {
            thread::sleep(KEY_STEP);
            user.keys(keys)
        }
        ["dito-giu", x, y] => user.fingers("begin", 1, Some((x.parse()?, y.parse()?))),
        ["dito", x, y] => {
            thread::sleep(STEP);
            user.fingers("update", 1, Some((x.parse()?, y.parse()?)))
        }
        ["dito-su"] => user.fingers("end", 1, None),
        // La prima delle due dita, e quanto è lontana l'altra.
        [action @ ("due-dita-giu" | "due-dita"), x, y, gap] => {
            let kind = if *action == "due-dita" {
                "update"
            } else {
                "begin"
            };
            thread::sleep(STEP);
            let place = Some((x.parse()?, y.parse()?));
            user.fingers_apart(kind, 2, place, gap.parse()?)
        }
        ["due-dita-su"] => user.fingers("end", 2, None),
        _ => Err("azione sconosciuta".into()),
    }
}

/// Attende che la finestra mostri l'immagine attesa.
pub(crate) fn see(
    user: &mut User<'_>,
    expected: &Path,
    name: &str,
    place: &Place,
) -> Result<(), Error> {
    let pixels = fs::read(expected.join(format!("{name}.rgba")))?;
    let end = user.limit();
    loop {
        let found = user.photo()?;
        let result = found.compare_part(place, CORNER, pixels.as_chunks().0);
        if result.is_ok() || Instant::now() >= end {
            let label = if result.is_ok() { name } else { "errata" };
            save(&found, &user.output(label))?;
            return result;
        }
        thread::sleep(POLL_INTERVAL);
    }
}
