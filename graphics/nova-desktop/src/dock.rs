//! Dock in tre parti: vedere la ADR 0265.
//!
//! Prima l'elenco delle applicazioni e quelle fissate, poi ciò che è soltanto aperto e le finestre ridotte a icona, infine
//! le cartelle fissate e il Cestino. Le miniature delle finestre le disegna il servizio grafico, come nella panoramica.

use nova_display_protocol::{Point, Previews, Slot};
use nova_ui::View;
use nova_ui::core::{Align, Layer, Length, Node, Rect, Surface, WidgetId, Zoom, dock_window_area};
use nova_ui::theme::{DockPlacement, DockSize, ResolvedTheme, base};

use crate::carry::What;
use crate::edit::DockLook;
use crate::installed::FILES;
use crate::layers::{APPLICATION, BORDER, DOCK, FOLDER, WINDOW, with_icon};
use crate::{Command, Installed, Part, State, zoom};

/// Apre l'elenco di tutte le applicazioni.
pub(crate) const ALL: WidgetId = WidgetId::new("tutte-le-applicazioni");
pub(crate) const TRASH: WidgetId = WidgetId::new("cestino");

/// Lunghezza del dock laterale, al massimo: l'altezza dello schermo non si conosce, e questa entra in uno di 720 punti.
const MAX_SIDE: f32 = 590.0;
/// Miniatura di una finestra rispetto a un'icona: in basso è larga così, di lato è larga e alta così.
const WIDE: f32 = 1.45;
const SIDE_WIDTH: f32 = 1.3;
const SIDE_HEIGHT: f32 = 0.9;
/// Icona dell'applicazione su una miniatura.
const BADGE: f32 = 0.5;
const SEPARATOR: f32 = 1.0;
/// Attorno al dock, chi trascina è già sul dock.
const NEAR: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    /// Apre l'elenco delle applicazioni.
    All,
    /// Posto tra le applicazioni installate.
    Application(usize),
    /// Finestra ridotta a icona: posto nell'elenco di tutte.
    Window(usize),
    /// Posto tra le cartelle fissate.
    Folder(usize),
    Trash,
    Separator,
    /// Posto lasciato a ciò che si trascina.
    Gap,
}

/// Dove si trova, rispetto al dock, ciò che si trascina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Outside,
    /// Posto tra le applicazioni o tra le cartelle fissate, senza contare quella trascinata.
    Place(usize),
    /// Sul Cestino, che può riceverlo.
    Trash,
    /// Sul dock, che non può averne altre.
    Full,
}

/// Misura del dock, secondo la dimensione scelta dall'utente. Un numero intero dà bordi netti.
pub(crate) fn sized(length: f32, size: DockSize) -> f32 {
    (length * size.factor()).round()
}

/// Elemento del dock in un punto della sua superficie: lo zero apre l'elenco delle applicazioni, e seguono quelle
/// fissate. Prima del primo e dopo l'ultimo continua a contare.
pub(crate) fn dock_item_at(look: DockLook, position: Point) -> i32 {
    let pitch = sized(base::SIZE_DOCK_PITCH, look.size);
    let length = match look.placement {
        DockPlacement::Bottom => position.x,
        DockPlacement::Side => position.y,
    };
    let length = length as f32 / Point::UNIT as f32;
    ((length - start(look)) / pitch).floor() as i32
}

/// Dove comincia il primo posto del dock nella sua superficie: ogni icona sta al centro del proprio.
fn start(look: DockLook) -> f32 {
    let space = sized(base::SIZE_DOCK_PITCH, look.size) - sized(base::SIZE_DOCK_ICON, look.size);
    BORDER
        + match look.placement {
            DockPlacement::Bottom => base::SPACE_2 / 2.0,
            DockPlacement::Side => base::SPACE_4 - space / 2.0,
        }
}

/// Larghezza e altezza della miniatura di una finestra.
fn thumbnail(look: DockLook) -> (f32, f32) {
    let icon = sized(base::SIZE_DOCK_ICON, look.size);
    match look.placement {
        DockPlacement::Bottom => ((icon * WIDE).round(), icon),
        DockPlacement::Side => ((icon * SIDE_WIDTH).round(), (icon * SIDE_HEIGHT).round()),
    }
}

