//! Ciò che si trascina nel dock, al suo interno e fuori: vedere le ADR 0266 e 0267.
//!
//! L'icona trascinata è una superficie a sé, che il servizio grafico tiene sotto al puntatore o al dito. Lo stesso
//! servizio dice dove si trova rispetto al dock. Di ciò che arriva da una finestra si conosce solo il genere, finché
//! l'utente non lo lascia sul dock.

use nova_display_protocol::{Cargo, Destination, Load, Point};
use nova_preferences::{MAX_FAVORITES, MAX_FOLDERS, Unplaced};
use nova_ui::Drag;
use nova_ui::core::{Align, Layer, Length, Node, Rect, Surface, TextRole, WidgetId, icon_factor};
use nova_ui::theme::{DockPlacement, ResolvedTheme, base};

use crate::dock::{self, Spot};
use crate::launcher::{FAVORITE, FOUND, RECENT};
use crate::layers::{APPLICATION, FOLDER, with_icon};
use crate::state::position;
use crate::{Command, Menu, Part, State};

pub const CARRIED: WidgetId = WidgetId::new("trascinata");
const ICON: WidgetId = WidgetId::new("icona-trascinata");
const ICON_SIZE: f32 = 56.0;
/// Lato della superficie, con il testo al 100%: contiene anche la scritta.
const SIDE: f32 = 200.0;

/// Che cosa l'utente trascina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    /// Applicazione, con il suo posto tra quelle installate.
    Application(usize),
    /// Cartella del dock, con il suo posto tra quelle.
    Folder(usize),
    /// Arriva da una finestra.
    Foreign(Load),
}

impl What {
    /// Può stare tra le applicazioni fissate.
    pub(crate) fn is_application(self) -> bool {
        matches!(
            self,
            Self::Application(_) | Self::Foreign(Load::Application)
        )
    }

    pub(crate) fn is_folder(self) -> bool {
        matches!(self, Self::Folder(_) | Self::Foreign(Load::Folder))
    }

    /// Può finire nel Cestino. Una cartella del dock no: se ne toglie solo l'icona.
    pub(crate) fn is_disposable(self) -> bool {
        matches!(
            self,
            Self::Foreign(Load::Folder | Load::Items | Load::Files)
        )
    }
}

#[derive(Debug)]
pub(crate) struct Carried {
    pub(crate) what: What,
    /// È partita dal dock, in cui era fissata.
    is_pinned: bool,
    /// È partita dal dock, che per questo ha la tastiera.
    has_keyboard: bool,
    /// Dove si trova rispetto al dock. Manca finché il servizio non lo dice.
    spot: Option<Spot>,
    /// Posto che le altre icone le lasciano. Sopra al Cestino resta: altrimenti si sposterebbe da sotto la mano.
    pub(crate) place: Option<usize>,
    /// L'utente l'ha lasciata sul dock, e si attende di sapere che cos'è.
    is_awaited: bool,
}

