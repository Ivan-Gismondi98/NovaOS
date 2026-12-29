//! Lo stesso giro dell'applicazione con mouse, sola tastiera e tocco. Ogni giro aggiunge una voce, scorre
//! l'elenco, usa menu, cursore e interruttore, ed elimina una voce dopo la domanda.

use nova_ui::core::Point;

use crate::script::{Outcome, Press, Script};
use crate::{
    ACTIONS, ADD, CONFIRM, CONTRAST, DUPLICATE, ITEM, LIST, NAME, REMOVE, SORT, TEXT_SIZE, THEME,
};

/// Punto della finestra senza componenti.
const NOWHERE: (f32, f32) = (20.0, 500.0);

/// Il testo si scrive comunque con la tastiera.
pub fn mouse(script: &mut Script, next_theme: u32) -> Outcome {
    script.click(NAME)?;
    script.write("Zucca")?;
    script.click(ADD)?;
    script.click(CONTRAST)?;
    script.click(CONTRAST)?;

    let list = script.rect(LIST)?;
    let middle = list.center();
    script.point(middle.x.floor(), middle.y.floor())?;
    script.wheel(3)?;
    // La barra di scorrimento, trascinata fino in fondo.
    let bar = list.right() - 6.0;
    let end = Point {
        x: bar,
        y: list.bottom() - 2.0,
    };
    script.drag(
        Point {
            x: bar,
            y: middle.y.floor(),
        },
        end,
    )?;
    let last = script.app.items().len() as u32 - 1;
    script.click(ITEM.item(last))?;

    script.click(ACTIONS)?;
    script.click(DUPLICATE)?;
    slide(script, 0.5, |script, from, to| script.drag(from, to))?;
    script.look("mouse-testo-grande")?;
    slide(script, 0.0, |script, from, to| script.drag(from, to))?;

    script.click(ACTIONS)?;
    script.click(SORT)?;
    script.click(ACTIONS)?;
    script.look("mouse-menu")?;
    script.click(REMOVE)?;
    script.look("mouse-domanda")?;
    script.click(CONFIRM)?;
    script.click(THEME.item(next_theme))?;
    script.point(NOWHERE.0, NOWHERE.1)?;
    script.look("mouse")
}

pub fn keyboard(script: &mut Script, next_theme: u32) -> Outcome {
    script.focus_on(NAME, false)?;
    script.write("Kiwi")?;
    // Ctrl+Z annulla solo ciò che si è scritto dopo aver spostato il cursore, Ctrl+Y lo rimette.
    script.press(Press::Home)?;
    script.write("x")?;
    for letter in ['z', 'y', 'z'] {
        script.press(Press::Control(letter))?;
    }
    script.press(Press::Enter)?;
    script.focus_on(CONTRAST, true)?;
    script.press(Press::Enter)?;
    script.look("tastiera-contrasto")?;
    script.press(Press::Enter)?;

    script.focus_on(ITEM.item(0), false)?;
    for _ in 0..12 {
        script.press(Press::Down)?;
    }
    script.press(Press::Enter)?;
    script.press(Press::Control('d'))?;

    script.focus_on(ACTIONS, true)?;
    script.press(Press::Enter)?;
    script.press(Press::Down)?;
    script.look("tastiera-menu")?;
    script.press(Press::Enter)?;

    script.focus_on(TEXT_SIZE, true)?;
    script.press(Press::Right)?;
    script.press(Press::Right)?;
    script.press(Press::Home)?;
    script.press(Press::Delete)?;
    // Il focus parte da Annulla.
    script.press(Press::Tab)?;
    script.look("tastiera-domanda")?;
    script.press(Press::Enter)?;
    script.focus_on(THEME.item(next_theme), true)?;
    script.press(Press::Enter)?;
    script.look("tastiera")
}

/// Il testo si scrive comunque con la tastiera.
pub fn touch(script: &mut Script, next_theme: u32) -> Outcome {
    script.hide_pointer();
    script.tap(NAME)?;
    script.write("Ananas")?;
    script.tap(ADD)?;

    let list = script.rect(LIST)?;
    let x = list.center().x.floor();
    let (top, bottom) = (list.y + 20.0, list.bottom() - 20.0);
    script.swipe(Point { x, y: bottom }, Point { x, y: top }, 6)?;
    script.look("tocco-scorso")?;
    script.tap(ITEM.item(9))?;
    script.tap(CONTRAST)?;
    script.tap(CONTRAST)?;
    slide(script, 0.25, |script, from, to| script.swipe(from, to, 4))?;
    slide(script, 0.0, |script, from, to| script.swipe(from, to, 4))?;

    script.tap(ACTIONS)?;
    script.tap(DUPLICATE)?;
    script.tap(ACTIONS)?;
    script.tap(SORT)?;
    script.tap(ACTIONS)?;
    script.tap(REMOVE)?;
    script.tap(CONFIRM)?;
    script.tap(THEME.item(next_theme))?;
    script.look("tocco")
}

/// Porta il cursore della dimensione del testo a una parte della sua corsa.
fn slide(
    script: &mut Script,
    share: f32,
    mut drag: impl FnMut(&mut Script, Point, Point) -> Outcome,
) -> Outcome {
    let rect = script.rect(TEXT_SIZE)?;
    let track = rect.width - 60.0;
    let y = rect.y + 12.0;
    let from = Point {
        x: rect.x + 12.0,
        y,
    };
    // Un poco oltre l'inizio, per arrivarci di sicuro.
    let x = if share > 0.0 {
        rect.x + 8.0 + (track * share).round()
    } else {
        rect.x
    };
    drag(script, from, Point { x, y })
}
