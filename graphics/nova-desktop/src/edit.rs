//! Edit Mode: modifica di dock, barra, launcher e Controlli rapidi, con anteprima.
//!
//! Nulla si salva prima della conferma: se la scrivania si interrompe, torna la disposizione di prima.

use std::time::Duration;

use nova_display_protocol::{Appearance, Button, EventKind, Phase, Point, Pointing};
use nova_interaction::Operation;
use nova_preferences::{Component, Group, Hidden, Movable, Order};
use nova_ui::core::{
    ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{DockPlacement, DockSize, Motion, ResolvedTheme, base};

use crate::dock::dock_item_at;
use crate::layers::{BORDER, DOCK, MENU, Note};
use crate::notifications::free_width;
use crate::{Command, Installed, Menu, Part, State, controls, launcher};

pub(crate) const EDIT: WidgetId = WidgetId::new("modifica-dock");
const HANDLES: WidgetId = WidgetId::new("dock-in-modifica");
const GRIP: WidgetId = WidgetId::new("maniglie-del-dock");
const LEAVE: WidgetId = WidgetId::new("esci-senza-salvare");
/// Parte della scrivania da modificare.
const SECTION: WidgetId = WidgetId::new("parte-da-modificare");
const VISIBLE: WidgetId = WidgetId::new("parte-visibile");
const BOTTOM: WidgetId = WidgetId::new("dock-in-basso");
const SIDE: WidgetId = WidgetId::new("dock-di-lato");
pub(crate) const SIZE: WidgetId = WidgetId::new("dimensione-del-dock");
pub(crate) const ORDER: WidgetId = WidgetId::new("ordine");
const BAR_TOP: WidgetId = WidgetId::new("barra-in-alto");
const BAR_BOTTOM: WidgetId = WidgetId::new("barra-in-basso");
const BEFORE: WidgetId = WidgetId::new("prima");
const AFTER: WidgetId = WidgetId::new("dopo");
/// Le stesse frecce, per le parti di barra, launcher e Controlli rapidi.
const EARLIER: WidgetId = WidgetId::new("parte-prima");
const LATER: WidgetId = WidgetId::new("parte-dopo");
const REMOVE: WidgetId = WidgetId::new("togli");
const UNDO: WidgetId = WidgetId::new("annulla-modifica");
const RESET: WidgetId = WidgetId::new("ripristina");
const DONE: WidgetId = WidgetId::new("fine");

const WIDTH: f32 = 380.0;
/// Applicazioni visibili insieme nell'elenco.
const ROWS: usize = 4;
/// Punti di cui un dito o il mouse si può muovere durante una pressione.
const SLOP: f32 = 8.0;

/// Aspetto del dock, come lo descrivono le preferenze.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockLook {
    pub placement: DockPlacement,
    pub size: DockSize,
}

impl DockLook {
    #[must_use]
    pub fn applied(self, appearance: Appearance) -> Appearance {
        Appearance {
            has_side_dock: self.placement == DockPlacement::Side,
            dock_percent: self.size.percent(),
            ..appearance
        }
    }
}

/// Dock sullo schermo e posizione suggerita dal tema.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    pub(crate) look: DockLook,
    suggested: DockPlacement,
    motion: Motion,
}

impl Shown {
    pub(crate) fn new(theme: &ResolvedTheme) -> Self {
        Self {
            look: DockLook {
                placement: theme.dock,
                size: theme.dock_size,
            },
            suggested: theme.theme.suggested_dock,
            motion: theme.motion,
        }
    }

    pub(crate) fn placement(&self) -> DockPlacement {
        self.look.placement
    }

    /// L'utente non ha chiesto meno movimento.
    pub(crate) fn has_motion(&self) -> bool {
        self.motion == Motion::Full
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Dock,
    Bar,
    Launcher,
    Controls,
}

impl Section {
    const ALL: [Self; 4] = [Self::Dock, Self::Bar, Self::Launcher, Self::Controls];

    fn name(self) -> &'static str {
        match self {
            Self::Dock => "Dock",
            Self::Bar => "Barra",
            Self::Launcher => "Launcher",
            Self::Controls => "Controlli",
        }
    }

