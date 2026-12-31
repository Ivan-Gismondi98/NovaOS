//! Puntatore, tocco e tastiera: a chi vanno e che cosa cambiano nelle finestre.

use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Button, Cursor, EventKind, Modifiers, Phase, Point, Speech};

use crate::geometry::{screen_near, whole};
use crate::manager::filled;
use crate::window::Fill;
use crate::{Bounds, Screen, Style, Window, WindowKey, WindowManager};

/// Spostamento, in punti, oltre il quale una finestra ingrandita segue il puntatore.
const DRAG_START: i32 = 8;
/// Distanza dal bordo dello schermo, in punti, entro la quale una finestra trascinata si affianca o si ingrandisce.
/// Un dito copre il bordo e non ci arriva con precisione.
const LANDING: i32 = 2;
const TOUCH_LANDING: i32 = 12;

/// Lati trascinati mentre si ridimensiona.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

/// Parte di una finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Content,
    Title,
    Close,
    Maximize,
    Minimize,
    Edge(Edges),
}

/// Che cosa fa il puntatore, o il primo dito, finché resta premuto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    /// Il programma riceve i movimenti anche fuori dalla finestra.
    Content(WindowKey),
    /// Pulsante della barra del titolo, che agisce al rilascio.
    Button(WindowKey, Part),
    Move {
        window: WindowKey,
        origin: (i32, i32),
        start: Bounds,
        /// È già stata trascinata.
        is_moved: bool,
    },
    Resize {
        window: WindowKey,
        origin: (i32, i32),
        start: Bounds,
        edges: Edges,
    },
    /// La finestra non c'è più, oppure la pressione era sullo sfondo.
    Nothing,
}

impl Grab {
    fn window(self) -> Option<WindowKey> {
        match self {
            Self::Content(window)
            | Self::Button(window, _)
            | Self::Move { window, .. }
            | Self::Resize { window, .. } => Some(window),
            Self::Nothing => None,
        }
    }
}

/// Che cosa può fare un clic sulla barra del titolo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleAction {
    /// Occupa una parte dello schermo, o torna com'era.
    Fill(Fill),
    Minimize,
}

/// Azioni dei clic sulla barra del titolo. `None` se non fanno nulla di proprio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleClicks {
    pub double: Option<TitleAction>,
    pub middle: Option<TitleAction>,
    pub secondary: Option<TitleAction>,
}

impl Default for TitleClicks {
    fn default() -> Self {
        Self {
            double: Some(TitleAction::Fill(Fill::Whole)),
            middle: None,
            secondary: None,
        }
    }
}

/// Come si mostrano i pulsanti della barra del titolo di una finestra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitleButtons {
    /// Quello sotto al puntatore o al dito.
    pub pointed: Option<Part>,
    /// Rilasciandolo adesso agirebbe.
    pub is_pressed: bool,
    /// I simboli si vedono: la funzione non si affida soltanto a colore e posizione.
    pub has_symbols: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Pointer {
    position: Point,
    /// È stato usato per ultimo, invece delle dita: solo allora indica qualcosa.
    is_used: bool,
    /// Ultimo pulsante della barra del titolo indicato.
    pointed: Option<(WindowKey, Part)>,
    /// Finestra che ha ricevuto l'ultimo movimento.
    inside: Option<WindowKey>,
    pressed: Vec<Button>,
    grab: Option<Grab>,
    /// Ultimo clic sulla barra del titolo, se è finito dov'era iniziato.
    title_click: Option<(WindowKey, (i32, i32), Duration)>,
}

#[derive(Debug, Default)]
pub(crate) struct Touch {
    fingers: Vec<(u16, Point)>,
    /// Le dita sono state usate per ultime.
    is_used: bool,
    /// Vale per tutte le dita, finché l'ultima non si alza.
    grab: Option<Grab>,
}

