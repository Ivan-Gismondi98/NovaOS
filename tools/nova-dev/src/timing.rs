//! Misura quanto impiega NOVA OS a mostrare le finestre, in Full HD e in 4K.
//!
//! I tempi li scrive `userland/nova-windows-test`, `timing.rs`. In emulazione non dicono nulla sulla fluidità: vanno
//! letti con `--kvm`, su un computer reale. Qui si controlla solo che la misura arrivi in fondo.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;
use crate::check::{POLL_INTERVAL, wait_for};
use crate::interaction::{LIMIT, User};
use crate::screen::{Size, Viewer, path};

const SIZES: [(Size, &str); 2] = [((1920, 1080), "Full HD"), ((3840, 2160), "4K")];
/// Punto della barra del titolo da cui si trascina la finestra.
const START: (i64, i64) = (400, 100);
/// Movimenti del mouse, e tempo tra due: più frequenti delle immagini, anche a 144 Hz.
const MOVES: i64 = 300;
const INTERVAL: Duration = Duration::from_millis(5);

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Finestra da misurare pronta", end)?;
    wait_for(log, "Dispositivi di input pronti: 2", end)?;
    let mut user = User::connect("tempi-finestre", directory, log, end)?;
    // Il puntatore compare al centro dello schermo attuale: da qui in poi se ne conosce la posizione.
    user.point(START.0, START.1)?;
    user.see_pointer(true)?;
    let mut viewer = Viewer::connect(&path(directory, 0))?;
    for (count, ((width, height), name)) in (1..).zip(SIZES) {
        viewer.resize((width, height))?;
        user.wait(&format!("Schermo 1: {width}x{height}"))?;
        // Il servizio risponde al tasto dopo aver mostrato la prima immagine.
        user.keys(&["a"])?;
        user.wait_count("Misura avviata", count)?;
        let before = user.photo()?;
        user.press(true)?;
        for step in 1..=MOVES {
            // Avanti e indietro, fino al punto di partenza.
            let distance = (MOVES / 2 - (step - MOVES / 2).abs()) * 2;
            user.point(START.0 + distance, START.1 + distance / 2)?;
            thread::sleep(INTERVAL);
        }
        user.keys(&["b"])?;
        user.wait_count("Finestra spostata: ", count)?;
        // Se il trascinamento non fosse iniziato, la misura riguarderebbe immagini tutte uguali.
        user.point(START.0 + 100, START.1 + 50)?;
        let end = Instant::now() + LIMIT;
        while user.photo()? == before {
            if Instant::now() >= end {
                return Err("la finestra non segue il mouse".into());
            }
            thread::sleep(POLL_INTERVAL);
        }
        user.point(START.0, START.1)?;
        user.press(false)?;
        user.keys(&["c"])?;
        user.wait_count("Finestra ridisegnata: ", 2 * count - 1)?;
        user.keys(&["meta_l", "up"])?;
        user.wait_count("Finestra ingrandita", count)?;
        user.keys(&["c"])?;
        user.wait_count("Finestra ridisegnata: ", 2 * count)?;
        user.keys(&["meta_l", "up"])?;
        let output = String::from_utf8_lossy(&fs::read(log)?).into_owned();
        let lines = output.lines().filter_map(|line| {
            let actions = ["Finestra spostata: ", "Finestra ridisegnata: "];
            let start = actions.iter().find_map(|action| line.find(action))?;
            Some(&line[start..])
        });
        // Tre misure per ogni schermo.
        for line in lines.skip(3 * (count - 1)) {
            println!("{name}. {line}");
        }
    }
    // La macchina può spegnersi prima che QEMU risponda: conta il messaggio.
    let _ = user.keys(&["alt", "f4"]);
    user.wait("Tempi misurati")
}