    /// Ciò che si può nascondere.
    fn components(self) -> &'static [(Component, &'static str)] {
        match self {
            Self::Dock => &[],
            Self::Bar => &[
                (Component::SystemName, "Nome del sistema"),
                (Component::Date, "Data"),
                (Component::UserName, "Nome dell'utente"),
            ],
            Self::Launcher => &[
                (Component::Favorites, "Applicazioni preferite"),
                (Component::Recent, "Applicazioni recenti"),
            ],
            Self::Controls => &[
                (Component::Network, "Rete"),
                (Component::Volume, "Volume"),
                (Component::Version, "Versione del sistema"),
            ],
        }
    }

    /// Ciò che si può spostare. L'ordine del dock è quello delle applicazioni preferite.
    fn group(self) -> Option<Group> {
        match self {
            Self::Dock => None,
            Self::Bar => Some(Group::Bar),
            Self::Launcher => Some(Group::Launcher),
            Self::Controls => Some(Group::Controls),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Arrangement {
    look: DockLook,
    /// L'utente ha chiesto la posizione del tema, qualunque sia.
    follows_theme: bool,
    favorites: Vec<String>,
    hidden: Hidden,
    order: Order,
    is_bar_low: bool,
}

#[derive(Debug)]
pub(crate) struct Editing {
    section: Section,
    initial: Arrangement,
    current: Arrangement,
    /// Disposizioni precedenti, dalla prima.
    history: Vec<Arrangement>,
    /// L'ultima modifica viene dal cursore: le successive ne fanno parte.
    is_sliding: bool,
    /// Applicazione che l'utente sta trascinando nel dock.
    dragged: Option<Dragged>,
}

#[derive(Debug)]
struct Dragged {
    name: String,
    /// `None` per il mouse.
    finger: Option<u16>,
    /// Quante modifiche c'erano prima: un trascinamento interrotto le ritrova.
    changes: usize,
}

/// Dopo quanto compare ciò che una pressione farà.
const NOTE_DELAY: Duration = Duration::from_millis(250);
/// Tempo tra due posizioni dell'anello.
const RING_FRAME: Duration = Duration::from_millis(40);

/// Pressione sul dock o sulla barra.
#[derive(Clone, Debug)]
pub(crate) struct Hold {
    section: Section,
    start: Duration,
    /// `None` per il mouse.
    finger: Option<u16>,
    origin: Option<Point>,
    /// Che cosa farà e dopo quanto, dal grado più breve. Vuoto finché non si conosce.
    presses: Vec<(Operation, Duration)>,
    /// Quanti gradi sono passati. Rilasciando vale l'ultimo.
    reached: usize,
    has_keyboard: bool,
}

impl Hold {
    fn part(&self) -> Part {
        match self.section {
            Section::Bar => Part::Bar,
            _ => Part::Dock,
        }
    }

    /// Quanto è trascorso di tutta la pressione, da 0 a 1. Con le animazioni ridotte avanza solo a ogni grado.
    fn share(&self, now: Duration, motion: Motion) -> f32 {
        let Some((_, end)) = self.presses.last() else {
            return 0.0;
        };
        let past = match motion {
            Motion::Full => now.saturating_sub(self.start),
            Motion::Reduced | Motion::Off => {
                let last = self.reached.checked_sub(1);
                last.map_or(Duration::ZERO, |last| self.presses[last].1)
            }
        };
        past.div_duration_f32(*end).min(1.0)
    }

    /// L'operazione del grado raggiunto.
    fn operation(&self) -> Option<Operation> {
        let (operation, _) = self.presses.get(self.reached.checked_sub(1)?)?;
        Some(*operation)
    }
}

impl State {
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Applicazioni preferite, nell'ordine che l'utente sta provando.
    pub(crate) fn favorites(&self) -> &[String] {
        match &self.editing {
            Some(editing) => &editing.current.favorites,
            None => self.applications.favorites(),
        }
    }

    /// Parte che si sta modificando.
    pub(crate) fn section(&self) -> Option<Section> {
        self.editing.as_ref().map(|editing| editing.section)
    }

    /// L'utente vuole vedere questa parte, secondo la disposizione che sta provando.
    pub(crate) fn shows(&self, component: Component) -> bool {
        let hidden = match &self.editing {
            Some(editing) => editing.current.hidden,
            None => self.applications.hidden,
        };
        !hidden.contains(component)
    }

    /// Ordine delle parti, secondo la disposizione che l'utente sta provando.
    pub(crate) fn order(&self) -> &Order {
        match &self.editing {
            Some(editing) => &editing.current.order,
            None => &self.applications.order,
        }
    }

    pub(crate) fn is_bar_low(&self) -> bool {
        match &self.editing {
            Some(editing) => editing.current.is_bar_low,
            None => self.applications.is_bar_low,
        }
    }

    pub(crate) fn start_editing(&mut self) {
        let Some(shown) = self.shown else {
            return;
        };
        let initial = Arrangement {
            look: shown.look,
            follows_theme: false,
            favorites: self.applications.favorites().to_vec(),
            hidden: self.applications.hidden,
            order: self.applications.order,
            is_bar_low: self.applications.is_bar_low,
        };
        self.editing = Some(Editing {
            section: Section::Dock,
            current: initial.clone(),
            initial,
            history: Vec::new(),
            is_sliding: false,
            dragged: None,
        });
    }

    /// Lascia le modifiche non confermate.
    pub(crate) fn stop_editing(&mut self) {
        if let Some(editing) = self.editing.take()
            && editing.current.look != editing.initial.look
        {
            self.commands.push(Command::ShowDock(None));
        }
    }

    /// Restituisce falso se il componente non appartiene a Edit Mode.
    pub(crate) fn edit(&mut self, id: WidgetId) -> bool {
        let Some(editing) = &mut self.editing else {
            return false;
        };
        let mut next = editing.current.clone();
        if id == LEAVE {
            self.close_menu();
            return true;
        } else if id == DONE {
            self.finish_editing();
            return true;
        } else if id == UNDO {
            if let Some(previous) = editing.history.pop() {
                editing.current = previous;
                editing.is_sliding = false;
                self.show_dock();
            }
            return true;
        } else if id == BOTTOM || id == SIDE {
            next.follows_theme = false;
            next.look.placement = if id == SIDE {
                DockPlacement::Side
            } else {
                DockPlacement::Bottom
            };
        } else if id == BAR_TOP || id == BAR_BOTTOM {
            next.is_bar_low = id == BAR_BOTTOM;
        } else if let Some(section) =
            (Section::ALL.into_iter()).find(|section| id == SECTION.item(*section as u32))
        {
            self.edit_section(section);
            return true;
        } else if let Some((component, _)) = (editing.section.components().iter())
            .find(|(component, _)| id == VISIBLE.item(*component as u32))
        {
            let is_hidden = next.hidden.contains(*component);
            next.hidden.set(*component, !is_hidden);
        } else if let Some((movable, is_forward)) = moved(id, editing) {
            next.order.shift(movable, is_forward);
        } else if id == RESET
            && let Some(group) = editing.section.group()
        {
            for (component, _) in editing.section.components() {
                next.hidden.set(*component, false);
            }
            next.order.reset(group);
            next.is_bar_low &= editing.section != Section::Bar;
        } else if id == RESET {
            next.follows_theme = true;
            next.look = DockLook {
                placement: self
                    .shown
                    .map_or(next.look.placement, |shown| shown.suggested),
                size: DockSize::NORMAL,
            };
        } else {
            let visible = visible(&next.favorites, &self.installed);
            let find = |button: WidgetId| {
                visible.iter().position(|index| {
                    let name = &next.favorites[*index];
                    let mut installed = self.installed.iter();
                    let index = installed.position(|installed| installed.name == *name);
                    index.is_some_and(|index| id == button.item(index as u32))
                })
            };
            if let Some(place) = find(BEFORE) {
                if let Some(before) = place.checked_sub(1) {
                    next.favorites.swap(visible[before], visible[place]);
                }
            } else if let Some(place) = find(AFTER) {
                if let Some(after) = visible.get(place + 1) {
                    next.favorites.swap(visible[place], *after);
                }
            } else if let Some(place) = find(REMOVE) {
                next.favorites.remove(visible[place]);
            } else {
                // Il resto del dock non si usa mentre lo si modifica.
                return id == GRIP;
            }
        }
        self.arrange(next, false);
        true
    }

    fn edit_section(&mut self, section: Section) {
        if let Some(editing) = &mut self.editing {
            editing.section = section;
            editing.is_sliding = false;
            self.scroll = 0.0;
            self.read_controls();
        }
    }

    /// `value` va da zero a uno.
    pub(crate) fn resize_dock(&mut self, value: f32) {
        let Some(editing) = &self.editing else {
            return;
        };
        let mut next = editing.current.clone();
        next.look.size = DockSize::at(value);
        self.arrange(next, true);
    }

    fn arrange(&mut self, next: Arrangement, is_sliding: bool) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        if next == editing.current {
            return;
        }
        let previous = std::mem::replace(&mut editing.current, next);
        if !(is_sliding && editing.is_sliding) {
            editing.history.push(previous);
        }
        editing.is_sliding = is_sliding;
        self.show_dock();
    }

    /// Comincia a trascinare l'applicazione preferita che sta in un punto del dock.
    fn drag(&mut self, finger: Option<u16>, position: Point) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let favorites = &editing.current.favorites;
        let item = dock_item_at(editing.current.look, position);
        // Il primo posto è dell'elenco delle applicazioni, che non si sposta.
        let place = usize::try_from(item - 1).ok();
        let visible = visible(favorites, &self.installed);
        editing.dragged = place
            .and_then(|place| visible.get(place))
            .map(|index| Dragged {
                name: favorites[*index].clone(),
                finger,
                changes: editing.history.len(),
            });
        editing.is_sliding = false;
    }

    /// L'applicazione trascinata prende subito il posto su cui si trova il dito o il puntatore.
    fn dragged(&mut self, finger: Option<u16>, position: Point) {
        let Some(editing) = &self.editing else {
            return;
        };
        let Some(dragged) = editing.dragged.as_ref().filter(|it| it.finger == finger) else {
            return;
        };
        let mut next = editing.current.clone();
        let visible = visible(&next.favorites, &self.installed);
        let place = visible
            .iter()
            .position(|index| next.favorites[*index] == dragged.name);
        let Some(place) = place else {
            return;
        };
        let item = dock_item_at(next.look, position) - 1;
        let target = item.clamp(0, visible.len() as i32 - 1) as usize;
        let name = next.favorites.remove(visible[place]);
        next.favorites.insert(visible[target], name);
        self.arrange(next, true);
    }

    fn drop_dragged(&mut self, finger: Option<u16>, is_cancelled: bool) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let Some(dragged) = editing.dragged.take_if(|it| it.finger == finger) else {
            return;
        };
        editing.is_sliding = false;
        if editing.history.len() <= dragged.changes {
            return;
        }
        // Riportarla dov'era non è una modifica.
        let is_back = editing.history.last() == Some(&editing.current);
        if (is_cancelled || is_back)
            && let Some(previous) = editing.history.pop()
        {
            editing.current = previous;
            self.show_dock();
        }
    }

    fn show_dock(&mut self) {
        if let Some(editing) = &self.editing {
            let look = editing.current.look;
            self.commands.push(Command::ShowDock(Some(look)));
        }
    }

    fn finish_editing(&mut self) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        let Arrangement {
            look,
            follows_theme,
            favorites,
            hidden,
            order,
            is_bar_low,
        } = editing.current;
        let mut changes = String::new();
        if follows_theme {
            changes.push_str("dock = tema\n");
        } else if look.placement != editing.initial.look.placement {
            changes.push_str(match look.placement {
                DockPlacement::Bottom => "dock = basso\n",
                DockPlacement::Side => "dock = lato\n",
            });
        }
        if look.size != editing.initial.look.size {
            changes.push_str(&format!("dimensione-dock = {}%\n", look.size.percent()));
        }
        let initial = &editing.initial;
        if favorites != initial.favorites
            || hidden != initial.hidden
            || order != initial.order
            || is_bar_low != initial.is_bar_low
        {
            self.applications.arrange(&favorites);
            self.applications.hidden = hidden;
            self.applications.order = order;
            self.applications.is_bar_low = is_bar_low;
            self.commands.push(Command::SaveApplications);
        }
        if !changes.is_empty() {
            self.commands.push(Command::SaveDock(changes));
        }
        self.close_menu();
    }

    /// Un evento del dock o della barra: il pulsante secondario e una lunga pressione aprono Edit Mode. Le altre parti
    /// non si modificano così.
    ///
    /// In Edit Mode si trascinano le applicazioni preferite nel dock.
    pub fn pressed(&mut self, part: Part, event: EventKind) {
        if let EventKind::CarriedMoved(position) = event {
            if part == Part::Dock {
                self.carried_moved(position);
            }
            return;
        }
        if part == Part::Dock {
            self.zoom_event(event);
        }
        self.peek_event(part, event);
        let section = match part {
            Part::Dock => Section::Dock,
            Part::Bar => Section::Bar,
            _ => return,
        };
        if self.is_editing() {
            if part == Part::Dock {
                if let EventKind::PointerMoved { position, .. } = event {
                    self.pointer = position;
                }
                self.dragged_or_dropped(event);
            }
            return;
        }
        if let EventKind::PointerMoved { position, .. } = event {
            self.pointer = position;
        }
        match event {
            EventKind::PointerButton {
                button: Button::Secondary,
                is_pressed: true,
                ..
            } => {
                self.end_hold();
                self.open_editing(section);
            }
            EventKind::PointerButton {
                button: Button::Primary,
                is_pressed: true,
                ..
            } => self.hold(section, None, None),
            EventKind::Touch {
                finger,
                phase: Phase::Down,
                position,
            } => {
                // Con più dita non è una pressione.
                if self.end_hold().is_none() {
                    self.hold(section, Some(finger), Some(position));
                }
            }
            EventKind::PointerMoved { position, .. } => {
                if (self.hold.as_ref()).is_some_and(|hold| hold.finger.is_none()) {
                    self.held_moved(position);
                }
            }
            EventKind::Touch {
                finger,
                phase: Phase::Moved,
                position,
            } => {
                if (self.hold.as_ref()).is_some_and(|hold| hold.finger == Some(finger)) {
                    self.held_moved(position);
                }
            }
            EventKind::PointerButton {
                button: Button::Primary,
                ..
            }
            | EventKind::Touch {
                phase: Phase::Up, ..
            } => self.released(),
            EventKind::PointerButton { .. } | EventKind::Touch { .. } | EventKind::PointerLeft => {
                self.end_hold();
            }
            _ => {}
        }
    }

    fn dragged_or_dropped(&mut self, event: EventKind) {
        match event {
            EventKind::PointerButton {
                button: Button::Primary,
                is_pressed: true,
                ..
            } => self.drag(None, self.pointer),
            EventKind::PointerMoved { position, .. } => self.dragged(None, position),
            EventKind::PointerButton {
                button: Button::Primary,
                ..
            } => self.drop_dragged(None, false),
            EventKind::PointerLeft => self.drop_dragged(None, true),
            EventKind::Touch {
                finger,
                phase,
                position,
            } => match phase {
                Phase::Down => self.drag(Some(finger), position),
                Phase::Moved => self.dragged(Some(finger), position),
                Phase::Up => self.drop_dragged(Some(finger), false),
                Phase::Cancelled => self.drop_dragged(Some(finger), true),
            },
            _ => {}
        }
    }

    fn hold(&mut self, section: Section, finger: Option<u16>, origin: Option<Point>) {
        self.hold = Some(Hold {
            section,
            start: self.now,
            finger,
            origin,
            presses: Vec::new(),
            reached: 0,
            has_keyboard: false,
        });
        self.commands.push(Command::ReadHold);
    }

    fn held_moved(&mut self, position: Point) {
        let allowed = self.pointing.allowed(SLOP);
        let Some(hold) = &mut self.hold else {
            return;
        };
        let origin = *hold.origin.get_or_insert(position);
        let distance = |a: i32, b: i32| (a - b) as f32 / Point::UNIT as f32;
        if distance(position.x, origin.x).hypot(distance(position.y, origin.y)) > allowed {
            self.end_hold();
        }
    }

    pub fn set_pointing(&mut self, pointing: Pointing) {
        self.pointing = pointing;
    }

    /// Risposta a [`Command::ReadHold`]: gradi e millisecondi, dal più breve. Nessuno se l'utente non li usa.
    pub fn hold_read(&mut self, presses: impl Iterator<Item = (Operation, u32)>) {
        let Some(hold) = &mut self.hold else {
            return;
        };
        let time = |time: u32| Duration::from_millis(time.into());
        hold.presses = presses
            .map(|(operation, after)| (operation, time(after)))
            .collect();
        if hold.presses.is_empty() {
            self.hold = None;
        }
    }

    /// Quando la pressione arriva al grado seguente.
    pub(crate) fn hold_end(&self) -> Option<Duration> {
        let hold = self.hold.as_ref()?;
        Some(hold.start + hold.presses.get(hold.reached)?.1)
    }

    /// Quando cambia ciò che si vede della pressione, prima del grado seguente.
    pub(crate) fn hold_frame(&self) -> Option<Duration> {
        let hold = self.hold.as_ref().filter(|hold| !hold.presses.is_empty())?;
        let appears = hold.start + NOTE_DELAY;
        if self.now < appears {
            return Some(appears);
        }
        let is_moving = self.shown.is_some_and(|shown| shown.has_motion());
        is_moving.then(|| self.now + RING_FRAME)
    }

    /// Se la pressione ha raggiunto un altro grado lo mostra, e se è l'ultimo ne esegue l'operazione. La prima volta
    /// restituisce l'evento che la annulla nella sua parte: al rilascio non si deve avviare un'applicazione.
    pub fn check_hold(&mut self) -> Option<(Part, EventKind)> {
        if self.hold_end()? > self.now {
            return None;
        }
        let hold = self.hold.as_mut()?;
        hold.reached += 1;
        let is_first = hold.reached == 1;
        let part = hold.part();
        let event = match hold.finger {
            Some(finger) => EventKind::Touch {
                finger,
                phase: Phase::Cancelled,
                position: hold.origin.unwrap_or_default(),
            },
            None => EventKind::PointerLeft,
        };
        if hold.reached == hold.presses.len() {
            self.released();
        } else if is_first {
            hold.has_keyboard = true;
            // Per poter annullare con Esc.
            self.commands.push(Command::TakeKeyboard(part));
        }
        is_first.then_some((part, event))
    }

    pub(crate) fn end_hold(&mut self) -> Option<Hold> {
        let hold = self.hold.take();
        if hold.as_ref().is_some_and(|hold| hold.has_keyboard) {
            self.commands.push(Command::ReturnKeyboard);
        }
        hold
    }

    /// Chi rilascia dopo aver raggiunto un grado esegue la sua operazione.
    fn released(&mut self) {
        let Some(hold) = self.end_hold() else {
            return;
        };
        if let Some(operation) = hold.operation() {
            self.pressed_long(operation, hold.section);
        }
    }

    /// Che cosa succede rilasciando e continuando, una riga ciascuno. Un clic normale finisce prima che compaia.
    pub(crate) fn hold_note(&self) -> Option<Note> {
        let hold = self.hold.as_ref()?;
        if self.now < hold.start + NOTE_DELAY && hold.reached == 0 {
            return None;
        }
        let next = hold.presses.get(hold.reached)?.0.label();
        let text = match hold.operation() {
            Some(now) => format!("Rilascia: {}\nContinua: {next}", now.label()),
            None => format!("Continua: {next}"),
        };
        let motion = self.shown.map_or(Motion::Off, |shown| shown.motion);
        let place = hold.origin.unwrap_or(self.pointer);
        let points = |value: i32| value as f32 / Point::UNIT as f32;
        Some(Note {
            text,
            part: hold.part(),
            spot: (points(place.x), points(place.y)),
            share: Some(hold.share(self.now, motion)),
        })
    }

    fn pressed_long(&mut self, operation: Operation, section: Section) {
        let menu = match operation {
            Operation::EditMode => return self.open_editing(section),
            Operation::Settings => return self.open_settings(),
            Operation::Launcher => Menu::Launcher,
            Operation::WindowOverview => Menu::Overview,
            Operation::Notifications => Menu::Notifications,
            Operation::QuickControls => Menu::Controls,
            _ => return,
        };
        self.toggle(menu);
    }

    pub(crate) fn open_editing(&mut self, section: Section) {
        if !self.is_editing() {
            self.open_menu(Menu::Editing);
        }
        self.edit_section(section);
    }
}