/// Spazio che un elemento occupa lungo il dock, distanza dal seguente compresa.
fn pitch(item: Item, look: DockLook) -> f32 {
    let pitch = sized(base::SIZE_DOCK_PITCH, look.size);
    let icon = sized(base::SIZE_DOCK_ICON, look.size);
    let length = match (item, look.placement) {
        (Item::All | Item::Application(_) | Item::Folder(_) | Item::Trash | Item::Gap, _) => icon,
        (Item::Window(_), DockPlacement::Bottom) => thumbnail(look).0,
        (Item::Window(_), DockPlacement::Side) => thumbnail(look).1,
        (Item::Separator, _) => SEPARATOR,
    };
    length + pitch - icon
}

/// Le tre parti, una dopo l'altra. Se lo spazio non basta le miniature lasciano il posto per prime, da quella usata
/// meno di recente: le loro finestre restano nel menu. Poi le applicazioni, per ultime quelle aperte.
fn items(state: &State, look: DockLook) -> Vec<Item> {
    let free = match look.placement {
        DockPlacement::Bottom => state.width - 2.0 * base::SPACE_4 - base::SPACE_2,
        DockPlacement::Side => MAX_SIDE,
    };
    let find = |name: &String| state.find(name);
    let mut pinned: Vec<usize> = state.favorites().iter().filter_map(find).collect();
    let carried = state.carried.as_ref();
    pinned.retain(|index| carried.is_none_or(|carried| carried.what != What::Application(*index)));
    let gap = |can_have: fn(What) -> bool| carried.filter(|it| can_have(it.what))?.place;
    let folder_gap = gap(What::is_folder);
    let gap = gap(What::is_application);
    let mut folders: Vec<usize> = (0..state.folders.paths().len()).collect();
    folders.retain(|index| carried.is_none_or(|carried| carried.what != What::Folder(*index)));
    let mut running: Vec<usize> = Vec::new();
    for index in state
        .running
        .iter()
        .filter_map(|(_, name)| state.find(name))
    {
        // Quella trascinata ha già il suo posto tra le fissate.
        let is_placed = gap.is_some()
            && carried.is_some_and(|carried| carried.what == What::Application(index));
        if !pinned.contains(&index) && !running.contains(&index) && !is_placed {
            running.push(index);
        }
    }
    let windows = state.windows.iter().enumerate();
    let minimized = windows.filter(|(_, window)| window.is_minimized);
    let mut windows: Vec<usize> = minimized.map(|(index, _)| index).collect();
    loop {
        let mut shown = windows.clone();
        // Nell'ordine in cui sono state aperte: non cambiano posto quando se ne usa un'altra.
        shown.sort_unstable_by_key(|index| state.windows[*index].number);
        let mut first: Vec<Item> = pinned.iter().copied().map(Item::Application).collect();
        if let Some(gap) = gap {
            first.insert(gap.min(first.len()), Item::Gap);
        }
        let mut last: Vec<Item> = Vec::new();
        if state.find(FILES).is_some() {
            last.extend(folders.iter().copied().map(Item::Folder));
            if let Some(gap) = folder_gap {
                last.insert(gap.min(last.len()), Item::Gap);
            }
            last.push(Item::Trash);
        }
        let open = running.iter().copied().map(Item::Application);
        let parts: [Vec<Item>; 3] = [
            [Item::All].into_iter().chain(first).collect(),
            open.chain(shown.into_iter().map(Item::Window)).collect(),
            last,
        ];
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        let items: Vec<Item> = parts.collect::<Vec<_>>().join(&Item::Separator);
        let length: f32 = items.iter().map(|item| pitch(*item, look)).sum();
        if length <= free || pinned.len() + running.len() + windows.len() <= 1 {
            return items;
        }
        let is_closed = |index: &usize| !state.is_running(&state.installed[*index].name);
        if windows.pop().is_some() || folders.pop().is_some() {
            continue;
        }
        if let Some(last) = pinned.iter().rposition(is_closed) {
            pinned.remove(last);
        } else if running.pop().is_none() {
            pinned.pop();
        }
    }
}