impl State {
    /// Che cosa si trascina da un componente.
    pub(crate) fn carriable(&self, part: Part, id: WidgetId) -> Option<What> {
        if self.is_editing() {
            return None;
        }
        let find = |list| position(id, list, self.installed.len()).map(What::Application);
        match part {
            Part::Dock => {
                let folder = position(id, FOLDER, self.folders.paths().len());
                find(APPLICATION).or(folder.map(What::Folder))
            }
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
                let Some(what) = self.carriable(part, source) else {
                    return;
                };
                // Esc deve poter annullare. Un menu aperto ha già la tastiera.
                let has_keyboard = part == Part::Dock;
                if has_keyboard {
                    self.commands.push(Command::TakeKeyboard(part));
                }
                let is_pinned = match what {
                    What::Application(index) => {
                        let name = &self.installed[index].name;
                        part == Part::Dock && self.applications.is_favorite(name)
                    }
                    _ => true,
                };
                self.pick_up(what, is_pinned, has_keyboard);
                let place = self.own_place(what).filter(|_| is_pinned && has_keyboard);
                if let Some(carried) = &mut self.carried {
                    // Il dock non cambia misura finché non ne esce: il servizio dice dove si trova rispetto a com'è ora.
                    carried.spot = place.map(Spot::Place);
                    carried.place = place;
                }
            }
            Drag::Dropped { .. } => self.put_down(true),
            Drag::Cancelled => self.put_down(false),
        }
    }

    /// Posto che occupa nel dock, tra le applicazioni che si vedono o tra le cartelle.
    fn own_place(&self, what: What) -> Option<usize> {
        match what {
            What::Application(index) => {
                let mut shown = self.favorites().iter().filter_map(|name| self.find(name));
                shown.position(|other| other == index)
            }
            What::Folder(index) => Some(index),
            What::Foreign(_) => None,
        }
    }

    fn pick_up(&mut self, what: What, is_pinned: bool, has_keyboard: bool) {
        self.end_hold();
        self.close_peek();
        self.pointed = None;
        self.carried = Some(Carried {
            what,
            is_pinned,
            has_keyboard,
            spot: None,
            place: None,
            is_awaited: false,
        });
    }

    /// Qualcosa è uscito da una finestra, o ci è tornato.
    pub fn cargo_out(&mut self, load: Option<Load>) {
        self.forget_foreign();
        if let Some(load) = load
            && self.carried.is_none()
            && !self.is_editing()
        {
            self.pick_up(What::Foreign(load), false, false);
        }
    }

    /// L'utente l'ha lasciato fuori dalla finestra.
    pub fn cargo_dropped(&mut self) {
        let Some(carried) = &mut self.carried else {
            return;
        };
        if !matches!(carried.what, What::Foreign(_)) {
            return;
        }
        match carried.spot {
            Some(Spot::Place(_)) => {
                carried.is_awaited = true;
                let take = Command::TakeCargo(Destination::Dock);
                self.commands.push(take);
            }
            Some(Spot::Trash) => {
                self.carried = None;
                let take = Command::TakeCargo(Destination::Trash);
                self.commands.push(take);
            }
            _ => self.carried = None,
        }
    }

    /// Il servizio dice che cosa è stato lasciato sul dock.
    pub(crate) fn cargo_received(&mut self, cargo: &Cargo) {
        let Some(carried) = self.carried.take_if(|carried| carried.is_awaited) else {
            return;
        };
        let place = carried.place.unwrap_or(usize::MAX);
        let name = cargo.name.as_str();
        match cargo.load {
            Load::Application => match self.find(name) {
                Some(index) => {
                    self.pin(index, place);
                }
                None => self.notice("Questa applicazione non è più installata."),
            },
            Load::Folder => match self.pin_folder(name, place) {
                Ok(()) => {}
                Err(Unplaced::Full) => self.notice(format!(
                    "Nel dock ci sono già {MAX_FOLDERS} cartelle: togline una e riprova."
                )),
                Err(Unplaced::Path) => {
                    self.notice("Il nome di questa cartella è troppo lungo per il dock.");
                }
            },
            Load::Items | Load::Files | Load::Text | Load::Private => {}
        }
    }

    pub(crate) fn forget_foreign(&mut self) {
        self.carried
            .take_if(|carried| matches!(carried.what, What::Foreign(_)));
    }

    /// Il servizio grafico dice dove si trova ciò che si trascina, rispetto al dock.
    pub fn carried_moved(&mut self, position: Point) {
        let Some(carried) = &self.carried else {
            return;
        };
        if carried.is_awaited {
            return;
        }
        let spot = match dock::spot(self, carried.what, position) {
            Spot::Place(_) if self.is_dock_full(carried.what) => Spot::Full,
            spot => spot,
        };
        if let Some(carried) = &mut self.carried {
            carried.spot = Some(spot);
            carried.place = match spot {
                Spot::Place(place) => Some(place),
                Spot::Trash => carried.place,
                _ => None,
            };
        }
    }

    /// Il menu da cui è partita si è chiuso: nessuno dirà quando si rilascia.
    pub(crate) fn forget_lost(&mut self) {
        let has_menu = matches!(self.menu, Some(Menu::Applications | Menu::Launcher));
        self.carried.take_if(|carried| {
            let is_foreign = matches!(carried.what, What::Foreign(_));
            !carried.has_keyboard && !is_foreign && !has_menu
        });
    }

    /// Di ciò che arriva da una finestra non si sa se nel dock c'è già.
    fn is_dock_full(&self, what: What) -> bool {
        let is_known = match what {
            What::Application(index) => {
                let name = &self.installed[index].name;
                self.applications.is_favorite(name)
            }
            What::Folder(_) => true,
            What::Foreign(_) => false,
        };
        let is_full = if what.is_folder() {
            self.folders.paths().len() >= MAX_FOLDERS
        } else {
            self.applications.favorites().len() >= MAX_FAVORITES
        };
        is_full && !is_known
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
        let is_removed = carried.spot == Some(Spot::Outside) && carried.is_pinned;
        match (carried.what, carried.place) {
            (What::Application(index), Some(place)) => self.pin(index, place),
            (What::Application(index), None) if is_removed => {
                let name = self.installed[index].name.clone();
                self.applications.toggle_favorite(&name);
                self.commands.push(Command::SaveApplications);
            }
            (What::Folder(index), Some(place)) => {
                let path = self.folders.paths()[index].clone();
                // Era già nel dock, quindi ci sta ancora.
                let _ = self.pin_folder(&path, place);
            }
            (What::Folder(index), None) if is_removed => self.unpin_folder(index),
            _ => {}
        }
    }

    /// Mette un'applicazione in questo posto tra le altre fissate.
    fn pin(&mut self, index: usize, place: usize) {
        let name = self.installed[index].name.clone();
        let before = self.applications.favorites().to_vec();
        let others = before.iter().filter(|other| **other != name);
        let mut shown = others.filter(|other| self.find(other).is_some());
        let next = shown.nth(place).cloned();
        self.applications.place_favorite(&name, next.as_deref());
        if self.applications.favorites() != before {
            self.commands.push(Command::SaveApplications);
        }
    }

    /// Lo stesso per una cartella, tra le altre.
    fn pin_folder(&mut self, path: &str, place: usize) -> Result<(), Unplaced> {
        let before = self.folders.clone();
        self.folders.place(path, place)?;
        if self.folders != before {
            self.commands.push(Command::SaveFolders);
        }
        Ok(())
    }

    pub(crate) fn unpin_folder(&mut self, index: usize) {
        self.folders.remove(index);
        self.commands.push(Command::SaveFolders);
    }

    /// Che cosa succede rilasciando qui, se non si vede già nel dock.
    fn carried_text(&self) -> Option<&'static str> {
        let carried = self.carried.as_ref()?;
        match carried.spot? {
            Spot::Outside if carried.is_pinned => Some("Togli dal dock"),
            Spot::Full if carried.what.is_folder() => Some("Il dock ha già quattro cartelle"),
            Spot::Full => Some("Il dock è pieno"),
            Spot::Trash => Some("Sposta nel Cestino"),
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
    let generic = |icon, name| Node::dock_item(ICON, icon, size, name, false);
    let icon = match carried.what {
        What::Application(index) => {
            let installed = &state.installed[index];
            with_icon(installed, |icon| {
                Node::dock_item(ICON, icon, size, &installed.title, false)
            })
        }
        What::Folder(index) => generic("folder", state.folder_name(index)),
        What::Foreign(Load::Application) => generic("application", "Applicazione"),
        What::Foreign(Load::Folder) => generic("folder", "Cartella"),
        What::Foreign(Load::Items | Load::Files) => generic("file", "Documenti"),
        What::Foreign(Load::Text | Load::Private) => generic("file-text", "Testo"),
    };
    let text = state.carried_text().map(|text| {
        Node::row([Node::text(text, TextRole::Caption)])
            .padding(base::SPACE_2)
            .surface(Surface::Panel)
    });
    // Di lato il dock è vicino al bordo dello schermo: la scritta comincia dove comincia l'icona.
    let (align, text) = match theme.dock {
        DockPlacement::Bottom => (Align::Center, text),
        DockPlacement::Side => {
            let before = Node::row([]).width(Length::Fixed(above - base::SPACE_2));
            (Align::Start, text.map(|text| Node::row([before, text])))
        }
    };
    let above = Node::column([Node::spacer()].into_iter().chain(text).collect::<Vec<_>>())
        .align(align)
        .width(Length::Fixed(side))
        .padding(base::SPACE_2)
        .height(Length::Fixed(above));
    let root = Node::column([above, icon]).align(Align::Center);
    let area = Rect::new(0.0, 0.0, side, side);
    Some(Layer::new(CARRIED, "Trascinamento", area, root))
}
