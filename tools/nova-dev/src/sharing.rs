//! Usa la macchina virtuale mentre un'applicazione legge lo schermo, provoca i guasti e controlla che le
//! finestre tornino utilizzabili.
//!
//! I programmi sono in `userland/nova-windows-test`, `sharing.rs`, le immagini attese in
//! `graphics/nova-compositor/examples/riservatezza.rs`, i guasti in `userland/nova-test-program`,
//! `faulty_screen.rs` e `faulty_input.rs`. Vanno cambiati insieme.

use std::path::Path;
use std::time::Instant;

use crate::check::wait_for;
use crate::interaction::User;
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