/// Dove si trova un punto della superficie del dock. Attorno al dock c'è un margine: chi trascina non deve essere preciso.
pub(crate) fn spot(state: &State, what: What, position: Point) -> Spot {
    let Some(shown) = &state.shown else {
        return Spot::Outside;
    };
    let look = shown.look;
    let items = items(state, look);
    let length: f32 = items.iter().map(|item| pitch(*item, look)).sum();
    let width = match look.placement {
        DockPlacement::Bottom => sized(base::SIZE_DOCK, look.size),
        DockPlacement::Side => sized(base::SIZE_DOCK_SIDE, look.size),
    };
    let unit = Point::UNIT as f32;
    let (x, y) = (position.x as f32 / unit, position.y as f32 / unit);
    let (along, across) = match look.placement {
        DockPlacement::Bottom => (x, y),
        DockPlacement::Side => (y, x),
    };
    let first = start(look);
    let step = sized(base::SIZE_DOCK_PITCH, look.size);
    let near = |value: f32, from: f32, to: f32| value >= from - NEAR && value <= to + NEAR;
    if !near(across, BORDER, BORDER + width) || !near(along, first, first + length) {
        return Spot::Outside;
    }
    if what.is_application() {
        let count = |item: &&Item| matches!(item, Item::Application(_) | Item::Gap);
        let count = items.iter().skip(1).take_while(count).count();
        return Spot::Place(place(&items[1..=count], first + step, along, step));
    }
    // Le cartelle e il Cestino sono in fondo.
    let Some(trash) = items.iter().position(|item| *item == Item::Trash) else {
        return Spot::Outside;
    };
    let before = |index: usize| items[..index].iter().map(|item| pitch(*item, look));
    if what.is_disposable() && along >= first + before(trash).sum::<f32>() {
        return Spot::Trash;
    }
    if !what.is_folder() {
        return Spot::Outside;
    }
    let count = |item: &&Item| matches!(item, Item::Folder(_) | Item::Gap);
    let start = trash - items[..trash].iter().rev().take_while(count).count();
    let from = first + before(start).sum::<f32>();
    Spot::Place(place(&items[start..trash], from, along, step))
}

/// Posto tra questi elementi, il primo dei quali comincia in `from`.
fn place(items: &[Item], from: f32, along: f32, step: f32) -> usize {
    let place = (along - from) / step;
    let is_open = items.contains(&Item::Gap);
    // Le altre si scostano da metà icona in poi. Quando il posto c'è già conta dove si trova.
    let place = if is_open {
        place.floor()
    } else {
        place.round()
    };
    let last = items.len() - usize::from(is_open);
    (place.max(0.0) as usize).min(last)
}

