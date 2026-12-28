use crate::frame::Element;
use crate::node::Kind;
use crate::paint::slider_track;
use crate::{EditCommand, Frame, Modality, Motion, Point, Rect, WidgetId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    /// Maiusc+Tab.
    BackTab,
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    PageUp,
    PageDown,
    /// Vale in un campo di testo. Altrove è un tasto qualsiasi, oppure una scorciatoia dell'applicazione.
    Edit(EditCommand),
    /// Carattere già tradotto dalla disposizione di tastiera; lo spazio è un carattere.
    Character(char),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiEvent {
    PointerMoved(Point),
    PointerPressed(Point),
    PointerReleased(Point),
    /// La pressione è diventata un altro gesto: il rilascio non deve attivare nulla.
    PointerCancelled,
    /// Il puntatore non è più sulla schermata, oppure il dito si è sollevato.
    PointerLeft,
    /// La finestra riceve la tastiera, oppure non più.
    WindowFocused(bool),
    KeyPressed(Key),
}

/// Richiesta all'applicazione, che decide se e come cambiare il proprio stato.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Activate(WidgetId),
    SetValue(WidgetId, f32),
    Edit(WidgetId, EditCommand),
    /// Nuova parte nascosta in alto di una zona scorrevole.
    Scroll(WidgetId, f32),
    /// Invio in un campo di testo.
    Submit(WidgetId),
    /// Chiusura del livello modale indicato.
    Dismiss(WidgetId),
}

/// Focus e puntatore: è l'unico stato che il toolkit conserva fra i frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Interaction {
    focus: Option<WidgetId>,
    /// Il contorno compare solo quando si usa la tastiera.
    focus_visible: bool,
    /// Dove si trova il puntatore. Assente fuori dalla finestra e quando si usa il tocco.
    pointer: Option<Point>,
    hover: Option<WidgetId>,
    pressed: Option<WidgetId>,
    /// Distanza tra il punto premuto e l'inizio del cursore della barra di scorrimento.
    grab: f32,
    /// Binario del cursore premuto, com'era in quel momento: il nuovo valore può cambiare la disposizione, per
    /// esempio con la dimensione del testo, e il puntatore fermo ne sceglierebbe un altro.
    track: Rect,
    /// La finestra non riceve la tastiera: focus e cursore non si vedono.
    inactive: bool,
    /// Livello modale aperto e focus da ripristinare alla sua chiusura.
    modal: Option<(WidgetId, Option<WidgetId>)>,
}

impl Interaction {
    pub fn focus(&self) -> Option<WidgetId> {
        self.focus
    }

    /// Componente sotto al puntatore, oppure quello indicato dal contorno se si usa la tastiera.
    pub fn pointed(&self) -> Option<WidgetId> {
        self.hover.or(self.focus.filter(|_| self.focus_visible()))
    }

    /// Porta il focus su un componente, per esempio un campo richiamato con una scorciatoia.
    pub fn set_focus(&mut self, frame: &Frame, id: WidgetId) {
        self.sync(frame);
        if frame.focusable().any(|element| element.id == Some(id)) {
            self.focus = Some(id);
            self.focus_visible = true;
        }
    }

    /// Componente tenuto premuto, anche se il puntatore ne è uscito.
    pub fn pressed(&self) -> Option<WidgetId> {
        self.pressed
    }

    pub fn focus_visible(&self) -> bool {
        self.focus_visible && !self.inactive
    }

    /// La finestra riceve la tastiera.
    pub fn is_active(&self) -> bool {
        !self.inactive
    }

    pub(crate) fn is_hovered(&self, id: Option<WidgetId>) -> bool {
        id.is_some() && self.hover == id
    }

    /// Premuto, anche se il puntatore ne è uscito.
    pub(crate) fn is_dragged(&self, id: Option<WidgetId>) -> bool {
        id.is_some() && self.pressed == id
    }

    pub(crate) fn is_pressed(&self, id: Option<WidgetId>) -> bool {
        id.is_some() && self.pressed == id && self.hover == id
    }

