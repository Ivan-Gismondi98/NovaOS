//! Eventi di NOVA OS, tradotti per il programma.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Button, EventKind, Modifiers, Phase, Point, WindowId};

use crate::drag::Holder;
use crate::keymap::{Key, Keymap, Lesson, key};
use crate::objects::Object;
use crate::server::Server;
use crate::surface::Role;
use crate::wire::Event;

/// Stato di puntatore, tastiera e dita.
#[derive(Default)]
pub(crate) struct Input {
    /// Superficie sotto il puntatore.
    pub(crate) pointed: Option<u32>,
    /// Ultima finestra e posizione del puntatore.
    last: Option<(WindowId, Point)>,
    /// Pulsanti premuti: finché ce n'è uno gli eventi restano alla stessa superficie.
    buttons: Vec<Button>,
    /// Finestra che riceve la tastiera.
    pub(crate) focused: Option<WindowId>,
    /// Superficie che la riceve, al suo interno.
    typed: Option<u32>,
    keymap: Keymap,
    /// Tasti premuti che il programma conosce.
    keys: Vec<u32>,
    modifiers: Modifiers,
    /// Tasto appena premuto, di cui deve arrivare il carattere.
    waiting: Option<(u16, bool)>,
    /// Caratteri che attendono una nuova descrizione dei tasti.
    postponed: Vec<char>,
    /// Per ogni dito, la superficie toccata.
    fingers: BTreeMap<u16, u32>,
    /// Dito che fa la parte del puntatore.
    finger: Option<u16>,
    /// Ultimo dito mosso, con la finestra e la posizione.
    last_touch: Option<(u16, WindowId, Point)>,
}

impl Input {
    /// Con cosa l'utente sta premendo, e dove.
    pub(crate) fn held(&self) -> Option<(Holder, WindowId, Point)> {
        if let Some((window, position)) = self.last.filter(|_| !self.buttons.is_empty()) {
            return Some((Holder::Pointer, window, position));
        }
        let touch = self.last_touch;
        let (finger, window, position) =
            touch.filter(|(finger, ..)| self.fingers.contains_key(finger))?;
        Some((Holder::Finger(finger), window, position))
    }

    /// Un dito che trascina non tocca più la superficie da cui è partito.
    pub(crate) fn release(&mut self, holder: Holder) {
        if let Holder::Finger(finger) = holder {
            self.fingers.remove(&finger);
        }
    }

    pub(crate) fn modifiers(&self) -> Modifiers {
        self.modifiers
    }
}

fn is_text(modifiers: Modifiers) -> bool {
    !(modifiers.control || modifiers.alt || modifiers.system)
}

/// Bit dei tasti di controllo nella descrizione della tastiera.
fn mask(modifiers: Modifiers) -> u32 {
    u32::from(modifiers.shift)
        | u32::from(modifiers.control) << 2
        | u32::from(modifiers.alt) << 3
        | u32::from(modifiers.system) << 6
}

impl<F> Server<F> {
    /// Un evento del servizio grafico, tranne quelli che riguardano la memoria delle immagini. `now` è il tempo
    /// dall'avvio.
    pub fn handle(&mut self, window: WindowId, event: &EventKind, now: Duration) {
        self.now = now;
        match *event {
            EventKind::Configured(configuration) => {
                self.set_place(window, configuration.size, configuration.scale);
            }
            EventKind::Shown(time) => self.finish_frame(window, time),
            EventKind::CloseRequested => {
                let role = self
                    .find_window(window)
                    .and_then(|surface| self.surfaces.get(&surface)?.shell)
                    .map(|shell| shell.role);
                if let Some(role) = role {
                    self.send(Event::new(role, 1));
                }
            }
            EventKind::Focused(is_focused) => self.focus(window, is_focused),
            EventKind::PointerMoved { position, time } => {
                self.input.last = Some((window, position));
                self.point(time);
            }
            EventKind::PointerLeft => {
                if self.is_dragging(Holder::Pointer) {
                    self.cancel_drag();
                    self.drag = None;
                }
                self.input.buttons.clear();
                self.input.last = None;
                self.enter(None);
            }
            EventKind::PointerButton {
                button,
                is_pressed,
                time,
            } => self.press(button, is_pressed, time),
            EventKind::Scrolled { amount, time } => self.scroll(amount, time),
            EventKind::Touch {
                finger,
                phase,
                position,
            } => self.touch(window, finger, phase, position),
            EventKind::TouchFrame(_) => {
                for (touch, _) in self.objects_like(|object| matches!(object, Object::Touch)) {
                    self.send(Event::new(touch, 3));
                }
            }
            EventKind::Key {
                code,
                is_pressed,
                is_repeated,
                modifiers,
                time,
            } => self.type_key(code, is_pressed, is_repeated, modifiers, time),
            EventKind::Text(character) => self.type_text(character),
            EventKind::CargoOut(load) => self.set_out(load.is_some()),
            EventKind::CargoOver { load, position } => self.drag_over(window, load, position),
            EventKind::CargoLeft => self.drag_left(window),
            EventKind::CargoLanded => self.land(),
            EventKind::CargoWanted => self.hand_over(),
            _ => {}
        }
    }

