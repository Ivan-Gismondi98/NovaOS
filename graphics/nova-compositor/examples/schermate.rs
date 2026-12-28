//! Disegna su Linux le immagini attese dallo scenario `finestre`, con lo stesso codice del servizio
//! grafico. Finestre e colori sono anche in `userland/nova-windows-test/src/application.rs`: vanno
//! cambiati insieme.

mod comune;

use std::path::Path;

use comune::{Desk, Outcome, WINDOW, colors, notes};
use nova_display_protocol::{Image, Request, Size};

fn updated_notes(x: u32, y: u32) -> [u8; 4] {
    if (40..160).contains(&x) && (60..140).contains(&y) {
        [20, 120, 220, 255]
    } else {
        notes(x, y)
    }
}

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    let mut desk = Desk::in_session()?;
    desk.save(&output.join("vuoto.bgrx"))?;
    let size = (480, 320);
    let first = desk.open(size, "Appunti", [notes, updated_notes])?;
    desk.save(&output.join("prima.bgrx"))?;
    let second = desk.open((360, 240), "Colori e trasparenze", [colors; 2])?;
    desk.save(&output.join("due.bgrx"))?;
    let size = Size::new(size.0, size.1).ok_or("dimensioni")?;
    desk.present(first, Image::Second, size)?;
    desk.save(&output.join("modificata.bgrx"))?;
    for client in [first, second] {
        desk.request(client, &Request::Close(WINDOW))?;
    }
    Ok(())
}