    /// Allinea il focus alla schermata: entra nei livelli modali, torna dov'era alla loro
    /// chiusura e abbandona i componenti spariti. Va chiamato dopo ogni nuovo [`Frame`].
    pub fn sync(&mut self, frame: &Frame) {
        let open = frame.modal().map(|index| frame.layers[index].id);
        match (self.modal, open) {
            (Some((current, _)), Some(id)) if current == id => {}
            (previous, Some(id)) => {
                // Con due livelli modali in successione si conserva il primo focus.
                let restore = previous.map_or(self.focus, |(_, restore)| restore);
                self.modal = Some((id, restore));
                self.focus = frame.focusable().next().and_then(|element| element.id);
            }
            (Some((_, restore)), None) => {
                self.modal = None;
                self.focus = restore;
            }
            (None, None) => {}
        }
        if !frame.focusable().any(|element| element.id == self.focus) {
            self.focus = None;
        }
        let exists = |id: &WidgetId| frame.find(*id).is_some();
        self.pressed = self.pressed.filter(exists);
        // Con il puntatore fermo può essersi spostata la schermata.
        self.hover = self
            .pointer
            .and_then(|point| frame.hit(point))
            .and_then(|element| element.id);
    }

    pub fn handle(&mut self, frame: &Frame, event: UiEvent) -> Option<Action> {
        match event {
            UiEvent::PointerMoved(point)
            | UiEvent::PointerPressed(point)
            | UiEvent::PointerReleased(point) => self.pointer = Some(point),
            UiEvent::PointerLeft => self.pointer = None,
            _ => {}
        }
        self.sync(frame);
        match event {
            UiEvent::PointerMoved(point) => self.drag(frame, point),
            UiEvent::PointerPressed(point) => self.press(frame, point),
            UiEvent::PointerReleased(point) => {
                let pressed = self.pressed.take()?;
                let element = frame.hit(point)?;
                let activates = element.id == Some(pressed)
                    && element.accepts_input()
                    && !matches!(
                        element.kind,
                        Kind::Slider { .. } | Kind::Field { .. } | Kind::Page { .. }
                    );
                activates.then_some(Action::Activate(pressed))
            }
            UiEvent::PointerCancelled => {
                self.pressed = None;
                None
            }
            UiEvent::PointerLeft => {
                self.pressed = None;
                None
            }
            UiEvent::WindowFocused(is_focused) => {
                self.inactive = !is_focused;
                self.pressed = None;
                None
            }
            UiEvent::KeyPressed(key) => self.key(frame, key),
        }
    }

    fn press(&mut self, frame: &Frame, point: Point) -> Option<Action> {
        self.focus_visible = false;
        if let Some(modal) = frame.modal()
            && !frame
                .layer_at(point)
                .is_some_and(|layer| frame.is_reachable(layer))
        {
            let layer = &frame.layers[modal];
            return (layer.modality == Modality::Popup).then_some(Action::Dismiss(layer.id));
        }
        let element = frame.hit(point);
        if let Some(area) = element.filter(|element| element.is_on_bar(point)) {
            // La barra non toglie il focus al componente in uso.
            let thumb = area.scroll_thumb()?;
            self.pressed = area.id;
            self.grab = if thumb.contains(Point {
                x: thumb.x,
                ..point
            }) {
                point.y - thumb.y
            } else {
                thumb.height / 2.0
            };
            return self.drag(frame, point);
        }
        let element = element.filter(|element| element.is_focusable());
        self.focus = element.and_then(|element| element.id);
        self.pressed = element
            .filter(|element| element.accepts_input())
            .and_then(|element| element.id);
        if let Some(element) = element {
            self.track = slider_track(&frame.theme, element.rect);
        }
        self.drag(frame, point)
    }

    /// Aggiorna il cursore o la barra tenuti premuti, anche se il puntatore ne è uscito.
    fn drag(&self, frame: &Frame, point: Point) -> Option<Action> {
        let id = self.pressed?;
        let element = frame.find(id)?;
        let value = match element.kind {
            Kind::Slider { value, .. } => value,
            Kind::Scroll { .. } => return element.scroll_for_thumb(point.y - self.grab),
            _ => return None,
        };
        let next = ((point.x - self.track.x) / self.track.width).clamp(0.0, 1.0);
        (next != value).then_some(Action::SetValue(id, next))
    }

