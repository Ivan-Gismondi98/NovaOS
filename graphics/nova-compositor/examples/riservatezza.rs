//! Disegna su Linux le immagini attese dallo scenario `riservatezza`. Le finestre sono quelle di
//! `userland/nova-windows-test/src/sharing.rs`; le azioni sono in `tools/nova-dev/src/sharing.rs`. Vanno
//! cambiati insieme.

mod comune;

use std::path::Path;

use comune::{Desk, Outcome, colors, notes};

/// Scrivania e lettore.
const WINDOWS: [((u32, u32), &str); 2] = [((480, 320), "Scrivania"), ((360, 240), "Lettore")];
const NOTICE: &str = "«Lettore» sta leggendo lo schermo";

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    let mut desk = Desk::new()?;
    desk.open((480, 320), "Scrivania", [notes; 2])?;
    // La seconda posizione è della prima esecuzione del lettore, già finita.
    let first = desk.open((360, 240), "Lettore", [colors; 2])?;
    desk.close(first);
    let reader = desk.open((360, 240), "Lettore", [colors; 2])?;
    desk.save(&output.join("due.bgrx"))?;
    desk.set_pointer(Some((100, 100)))?;
    desk.save(&output.join("puntatore-spostato.bgrx"))?;
    desk.set_pointer(Some((640, 400)))?;
    desk.save(&output.join("due-puntatore.bgrx"))?;
    desk.set_notice(Some(NOTICE))?;
    desk.save(&output.join("avviso-puntatore.bgrx"))?;
    desk.set_pointer(None)?;
    desk.save(&output.join("avviso.bgrx"))?;
    desk.set_notice(None)?;
    desk.windows.toggle_maximized(Desk::key(reader));
    desk.answer(reader, [colors; 2])?;
    desk.save(&output.join("ingrandita.bgrx"))?;

    // Dopo un guasto del servizio i due programmi chiedono la finestra in un ordine qualunque, da cui dipendono le
    // posizioni, e la disegnano in un altro, da cui dipende quale sta davanti.
    for asks_first in [false, true] {
        for is_front in [false, true] {
            let mut desk = Desk::new()?;
            let mut clients = [None; 2];
            for is_reader in [asks_first, !asks_first] {
                let (size, title) = WINDOWS[usize::from(is_reader)];
                clients[usize::from(is_reader)] = Some(desk.ask(size, title)?);
            }
            let position = if asks_first { "prima" } else { "seconda" };
            let depth = if is_front { "davanti" } else { "dietro" };
            for is_reader in [!is_front, is_front] {
                let client = clients[usize::from(is_reader)].ok_or("programma")?;
                let pixel = if is_reader { colors } else { notes };
                desk.answer(client, [pixel; 2])?;
                // Ognuna compare in un'immagine diversa.
                desk.save(&output.join(format!("{position}-{depth}.bgrx")))?;
            }
        }
    }
    Ok(())
}