/// Posizioni delle preferite che si vedono: un'applicazione tolta resta tra le scelte dell'utente, ma non ha un'icona.
fn visible(favorites: &[String], installed: &[Installed]) -> Vec<usize> {
    let is_installed = |name: &String| installed.iter().any(|installed| installed.name == *name);
    let places = favorites.iter().enumerate();
    places
        .filter(|(_, name)| is_installed(name))
        .map(|(index, _)| index)
        .collect()
}

/// Parte di cui si è premuta una freccia, e se va verso la fine.
fn moved(id: WidgetId, editing: &Editing) -> Option<(Movable, bool)> {
    let mut parts = editing.current.order.of(editing.section.group()?);
    parts.find_map(|movable| {
        let number = movable as u32;
        let is_forward = id == LATER.item(number);
        (is_forward || id == EARLIER.item(number)).then_some((movable, is_forward))
    })
}

/// Il nome di una parte e, se si può anche nascondere, che cosa la nasconde.
fn described(movable: Movable) -> (&'static str, Option<Component>) {
    match movable {
        Movable::Clock => ("Data e ora", None),
        Movable::Controls => ("Controlli rapidi", None),
        Movable::Notifications => ("Notifiche", None),
        Movable::User => ("Utente", None),
        Movable::Favorites => ("Applicazioni preferite", Some(Component::Favorites)),
        Movable::Recent => ("Applicazioni recenti", Some(Component::Recent)),
        Movable::Network => ("Rete", Some(Component::Network)),
        Movable::Volume => ("Volume", Some(Component::Volume)),
        Movable::Quiet => ("Non disturbare", None),
        Movable::Version => ("Versione del sistema", Some(Component::Version)),
    }
}