    /// La superficie visibile in un punto, e la posizione al suo interno.
    pub(crate) fn find(&self, window: WindowId, position: Point) -> Option<(u32, Point)> {
        let surface = self.find_window(window)?;
        let unit = Point::UNIT;
        let (x, y) = (position.x.div_euclid(unit), position.y.div_euclid(unit));
        let layers = self.layers(surface);
        layers.into_iter().rev().find_map(|(id, left, top)| {
            let is_hit = self
                .surfaces
                .get(&id)?
                .accepts(x.saturating_sub(left), y.saturating_sub(top));
            (is_hit && !self.is_dragged(id)).then(|| (id, inside(position, left, top)))
        })
    }

    fn pointers(&self) -> Vec<(u32, u32)> {
        self.objects_like(|object| matches!(object, Object::Pointer))
    }

    /// Un evento per ogni puntatore del programma, seguito dalla fine del gruppo.
    fn point_all(&mut self, event: impl Fn(u32) -> Event) {
        for (pointer, version) in self.pointers() {
            self.send(event(pointer));
            if version >= 5 {
                self.send(Event::new(pointer, 5));
            }
        }
    }

    pub(crate) fn enter(&mut self, target: Option<(u32, Point)>) {
        let old = self.input.pointed;
        let new = target.map(|(surface, _)| surface);
        if old == new {
            return;
        }
        self.input.pointed = new;
        if let Some(old) = old {
            let serial = self.next_serial();
            self.point_all(|pointer| Event::new(pointer, 1).number(serial).number(old));
        }
        if let Some((surface, position)) = target {
            let serial = self.next_serial();
            self.point_all(|pointer| {
                let event = Event::new(pointer, 0).number(serial).number(surface);
                event.signed(position.x).signed(position.y)
            });
        }
    }

    fn point(&mut self, time: Duration) {
        let Some((window, position)) = self.input.last else {
            return;
        };
        if self.is_dragging(Holder::Pointer) {
            self.move_drag(position, time);
            return;
        }
        let held = self
            .input
            .pointed
            .filter(|_| !self.input.buttons.is_empty());
        let held = held.and_then(|surface| {
            let (_, left, top) = self.window_of(surface)?;
            Some((surface, inside(position, left, top)))
        });
        let target = held.or_else(|| self.find(window, position));
        if target.map(|(surface, _)| surface) != self.input.pointed {
            self.enter(target);
            return;
        }
        if let Some((_, position)) = target {
            let time = time.as_millis() as u32;
            self.point_all(|pointer| {
                let event = Event::new(pointer, 2).number(time);
                event.signed(position.x).signed(position.y)
            });
        }
    }

    fn press(&mut self, button: Button, is_pressed: bool, time: Duration) {
        let is_dragging = self.is_dragging(Holder::Pointer);
        if is_pressed {
            if !is_dragging {
                self.close_menus();
            }
            self.input.buttons.push(button);
        } else {
            self.input.buttons.retain(|held| *held != button);
        }
        if is_dragging && self.input.buttons.is_empty() {
            self.drop_dragged();
        }
        if self.input.pointed.is_some() {
            let serial = self.next_serial();
            let code = match button {
                Button::Primary => 0x110,
                Button::Secondary => 0x111,
                Button::Middle => 0x112,
                Button::Back => 0x113,
                Button::Forward => 0x114,
            };
            let time_in_milliseconds = time.as_millis() as u32;
            self.point_all(|pointer| {
                let event = Event::new(pointer, 3).number(serial);
                let event = event.number(time_in_milliseconds).number(code);
                event.number(is_pressed.into())
            });
        }
        if !is_pressed && self.input.buttons.is_empty() {
            // Il puntatore può essersi spostato altrove.
            self.point(time);
        }
    }

