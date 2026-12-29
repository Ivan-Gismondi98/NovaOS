//! La finestra del programma di prova per Linux: ciò che `compat/nova-linux-test` mostra in risposta agli stessi eventi.

#[path = "../../../../compat/nova-linux-test/src/drawing.rs"]
mod drawing;

use nova_display_protocol::{Button, EventKind, Modifiers, Phase, Point};

use drawing::{DRAGGED, Drawing, MENU, SHIFT, TEXT};
pub(crate) use drawing::{MINIMUM, SIZE};

const BACKSPACE: u16 = 0x2a;
const ESCAPE: u16 = 0x29;
const COPY: u16 = 0x06;
const PASTE: u16 = 0x19;

#[derive(Default)]
pub(crate) struct Foreign {
    drawing: Drawing,
    /// Angolo del menu aperto.
    menu: Option<(i32, i32)>,
    pointer: (i32, i32),
    copied: String,
    /// L'utente sta trascinando il testo.
    is_dragging: bool,
    size: (i32, i32),
}

/// Il punto sta nel rettangolo, e dove.
fn within([left, top, width, height]: [i32; 4], x: i32, y: i32) -> Option<(i32, i32)> {
    let (x, y) = (x - left, y - top);
    ((0..width).contains(&x) && (0..height).contains(&y)).then_some((x, y))
}

impl Foreign {
    pub(crate) fn handle(&mut self, event: EventKind) {
        match event {
            EventKind::Configured(configuration) => {
                let size = configuration.size;
                self.size = (size.width() as i32, size.height() as i32);
            }
            EventKind::PointerMoved { position, .. } => self.point(position),
            EventKind::PointerButton {
                button,
                is_pressed: true,
                ..
            } => self.press(button),
            EventKind::PointerButton {
                is_pressed: false, ..
            }
            | EventKind::Touch {
                phase: Phase::Up, ..
            } => self.release(),
            EventKind::Touch {
                phase: Phase::Moved,
                position,
                ..
            } => self.point(position),
            EventKind::Key {
                code: ESCAPE,
                is_pressed: true,
                ..
            } => self.is_dragging = false,
            // Il programma non conosce il tocco: vale come il puntatore.
            EventKind::Touch {
                phase: Phase::Down,
                position,
                ..
            } => {
                self.point(position);
                self.press(Button::Primary);
            }
            EventKind::Text(letter) => self.drawing.text.push(letter),
            EventKind::Key {
                code: BACKSPACE,
                is_pressed: true,
                ..
            } => drop(self.drawing.text.pop()),
            EventKind::Key {
                code,
                is_pressed: true,
                modifiers: Modifiers { control: true, .. },
                ..
            } => match code {
                COPY => self.copied.clone_from(&self.drawing.text),
                PASTE => self.drawing.text.push_str(&self.copied),
                _ => {}
            },
            _ => {}
        }
    }

    fn point(&mut self, position: Point) {
        self.pointer = (position.x / Point::UNIT, position.y / Point::UNIT);
    }

    fn press(&mut self, button: Button) {
        let (x, y) = self.pointer;
        if let Some((left, top)) = self.menu.take()
            && let Some((_, y)) = within([left, top, MENU.0, MENU.1], x, y)
        {
            self.drawing.choose(y);
        } else if within(TEXT, x, y).is_none() {
            match button {
                Button::Primary => self.drawing.marks.push((x, y)),
                Button::Secondary => self.menu = Some((x, y)),
                _ => {}
            }
        } else {
            self.is_dragging = button == Button::Primary && !self.drawing.text.is_empty();
        }
    }

    /// Il testo si può lasciare in tutta la finestra, tranne dov'è già.
    fn release(&mut self) {
        let (x, y) = self.pointer;
        let is_dragging = core::mem::take(&mut self.is_dragging);
        let (width, height) = self.size;
        if is_dragging
            && within([0, 0, width, height], x, y).is_some()
            && within(TEXT, x, y).is_none()
        {
            let text = self.drawing.text.clone();
            self.drawing.drop_text((x, y), &text);
        }
    }

    pub(crate) fn pixels(&self) -> Vec<u8> {
        let (width, height) = self.size;
        let points = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        points
            .flat_map(|(x, y)| {
                let menu = self.menu.and_then(|(left, top)| {
                    let (x, y) = within([left, top, MENU.0, MENU.1], x, y)?;
                    Some(Drawing::menu(x, y))
                });
                let dragged = || {
                    let (left, top) = (self.pointer.0 + SHIFT.0, self.pointer.1 + SHIFT.1);
                    let (x, y) = within([left, top, DRAGGED.0, DRAGGED.1], x, y)?;
                    self.is_dragging.then(|| self.drawing.dragged(x, y))
                };
                let text = || within(TEXT, x, y).map(|(x, y)| self.drawing.letter(x, y));
                let color = dragged().or(menu).or_else(text);
                let [red, green, blue] = color.unwrap_or_else(|| self.drawing.background(x, y));
                [red, green, blue, 255]
            })
            .collect()
    }
}
