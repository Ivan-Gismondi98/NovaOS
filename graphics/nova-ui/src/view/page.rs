//! Eventi del componente [`nova_ui_core::Node::page`], il cui contenuto è disegnato da altri.

use nova_display_protocol::{Button, Cursor, EventKind};
use nova_ui_core::{Point, Rect, UiEvent, WidgetId};

use super::{Application, Shortcut, View, point};

/// Ciò che arriva alla pagina di una schermata. I posti sono in pixel dal suo angolo in alto a sinistra, anche fuori dalla
/// pagina mentre un pulsante è premuto.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// Lo spazio della pagina è cambiato: pixel, e quanti ce ne sono in un punto. Arriva prima di ogni altro.
    Resized {
        width: u32,
        height: u32,
        scale: f32,
    },
    /// La pagina riceve la tastiera, o smette: i tasti premuti vanno considerati rilasciati.
    Focused(bool),
    Moved(Point),
    /// Il puntatore non è più sulla pagina.
    Left,
    Pressed(Button, Point),
    Released(Button, Point),
    /// Pixel: positivi per mostrare ciò che sta a destra e in basso. Arriva dalla rotellina e dalle dita.
    Scrolled {
        at: Point,
        amount: Point,
    },
    /// Tasto fisico. I caratteri arrivano a parte.
    Key {
        key: Shortcut,
        is_pressed: bool,
    },
    Text(char),
    /// Testo chiesto con [`super::ClipboardRequest::Paste`].
    Pasted(String),
}

/// Che cosa sa la pagina.
#[derive(Default)]
pub(super) struct PageState {
    /// Spazio comunicato, in pixel: posto, dimensioni e pixel per punto.
    place: Option<(Rect, f32)>,
    has_focus: bool,
    /// Il puntatore è sopra.
    is_over: bool,
    /// Pulsante premuto sulla pagina: fino al rilascio riceve lei ogni movimento.
    pressed: Option<Button>,
}

impl PageState {
    fn inside(&self, at: Point) -> Point {
        let (origin, scale) = self.place.map_or((Rect::default(), 1.0), |place| place);
        Point {
            x: at.x * scale - origin.x,
            y: at.y * scale - origin.y,
        }
    }
}

impl View {
    /// Comunica alla pagina spazio e tastiera, se sono cambiati. Va chiamata prima di [`Self::draw`]; senza una pagina non
    /// fa nulla.
    pub fn settle(&mut self, app: &mut dyn Application) {
        let Some((_, scale)) = self.size else {
            return;
        };
        let scale = f32::from(scale.percent()) / 100.0;
        self.frame(app);
        let page = self.frame.as_ref().and_then(nova_ui_core::Frame::page);
        let Some((id, rect, is_reachable)) = page else {
            self.page = PageState::default();
            return;
        };
        let pixel = |place: f32| (place * scale).round();
        let (left, top) = (pixel(rect.x), pixel(rect.y));
        let (right, bottom) = (pixel(rect.x + rect.width), pixel(rect.y + rect.height));
        let place = Rect::new(left, top, right - left, bottom - top);
        if self.page.place != Some((place, scale)) && place.width >= 1.0 && place.height >= 1.0 {
            self.page.place = Some((place, scale));
            let (width, height) = (place.width as u32, place.height as u32);
            self.page_event(
                app,
                PageEvent::Resized {
                    width,
                    height,
                    scale,
                },
            );
        }
        let has_focus =
            is_reachable && self.interaction.is_active() && self.interaction.focus() == Some(id);
        if self.page.has_focus != has_focus {
            self.page.has_focus = has_focus;
            self.page_event(app, PageEvent::Focused(has_focus));
        }
    }

    /// La pagina, se può ricevere puntatore e tastiera.
    fn reachable_page(&mut self, app: &dyn Application) -> Option<WidgetId> {
        let (id, _, is_reachable) = self.frame(app)?.page()?;
        is_reachable.then_some(id)
    }

    /// La pagina, se ha la tastiera.
    pub(super) fn focused_page(&mut self, app: &dyn Application) -> Option<WidgetId> {
        let focus = self.interaction.focus()?;
        self.reachable_page(app).filter(|id| *id == focus)
    }