    /// Un clic fuori dai menu aperti li chiude tutti, dal più recente.
    fn close_menus(&mut self) {
        let is_inside = self.input.pointed.is_some_and(|surface| {
            let role = self.surfaces.get(&surface).map(|surface| &surface.role);
            matches!(role, Some(Role::Popup { .. }))
        });
        if is_inside {
            return;
        }
        let menus = self.menus();
        for (_, menu) in menus.into_iter().rev() {
            self.send(Event::new(menu, 1));
        }
    }

    /// Menu che vogliono la tastiera, dal più vecchio: superficie e `xdg_popup`.
    fn menus(&self) -> Vec<(u32, u32)> {
        let window = self.input.focused.or(self.input.last.map(|last| last.0));
        let Some(window) = window.and_then(|window| self.find_window(window)) else {
            return Vec::new();
        };
        let layers = self.layers(window).into_iter();
        layers
            .filter_map(|(id, ..)| {
                let surface = self.surfaces.get(&id)?;
                let is_menu = matches!(
                    surface.role,
                    Role::Popup {
                        is_grabbing: true,
                        ..
                    }
                );
                is_menu.then_some((id, surface.shell?.role))
            })
            .collect()
    }

    fn scroll(&mut self, amount: Point, time: Duration) {
        if self.input.pointed.is_none() {
            return;
        }
        let time = time.as_millis() as u32;
        for (pointer, version) in self.pointers() {
            for (axis, value) in [(0, amount.y), (1, amount.x)] {
                if value != 0 {
                    let event = Event::new(pointer, 4).number(time).number(axis);
                    self.send(event.signed(value));
                }
            }
            if version >= 5 {
                self.send(Event::new(pointer, 5));
            }
        }
    }

    /// Per un programma che non conosce il tocco, il primo dito fa la parte del puntatore.
    fn point_with_finger(&mut self, window: WindowId, finger: u16, phase: Phase, position: Point) {
        let time = self.now;
        let is_held = !self.input.buttons.is_empty();
        if phase == Phase::Down && !is_held {
            self.input.finger = Some(finger);
        }
        if self.input.finger != Some(finger) {
            return;
        }
        if matches!(phase, Phase::Down | Phase::Moved) {
            self.input.last = Some((window, position));
            self.point(time);
        }
        if phase == Phase::Down {
            self.press(Button::Primary, true, time);
        }
        if matches!(phase, Phase::Up | Phase::Cancelled) {
            self.input.finger = None;
            self.press(Button::Primary, false, time);
        }
    }

    fn touch(&mut self, window: WindowId, finger: u16, phase: Phase, position: Point) {
        let touches = self.objects_like(|object| matches!(object, Object::Touch));
        if touches.is_empty() {
            self.point_with_finger(window, finger, phase, position);
            return;
        }
        if self.is_dragging(Holder::Finger(finger)) {
            match phase {
                Phase::Down => {}
                Phase::Moved => self.move_drag(position, self.now),
                Phase::Up => self.drop_dragged(),
                Phase::Cancelled => {
                    self.cancel_drag();
                    self.drag = None;
                }
            }
            return;
        }
        if matches!(phase, Phase::Down | Phase::Moved) {
            self.input.last_touch = Some((finger, window, position));
        }
        let time = self.milliseconds();
        let id = i32::from(finger);
        let (event, serial): (&dyn Fn(u32, u32) -> Event, _) = match phase {
            Phase::Down => {
                let Some((surface, position)) = self.find(window, position) else {
                    return;
                };
                self.close_menus_except(surface);
                self.input.fingers.insert(finger, surface);
                let serial = self.next_serial();
                for (touch, _) in touches {
                    let event = Event::new(touch, 0).number(serial).number(time);
                    let event = event.number(surface).signed(id);
                    self.send(event.signed(position.x).signed(position.y));
                }
                return;
            }
            Phase::Moved => {
                let surface = self.input.fingers.get(&finger);
                let Some((_, left, top)) = surface.and_then(|surface| self.window_of(*surface))
                else {
                    return;
                };
                let position = inside(position, left, top);
                for (touch, _) in touches {
                    let event = Event::new(touch, 2).number(time).signed(id);
                    self.send(event.signed(position.x).signed(position.y));
                }
                return;
            }
            Phase::Up if self.input.fingers.remove(&finger).is_some() => (
                &|touch, serial| {
                    let event = Event::new(touch, 1).number(serial).number(time);
                    event.signed(id)
                },
                self.next_serial(),
            ),
            Phase::Up => return,
            Phase::Cancelled => {
                self.input.fingers.clear();
                (&|touch, _| Event::new(touch, 4), 0)
            }
        };
        for (touch, _) in touches {
            self.send(event(touch, serial));
        }
    }

