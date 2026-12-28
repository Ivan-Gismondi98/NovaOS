//! Disegna su Linux le immagini attese dallo scenario `interazione`. Le finestre sono quelle di
//! `userland/nova-windows-test/src/interaction.rs`; le azioni dell'utente sono in
//! `tools/nova-dev/src/interaction.rs`, qui se ne ripete solo l'effetto. Vanno cambiati insieme.

mod comune;

use std::path::Path;
use std::time::Duration;

use comune::{Desk, Outcome, colors, notes};
use nova_compositor::draw_cursor;
use nova_display_protocol::{Cursor, Phase, Point, Scale};
use nova_window_manager::Bounds;

const TEXT: Bounds = Bounds::new(400, 259, 480, 320);
const COLORS: Bounds = Bounds::new(492, 331, 360, 240);

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    let mut desk = Desk::in_session()?;
    let cursors = [
        (Cursor::Arrow, "freccia"),
        (Cursor::ResizeFalling, "angolo"),
        (Cursor::Text, "testo"),
    ];
    for (cursor, name) in cursors {
        let scale = Scale::new(100).ok_or("ingrandimento")?;
        let image = draw_cursor(cursor, scale, &mut desk.painter)?.ok_or("puntatore")?;
        let mut data = vec![image.spot.0 as u8, image.spot.1 as u8];
        data.extend(image.pixels);
        std::fs::write(output.join(format!("{name}.rgba")), data)?;
    }
    desk.save(&output.join("vuoto.bgrx"))?;
    let text = desk.open((480, 320), "Testo", [notes; 2])?;
    desk.save(&output.join("prima.bgrx"))?;
    let second = desk.open((360, 240), "Colori", [colors; 2])?;
    desk.save(&output.join("aperte.bgrx"))?;
    let (text_key, colors_key) = (Desk::key(text), Desk::key(second));
    // Le posizioni da cui partono le azioni.
    for (key, expected) in [(text_key, TEXT), (colors_key, COLORS)] {
        let window = desk.windows.window(key).ok_or("finestra")?;
        if window.content_bounds() != expected {
            return Err(format!("{:?} invece di {expected:?}", window.content_bounds()).into());
        }
    }

    // Mouse.
    desk.windows.focus(text_key);
    desk.windows.move_by(text_key, -300, -150);
    desk.save(&output.join("spostata.bgrx"))?;
    desk.windows.resize_by(text_key, 60, 40);
    desk.answer(text, [notes; 2])?;
    desk.save(&output.join("ridimensionata.bgrx"))?;
    desk.windows.toggle_maximized(text_key);
    desk.answer(text, [notes; 2])?;
    desk.save(&output.join("ingrandita.bgrx"))?;
    desk.windows.toggle_maximized(text_key);
    desk.answer(text, [notes; 2])?;
    desk.save(&output.join("ritornata.bgrx"))?;

    // Tastiera.
    desk.windows.focus(colors_key);
    desk.windows.move_by(colors_key, 49, 0);
    desk.windows.resize_by(colors_key, 0, 16);
    desk.answer(second, [colors; 2])?;
    desk.save(&output.join("da-tastiera.bgrx"))?;

    // Tocco.
    desk.windows.move_by(colors_key, 100, 80);
    // Dopo un tocco i simboli dei pulsanti restano visibili.
    for phase in [Phase::Down, Phase::Up] {
        desk.windows.touch(1, phase, Point::default());
        desk.windows.touch_frame(Duration::ZERO);
    }
    desk.save(&output.join("toccata.bgrx"))?;
    Ok(())
}