pub(crate) fn dock(state: &State, theme: &ResolvedTheme) -> Layer {
    let look = DockLook {
        placement: theme.dock,
        size: theme.dock_size,
    };
    let icon_size = sized(base::SIZE_DOCK_ICON, look.size);
    let normal = sized(base::SIZE_DOCK_PITCH, look.size);
    let space = normal - icon_size;
    let (growth, from) = zoom::growth(look.placement);
    let mut end = start(look);
    let items = items(state, look).into_iter().map(|item| {
        let length = pitch(item, look);
        let center = end + length / 2.0;
        end += length;
        let node = node(state, item, look);
        if !state.zooms() || state.carried.is_some() || item == Item::Gap {
            return node;
        }
        node.zoomed(Zoom {
            factor: state.zoom_at(look.placement, center, normal),
            largest: 1.0 + growth,
            from,
            reach: space / 2.0,
        })
    });
    let items: Vec<Node> = items.collect();
    let (size, root) = match look.placement {
        DockPlacement::Bottom => {
            let height = sized(base::SIZE_DOCK, look.size);
            (
                (end - start(look) + base::SPACE_2, height),
                Node::row([Node::spacer(), Node::row(items).gap(space), Node::spacer()])
                    .padding((height - icon_size) / 2.0)
                    .surface(Surface::Dock),
            )
        }
        DockPlacement::Side => (
            (sized(base::SIZE_DOCK_SIDE, look.size), 0.0),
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

fn node(state: &State, item: Item, look: DockLook) -> Node {
    let size = sized(base::SIZE_DOCK_ICON, look.size);
    match item {
        Item::All => Node::dock_item(ALL, "applications", size, "Applicazioni", false),
        Item::Application(index) => {
            let installed = &state.installed[index];
            let id = APPLICATION.item(index as u32);
            let is_running = state.is_running(&installed.name);
            with_icon(installed, |icon| {
                Node::dock_item(id, icon, size, installed.title.as_str(), is_running)
            })
        }
        Item::Window(index) => {
            let id = WINDOW.item(index as u32);
            let name = state.window_name(index);
            let window = |icon| Node::dock_window(id, icon, badge(look), name, thumbnail(look));
            let application = state.windows[index].application;
            let mut running = state.running.iter();
            let running = running.find(|(id, _)| *id == application);
            let installed = running.and_then(|(_, name)| state.find(name));
            match installed.map(|index| &state.installed[index]) {
                Some(Installed {
                    icon: Some(icon), ..
                }) => window(icon),
                Some(installed) => window("application").with_initial_of(&installed.title),
                None => window("application"),
            }
        }
        Item::Folder(index) => {
            let id = FOLDER.item(index as u32);
            Node::dock_item(id, "folder", size, state.folder_name(index), false)
        }
        Item::Trash if state.has_trash => {
            Node::dock_item(TRASH, "trash-full", size, "Cestino, non vuoto", false)
        }
        Item::Trash => Node::dock_item(TRASH, "trash", size, "Cestino", false),
        Item::Gap => Node::row([])
            .width(Length::Fixed(size))
            .height(Length::Fixed(size)),
        Item::Separator => {
            let line = Node::separator();
            match look.placement {
                DockPlacement::Bottom => line.width(Length::Fixed(SEPARATOR)),
                DockPlacement::Side => line.width(Length::Fixed(size)),
            }
        }
    }
}

fn badge(look: DockLook) -> f32 {
    (sized(base::SIZE_DOCK_ICON, look.size) * BADGE).round()
}

impl State {
    /// Titolo di una finestra, o il nome della sua applicazione.
    pub(crate) fn window_name(&self, index: usize) -> &str {
        let window = &self.windows[index];
        match window.title.as_str() {
            "" => self.owner(window.application),
            title => title,
        }
    }

    /// Nome di una cartella del dock, senza quelle che la contengono.
    pub(crate) fn folder_name(&self, index: usize) -> &str {
        let path = self.folders.paths()[index].as_str();
        path.rsplit_once('/').map_or(path, |(_, name)| name)
    }

    /// Nel Cestino dell'utente c'è qualcosa.
    pub fn set_has_trash(&mut self, has_trash: bool) {
        self.has_trash = has_trash;
    }

    /// RustyFiles è aperto: il Cestino può cambiare in ogni momento.
    #[must_use]
    pub fn can_change_trash(&self) -> bool {
        self.is_running(FILES)
    }

    /// Porta davanti RustyFiles, se è aperto, e gli fa mostrare il Cestino.
    pub(crate) fn open_trash(&mut self) {
        self.open_at(FILES, Command::OpenTrash);
    }

    /// Dove il servizio deve disegnare le finestre ridotte a icona. `view` è la schermata del dock.
    pub(crate) fn dock_previews(&mut self, view: &mut View) -> Option<Previews> {
        let theme = view.theme();
        let look = DockLook {
            placement: theme.dock,
            size: theme.dock_size,
        };
        let items = items(self, look);
        let numbers: Vec<(usize, u64)> = (items.into_iter())
            .filter_map(|item| match item {
                Item::Window(index) => Some((index, self.windows[index].number)),
                _ => None,
            })
            .collect();
        let face = self.face(Part::Dock);
        let (frame, _) = view.state(&face)?;
        let slots = numbers.into_iter().filter_map(|(index, number)| {
            let rect = frame.rect(WINDOW.item(index as u32))?;
            let (area, corner) = dock_window_area(rect, badge(look));
            Some(Slot {
                number,
                x: area.x as u16,
                y: area.y as u16,
                width: area.width as u16,
                height: area.height as u16,
                corner: corner as u16,
            })
        });
        Some(Previews::new(slots))
    }
}
