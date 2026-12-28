//! Aspetto e posto delle parti della scrivania.

use nova_display_protocol::{Desktops, Margins, Panel, Place, Point, Size};
use nova_interaction::Operation;
use nova_preferences::{Component, Group, Movable};
use nova_ui::View;
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId, Zoom,
    icon_factor,
};
use nova_ui::theme::{DockPlacement, DockSize, ResolvedTheme, base};

use crate::controls::{self, CONTROLS};
use crate::edit::{self, DockLook, EDIT};
use crate::notifications::NOTIFICATIONS;
use crate::overview::OPEN_OVERVIEW;
use crate::{
    End, Installed, Menu, State, find, launcher, notifications, peek, permissions, updates, zoom,
};

pub const BAR: WidgetId = WidgetId::new("barra");
pub const DOCK: WidgetId = WidgetId::new("dock");
pub const MENU: WidgetId = WidgetId::new("menu");
/// Nome di un elemento del dock.
pub const NOTE: WidgetId = WidgetId::new("nome");
/// Pulsante che apre il launcher, nella barra e nel dock.
pub(crate) const APPLICATIONS: WidgetId = WidgetId::new("applicazioni");
/// Pulsante della barra che apre la ricerca.
pub(crate) const FIND: WidgetId = WidgetId::new("apri-la-ricerca");
pub(crate) const LAUNCHER: WidgetId = WidgetId::new("launcher");
/// Pulsante con l'elenco delle finestre.
/// Disposizione dei tasti in uso.
pub(crate) const KEYBOARD: WidgetId = WidgetId::new("disposizione-dei-tasti");
pub(crate) const WINDOWS: WidgetId = WidgetId::new("finestre");
pub(crate) const USER: WidgetId = WidgetId::new("utente");
pub(crate) const WINDOW: WidgetId = WidgetId::new("finestra");
/// Desktop virtuale, da zero.
pub(crate) const DESKTOP: WidgetId = WidgetId::new("desktop");
/// Spostano la finestra in uso in un altro desktop.
pub(crate) const MOVE_BACK: WidgetId = WidgetId::new("sposta-indietro");
pub(crate) const MOVE_ON: WidgetId = WidgetId::new("sposta-avanti");
pub(crate) const APPLICATION: WidgetId = WidgetId::new("applicazione");
pub(crate) const SETTINGS_ITEM: WidgetId = WidgetId::new("impostazioni");
pub(crate) const LOCK: WidgetId = WidgetId::new("blocca");
pub(crate) const LOG_OUT: WidgetId = WidgetId::new("esci");
pub(crate) const RESTART: WidgetId = WidgetId::new("riavvia");
pub(crate) const SHUT_DOWN: WidgetId = WidgetId::new("spegni");
/// Esce senza attendere le applicazioni.
pub(crate) const FORCE: WidgetId = WidgetId::new("comunque");
/// Conferma un'uscita scelta dalla ricerca.
pub(crate) const CONFIRM: WidgetId = WidgetId::new("conferma");
pub(crate) const CANCEL: WidgetId = WidgetId::new("annulla");
pub(crate) const CLOSE: WidgetId = WidgetId::new("chiudi");

/// Punti attorno a dock e menu, per ombra e bagliore.
pub(crate) const BORDER: f32 = 24.0;
/// Applicazioni nel dock laterale: l'altezza dello schermo non si conosce. Vale per la dimensione normale.
const MAX_SIDE: f32 = 8.0;
/// Finestre elencate nel menu.
const MAX_WINDOWS: usize = 12;
const MENU_WIDTH: f32 = 280.0;
/// Larghezza del nome di un elemento del dock, al massimo, e spazio attorno al testo.
const MAX_NOTE: f32 = 260.0;
const NOTE_PADDING: f32 = 6.0;
/// Tra la barra e un menu.
const MENU_GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Bar,
    Dock,
    Menu,
    /// Nome di ciò che si indica nel dock, o ciò che fa una pressione prolungata.
    Note,
    /// Nuova notifica, nell'angolo.
    Banner,
    /// Anteprime delle finestre di un'applicazione del dock.
    Peek,
}

impl Part {
    pub const COUNT: usize = 6;
    pub const ALL: [Self; Self::COUNT] = [
        Self::Bar,
        Self::Dock,
        Self::Menu,
        Self::Note,
        Self::Banner,
        Self::Peek,
    ];
}