    fn close_menus_except(&mut self, touched: u32) {
        let old = self.input.pointed.replace(touched);
        self.close_menus();
        self.input.pointed = old;
    }

    fn keyboards(&self) -> Vec<(u32, u32)> {
        self.objects_like(|object| matches!(object, Object::Keyboard))
    }

    /// Una tastiera nuova riceve la descrizione dei tasti, che va in un file.
    pub(crate) fn add_keyboard(&mut self, keyboard: u32, version: u32) {
        self.wants_keymap.push(keyboard);
        if version >= 4 {
            // Le ripetizioni le decide NOVA OS.
            self.send(Event::new(keyboard, 5).signed(0).signed(0));
        }
        if let Some(surface) = self.input.typed {
            self.enter_keyboard(keyboard, surface);
        }
    }

    /// Descrizione dei tasti da consegnare con [`Self::give_keymap`], se il programma ne attende una.
    #[must_use]
    pub fn wanted_keymap(&self) -> Option<Vec<u8>> {
        (!self.wants_keymap.is_empty()).then(|| self.input.keymap.text())
    }

    /// Consegna la descrizione, in un file che il programma può leggere. `share` ne crea un altro riferimento.
    pub fn give_keymap(&mut self, length: u32, mut share: impl FnMut() -> F) {
        const XKB: u32 = 1;
        for keyboard in core::mem::take(&mut self.wants_keymap) {
            self.sent_files.push_back(share());
            self.send(Event::new(keyboard, 0).number(XKB).number(length));
        }
        for character in core::mem::take(&mut self.input.postponed) {
            self.tap(character);
        }
    }

    fn enter_keyboard(&mut self, keyboard: u32, surface: u32) {
        let serial = self.next_serial();
        let event = Event::new(keyboard, 1).number(serial).number(surface);
        self.send(event.array(&[]));
        self.send_modifiers(keyboard, mask(self.input.modifiers));
    }

    fn send_modifiers(&mut self, keyboard: u32, mask: u32) {
        let serial = self.next_serial();
        let event = Event::new(keyboard, 4).number(serial).number(mask);
        self.send(event.number(0).number(0).number(0));
    }

    fn focus(&mut self, window: WindowId, is_focused: bool) {
        if is_focused {
            self.input.focused = Some(window);
            self.renew_clipboard();
        } else if self.input.focused == Some(window) {
            self.input.focused = None;
        }
        let surface = self.find_window(window);
        if let Some(surface) = surface
            && let Some(Role::Window(state)) =
                (self.surfaces.get_mut(&surface)).map(|surface| &mut surface.role)
        {
            state.is_focused = is_focused;
            self.configure(surface);
        }
        if !is_focused {
            self.input.modifiers = Modifiers::default();
        }
        self.move_focus();
    }

    /// Dà la tastiera al menu aperto per ultimo, o alla finestra.
    pub(crate) fn move_focus(&mut self) {
        let menu = self.menus().last().map(|(surface, _)| *surface);
        let window = self.input.focused.and_then(|id| self.find_window(id));
        let new = window.map(|window| menu.unwrap_or(window));
        let old = self.input.typed;
        if old == new {
            return;
        }
        self.input.typed = new;
        self.input.waiting = None;
        // Chi perde la tastiera considera rilasciati i tasti.
        self.input.keys.clear();
        for (keyboard, _) in self.keyboards() {
            if let Some(old) = old {
                let serial = self.next_serial();
                self.send(Event::new(keyboard, 2).number(serial).number(old));
            }
            if let Some(new) = new {
                self.enter_keyboard(keyboard, new);
            }
        }
    }

    /// Una superficie non esiste più.
    pub(crate) fn forget_surface(&mut self, id: u32) {
        if self.input.pointed == Some(id) {
            self.input.pointed = None;
        }
        if self.input.typed == Some(id) {
            self.input.typed = None;
            self.move_focus();
        }
        self.input.fingers.retain(|_, surface| *surface != id);
        self.forget_dragged(id);
    }