impl Window {
    pub(crate) fn part_at(&self, style: Style, point: Point) -> Option<Part> {
        self.content()?;
        if self.panel.is_some_and(|(panel, _)| panel.place.is_note()) {
            return None;
        }
        if self.is_panel() {
            return self
                .useful_bounds()
                .contains(point)
                .then_some(Part::Content);
        }
        let bounds = self.bounds(style);
        if bounds.contains(point) {
            if !self.title_bounds(style).contains(point) {
                return Some(Part::Content);
            }
            let (x, _) = whole(point);
            let start = if style.has_buttons_on_right {
                bounds.right() - style.buttons_width()
            } else {
                bounds.x
            };
            let (x, first) = (x - start, style.button_margin + style.button_width);
            return Some(if x < 0 || x >= style.buttons_width() {
                Part::Title
            } else if x < first {
                Part::Close
            } else if x < first + style.button_width {
                Part::Minimize
            } else {
                Part::Maximize
            });
        }
        if self.is_maximized() || !bounds.grown(style.grip).contains(point) {
            return None;
        }
        let (x, y) = whole(point);
        // Vicino a un angolo si trascinano entrambi i lati.
        let corner = 2 * style.grip;
        Some(Part::Edge(Edges {
            left: x < bounds.x + corner,
            right: x >= bounds.right() - corner,
            top: y < bounds.y + corner,
            bottom: y >= bounds.bottom() - corner,
        }))
    }
}

impl WindowManager {
    /// Finestra e parte in una posizione.
    pub fn hit(&self, point: Point) -> Option<(WindowKey, Part)> {
        self.windows
            .iter()
            .rev()
            .filter(|window| self.is_here(window))
            .find_map(|window| Some((window.key, window.part_at(self.style, point)?)))
    }

    /// Pulsante di una barra del titolo sotto al puntatore o al primo dito, e se è premuto.
    fn pointed_button(&self) -> Option<(WindowKey, Part, bool)> {
        let finger = self.touch.fingers.first().map(|(_, position)| *position);
        let (grab, position) = match finger {
            Some(finger) => (Some(self.touch.grab?), finger),
            None if self.pointer.is_used => (self.pointer.grab, self.pointer.position),
            None => return None,
        };
        let hit = self.hit(position);
        match grab {
            Some(Grab::Button(window, part)) => {
                (hit == Some((window, part))).then_some((window, part, true))
            }
            Some(_) => None,
            None => hit
                .filter(|(_, part)| matches!(part, Part::Close | Part::Minimize | Part::Maximize))
                .map(|(window, part)| (window, part, false)),
        }
    }

    pub fn title_buttons(&self, window: WindowKey) -> TitleButtons {
        let pointed = self.pointed_button().filter(|(key, ..)| *key == window);
        let is_helped = self
            .appearance
            .is_some_and(|appearance| appearance.increased_contrast || appearance.is_read_aloud);
        TitleButtons {
            pointed: pointed.map(|(_, part, _)| part),
            is_pressed: pointed.is_some_and(|(.., is_pressed)| is_pressed),
            has_symbols: pointed.is_some() || is_helped || self.touch.is_used,
        }
    }

    /// Dice al lettore dello schermo il pulsante appena raggiunto: con la tastiera non ci si arriva.
    fn name_button(&mut self) {
        let pointed = self
            .pointed_button()
            .map(|(window, part, _)| (window, part));
        if self.pointer.pointed == pointed {
            return;
        }
        self.pointer.pointed = pointed;
        let Some((window, part)) = pointed else {
            return;
        };
        if !self
            .appearance
            .is_some_and(|appearance| appearance.is_read_aloud)
        {
            return;
        }
        let is_full = self.window(window).is_some_and(Window::is_full_screen);
        self.description = Some(Speech::new(match part {
            Part::Close => "Chiudi, pulsante",
            Part::Minimize => "Riduci a icona, pulsante",
            _ if is_full => "Esci da schermo intero, pulsante",
            _ => "Schermo intero, pulsante",
        }));
    }

    pub fn pointer_position(&self) -> Point {
        self.pointer.position
    }