impl State {
    /// Posto e dimensioni di una parte, bordo compreso, oppure `None` se non si mostra. `bar` è la schermata della
    /// barra, che ha già l'aspetto attuale.
    pub fn place(&mut self, part: Part, bar: &mut View) -> Option<(Panel, Size)> {
        let theme = *bar.theme();
        let radius = match part {
            Part::Bar => 0.0,
            Part::Dock => theme.theme.dock_radius,
            Part::Menu | Part::Note | Part::Banner | Part::Peek => base::RADIUS_XL,
        };
        let (place, border, gap, (width, height)) = match part {
            Part::Bar => {
                // La larghezza è quella dello schermo.
                let size = (self.width.max(1.0), bar_height(&theme));
                let place = if self.is_bar_low() {
                    Place::Bottom
                } else {
                    Place::Top
                };
                (place, 0.0, 0.0, size)
            }
            Part::Dock => {
                if self.width == 0.0 {
                    return None;
                }
                let size = bar.measure(dock(self, &theme));
                match theme.dock {
                    DockPlacement::Bottom => {
                        let gap = base::SPACE_3 + self.low_bar(&theme);
                        (Place::Bottom, BORDER, gap, size)
                    }
                    DockPlacement::Side => (Place::Left, BORDER, base::SPACE_4, size),
                }
            }
            Part::Menu if self.menu == Some(Menu::Overview) => {
                // Lo spazio libero lo conosce il servizio.
                (Place::Free, BORDER, base::SPACE_3, (1.0, 1.0))
            }
            Part::Menu => {
                let layer = match self.menu()? {
                    Menu::Launcher => launcher::layer(self, &theme),
                    Menu::Search => find::layer(self, &theme, None),
                    Menu::Notifications => notifications::list(self, &theme),
                    Menu::Controls => controls::layer(self, &theme),
                    Menu::Editing => edit::layer(self, &theme)?,
                    Menu::Permission => permissions::layer(self, &theme)?,
                    Menu::Updates => updates::layer(self, &theme),
                    _ => menu(self, &theme)?,
                };
                let mut size = bar.measure(layer);
                if self.menu == Some(Menu::Search) {
                    // Cresce con i risultati, poi scorrono.
                    size.1 = size.1.min(base::SIZE_LAUNCHER_HEIGHT);
                }
                let opener = match self.menu()? {
                    Menu::Launcher => Some(APPLICATIONS),
                    Menu::Windows => Some(WINDOWS),
                    Menu::User => Some(USER),
                    Menu::Notifications => Some(NOTIFICATIONS),
                    Menu::Controls => Some(CONTROLS),
                    Menu::Editing
                    | Menu::Overview
                    | Menu::Search
                    | Menu::Confirm(_)
                    | Menu::Leaving
                    | Menu::Permission
                    | Menu::Updates
                    | Menu::Notice(_) => None,
                };
                let bar_width = self.width;
                let face = self.face(Part::Bar);
                let opener = opener.and_then(|id| bar.state(&face)?.0.rect(id));
                let x = match opener {
                    // Accanto al lato destro il menu si allinea alla fine del pulsante.
                    Some(rect) if rect.x + size.0 > bar_width => rect.right() - size.0,
                    Some(rect) => rect.x,
                    None => (bar_width - size.0) / 2.0,
                };
                let x = x.max(0.0).round() as u16;
                let y = (bar_height(&theme) + MENU_GAP).round() as u16;
                // Edit Mode resta in alto: mentre si prova la posizione della barra non deve spostarsi. La ricerca ha un
                // posto suo, in cui cresce verso il basso.
                let is_high = matches!(self.menu, Some(Menu::Editing | Menu::Search));
                let y = if self.menu == Some(Menu::Search) {
                    y + base::SPACE_8 as u16
                } else {
                    y
                };
                let place = if self.is_bar_low() && !is_high {
                    Place::MenuAbove { x, y }
                } else {
                    Place::Menu { x, y }
                };
                (place, BORDER, 0.0, size)
            }
            Part::Banner => {
                let size = bar.measure(notifications::banner(self, &theme)?);
                (Place::Corner, BORDER, base::SPACE_3, size)
            }
            Part::Peek => {
                let icon = self.peeked().filter(|_| self.menu.is_none())?;
                let (x, y) = icon.spot;
                let size = bar.measure(peek::layer(self, &theme)?);
                let place = match theme.dock {
                    // Il posto non dipende da quanto sono ingrandite le icone: tornano piccole quando il puntatore va
                    // sul pannello.
                    DockPlacement::Bottom => {
                        let (x, y) = self.above_dock(bar, &theme, x, self.zooms());
                        Place::PreviewsAbove { x, y }
                    }
                    DockPlacement::Side => {
                        let (x, y) = self.beside_dock(&theme, y, size.1);
                        let bar = bar_height(&theme) - self.low_bar(&theme) + MENU_GAP;
                        Place::Previews {
                            x,
                            y: y.max(bar as u16),
                        }
                    }
                };
                (place, BORDER, 0.0, size)
            }
            Part::Note => {
                let note = self.noted().filter(|_| self.menu.is_none())?;
                let (part, (x, y)) = (note.part, note.spot);
                let style = theme.text(base::TYPE_CAPTION);
                let widths = note
                    .text
                    .lines()
                    .map(|line| bar.text_width(line, style).ceil());
                let text = widths.fold(0.0, f32::max);
                let ring = note.share.map_or(0.0, |_| RING * icon_factor(&theme));
                let beside = note.share.map_or(0.0, |_| ring + base::SPACE_2);
                let width = text.min(MAX_NOTE) + beside + 2.0 * NOTE_PADDING + 2.0;
                let text = note.text.lines().count() as f32 * style.line_height;
                let height = text.max(ring) + 2.0 * NOTE_PADDING;
                let low_bar = self.low_bar(&theme);
                let place = match theme.dock {
                    _ if part == Part::Bar && self.is_bar_low() => Place::NoteAbove {
                        x: x.round() as u16,
                        y: (low_bar + MENU_GAP).round() as u16,
                    },
                    _ if part == Part::Bar => Place::Note {
                        x: (x - width / 2.0).max(0.0).round() as u16,
                        y: (bar_height(&theme) + MENU_GAP).round() as u16,
                    },
                    DockPlacement::Bottom => {
                        let (x, y) = self.above_dock(bar, &theme, x, self.is_zoomed());
                        Place::NoteAbove { x, y }
                    }
                    DockPlacement::Side => {
                        let (x, y) = self.beside_dock(&theme, y, height);
                        Place::Note { x, y }
                    }
                };
                (place, BORDER, 0.0, (width, height))
            }
        };
        let side = |length: f32| (length + 2.0 * border).ceil() as u32;
        let size = Size::new(side(width), side(height))?;
        let panel = Panel {
            place,
            border: border as u16,
            gap: gap as u16,
            radius: radius as u16,
        };
        Some((panel, size))
    }
}

