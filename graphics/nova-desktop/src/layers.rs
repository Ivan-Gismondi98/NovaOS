//! Aspetto e posto delle parti della scrivania.

use nova_display_protocol::{Margins, Panel, Place, Size};
use nova_ui::View;
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{DockPlacement, ResolvedTheme, base};

use crate::{Installed, Menu, State};

pub const BAR: WidgetId = WidgetId::new("barra");
pub const DOCK: WidgetId = WidgetId::new("dock");
pub const MENU: WidgetId = WidgetId::new("menu");
/// Pulsante con l'elenco delle finestre.
pub(crate) const WINDOWS: WidgetId = WidgetId::new("finestre");
pub(crate) const USER: WidgetId = WidgetId::new("utente");
pub(crate) const WINDOW: WidgetId = WidgetId::new("finestra");
pub(crate) const APPLICATION: WidgetId = WidgetId::new("applicazione");
pub(crate) const LOG_OUT: WidgetId = WidgetId::new("esci");
pub(crate) const CLOSE: WidgetId = WidgetId::new("chiudi");

/// Punti attorno a dock e menu, per ombra e bagliore.
const BORDER: f32 = 24.0;
/// Applicazioni nel dock laterale: l'altezza dello schermo non si conosce.
const MAX_SIDE: usize = 8;
/// Finestre elencate nel menu.
const MAX_WINDOWS: usize = 12;
const MENU_WIDTH: f32 = 280.0;
/// Tra la barra e un menu.
const MENU_GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Bar,
    Dock,
    Menu,
}

impl Part {
    pub const ALL: [Self; 3] = [Self::Bar, Self::Dock, Self::Menu];
}

impl State {
    /// Posto e dimensioni di una parte, bordo compreso, oppure `None` se non si mostra. `bar` è la schermata della
    /// barra, che ha già l'aspetto attuale.
    pub fn place(&mut self, part: Part, bar: &mut View) -> Option<(Panel, Size)> {
        let theme = *bar.theme();
        let (place, border, gap, (width, height)) = match part {
            Part::Bar => {
                // La larghezza è quella dello schermo.
                let size = (self.width.max(1.0), bar_height(&theme));
                (Place::Top, 0.0, 0.0, size)
            }
            Part::Dock => {
                if self.installed.is_empty() || self.width == 0.0 {
                    return None;
                }
                let size = bar.measure(dock(self, &theme));
                match theme.dock {
                    DockPlacement::Bottom => (Place::Bottom, BORDER, base::SPACE_3, size),
                    DockPlacement::Side => (Place::Left, BORDER, base::SPACE_4, size),
                }
            }
            Part::Menu => {
                let size = bar.measure(menu(self, &theme)?);
                let opener = match self.menu()? {
                    Menu::Windows => Some(WINDOWS),
                    Menu::User => Some(USER),
                    Menu::Notice(_) => None,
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
                let place = Place::Menu {
                    x: x.max(0.0).round() as u16,
                    y: (bar_height(&theme) + MENU_GAP).round() as u16,
                };
                (place, BORDER, 0.0, size)
            }
        };
        let side = |length: f32| (length + 2.0 * border).ceil() as u32;
        let size = Size::new(side(width), side(height))?;
        let panel = Panel {
            place,
            border: border as u16,
            gap: gap as u16,
        };
        Some((panel, size))
    }
}

fn bar_height(theme: &ResolvedTheme) -> f32 {
    let text = theme.text(base::TYPE_BODY).line_height;
    base::SIZE_TOPBAR.max(text + base::SPACE_4).ceil()
}

pub(crate) fn margins(state: &State, theme: &ResolvedTheme) -> Margins {
    let mut margins = Margins {
        top: bar_height(theme) as u16,
        ..Margins::default()
    };
    if !state.installed.is_empty() {
        match theme.dock {
            DockPlacement::Bottom => {
                margins.bottom = (base::SIZE_DOCK + base::SPACE_3 + base::SPACE_2) as u16;
            }
            DockPlacement::Side => {
                margins.left = (base::SIZE_DOCK_SIDE + base::SPACE_4 + base::SPACE_2) as u16;
            }
        }
    }
    margins
}

pub(crate) fn bar(state: &State, theme: &ResolvedTheme, width: f32) -> Layer {
    let content = Node::row([
        Node::row([]).width(Length::Fixed(base::SPACE_1)),
        Node::picture("simbolo-semplificato", 24.0),
        Node::text("NOVA OS", TextRole::Heading),
        Node::button(WINDOWS, "Finestre", ButtonStyle::Plain),
        Node::spacer(),
        Node::text(state.time.as_str(), TextRole::Label),
        Node::button(USER, state.user.as_str(), ButtonStyle::Plain).leading_icon("user"),
        Node::row([]).width(Length::Fixed(base::SPACE_1)),
    ])
    .gap(base::SPACE_3)
    .padding(base::SPACE_1)
    .surface(Surface::Bar);
    let area = Rect::new(0.0, 0.0, width, bar_height(theme));
    Layer::new(BAR, "Barra superiore", area, content)
}

/// Applicazioni che entrano nel dock: se sono troppe, prima quelle aperte.
fn shown(state: &State, limit: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..state.installed.len()).collect();
    if indices.len() > limit {
        indices.sort_by_key(|index| !state.is_running(&state.installed[*index].name));
        indices.truncate(limit);
        indices.sort_unstable();
    }
    indices
}