    /// Il puntatore o un dito è premuto nel contenuto di questa finestra.
    pub(crate) fn is_held(&self, window: WindowKey) -> bool {
        let grab = Some(Grab::Content(window));
        self.pointer.grab == grab && !self.pointer.pressed.is_empty()
            || self.touch.grab == grab && !self.touch.fingers.is_empty()
    }

    pub(crate) fn is_pointer_used(&self) -> bool {
        self.pointer.is_used
    }

    pub(crate) fn is_pointer_grabbed(&self) -> bool {
        self.pointer.grab.is_some()
    }

    /// Forma del puntatore.
    pub fn cursor(&self) -> Cursor {
        if let Some(cursor) = self.cargo_cursor() {
            return cursor;
        }
        let part = match self.pointer.grab {
            Some(Grab::Content(window)) => Some((window, Part::Content)),
            Some(Grab::Resize { window, edges, .. }) => Some((window, Part::Edge(edges))),
            Some(_) => None,
            None => self.hit(self.pointer.position),
        };
        match part {
            Some((window, Part::Content)) => self
                .window(window)
                .map(|window| window.cursor)
                .unwrap_or_default(),
            Some((_, Part::Edge(edges))) => {
                match (edges.left || edges.right, edges.top || edges.bottom) {
                    (true, false) => Cursor::ResizeHorizontal,
                    (false, _) => Cursor::ResizeVertical,
                    (true, true) if edges.left == edges.top => Cursor::ResizeFalling,
                    (true, true) => Cursor::ResizeRising,
                }
            }
            _ => Cursor::Arrow,
        }
    }

    pub fn pointer_moved(&mut self, position: Point, time: Duration) {
        self.now = time;
        self.pointer.position = position;
        self.pointer.is_used = true;
        self.touch.is_used = false;
        if self.touch.fingers.is_empty() {
            self.hand = position;
        }
        match self.pointer.grab {
            Some(Grab::Content(window)) => self.send_pointer(window),
            Some(grab) => self.pointer.grab = Some(self.drag(grab, position)),
            None => self.hover_if_idle(),
        }
        self.follow_rest();
        self.follow_full_screens();
        if self.touch.fingers.is_empty() {
            self.follow_hand();
        }
        self.name_button();
    }

    pub fn pointer_button(&mut self, button: Button, is_pressed: bool, time: Duration) {
        self.now = time;
        if is_pressed == self.pointer.pressed.contains(&button) {
            return;
        }
        if is_pressed {
            self.end_rest();
            self.pointer.pressed.push(button);
            if self.pointer.grab.is_none() {
                let position = self.pointer.position;
                let hit = self.hit(position);
                let title = hit.filter(|(_, part)| *part == Part::Title);
                let grab = self.press(position, button == Button::Primary);
                self.pointer.grab = Some(self.title_pressed(grab, time));
                let action = match button {
                    Button::Middle => self.title_clicks.middle,
                    Button::Secondary => self.title_clicks.secondary,
                    _ => None,
                };
                if let Some((window, _)) = title {
                    self.act_on_title(window, action);
                }
                self.update_full_screens();
                self.hover();
            }
        } else {
            self.pointer.pressed.retain(|pressed| *pressed != button);
        }
        if let Some(Grab::Content(window)) = self.pointer.grab {
            if self.pointer.pressed.is_empty() {
                self.drop_cargo(window);
            }
            self.send_input(
                window,
                EventKind::PointerButton {
                    button,
                    is_pressed,
                    time,
                },
            );
        }
        if self.pointer.pressed.is_empty()
            && let Some(grab) = self.pointer.grab.take()
        {
            self.release(grab, self.pointer.position, LANDING, time);
            self.update_full_screens();
            self.hover();
        }
    }

    fn drag_start(&self) -> i32 {
        DRAG_START * i32::from(self.pointing.movement_percent) / 100
    }