impl State {
    /// Spazio che la barra occupa in basso.
    fn low_bar(&self, theme: &ResolvedTheme) -> f32 {
        if self.is_bar_low() {
            bar_height(theme)
        } else {
            0.0
        }
    }

    /// Centro e distanza dal lato inferiore di ciò che sta sopra al punto `x` del dock in basso.
    fn above_dock(
        &self,
        bar: &mut View,
        theme: &ResolvedTheme,
        x: f32,
        is_zoomed: bool,
    ) -> (u16, u16) {
        let dock = bar.measure(dock(self, theme)).0;
        let x = (self.width - dock) / 2.0 - BORDER + x;
        let y = self.low_bar(theme)
            + base::SPACE_3
            + sized(base::SIZE_DOCK, theme.dock_size)
            + self.overhang(theme, is_zoomed)
            + base::SPACE_2;
        (x.round() as u16, y as u16)
    }

    /// Angolo di ciò che sta accanto al punto `y` del dock laterale, alto `height`.
    fn beside_dock(&self, theme: &ResolvedTheme, y: f32, height: f32) -> (u16, u16) {
        let top = bar_height(theme) - self.low_bar(theme) + base::SPACE_4 - BORDER;
        let x = base::SPACE_4 + sized(base::SIZE_DOCK_SIDE, theme.dock_size) + base::SPACE_2;
        (x as u16, (top + y - height / 2.0).round() as u16)
    }