    fn key(&mut self, frame: &Frame, key: Key) -> Option<Action> {
        match key {
            Key::Tab | Key::BackTab => {
                self.move_focus(frame, key == Key::BackTab, |_| true);
                return None;
            }
            Key::Escape => {
                let layer = &frame.layers[frame.modal()?];
                return Some(Action::Dismiss(layer.id));
            }
            Key::PageUp | Key::PageDown => {
                return frame.scroll_page(self.focus, key == Key::PageUp);
            }
            _ => {}
        }
        let element = frame.find(self.focus?)?;
        let id = element.id?;
        let is_field = matches!(element.kind, Kind::Field { .. });
        let key = match key {
            Key::Edit(command) if !is_field => without_selection(command)?,
            key => key,
        };
        self.focus_visible = true;
        if self.move_between_siblings(frame, element, key) || !element.accepts_input() {
            return None;
        }
        match (&element.kind, key) {
            (Kind::Slider { value, step, .. }, _) => {
                let next = match key {
                    Key::Left | Key::Down => value - step,
                    Key::Right | Key::Up => value + step,
                    Key::Home => 0.0,
                    Key::End => 1.0,
                    _ => return None,
                }
                .clamp(0.0, 1.0);
                (next != *value).then_some(Action::SetValue(id, next))
            }
            (Kind::Field { .. }, Key::Enter) => Some(Action::Submit(id)),
            (Kind::Field { .. }, _) => {
                let command = match key {
                    Key::Character(character) if !character.is_control() => {
                        EditCommand::Insert(character)
                    }
                    Key::Backspace => EditCommand::Backspace,
                    Key::Delete => EditCommand::Delete,
                    Key::Left => EditCommand::Move(Motion::Left),
                    Key::Right => EditCommand::Move(Motion::Right),
                    Key::Home => EditCommand::Move(Motion::Start),
                    Key::End => EditCommand::Move(Motion::End),
                    Key::Edit(command) => command,
                    _ => return None,
                };
                Some(Action::Edit(id, command))
            }
            (_, Key::Enter | Key::Character(' ')) => Some(Action::Activate(id)),
            _ => None,
        }
    }

    /// Frecce negli elenchi: in verticale per menu e navigazione, in orizzontale nelle griglie. Il dock può essere
    /// disposto in entrambi i modi.
    fn move_between_siblings(&mut self, frame: &Frame, element: &Element, key: Key) -> bool {
        if matches!(element.kind, Kind::Field { .. }) && matches!(key, Key::Up | Key::Down) {
            // Da una ricerca si passa ai risultati.
            self.move_focus(frame, key == Key::Up, |_| true);
            return true;
        }
        let backward = match (&element.kind, key) {
            (
                Kind::NavItem { .. }
                | Kind::MenuItem { .. }
                | Kind::ListItem { .. }
                | Kind::Radio { .. }
                | Kind::DockItem { .. },
                Key::Up,
            )
            | (
                Kind::DockItem { .. }
                | Kind::GridItem { .. }
                | Kind::Preview { .. }
                | Kind::Radio { .. },
                Key::Left,
            ) => true,
            (
                Kind::NavItem { .. }
                | Kind::MenuItem { .. }
                | Kind::ListItem { .. }
                | Kind::Radio { .. }
                | Kind::DockItem { .. },
                Key::Down,
            )
            | (
                Kind::DockItem { .. }
                | Kind::GridItem { .. }
                | Kind::Preview { .. }
                | Kind::Radio { .. },
                Key::Right,
            ) => false,
            _ => return false,
        };
        self.move_focus(frame, backward, |other| element.is_sibling(other));
        true
    }

    /// Sposta il focus fra i componenti ammessi, ricominciando da capo alla fine.
    fn move_focus(&mut self, frame: &Frame, backward: bool, allowed: impl Fn(&Element) -> bool) {
        self.focus_visible = true;
        let order = || frame.focusable().filter(|element| allowed(element));
        let count = order().count();
        if count == 0 {
            return;
        }
        let next = match (
            order().position(|element| element.id == self.focus),
            backward,
        ) {
            (Some(index), true) => (index + count - 1) % count,
            (Some(index), false) => (index + 1) % count,
            (None, true) => count - 1,
            (None, false) => 0,
        };
        self.focus = order().nth(next).and_then(|element| element.id);
    }
}

/// Con Maiusc, le frecce si muovono tra i componenti come senza.
fn without_selection(command: EditCommand) -> Option<Key> {
    match command {
        EditCommand::Select(Motion::Left) => Some(Key::Left),
        EditCommand::Select(Motion::Right) => Some(Key::Right),
        EditCommand::Select(Motion::Start) => Some(Key::Home),
        EditCommand::Select(Motion::End) => Some(Key::End),
        _ => None,
    }
}