/// Maniglie attorno al dock.
pub(crate) fn handles(state: &State) -> Option<Layer> {
    state
        .section()
        .filter(|section| *section == Section::Dock)?;
    let grip = Node::grip(GRIP, "Dock in modifica", true);
    Some(Layer::covering(HANDLES, "Dock in modifica", DOCK, grip))
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let editing = state.editing.as_ref()?;
    let title = Node::row([
        Node::text("Modifica la scrivania", TextRole::Heading),
        Node::spacer(),
        Node::icon_button(LEAVE, "close", "Esci senza salvare"),
    ]);
    let mut rows = vec![title, sections(editing.section, theme)];
    match editing.section {
        Section::Dock => rows.extend(dock(state, theme, editing.current.look)),
        section => rows.extend(components(state, section)),
    }
    rows.push(Node::separator());
    rows.push(
        Node::row([
            Node::button(UNDO, "Annulla modifica", ButtonStyle::Plain)
                .disabled(editing.history.is_empty()),
            Node::button(RESET, "Ripristina", ButtonStyle::Plain),
            Node::spacer(),
            Node::button(DONE, "Fine", ButtonStyle::Primary),
        ])
        .gap(base::SPACE_1),
    );
    let root = Node::column(rows)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
    let area = Rect::new(BORDER, BORDER, free_width(state, theme, WIDTH), 0.0);
    Some(Layer::new(MENU, "Modifica la scrivania", area, root).modality(Modality::Popup))
}