    /// Quanto le icone ingrandite escono dal dock in basso.
    fn overhang(&self, theme: &ResolvedTheme, is_zoomed: bool) -> f32 {
        if !is_zoomed {
            return 0.0;
        }
        let icon = sized(base::SIZE_DOCK_ICON, theme.dock_size);
        let above = (sized(base::SIZE_DOCK, theme.dock_size) - icon) / 2.0;
        (icon * zoom::growth(DockPlacement::Bottom).0 - above)
            .max(0.0)
            .ceil()
    }

    fn noted(&self) -> Option<Note> {
        self.hold_note().or_else(|| {
            // Il pannello con le anteprime ha già il nome.
            let (name, item) = self.pointed.as_ref().filter(|_| self.peeked().is_none())?;
            let center = item.center();
            Some(Note {
                text: name.clone(),
                part: Part::Dock,
                spot: (center.x, center.y),
                share: None,
            })
        })
    }
}

/// Testo accanto a un punto di una parte.
pub(crate) struct Note {
    pub(crate) text: String,
    pub(crate) part: Part,
    /// In punti, dall'angolo della parte.
    pub(crate) spot: (f32, f32),
    /// Quanto è trascorso di una pressione prolungata.
    pub(crate) share: Option<f32>,
}

/// Anello di una pressione prolungata, con il testo al 100%.
const RING: f32 = 24.0;

fn bar_height(theme: &ResolvedTheme) -> f32 {
    let text = theme.text(base::TYPE_BODY).line_height;
    base::SIZE_TOPBAR.max(text + base::SPACE_4).ceil()
}

pub(crate) fn margins(state: &State, theme: &ResolvedTheme) -> Margins {
    let bottom = state.low_bar(theme);
    let mut margins = Margins {
        top: (bar_height(theme) - bottom) as u16,
        bottom: bottom as u16,
        left: 0,
    };
    match theme.dock {
        DockPlacement::Bottom => {
            margins.bottom +=
                (sized(base::SIZE_DOCK, theme.dock_size) + base::SPACE_3 + base::SPACE_2) as u16;
        }
        DockPlacement::Side => {
            margins.left = (sized(base::SIZE_DOCK_SIDE, theme.dock_size)
                + base::SPACE_4
                + base::SPACE_2) as u16;
        }
    }
    margins
}

/// Con meno spazio, per esempio con il testo grande, la barra mostra solo l'ora. In punti con il testo al 100%.
const DATE_WIDTH: f32 = 900.0;

pub(crate) fn bar(state: &State, theme: &ResolvedTheme, width: f32) -> Layer {
    let Desktops { current, count } = state.desktops;
    let desktop = match count {
        1 => String::new(),
        _ => format!("{} di {count}", desktop_name(current)),
    };
    let date = if !state.shows(Component::Date) || width < DATE_WIDTH * theme.text_scale.factor() {
        ""
    } else {
        state.date.as_str()
    };
    let system = if state.shows(Component::SystemName) {
        "NOVA OS"
    } else {
        ""
    };
    let mut content = vec![
        Node::row([]).width(Length::Fixed(base::SPACE_1)),
        Node::picture("simbolo-semplificato", 24.0),
        Node::text(system, TextRole::Heading),
        Node::button(APPLICATIONS, "Applicazioni", ButtonStyle::Plain),
        Node::button(WINDOWS, "Finestre", ButtonStyle::Plain),
        Node::text(desktop, TextRole::Body).secondary(),
        Node::spacer(),
    ];
    // Chi scrive con due alfabeti deve sapere quale sta usando.
    content.extend(
        state
            .layout
            .map(|layout| Node::button(KEYBOARD, layout.label(), ButtonStyle::Plain)),
    );
    content.push(Node::icon_button(FIND, "search", "Cerca"));
    for movable in state.order().of(Group::Bar) {
        match movable {
            Movable::Clock => {
                content.push(Node::text(date, TextRole::Label).secondary());
                content.push(Node::text(state.time.as_str(), TextRole::Label));
            }
            Movable::Controls => {
                content.push(Node::icon_button(CONTROLS, "sliders", "Controlli rapidi"));
            }
            Movable::Notifications => content.push(notifications::button(state)),
            Movable::User => content.push(user(state)),
            _ => {}
        }
    }
    content.push(Node::row([]).width(Length::Fixed(base::SPACE_1)));
    let content = Node::row(content)
        .gap(base::SPACE_3)
        .padding(base::SPACE_1)
        .surface(Surface::Bar);
    let area = Rect::new(0.0, 0.0, width, bar_height(theme));
    Layer::new(BAR, "Barra", area, content)
}