pub(crate) fn dock(state: &State, theme: &ResolvedTheme) -> Layer {
    let space = base::SIZE_DOCK_PITCH - base::SIZE_DOCK_ICON;
    let limit = match theme.dock {
        DockPlacement::Side => MAX_SIDE,
        DockPlacement::Bottom => {
            let free = state.width - 2.0 * base::SPACE_4;
            ((free / base::SIZE_DOCK_PITCH) as usize).max(1)
        }
    };
    let items: Vec<Node> = shown(state, limit)
        .into_iter()
        .map(|index| {
            let Installed { name, title } = &state.installed[index];
            let id = APPLICATION.item(index as u32);
            Node::dock_item(id, "application", title.as_str(), state.is_running(name))
                .with_initial()
        })
        .collect();
    let count = items.len() as f32;
    let (size, root) = match theme.dock {
        DockPlacement::Bottom => (
            (
                count * base::SIZE_DOCK_PITCH + base::SPACE_2,
                base::SIZE_DOCK,
            ),
            Node::row([Node::spacer(), Node::row(items).gap(space), Node::spacer()])
                .padding((base::SIZE_DOCK - base::SIZE_DOCK_ICON) / 2.0)
                .surface(Surface::Dock),
        ),
        DockPlacement::Side => (
            (base::SIZE_DOCK_SIDE, 0.0),
            Node::column(items)
                .align(Align::Center)
                .gap(base::SPACE_5)
                .padding(base::SPACE_4)
                .surface(Surface::Panel),
        ),
    };
    let area = Rect::new(BORDER, BORDER, size.0, size.1);
    Layer::new(DOCK, "Dock", area, root)
}

pub(crate) fn menu(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let note = |text: String| {
        Node::row([Node::paragraph(text, TextRole::Caption).secondary()]).padding(base::SPACE_2)
    };
    let (name, items) = match state.menu()? {
        Menu::Windows => {
            let mut items: Vec<Node> = (0..)
                .zip(state.windows.iter().take(MAX_WINDOWS))
                .map(|(index, window)| {
                    let is_current = state.current == Some(window.number);
                    let title = match window.title.as_str() {
                        "" => "Senza titolo",
                        title => title,
                    };
                    Node::menu_item(WINDOW.item(index), title, is_current.then_some("In uso"))
                })
                .collect();
            match state.windows.len().saturating_sub(MAX_WINDOWS) {
                _ if items.is_empty() => items.push(note("Nessuna finestra aperta".into())),
                0 => {}
                others => items.push(note(format!("Altre {others} con Alt+Tab"))),
            }
            ("Finestre", items)
        }
        Menu::User => {
            let items = vec![
                note(format!(
                    "Accesso di {}. Uscendo si chiudono anche le applicazioni aperte.",
                    state.user
                )),
                Node::menu_item(LOG_OUT, "Esci", None),
            ];
            ("Utente", items)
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