    fn is_over_page(&mut self, app: &dyn Application, at: Point) -> bool {
        let page = self.reachable_page(app);
        page.is_some() && self.under(app, at) == page
    }

    pub(super) fn page_event(&mut self, app: &mut dyn Application, event: PageEvent) {
        app.page(event);
        self.frame = None;
        self.take_request(app);
    }

    /// Il puntatore da mostrare, se si trova sulla pagina.
    pub(super) fn page_cursor(&mut self, app: &dyn Application) -> Option<Cursor> {
        self.is_over_page(app, self.pointer)
            .then(|| app.page_cursor())
    }

    /// Falso se in questo punto non c'è la pagina.
    pub(super) fn scroll_page(
        &mut self,
        app: &mut dyn Application,
        at: Point,
        amount: Point,
    ) -> bool {
        if !self.is_over_page(app, at) {
            return false;
        }
        let scale = self.page.place.map_or(1.0, |(_, scale)| scale);
        let at = self.page.inside(at);
        let amount = Point {
            x: amount.x * scale,
            y: amount.y * scale,
        };
        self.page_event(app, PageEvent::Scrolled { at, amount });
        true
    }

    /// Un dito ha toccato la pagina senza spostarsi: vale come un clic.
    pub(super) fn tap_page(&mut self, app: &mut dyn Application, at: Point) {
        if !self.is_over_page(app, at) {
            return;
        }
        let at = self.page.inside(at);
        for event in [
            PageEvent::Moved(at),
            PageEvent::Pressed(Button::Primary, at),
            PageEvent::Released(Button::Primary, at),
            PageEvent::Left,
        ] {
            self.page_event(app, event);
        }
    }

    /// Vero se l'evento riguarda solo la pagina.
    pub(super) fn handle_page(&mut self, app: &mut dyn Application, event: EventKind) -> bool {
        if self.page.place.is_none() {
            return false;
        }
        match event {
            EventKind::Key {
                code,
                is_pressed,
                modifiers,
                ..
            } if self.focused_page(app).is_some() => {
                let key = Shortcut { code, modifiers };
                self.page_event(app, PageEvent::Key { key, is_pressed });
            }
            EventKind::Text(character) if self.focused_page(app).is_some() => {
                self.page_event(app, PageEvent::Text(character));
            }
            EventKind::PointerMoved { position, .. } if self.touch.is_none() => {
                let at = point(position);
                let is_over = self.is_over_page(app, at);
                if self.page.pressed.is_none() && !is_over {
                    self.leave_page(app);
                    return false;
                }
                self.pointer = at;
                self.page.is_over |= is_over;
                self.send(app, UiEvent::PointerMoved(at));
                self.page_event(app, PageEvent::Moved(self.page.inside(at)));
            }
            EventKind::PointerLeft => {
                self.leave_page(app);
                return false;
            }
            EventKind::PointerButton {
                button,
                is_pressed: true,
                ..
            } => {
                if !self.is_over_page(app, self.pointer) {
                    return false;
                }
                // Un pulsante alla volta.
                if self.page.pressed.is_none() {
                    self.press(app, self.pointer, 1);
                    self.page.pressed = Some(button);
                    let at = self.page.inside(self.pointer);
                    self.page_event(app, PageEvent::Pressed(button, at));
                }
            }
            EventKind::PointerButton {
                button,
                is_pressed: false,
                ..
            } => {
                let Some(pressed) = self.page.pressed else {
                    return false;
                };
                if pressed == button {
                    self.page.pressed = None;
                    self.send(app, UiEvent::PointerReleased(self.pointer));
                    let at = self.page.inside(self.pointer);
                    self.page_event(app, PageEvent::Released(button, at));
                }
            }
            EventKind::Scrolled { amount, .. } => {
                return self.scroll_page(app, self.pointer, point(amount));
            }
            _ => return false,
        }
        true
    }

    fn leave_page(&mut self, app: &mut dyn Application) {
        if let Some(button) = self.page.pressed.take() {
            let at = self.page.inside(self.pointer);
            self.page_event(app, PageEvent::Released(button, at));
        }
        if std::mem::take(&mut self.page.is_over) {
            self.page_event(app, PageEvent::Left);
        }
    }
}