fn user(state: &State) -> Node {
    let name = state.user.as_str();
    if state.shows(Component::UserName) {
        Node::button(USER, name, ButtonStyle::Plain).leading_icon("user")
    } else {
        // Il nome resta per chi usa un lettore dello schermo.
        Node::icon_button(USER, "user", name)
    }
}

/// Applicazioni che entrano nel dock: le preferite, poi le altre aperte. Se sono troppe restano prima quelle aperte.
fn shown(state: &State, limit: usize) -> Vec<usize> {
    let favorites = state.favorites().iter();
    let running = state.running.iter().map(|(_, name)| name);
    let mut indices = Vec::new();
    for name in favorites.chain(running) {
        if let Some(index) = state.find(name)
            && !indices.contains(&index)
        {
            indices.push(index);
        }
    }
    let is_running = |index: &usize| state.is_running(&state.installed[*index].name);
    while indices.len() > limit {
        let last = indices.iter().rposition(|index| !is_running(index));
        indices.remove(last.unwrap_or(indices.len() - 1));
    }
    indices
}

/// Le applicazioni senza un'icona propria si riconoscono dall'iniziale.
pub(crate) fn with_icon(installed: &Installed, item: impl FnOnce(&'static str) -> Node) -> Node {
    match installed.icon {
        Some(icon) => item(icon),
        None => item("application").with_initial(),
    }
}

/// Misura del dock, secondo la dimensione scelta dall'utente. Un numero intero dà bordi netti.
fn sized(length: f32, size: DockSize) -> f32 {
    (length * size.factor()).round()
}

/// Elemento del dock in un punto della sua superficie: lo zero apre il launcher. Prima del primo e dopo l'ultimo continua
/// a contare.
pub(crate) fn dock_item_at(look: DockLook, position: Point) -> i32 {
    let pitch = sized(base::SIZE_DOCK_PITCH, look.size);
    let length = match look.placement {
        DockPlacement::Bottom => position.x,
        DockPlacement::Side => position.y,
    };
    let length = length as f32 / Point::UNIT as f32;
    ((length - dock_start(look)) / pitch).floor() as i32
}

/// Dove comincia il primo posto del dock nella sua superficie: ogni icona sta al centro del proprio.
fn dock_start(look: DockLook) -> f32 {
    let space = sized(base::SIZE_DOCK_PITCH, look.size) - sized(base::SIZE_DOCK_ICON, look.size);
    BORDER
        + match look.placement {
            DockPlacement::Bottom => base::SPACE_2 / 2.0,
            DockPlacement::Side => base::SPACE_4 - space / 2.0,
        }
}

pub(crate) fn dock(state: &State, theme: &ResolvedTheme) -> Layer {
    let [height, side, icon_size, pitch] = [
        base::SIZE_DOCK,
        base::SIZE_DOCK_SIDE,
        base::SIZE_DOCK_ICON,
        base::SIZE_DOCK_PITCH,
    ]
    .map(|length| sized(length, theme.dock_size));
    let space = pitch - icon_size;
    let limit = match theme.dock {
        DockPlacement::Side => (MAX_SIDE / theme.dock_size.factor()) as usize,
        DockPlacement::Bottom => {
            let free = state.width - 2.0 * base::SPACE_4;
            ((free / pitch) as usize).max(2)
        }
    };
    let applications = shown(state, limit - 1).into_iter().map(|index| {
        let installed = &state.installed[index];
        let id = APPLICATION.item(index as u32);
        let is_running = state.is_running(&installed.name);
        with_icon(installed, |icon| {
            Node::dock_item(id, icon, icon_size, installed.title.as_str(), is_running)
        })
    });
    let launcher = Node::dock_item(
        LAUNCHER,
        "simbolo-semplificato",
        icon_size,
        "Applicazioni",
        false,
    );
    let start = dock_start(DockLook {
        placement: theme.dock,
        size: theme.dock_size,
    });
    let (growth, from) = zoom::growth(theme.dock);
    let zoomed = |(index, item): (usize, Node)| {
        if !state.zooms() {
            return item;
        }
        let center = start + (index as f32 + 0.5) * pitch;
        item.zoomed(Zoom {
            factor: state.zoom_at(theme.dock, center, pitch),
            largest: 1.0 + growth,
            from,
            reach: space / 2.0,
        })
    };
    let items = [launcher].into_iter().chain(applications).enumerate();
    let items: Vec<Node> = items.map(zoomed).collect();
    let count = items.len() as f32;
    let (size, root) = match theme.dock {
        DockPlacement::Bottom => (
            (count * pitch + base::SPACE_2, height),
            Node::row([Node::spacer(), Node::row(items).gap(space), Node::spacer()])
                .padding((height - icon_size) / 2.0)
                .surface(Surface::Dock),
        ),
        DockPlacement::Side => (
            (side, 0.0),
            Node::column(items)
                .align(Align::Center)
                .gap(space)
                .padding(base::SPACE_4)
                .surface(Surface::Panel),
        ),
    };
    let area = Rect::new(BORDER, BORDER, size.0, size.1);
    Layer::new(DOCK, "Dock", area, root)
}

pub(crate) fn desktop_name(index: u8) -> String {
    format!("Desktop {}", index + 1)
}

/// Desktop aperti e ciò che ci si può fare. Vuoto finché non c'è una finestra: un desktop solo e vuoto non serve.
fn desktops(state: &State) -> Vec<Node> {
    let Desktops { current, count } = state.desktops;
    if state.windows.is_empty() {
        return Vec::new();
    }
    let mut items = vec![Node::separator()];
    if count > 1 {
        items.extend((0..count).map(|index| {
            let detail = (index == current).then_some("Visibile");
            Node::menu_item(DESKTOP.item(index.into()), desktop_name(index), detail)
        }));
    }
    let is_used = state.windows.iter().any(|window| window.desktop == current);
    if is_used && count < Desktops::MAX {
        items.push(Node::menu_item(
            DESKTOP.item(count.into()),
            "Nuovo desktop",
            None,
        ));
    }
    for (id, text) in [
        (MOVE_BACK, "Sposta nel desktop precedente"),
        (MOVE_ON, "Sposta nel desktop seguente"),
    ] {
        if state.moved(id).is_some() {
            items.push(Node::menu_item(id, text, None));
        }
    }
    items
}

impl State {
    /// Finestra e desktop di una voce che la sposta, se si può.
    pub(crate) fn moved(&self, id: WidgetId) -> Option<(u64, u8)> {
        let Desktops { current, count } = self.desktops;
        let number = self.current?;
        let index = if id == MOVE_BACK {
            current.checked_sub(1)?
        } else if id == MOVE_ON {
            current + 1
        } else {
            return None;
        };
        let here = self
            .windows
            .iter()
            .filter(|window| window.desktop == current);
        // Da sola in un desktop non ha bisogno di uno nuovo.
        let can_open = count < Desktops::MAX && here.count() > 1;
        (index < count || can_open).then_some((number, index))
    }
}

pub(crate) fn menu(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let note = |text: String| {
        Node::row([Node::paragraph(text, TextRole::Caption).secondary()]).padding(base::SPACE_2)
    };
    let (name, items) = match state.menu()? {
        // Hanno una forma propria.
        Menu::Launcher
        | Menu::Search
        | Menu::Notifications
        | Menu::Controls
        | Menu::Updates
        | Menu::Editing
        | Menu::Overview
        | Menu::Permission => {
            return None;
        }
        Menu::Windows => {
            let mut items: Vec<Node> = (0..)
                .zip(state.windows.iter().take(MAX_WINDOWS))
                .map(|(index, window)| {
                    let is_current = state.current == Some(window.number);
                    let title = match window.title.as_str() {
                        "" => "Senza titolo",
                        title => title,
                    };
                    let detail = if is_current {
                        Some("In uso".into())
                    } else if window.is_minimized {
                        Some("A icona".into())
                    } else {
                        let is_elsewhere = window.desktop != state.desktops.current;
                        is_elsewhere.then(|| desktop_name(window.desktop))
                    };
                    Node::menu_item(WINDOW.item(index), title, detail.as_deref())
                })
                .collect();
            match state.windows.len().saturating_sub(MAX_WINDOWS) {
                _ if items.is_empty() => items.push(note("Nessuna finestra aperta".into())),
                0 => {}
                others => items.push(note(format!("Altre {others} nella panoramica"))),
            }
            items.extend(desktops(state));
            if !state.windows.is_empty() {
                let shortcut = state.shortcut(Operation::WindowOverview);
                items.push(Node::menu_item(
                    OPEN_OVERVIEW,
                    "Panoramica",
                    shortcut.as_deref(),
                ));
            }
            ("Finestre", items)
        }
        Menu::User => {
            let mut items = vec![note(format!(
                "Accesso di {}. Uscendo si chiudono anche le applicazioni aperte.",
                state.user
            ))];
            if state.has_settings() {
                let shortcut = state.shortcut(Operation::Settings);
                items.push(Node::menu_item(
                    SETTINGS_ITEM,
                    "Impostazioni",
                    shortcut.as_deref(),
                ));
            }
            let shortcut = state.shortcut(Operation::EditMode);
            items.push(Node::menu_item(
                EDIT,
                "Modifica la scrivania",
                shortcut.as_deref(),
            ));
            if state.can_lock {
                let shortcut = state.shortcut(Operation::LockScreen);
                items.push(Node::menu_item(LOCK, "Blocca", shortcut.as_deref()));
            }
            items.extend([
                Node::menu_item(LOG_OUT, "Esci", None),
                Node::menu_item(RESTART, "Riavvia", None),
                Node::menu_item(SHUT_DOWN, "Spegni", None),
            ]);
            ("Utente", items)
        }
        Menu::Leaving => {
            let leaving = state.leaving?;
            let cancel = Node::menu_item(CANCEL, "Annulla", None);
            let items = if leaving.is_late {
                let mut titles: Vec<&str> = Vec::new();
                for window in &state.windows {
                    let title = state.owner(window.application);
                    if !titles.contains(&title) {
                        titles.push(title);
                    }
                }
                let text = format!(
                    "Ancora aperte: {}. Se continui, ciò che non hai salvato va perso.",
                    titles.join(", ")
                );
                let force = match leaving.end {
                    End::LogOut => "Esci comunque",
                    End::Restart => "Riavvia comunque",
                    End::ShutDown => "Spegni comunque",
                };
                vec![note(text), cancel, Node::menu_item(FORCE, force, None)]
            } else {
                vec![
                    note("Attendo che le applicazioni si chiudano.".into()),
                    cancel,
                ]
            };
            ("Uscita", items)
        }
        Menu::Confirm(end) => {
            let (question, answer) = match end {
                End::LogOut => ("Vuoi uscire?", "Esci"),
                End::Restart => ("Vuoi riavviare il computer?", "Riavvia"),
                End::ShutDown => ("Vuoi spegnere il computer?", "Spegni"),
            };
            // La prima voce ha il focus: chi preme Invio due volte non spegne.
            let items = vec![
                note(question.into()),
                Node::menu_item(CANCEL, "Annulla", None),
                Node::menu_item(CONFIRM, answer, None),
            ];
            ("Conferma", items)
        }
        Menu::Notice(text) => {
            let items = vec![note(text.clone()), Node::menu_item(CLOSE, "Chiudi", None)];
            ("Avviso", items)
        }
    };
    let root = Node::column(items).padding(6.0).surface(Surface::Panel);
    let width = MENU_WIDTH * theme.text_scale.factor();
    let area = Rect::new(BORDER, BORDER, width, 0.0);
    Some(Layer::new(MENU, name, area, root).modality(Modality::Popup))
}

/// Nome di ciò che si indica nel dock, o ciò che fa una pressione prolungata.
pub(crate) fn note(state: &State, width: f32) -> Option<Layer> {
    let note = state.noted()?;
    let lines = note.text.lines();
    let content = if let Some(share) = note.share {
        let lines = lines.map(|line| Node::text(line, TextRole::Caption));
        let lines = Node::column(lines.collect::<Vec<_>>());
        Node::row([Node::ring(share, RING), lines]).gap(base::SPACE_2)
    } else {
        let lines = lines.map(|line| {
            Node::row([
                Node::spacer(),
                Node::text(line, TextRole::Caption),
                Node::spacer(),
            ])
        });
        Node::column(lines.collect::<Vec<_>>())
    };
    let root = content.padding(NOTE_PADDING).surface(Surface::Panel);
    // La superficie è grande quanto serve al testo: vedere `State::place`.
    let area = Rect::new(BORDER, BORDER, width - 2.0 * BORDER, 0.0);
    Some(Layer::new(NOTE, "Nome", area, root))
}