    /// Il puntatore resta dov'è sul monitor, anche se uno schermo ha un altro ingrandimento.
    pub(crate) fn keep_pointer(&mut self, screens: &[Screen]) {
        let place = self.pointer.position;
        let mut pairs = self.screens.iter().zip(screens);
        let found = pairs.find(|(old, _)| old.area.contains(place));
        let Some((old, new)) = found.filter(|(old, new)| old.scale != new.scale) else {
            return;
        };
        let moved = |value: i32, from: i32, to: i32| {
            let offset = i64::from(value) - i64::from(from) * i64::from(Point::UNIT);
            let offset = offset * i64::from(old.scale.percent()) / i64::from(new.scale.percent());
            i32::try_from(i64::from(to) * i64::from(Point::UNIT) + offset).unwrap_or(value)
        };
        self.pointer.position = Point {
            x: moved(place.x, old.area.x, new.area.x),
            y: moved(place.y, old.area.y, new.area.y),
        };
    }

    fn act_on_title(&mut self, window: WindowKey, action: Option<TitleAction>) {
        match action {
            Some(TitleAction::Fill(fill)) => self.toggle_fill(window, fill),
            Some(TitleAction::Minimize) => self.minimize(window),
            None => {}
        }
    }

    /// Il secondo clic sulla barra del titolo esegue l'azione scelta dall'utente.
    fn title_pressed(&mut self, grab: Grab, time: Duration) -> Grab {
        let previous = self.pointer.title_click.take();
        let Grab::Move { window, origin, .. } = grab else {
            return grab;
        };
        if let Some((clicked, (x, y), before)) = previous
            && clicked == window
            && time.saturating_sub(before) <= self.pointing.double_click
            && self.title_clicks.double.is_some()
            && (origin.0 - x).abs().max((origin.1 - y).abs()) < self.drag_start()
        {
            self.act_on_title(window, self.title_clicks.double);
            return Grab::Nothing;
        }
        self.pointer.title_click = Some((window, origin, time));
        grab
    }

    /// Il mouse non c'è più o ha perso degli eventi: i pulsanti vanno considerati rilasciati, senza che
    /// ciò equivalga a un clic.
    pub fn cancel_pointer(&mut self, time: Duration) {
        self.now = time;
        self.pointer.pressed.clear();
        self.pointer.is_used = false;
        self.pointer.title_click = None;
        if let Some(grab) = self.pointer.grab.take()
            && let Grab::Content(window) = grab
            && self.pointer.inside == Some(window)
        {
            self.forget_cargo(window);
            // Annulla i pulsanti premuti.
            self.pointer.inside = None;
            self.send_input(window, EventKind::PointerLeft);
        }
        self.hover();
    }

    /// Rotellina o touchpad.
    pub fn scrolled(&mut self, amount: Point, time: Duration) {
        self.end_rest();
        if let Some(window) = self.pointer.inside {
            self.send_input(window, EventKind::Scrolled { amount, time });
        }
    }

    /// Un dito. Dopo tutti i cambiamenti di uno stesso istante serve [`Self::touch_frame`].
    pub fn touch(&mut self, finger: u16, phase: Phase, position: Point) {
        let known = self
            .touch
            .fingers
            .iter()
            .position(|(known, _)| *known == finger);
        match (phase, known) {
            (Phase::Down, None) => {
                if self.touch.fingers.is_empty() {
                    self.pointer.is_used = false;
                    self.touch.is_used = true;
                    self.pointer.title_click = None;
                    self.touch.grab = Some(if self.touch_reveals(position) {
                        Grab::Nothing
                    } else {
                        self.press(position, true)
                    });
                }
                self.touch.fingers.push((finger, position));
            }
            (Phase::Moved, Some(index)) => self.touch.fingers[index].1 = position,
            (Phase::Up | Phase::Cancelled, Some(_)) => {
                self.touch.fingers.retain(|(known, _)| *known != finger);
            }
            _ => return,
        }
        if let (Phase::Down, None, 1) | (Phase::Moved, Some(0), _) =
            (phase, known, self.touch.fingers.len())
        {
            self.hand = position;
        }
        match self.touch.grab {
            Some(Grab::Content(window)) => {
                if self.touch.fingers.is_empty() {
                    if phase == Phase::Up {
                        self.drop_cargo(window);
                    } else {
                        self.forget_cargo(window);
                    }
                }
                if let Some(position) = self.inside(window, position) {
                    self.send_input(
                        window,
                        EventKind::Touch {
                            finger,
                            phase,
                            position,
                        },
                    );
                }
            }
            // Le finestre seguono solo il primo dito.
            Some(grab) if phase == Phase::Moved && known == Some(0) => {
                self.touch.grab = Some(self.drag(grab, position));
            }
            _ => {}
        }
        if phase == Phase::Moved {
            self.follow_hand();
        }
        if self.touch.fingers.is_empty()
            && let Some(grab) = self.touch.grab
        {
            if phase == Phase::Up {
                self.release(grab, position, TOUCH_LANDING, Duration::ZERO);
            }
            // Per una finestra il gesto finisce con `touch_frame`.
            if !matches!(grab, Grab::Content(_)) {
                self.touch.grab = None;
            }
        }
        self.follow_full_screens();
        self.name_button();
    }