/// Scelta della parte da modificare.
fn sections(current: Section, theme: &ResolvedTheme) -> Node {
    let choice = |section: Section| {
        let id = SECTION.item(section as u32);
        Node::radio(id, section.name(), section == current).width(Length::Fill)
    };
    let [dock, bar, launcher, controls] = Section::ALL.map(choice);
    // Con il testo grande quattro nomi su una riga non entrano.
    if theme.text_scale.factor() > 1.0 {
        let rows = [Node::row([dock, bar]), Node::row([launcher, controls])];
        return Node::column(rows);
    }
    Node::row([dock, bar, launcher, controls])
}

/// Ciò che si può nascondere o spostare, e l'anteprima di ciò che dalla scrivania non si vede.
fn components(state: &State, section: Section) -> Vec<Node> {
    let switch = |component: Component, name: &'static str| {
        let id = VISIBLE.item(component as u32);
        Node::switch(id, name, state.shows(component))
    };
    let mut rows = Vec::new();
    // Le altre parti hanno l'interruttore accanto alle frecce.
    if section == Section::Bar {
        let is_low = state.is_bar_low();
        rows.push(Node::text("Posizione", TextRole::Label));
        rows.push(Node::row([
            Node::radio(BAR_TOP, "In alto", !is_low).width(Length::Fill),
            Node::radio(BAR_BOTTOM, "In basso", is_low).width(Length::Fill),
        ]));
        let switches = section.components().iter();
        rows.extend(switches.map(|(component, name)| switch(*component, name)));
        rows.push(Node::text("Ordine", TextRole::Label));
    }
    let movable: Vec<Movable> = (section.group().into_iter())
        .flat_map(|group| state.order().of(group))
        .collect();
    let count = movable.len();
    let parts = movable.into_iter().enumerate().map(|(place, movable)| {
        let (name, component) = described(movable);
        let ids = [EARLIER, LATER].map(|id| id.item(movable as u32));
        let mut row = match component {
            Some(component) => vec![switch(component, name).width(Length::Fill)],
            None => vec![Node::text(name, TextRole::Body), Node::spacer()],
        };
        row.extend(arrows(ids, name, [place == 0, place + 1 == count]));
        Node::row(row).gap(base::SPACE_1)
    });
    rows.push(Node::column(parts.collect::<Vec<_>>()));
    let preview = match section {
        Section::Dock | Section::Bar => return rows,
        Section::Launcher => launcher::chosen(state),
        Section::Controls => controls::rows(state),
    };
    rows.push(Node::text("Anteprima", TextRole::Label));
    if preview.is_empty() {
        rows.push(Node::text("Nessuna sezione", TextRole::Body).secondary());
    } else {
        let preview = Node::column(preview).gap(base::SPACE_2);
        rows.push(
            preview
                .padding(base::SPACE_3)
                .surface(Surface::Card)
                .inert(),
        );
    }
    rows
}