    fn send_key(&mut self, key: u32, is_pressed: bool, time: u32) {
        for (keyboard, _) in self.keyboards() {
            let serial = self.next_serial();
            let event = Event::new(keyboard, 3).number(serial).number(time);
            self.send(event.number(key).number(is_pressed.into()));
        }
        if is_pressed {
            self.input.keys.push(key);
        } else {
            self.input.keys.retain(|held| *held != key);
        }
    }

    /// Preme un tasto. Una ripetizione lo rilascia prima.
    fn push_key(&mut self, key: u32, time: u32) {
        if self.input.keys.contains(&key) {
            self.send_key(key, false, time);
        }
        self.send_key(key, true, time);
    }

    fn type_key(
        &mut self,
        code: u16,
        is_pressed: bool,
        is_repeated: bool,
        modifiers: Modifiers,
        time: Duration,
    ) {
        const ESCAPE: u16 = 0x29;
        if self.drag.is_some() && !self.is_dragging(Holder::Outside) && code == ESCAPE && is_pressed
        {
            self.cancel_drag();
            return;
        }
        if self.input.typed.is_none() {
            return;
        }
        let time = time.as_millis() as u32;
        let old = core::mem::replace(&mut self.input.modifiers, modifiers);
        if old != modifiers {
            self.change_modifiers(mask(modifiers));
            self.choose_action();
        }
        let is_printable = matches!(key(code), Key::Printable(_));
        match key(code) {
            Key::Printable(key) | Key::Other(key) if !is_pressed => {
                if self.input.keys.contains(&key) {
                    self.send_key(key, false, time);
                }
            }
            _ if !is_pressed => {}
            Key::Other(key) => self.push_key(key, time),
            Key::Printable(key) if !is_text(modifiers) => self.push_key(key, time),
            // Il carattere arriva subito dopo, se il tasto ne produce uno.
            _ => {}
        }
        self.input.waiting = (is_pressed && is_printable).then_some((code, is_repeated));
    }

    fn type_text(&mut self, character: char) {
        if self.input.typed.is_none() || self.keyboards().is_empty() {
            return;
        }
        let time = self.milliseconds();
        let modifiers = self.input.modifiers;
        if let Some((code, _)) = self.input.waiting.take()
            && let Key::Printable(key) = key(code)
        {
            // Un tasto premuto prima che arrivi la nuova descrizione attende con gli altri.
            if is_text(modifiers) && self.wants_keymap.is_empty() {
                match self.input.keymap.learn(code, modifiers.shift, character) {
                    Lesson::Known => {
                        self.push_key(key, time);
                        return;
                    }
                    Lesson::New => self.renew_keymap(),
                    Lesson::Elsewhere => {}
                }
            }
            // Con AltGr alcuni tasti hanno già inviato la scorciatoia, che non era voluta.
            if self.input.keys.contains(&key) {
                self.send_key(key, false, time);
            }
        }
        self.tap(character);
    }

    fn renew_keymap(&mut self) {
        let keyboards = self.keyboards().into_iter();
        self.wants_keymap = keyboards.map(|(keyboard, _)| keyboard).collect();
    }

    /// Preme e rilascia un tasto che produce `character`, qualunque cosa l'utente tenga premuto.
    fn tap(&mut self, character: char) {
        let place = self.input.keymap.find(character);
        let place = place.filter(|_| self.wants_keymap.is_empty());
        let Some((key, shift)) = place else {
            // Chi attende già una descrizione riprova con quella.
            if self.wants_keymap.is_empty() {
                self.input.keymap.add(character);
                self.renew_keymap();
            }
            self.input.postponed.push(character);
            return;
        };
        let time = self.milliseconds();
        let (held, needed) = (mask(self.input.modifiers), u32::from(shift));
        if held != needed {
            self.change_modifiers(needed);
        }
        self.push_key(key, time);
        self.send_key(key, false, time);
        if held != needed {
            self.change_modifiers(held);
        }
    }

    fn change_modifiers(&mut self, mask: u32) {
        for (keyboard, _) in self.keyboards() {
            self.send_modifiers(keyboard, mask);
        }
    }
}

/// Posizione rispetto a una superficie che comincia in `left` e `top`, in punti.
fn inside(position: Point, left: i32, top: i32) -> Point {
    Point {
        x: position.x.saturating_sub(left.saturating_mul(Point::UNIT)),
        y: position.y.saturating_sub(top.saturating_mul(Point::UNIT)),
    }
}