    pub fn touch_frame(&mut self, time: Duration) {
        if let Some(Grab::Content(window)) = self.touch.grab {
            self.send_input(window, EventKind::TouchFrame(time));
        }
        if self.touch.fingers.is_empty() {
            self.touch.grab = None;
        }
        self.follow_full_screens();
    }

    /// Almeno un dito è sullo schermo.
    #[must_use]
    pub fn is_touched(&self) -> bool {
        !self.touch.fingers.is_empty()
    }

    /// Identificativo dell'applicazione su cui sono le dita. Vuoto se non sono sulla finestra di un'applicazione.
    #[must_use]
    pub fn touched_application(&self) -> &str {
        let window = self.touch.grab.and_then(Grab::window);
        let program = window.and_then(|window| self.program(window.client));
        program.map_or("", |program| program.application.as_str())
    }

    /// Il gesto è del sistema, per esempio con tre dita: il programma non deve più seguirlo.
    pub fn cancel_touch(&mut self, time: Duration) {
        let fingers = self.touch.fingers.clone();
        if let Some(Grab::Content(window)) = self.touch.grab {
            self.forget_cargo(window);
            for (finger, position) in fingers {
                if let Some(position) = self.inside(window, position) {
                    self.send_input(
                        window,
                        EventKind::Touch {
                            finger,
                            phase: Phase::Cancelled,
                            position,
                        },
                    );
                }
            }
            self.send_input(window, EventKind::TouchFrame(time));
        }
        if self.touch.grab.is_some() {
            self.touch.grab = Some(Grab::Nothing);
        }
    }

    /// Tasto fisico, per la finestra con il focus.
    pub fn key(
        &mut self,
        code: u16,
        is_pressed: bool,
        is_repeated: bool,
        modifiers: Modifiers,
        time: Duration,
    ) {
        let Some(window) = self.focus else {
            return;
        };
        let is_known = self.keys.contains(&code);
        if is_pressed && !is_known {
            self.keys.push(code);
        } else if !is_pressed {
            // Premuto quando il focus era altrove: il programma non ne sa nulla.
            if !is_known {
                return;
            }
            self.keys.retain(|key| *key != code);
        }
        if is_pressed {
            self.invite(window.client, code, modifiers);
        }
        self.send_input(
            window,
            EventKind::Key {
                code,
                is_pressed,
                is_repeated,
                modifiers,
                time,
            },
        );
    }

    /// Carattere prodotto dalla disposizione di tastiera.
    pub fn text(&mut self, character: char) {
        if let Some(window) = self.focus
            && !character.is_control()
        {
            self.send_input(window, EventKind::Text(character));
        }
    }

