//! Applicazioni trascinate nel dock, al suo interno e fuori: vedere la ADR 0266.
//!
//! L'icona trascinata è una superficie a sé, che il servizio grafico tiene sotto al puntatore o al dito. Lo stesso
//! servizio dice dove si trova rispetto al dock.

use nova_display_protocol::Point;
use nova_preferences::MAX_FAVORITES;
use nova_ui::Drag;
use nova_ui::core::{Align, Layer, Length, Node, Rect, Surface, TextRole, WidgetId, icon_factor};
use nova_ui::theme::{ResolvedTheme, base};

use crate::dock::{self, Spot};
use crate::launcher::{FAVORITE, FOUND, RECENT};
use crate::layers::{APPLICATION, with_icon};
use crate::state::position;
use crate::{Command, Menu, Part, State};

pub const CARRIED: WidgetId = WidgetId::new("trascinata");
const ICON: WidgetId = WidgetId::new("icona-trascinata");
const ICON_SIZE: f32 = 56.0;
/// Lato della superficie, con il testo al 100%: contiene anche la scritta.
const SIDE: f32 = 200.0;

/// Applicazione che l'utente trascina.
#[derive(Debug)]
pub(crate) struct Carried {
    /// Posto tra quelle installate.
    pub(crate) index: usize,
    /// È partita dal dock, in cui era fissata.
    is_pinned: bool,
    /// È partita dal dock, che per questo ha la tastiera.
    has_keyboard: bool,
    /// Dove si trova rispetto al dock. Manca finché il servizio non lo dice.
    spot: Option<Spot>,
}

impl Carried {
    /// Posto tra le altre applicazioni fissate, se è sul dock.
    pub(crate) fn place(&self) -> Option<usize> {
        match self.spot {
            Some(Spot::Place(place)) => Some(place),
            _ => None,
        }
    }
}

impl State {
    /// Applicazione rappresentata da un componente, se si può trascinare.
    pub(crate) fn carriable(&self, part: Part, id: WidgetId) -> Option<usize> {
        if self.is_editing() {
            return None;
        }
        let find = |list| position(id, list, self.installed.len());
        match part {
            Part::Dock => find(APPLICATION),
            Part::Menu if matches!(self.menu, Some(Menu::Applications | Menu::Launcher)) => {
                [FAVORITE, RECENT, FOUND].into_iter().find_map(find)
            }
            _ => None,
        }
    }

    pub(crate) fn carry(&mut self, part: Part, drag: Drag) {
        match drag {
            Drag::Moved { source, .. } => {
                if self.carried.is_some() {
                    return;
                }
                let Some(index) = self.carriable(part, source) else {
                    return;
                };
                self.end_hold();
                self.close_peek();
                self.pointed = None;
                // Esc deve poter annullare. Un menu aperto ha già la tastiera.
                let has_keyboard = part == Part::Dock;
                if has_keyboard {
                    self.commands.push(Command::TakeKeyboard(part));
                }
                let name = &self.installed[index].name;
                self.carried = Some(Carried {
                    index,
                    is_pinned: part == Part::Dock && self.applications.is_favorite(name),
                    has_keyboard,
                    spot: None,
                });
            }
            Drag::Dropped { .. } => self.put_down(true),
            Drag::Cancelled => self.put_down(false),
        }
    }

    /// Il servizio grafico dice dove si trova ciò che si trascina, rispetto al dock.
    pub fn carried_moved(&mut self, position: Point) {
        let Some(carried) = &self.carried else {
            return;
        };
        let spot = match dock::spot(self, position) {
            Spot::Place(_) if self.is_dock_full(carried.index) => Spot::Full,
            spot => spot,
        };
        if let Some(carried) = &mut self.carried {
            carried.spot = Some(spot);
        }
    }

    /// Il menu da cui è partita si è chiuso: nessuno dirà quando si rilascia.
    pub(crate) fn forget_lost(&mut self) {
        let has_menu = matches!(self.menu, Some(Menu::Applications | Menu::Launcher));
        self.carried
            .take_if(|carried| !carried.has_keyboard && !has_menu);
    }

    fn is_dock_full(&self, index: usize) -> bool {
        let name = &self.installed[index].name;
        !self.applications.is_favorite(name) && self.applications.favorites().len() >= MAX_FAVORITES
    }

    fn put_down(&mut self, is_accepted: bool) {
        let Some(carried) = self.carried.take() else {
            return;
        };
        if carried.has_keyboard {
            self.commands.push(Command::ReturnKeyboard);
        }
        if !is_accepted {
            return;
        }
        let name = self.installed[carried.index].name.clone();
        let before = self.applications.favorites().to_vec();
        match carried.spot {
            Some(Spot::Place(place)) => {
                let others = before.iter().filter(|other| **other != name);
                let mut shown = others.filter(|other| self.find(other).is_some());
                let next = shown.nth(place).cloned();
                self.applications.place_favorite(&name, next.as_deref());
            }
            Some(Spot::Outside) if carried.is_pinned => {
                self.applications.toggle_favorite(&name);
            }
            _ => {}
        }
        if self.applications.favorites() != before {
            self.commands.push(Command::SaveApplications);
        }
    }

    /// Che cosa succede rilasciando qui, se non si vede già nel dock.
    fn carried_text(&self) -> Option<&'static str> {
        let carried = self.carried.as_ref()?;
        match carried.spot? {
            Spot::Outside if carried.is_pinned => Some("Togli dal dock"),
            Spot::Full => Some("Il dock è pieno"),
            _ => None,
        }
    }
}

/// Lato della superficie. È quadrata, e il puntatore ne è il centro.
pub(crate) fn side(theme: &ResolvedTheme) -> f32 {
    // Pari, perché il centro sia un punto intero.
    (SIDE * theme.text_scale.factor() / 2.0).ceil() * 2.0
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let carried = state.carried.as_ref()?;
    let side = side(theme);
    let size = (ICON_SIZE * icon_factor(theme)).round();
    let above = (side - size) / 2.0;
    let installed = &state.installed[carried.index];
    let icon = with_icon(installed, |icon| {
        Node::dock_item(ICON, icon, size, &installed.title, false)
    });
    let text = state.carried_text().map(|text| {
        Node::row([Node::text(text, TextRole::Caption)])
            .padding(base::SPACE_2)
            .surface(Surface::Panel)
    });
    let above = Node::column([Node::spacer()].into_iter().chain(text).collect::<Vec<_>>())
        .align(Align::Center)
        .padding(base::SPACE_2)
        .height(Length::Fixed(above));
    let root = Node::column([above, icon]).align(Align::Center);
    let area = Rect::new(0.0, 0.0, side, side);
    Some(Layer::new(CARRIED, "Trascinamento", area, root))
}
