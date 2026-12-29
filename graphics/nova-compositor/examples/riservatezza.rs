//! Disegna su Linux le immagini attese dallo scenario `riservatezza`. Le finestre sono quelle di
//! `userland/nova-windows-test/src/sharing.rs`; le azioni sono in `tools/nova-dev/src/sharing.rs`. Vanno
//! cambiati insieme.

mod comune;

use std::path::Path;
use std::time::Duration;

use comune::{Desk, Outcome, colors, notes};
use nova_display_protocol::Point;

/// Scrivania e lettore.
const WINDOWS: [((u32, u32), &str); 2] = [((480, 320), "Scrivania"), ((360, 240), "Lettore")];
/// Schermi collegati alla destra del primo, uno per volta.
const SECOND: (u32, u32) = (1600, 1000);
const THIRD: (u32, u32) = (1024, 768);
const NOTICE: &str = "«Lettore» sta leggendo lo schermo";

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    let mut desk = Desk::in_session()?;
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
    // Il puntatore è nell'angolo dello schermo, dove arriva il pulsante di chiusura.
    desk.windows.pointer_moved(Point::default(), Duration::ZERO);
    desk.windows.toggle_maximized(Desk::key(reader));
    desk.answer(reader, [colors; 2])?;
    desk.save(&output.join("ingrandita.bgrx"))?;

    // Due schermi. La finestra che ne cambia uno va ridisegnata nelle nuove dimensioni.
    let mut desk = Desk::in_session()?;
    desk.open(WINDOWS[0].0, WINDOWS[0].1, [notes; 2])?;
    let first = desk.open(WINDOWS[1].0, WINDOWS[1].1, [colors; 2])?;
    desk.close(first);
    let reader = desk.open(WINDOWS[1].0, WINDOWS[1].1, [colors; 2])?;
    desk.set_screens(&[SECOND]);
    desk.save(&output.join("due-con-secondo.bgrx"))?;
    desk.write(1, &output.join("secondo-vuoto.bgrx"))?;
    desk.windows.move_by(Desk::key(reader), 650, -120);
    desk.settle(reader, [colors; 2])?;
    desk.save(&output.join("primo-a-cavallo.bgrx"))?;
    desk.write(1, &output.join("secondo-a-cavallo.bgrx"))?;
    desk.windows.move_by(Desk::key(reader), 350, -80);
    desk.settle(reader, [colors; 2])?;
    desk.save(&output.join("sola-scrivania.bgrx"))?;
    desk.write(1, &output.join("secondo-lettore.bgrx"))?;
    desk.set_screens(&[]);
    desk.settle(reader, [colors; 2])?;
    desk.save(&output.join("ritornata-sul-primo.bgrx"))?;
    desk.set_screens(&[THIRD]);
    desk.save(&output.join("ritornata-con-terzo.bgrx"))?;
    desk.write(1, &output.join("terzo-vuoto.bgrx"))?;

    // Dopo un guasto del servizio i due programmi chiedono la finestra in un ordine qualunque, da cui dipendono le
    // posizioni, e la disegnano in un altro, da cui dipende quale sta davanti.
    for asks_first in [false, true] {
        for is_front in [false, true] {
            let mut desk = Desk::in_session()?;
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