    fn press(&mut self, position: Point, is_primary: bool) -> Grab {
        let hit = self.hit(position);
        let keeps_focus = hit.is_some_and(|(key, _)| {
            // Barra e dock agiscono sulla finestra in uso: non le tolgono la tastiera. Un menu della scrivania
            // resta aperto solo se si preme su un'altra sua superficie, che decide.
            self.window(key).is_some_and(Window::is_panel)
        });
        let Some((window, part)) = hit else {
            if self.active().is_none() {
                self.return_keyboard();
            }
            return Grab::Nothing;
        };
        if !keeps_focus {
            self.focus(window);
        }
        let start = self
            .window(window)
            .map(Window::content_bounds)
            .unwrap_or_default();
        // A schermo intero il titolo copre il contenuto: trascinandolo deve restare sotto al puntatore.
        let title = self
            .window(window)
            .map_or(start.y, |window| window.title_bounds(self.style).bottom());
        let origin = whole(position);
        match part {
            Part::Content => Grab::Content(window),
            _ if !is_primary => Grab::Nothing,
            Part::Close | Part::Maximize | Part::Minimize => Grab::Button(window, part),
            Part::Title => Grab::Move {
                window,
                origin,
                start: Bounds { y: title, ..start },
                is_moved: false,
            },
            Part::Edge(edges) => Grab::Resize {
                window,
                origin,
                start,
                edges,
            },
        }
    }

    fn drag(&mut self, grab: Grab, position: Point) -> Grab {
        let (x, y) = whole(position);
        match grab {
            Grab::Move {
                window,
                origin,
                start,
                is_moved,
            } => {
                let (dx, dy) = (x - origin.0, y - origin.1);
                let is_moved = is_moved || dx.abs().max(dy.abs()) >= self.drag_start();
                if is_moved {
                    self.pointer.title_click = None;
                }
                let restored = self.window(window).and_then(|window| window.restored);
                if let Some(restored) = restored {
                    if !is_moved {
                        return grab;
                    }
                    // Il puntatore resta sulla barra, alla stessa distanza relativa dai bordi.
                    let share = i64::from(origin.0 - start.x) * i64::from(restored.width)
                        / i64::from(start.width.max(1));
                    let start = Bounds {
                        x: origin.0 - i32::try_from(share).unwrap_or(0),
                        y: start.y,
                        ..restored
                    };
                    self.restore(window);
                    self.place(window, start.x + dx, start.y + dy, position);
                    return Grab::Move {
                        window,
                        origin,
                        start,
                        is_moved,
                    };
                }
                self.place(window, start.x + dx, start.y + dy, position);
                Grab::Move {
                    window,
                    origin,
                    start,
                    is_moved,
                }
            }
            Grab::Resize {
                window,
                origin,
                start,
                edges,
            } => {
                self.stretch(window, start, edges, (x - origin.0, y - origin.1));
                grab
            }
            Grab::Content(_) | Grab::Button(..) | Grab::Nothing => grab,
        }
    }

    /// Posto che la finestra trascinata prenderà se viene lasciata adesso, con la barra del titolo.
    pub fn landing(&self) -> Option<Bounds> {
        let finger = self.touch.fingers.first().map(|(_, position)| *position);
        let grabs = [
            (self.pointer.grab, Some(self.pointer.position), LANDING),
            (self.touch.grab, finger, TOUCH_LANDING),
        ];
        grabs.into_iter().find_map(|(grab, position, reach)| {
            let (window, fill, screen, _) = self.lands(grab?, position?, reach)?;
            let (area, title) = (self.work_area(screen), self.style.title_height);
            let content = filled(area, fill, self.window(window)?.minimum, title);
            Some(Bounds {
                y: content.y - title,
                height: content.height + title,
                ..content
            })
        })
    }

    /// Finestra, parte dello schermo che occuperebbe, e posto da cui è partita.
    fn lands(
        &self,
        grab: Grab,
        position: Point,
        reach: i32,
    ) -> Option<(WindowKey, Fill, Screen, Bounds)> {
        let Grab::Move {
            window,
            start,
            is_moved: true,
            ..
        } = grab
        else {
            return None;
        };
        let screen = screen_near(&self.screens, position)?;
        let ((x, y), area) = (whole(position), screen.area);
        let fill = if x < area.x + reach {
            Fill::LeftHalf
        } else if x >= area.right() - reach {
            Fill::RightHalf
        } else if y < area.y + reach {
            Fill::Whole
        } else {
            return None;
        };
        Some((window, fill, screen, start))
    }