/// Posizione, dimensione e applicazioni del dock.
fn dock(state: &State, theme: &ResolvedTheme, look: DockLook) -> Vec<Node> {
    let is_side = look.placement == DockPlacement::Side;
    let placement = Node::row([
        Node::radio(BOTTOM, "In basso", !is_side).width(Length::Fill),
        Node::radio(SIDE, "A sinistra", is_side).width(Length::Fill),
    ]);
    let size = Node::slider(SIZE, "Dimensione", look.size.position())
        .steps(DockSize::STEPS)
        .value_text(format!("{}%", look.size.percent()));
    vec![
        Node::text("Posizione", TextRole::Label),
        placement,
        Node::text("Dimensione", TextRole::Label),
        size,
        Node::text("Ordine delle applicazioni preferite", TextRole::Label),
        order(state, theme),
    ]
}

/// Pulsanti che spostano un elemento prima e dopo. Il primo elemento e l'ultimo si spostano in un solo verso.
fn arrows([before, after]: [WidgetId; 2], name: &str, [is_first, is_last]: [bool; 2]) -> [Node; 2] {
    [
        Node::icon_button(before, "arrow-left", format!("Sposta {name} prima")).disabled(is_first),
        Node::icon_button(after, "arrow-right", format!("Sposta {name} dopo")).disabled(is_last),
    ]
}

