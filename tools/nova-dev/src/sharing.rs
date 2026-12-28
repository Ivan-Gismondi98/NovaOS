//! Usa la macchina virtuale mentre un'applicazione legge lo schermo, provoca i guasti e controlla che le
//! finestre tornino utilizzabili.
//!
//! I programmi sono in `userland/nova-windows-test`, `sharing.rs`, le immagini attese in
//! `graphics/nova-compositor/examples/riservatezza.rs`, i guasti in `userland/nova-test-program`,
//! `faulty_screen.rs` e `faulty_input.rs`. Vanno cambiati insieme.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::check::wait_for;
use crate::interaction::User;
use crate::screen::{Viewer, path};
use crate::windows::Expected;
use crate::{Error, volume};

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = directory.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_windows("riservatezza", &["run", "--", path])
}

/// L'immagine letta dal programma è quella dello schermo, senza avviso e senza puntatore.
fn check_reading(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let sum = Expected::read(directory, "due")?.sum();
    wait_for(log, &format!("Schermo letto: 1280x800, {sum:08x}"), end)
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check_reading(directory, log, end)?;
    let mut user = User::connect("riservatezza", directory, log, end)?;
    user.see("avviso")?;
    user.see("due")?;

    // Il driver dello schermo si interrompe.
    // Il puntatore compare al primo movimento.
    user.point(600, 300)?;
    user.see_pointer(true)?;
    user.point(0, 0)?;
    user.wait("Driver degli schermi perso")?;
    user.keys(&["meta_l", "up"])?;
    user.see("ingrandita")?;
    user.keys(&["meta_l", "up"])?;
    user.see("due")?;

    // Il servizio grafico si interrompe.
    user.point(1279, 0)?;
    user.wait("Lettore: finestra ritrovata")?;
    user.wait("Scrivania: finestra ritrovata")?;
    // Il lettore può aver chiesto la finestra per primo o per secondo, e averla disegnata prima o dopo.
    let returned = [
        "prima-davanti",
        "prima-dietro",
        "seconda-davanti",
        "seconda-dietro",
    ];
    if user.see_one_of(&returned)?.ends_with("dietro") {
        user.keys(&["alt", "tab"])?;
    }
    user.keys(&["c"])?;
    user.wait("Schermo letto di nuovo")?;

    // Il driver della tastiera si interrompe con un tasto premuto.
    user.keys(&["f12"])?;
    user.wait_after(
        "Dispositivo di input perso",
        "Dispositivi di input pronti: 2",
    )?;
    user.keys(&["a"])?;
    user.wait("Lettore: scritto a")?;
    close(&mut user)
}

/// Il secondo schermo è a destra del primo e mostra tutto ingrandito del 50%.
pub(crate) fn check_two_screens(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    const SECOND: (u32, u32) = (1600, 1000);
    const THIRD: (u32, u32) = (1024, 768);
    const LARGE: (u32, u32) = (3840, 2160);
    check_reading(directory, log, end)?;
    let mut user = User::connect("due-schermi", directory, log, end)?;
    let mut second = Viewer::connect(&path(directory, 1))?;
    second.resize(SECOND)?;
    user.wait("Schermo 2: 1600x1000")?;
    user.see("due")?;
    user.see_second("secondo-vuoto", SECOND)?;
    // QEMU unisce le due richieste, e avvisa di un cambiamento quando le dimensioni sono di nuovo le stesse.
    second.resize(THIRD)?;
    second.resize(SECOND)?;
    // Il suo avviso parte dopo un secondo.
    thread::sleep(Duration::from_secs(2));
    if fs::read_to_string(log)?.contains("Driver degli schermi perso") {
        return Err("un avviso senza cambiamenti ha interrotto gli schermi".into());
    }

    // Metà su uno schermo e metà sull'altro, poi del tutto sul secondo.
    user.drag((640, 345), (1290, 225))?;
    user.see("primo-a-cavallo")?;
    user.see_second("secondo-a-cavallo", SECOND)?;
    user.drag((1290, 225), (1640, 145))?;
    user.see("sola-scrivania")?;
    user.see_second("secondo-lettore", SECOND)?;

    // Scollegato lo schermo, la finestra torna sul primo.
    second.resize((0, 0))?;
    user.see("ritornata-sul-primo")?;
    // Uno che non sta nella memoria resta spento, e l'altro continua a funzionare.
    second.resize((8192, 8192))?;
    user.wait("Schermo 2 non usato")?;
    user.see("ritornata-sul-primo")?;
    // Un altro schermo al suo posto.
    second.resize(THIRD)?;
    user.wait("Schermo 2: 1024x768")?;
    user.see_second("terzo-vuoto", THIRD)?;
    // Due schermi 4K stanno nella memoria del servizio, anche se cambiano uno dopo l'altro.
    second.resize(LARGE)?;
    user.wait("Schermo 2: 3840x2160")?;
    // QEMU ignora la richiesta se il collegamento si chiude prima che l'abbia letta.
    let mut first = Viewer::connect(&path(directory, 0))?;
    first.resize(LARGE)?;
    user.wait_after("Schermo 1: 3840x2160", "Schermi in uso: 2")?;
    close(&mut user)
}

/// Sullo schermo del firmware il puntatore fa parte dell'immagine.
pub(crate) fn check_firmware(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check_reading(directory, log, end)?;
    let mut user = User::connect("finestre-firmware", directory, log, end)?;
    // Il puntatore compare al primo movimento, e finisce al centro.
    user.point(600, 300)?;
    user.point(640, 400)?;
    user.see("avviso-puntatore")?;
    user.see("due-puntatore")?;
    user.point(100, 100)?;
    user.see("puntatore-spostato")?;
    close(&mut user)
}

fn close(user: &mut User<'_>) -> Result<(), Error> {
    // La macchina può spegnersi prima che QEMU risponda: conta il messaggio.
    let _ = user.keys(&["alt", "f4"]);
    user.wait("Lettore finito")
}