    fn release(&mut self, grab: Grab, position: Point, reach: i32, time: Duration) {
        if let Some((window, fill, screen, start)) = self.lands(grab, position, reach) {
            // Tornerà dov'era prima del trascinamento.
            if let Some(window) = self.window_mut(window) {
                window.restored = Some(start);
            }
            self.fill(window, fill, screen);
            return;
        }
        if let Grab::Button(window, part) = grab
            && self.hit(position) == Some((window, part))
        {
            match part {
                Part::Close => self.close_requested(window, time),
                Part::Minimize => self.minimize(window),
                _ => self.toggle_full_screen(window),
            }
        }
    }

    /// Aggiorna la finestra sotto il puntatore, per esempio dopo che una finestra si è chiusa.
    pub(crate) fn hover(&mut self) {
        let inside = match self.pointer.grab {
            Some(Grab::Content(window)) => Some(window),
            Some(_) => None,
            None => match self.hit(self.pointer.position) {
                Some((window, Part::Content)) => Some(window),
                _ => None,
            },
        };
        if self.pointer.inside != inside
            && let Some(previous) = self.pointer.inside.take()
        {
            self.send_input(previous, EventKind::PointerLeft);
        }
        if let Some(window) = inside {
            self.send_pointer(window);
        }
    }

    fn send_pointer(&mut self, window: WindowKey) {
        let time = self.now;
        if let Some(position) = self.inside(window, self.pointer.position) {
            self.pointer.inside = Some(window);
            self.send_input(window, EventKind::PointerMoved { position, time });
        }
    }

    /// Posizione rispetto al contenuto di una finestra.
    pub(crate) fn inside(&self, window: WindowKey, position: Point) -> Option<Point> {
        let bounds = self.window(window)?.content_bounds();
        Some(Point {
            x: position.x - bounds.x * Point::UNIT,
            y: position.y - bounds.y * Point::UNIT,
        })
    }

    /// La finestra non esiste più.
    pub(crate) fn forget_input(&mut self, window: WindowKey) {
        self.forget_cargo(window);
        self.lose_target(window);
        for grab in [&mut self.pointer.grab, &mut self.touch.grab] {
            if grab.is_some_and(|grab| grab.window() == Some(window)) {
                *grab = Some(Grab::Nothing);
            }
        }
        if self.pointer.inside == Some(window) {
            self.pointer.inside = None;
        }
    }

    /// Dita e pulsanti premuti finora non riguardano ciò che si vede adesso.
    pub(crate) fn forget_presses(&mut self) {
        self.cancel_cargo();
        self.pointer.title_click = None;
        for grab in [&mut self.pointer.grab, &mut self.touch.grab] {
            if grab.is_some() {
                *grab = Some(Grab::Nothing);
            }
        }
    }

    /// La finestra non si vede più: dita e pulsanti premuti non la riguardano.
    pub(crate) fn leave_window(&mut self, window: WindowKey) {
        if self.touch.grab == Some(Grab::Content(window)) {
            self.cancel_touch(self.now);
        }
        if self.pointer.inside == Some(window) {
            self.send_input(window, EventKind::PointerLeft);
        }
        self.forget_input(window);
    }

    /// Il programma ha perso degli eventi: non deve credere che un tasto o un dito siano ancora premuti,
    /// né di avere ancora il focus.
    pub(crate) fn interrupt_input(&mut self, window: WindowKey) {
        if self.touch.grab == Some(Grab::Content(window)) {
            self.cancel_touch(self.now);
        }
        self.forget_cargo(window);
        if self.pointer.grab == Some(Grab::Content(window)) {
            self.pointer.grab = Some(Grab::Nothing);
        }
        if self.pointer.inside == Some(window) {
            self.pointer.inside = None;
        }
        self.send_input(window, EventKind::PointerLeft);
        self.send_input(window, EventKind::Focused(false));
        if self.focus == Some(window) {
            self.keys.clear();
            self.send_input(window, EventKind::Focused(true));
        }
    }
}