/// Applicazioni preferite, con i pulsanti per spostarle.
fn order(state: &State, theme: &ResolvedTheme) -> Node {
    let indices: Vec<usize> = state
        .favorites()
        .iter()
        .filter_map(|name| state.find(name))
        .collect();
    if indices.is_empty() {
        let text = "Nessuna: aggiungile dal launcher.";
        return Node::paragraph(text, TextRole::Caption).secondary();
    }
    let last = indices.len() - 1;
    let rows: Vec<Node> = indices
        .iter()
        .enumerate()
        .map(|(place, index)| {
            let title = &state.installed[*index].title;
            let id = *index as u32;
            let ids = [BEFORE.item(id), AFTER.item(id)];
            let [before, after] = arrows(ids, title, [place == 0, place == last]);
            Node::row([
                Node::text(title.as_str(), TextRole::Body),
                Node::spacer(),
                before,
                after,
                Node::icon_button(REMOVE.item(id), "close", format!("Togli {title} dal dock")),
            ])
            .gap(base::SPACE_1)
        })
        .collect();
    let count = rows.len().min(ROWS) as f32;
    let row = base::SIZE_HIT_MIN * theme.text_scale.factor();
    let list = Node::column(rows).gap(base::SPACE_1);
    Node::scroll(ORDER, "Applicazioni preferite", state.scroll, list)
        .height(Length::Fixed(count * (row + base::SPACE_1)))
}
