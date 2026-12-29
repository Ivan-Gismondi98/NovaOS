use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use nova_theme::{QuickTile, ResolvedTheme, TextStyle, base};

use crate::node::{Direction, Kind};
use crate::paint::{FieldText, field_text};
use crate::scroll::SCROLL_BAR;
use crate::text::{fit, wrap};
use crate::{
    Align, Availability, Bitmap, Cell, GridRun, Layer, LayerStyle, Length, Modality, Node,
    Placement, Point, Rect, Surface, TextEdit, TextMeasurer, TextRole, WidgetId,
};

pub(crate) const ICON: f32 = 16.0;
pub(crate) const SWITCH_WIDTH: f32 = 40.0;
pub(crate) const SWITCH_HEIGHT: f32 = 22.0;
pub(crate) const TILE_ICON: f32 = 20.0;
const TILE_FACE_HEIGHT: f32 = 36.0;
const TILE_FACE_WIDTH: f32 = 72.0;
const TILE_CIRCLE: f32 = 40.0;
/// Righe al massimo per il nome di un elemento della griglia.
const GRID_LINES: usize = 2;

/// Distanze dal bordo sinistro del testo di un campo.
#[derive(Clone, Debug, Default)]
pub(crate) struct FieldPlaces {
    pub(crate) caret: f32,
    pub(crate) selected: Vec<Range<f32>>,
    /// Larghezza di un testo che si scrive da destra a sinistra.
    pub(crate) rtl_width: Option<f32>,
}

/// Componente già collocato.
#[derive(Clone, Debug)]
pub(crate) struct Element {
    pub(crate) id: Option<WidgetId>,
    pub(crate) kind: Kind,
    pub(crate) surface: Surface,
    pub(crate) rect: Rect,
    /// Testo principale, già diviso o accorciato.
    pub(crate) lines: Vec<String>,
    /// Testo di stato o di errore sotto a quello principale.
    pub(crate) status: Vec<String>,
    /// Dove cadono cursore e selezione, per i campi.
    pub(crate) field: FieldPlaces,
    pub(crate) disabled: bool,
    pub(crate) availability: Availability,
    pub(crate) parent: Option<usize>,
    pub(crate) layer: usize,
    /// Zona scorrevole fuori dalla quale non si vede.
    pub(crate) clip: Option<Rect>,
    /// Altezza del contenuto di una zona scorrevole.
    pub(crate) extent: f32,
}

impl Element {
    /// Un controllo non disponibile riceve comunque il focus, così se ne può leggere il motivo.
    pub(crate) fn is_focusable(&self) -> bool {
        self.id.is_some() && !self.disabled && !matches!(self.kind, Kind::Scroll { .. })
    }

    /// Dove si può premere.
    fn sensitive(&self) -> Rect {
        match self.kind {
            Kind::DockItem {
                zoom: Some(zoom), ..
            } => self.rect.inset(-zoom.reach),
            // Chi seleziona dall'inizio di una riga parte spesso dal margine.
            Kind::Grid { .. } => self.rect.inset(-base::SPACE_2),
            _ => self.rect,
        }
    }

    pub(crate) fn accepts_input(&self) -> bool {
        self.is_focusable() && self.availability.accepts_input()
    }

    /// Voce dello stesso elenco, menu o dock.
    pub(crate) fn is_sibling(&self, other: &Self) -> bool {
        // Le righe di una griglia sono contenitori distinti dello stesso elenco.
        let is_grid = matches!(
            self.kind,
            Kind::GridItem { .. } | Kind::ListItem { .. } | Kind::Preview { .. }
        );
        let is_same_list = other.parent == self.parent || (is_grid && other.layer == self.layer);
        is_same_list && core::mem::discriminant(&other.kind) == core::mem::discriminant(&self.kind)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PlacedLayer {
    pub(crate) id: WidgetId,
    pub(crate) name: String,
    pub(crate) rect: Rect,
    pub(crate) modality: Modality,
    pub(crate) active: bool,
    pub(crate) style: LayerStyle,
}

/// Livello e componente sotto a un punto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub layer: WidgetId,
    pub widget: Option<WidgetId>,
    /// Il componente segue il puntatore mentre è premuto, come un cursore.
    pub drags: bool,
    /// È un campo in cui si può scrivere.
    pub edits: bool,
}

/// Difetto di una schermata, da correggere prima di mostrarla.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    DuplicateId(WidgetId),
    MissingName(WidgetId),
    /// Area attiva più piccola del minimo.
    SmallTarget(WidgetId, Rect),
    /// Contenuto fuori dal proprio livello.
    Overflow(WidgetId, Rect),
}

/// Schermata disposta: è la base comune di disegno, input e semantica, che quindi non
/// possono divergere.
#[derive(Clone, Debug)]
pub struct Frame {
    pub(crate) theme: ResolvedTheme,
    pub(crate) elements: Vec<Element>,
    pub(crate) layers: Vec<PlacedLayer>,
}

impl Frame {
    pub fn new(theme: &ResolvedTheme, layers: Vec<Layer>, measurer: &dyn TextMeasurer) -> Self {
        let metrics = Metrics { theme, measurer };
        let mut elements = Vec::new();
        let mut placed = Vec::new();
        for (index, layer) in layers.into_iter().enumerate() {
            let mut rect = layer.rect;
            let area = placed.first().map(|first: &PlacedLayer| first.rect);
            if let Placement::Cover(target, margin) = layer.place
                && let Some(target) = placed.iter().find(|other| other.id == target)
            {
                rect = target.rect.inset(-margin);
            }
            if let (Placement::Below(_) | Placement::Center, Some(area)) = (layer.place, area) {
                rect.width = rect.width.min(area.width);
            }
            if rect.height <= 0.0 {
                rect.height = metrics.height(&layer.root, rect.width);
            }
            let target = match layer.place {
                Placement::Below(opener) => elements
                    .iter()
                    .find(|other: &&Element| other.id == Some(opener)),
                _ => None,
            };
            match (layer.place, area) {
                (Placement::Below(_), Some(area)) => {
                    let opener = target.map_or(area, |target| target.rect);
                    rect = below(rect, opener, area);
                }
                (Placement::Center, Some(area)) => {
                    let center = area.centered(rect.width, rect.height);
                    (rect.x, rect.y) = (snap(center.x), snap(center.y));
                }
                _ => {}
            }
            let place = Place {
                parent: None,
                layer: index,
                clip: None,
            };
            metrics.place(&layer.root, rect, place, &mut elements);
            placed.push(PlacedLayer {
                id: layer.id,
                name: layer.name,
                rect,
                modality: layer.modality,
                active: layer.active,
                style: layer.style,
            });
        }
        Self {
            theme: *theme,
            elements,
            layers: placed,
        }
    }

    /// Posizione di un componente o di un livello.
    pub fn rect(&self, id: WidgetId) -> Option<Rect> {
        self.find(id)
            .map(|element| element.rect)
            .or_else(|| self.layers.iter().find(|l| l.id == id).map(|l| l.rect))
    }

    /// Controlla nomi, aree attive, identificatori e contenuti fuori dal livello.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (index, element) in self.elements.iter().enumerate() {
            let layer = &self.layers[element.layer];
            let (outer, inner) = (layer.rect, element.rect);
            let tolerance = 0.5;
            let is_outside = inner.x < outer.x - tolerance
                || inner.y < outer.y - tolerance
                || inner.right() > outer.right() + tolerance
                || inner.bottom() > outer.bottom() + tolerance;
            // Il contenuto di una zona scorrevole ne esce per forza.
            if is_outside && element.clip.is_none() {
                problems.push(Problem::Overflow(element.id.unwrap_or(layer.id), inner));
            }
            let Some(id) = element.id else { continue };
            if self.elements[..index].iter().any(|e| e.id == Some(id)) {
                problems.push(Problem::DuplicateId(id));
            }
            if element.name().is_empty() {
                problems.push(Problem::MissingName(id));
            }
            if inner.width < base::SIZE_HIT_MIN || inner.height < base::SIZE_HIT_MIN {
                problems.push(Problem::SmallTarget(id, inner));
            }
        }
        problems
    }

    pub(crate) fn find(&self, id: WidgetId) -> Option<&Element> {
        self.elements.iter().find(|element| element.id == Some(id))
    }

    /// Livello modale più in alto, se presente.
    pub(crate) fn modal(&self) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|layer| layer.modality != Modality::None)
    }

    /// Il livello riceve l'input: non ce ne sono di modali, oppure è fra quelli.
    pub(crate) fn is_reachable(&self, layer: usize) -> bool {
        self.modal().is_none_or(|modal| {
            layer == modal
                || (self.layers[modal].modality == Modality::Edit
                    && self.layers[layer].modality == Modality::Edit)
        })
    }

    /// Che cosa si trova in un punto. `None` se è lo sfondo o se un livello modale lo blocca.
    pub fn hit_test(&self, point: Point) -> Option<Hit> {
        let layer = self.layer_at(point)?;
        let element = self.hit(point);
        self.is_reachable(layer).then(|| Hit {
            layer: self.layers[layer].id,
            widget: element.and_then(|element| element.id),
            drags: element.is_some_and(|element| match element.kind {
                Kind::Slider { .. } => true,
                Kind::Scroll { .. } => element.is_on_bar(point),
                _ => false,
            }),
            edits: element.is_some_and(|element| {
                matches!(element.kind, Kind::Field { .. } | Kind::Grid { .. })
                    && element.accepts_input()
            }),
        })
    }

    /// Griglia che ha ricevuto la tastiera o in cui si preme, e la sua zona.
    pub fn grid(&self, id: WidgetId) -> Option<(Rect, Cell)> {
        let element = self.find(id).filter(|element| element.accepts_input())?;
        let is_reachable = self.is_reachable(element.layer);
        match element.kind {
            Kind::Grid { cell, .. } if is_reachable => Some((element.rect, cell)),
            _ => None,
        }
    }

    /// La pagina della schermata, dove si trova e se può ricevere puntatore e tastiera. Vedere [`Node::page`].
    pub fn page(&self) -> Option<(WidgetId, Rect, bool)> {
        let mut elements = self.elements.iter();
        let element = elements.find(|element| matches!(element.kind, Kind::Page { .. }))?;
        let is_reachable = element.accepts_input() && self.is_reachable(element.layer);
        Some((element.id?, element.rect, is_reachable))
    }

    /// Campo in cui si preme e posizione nel suo testo.
    pub fn text_at(&self, point: Point, measurer: &dyn TextMeasurer) -> Option<(WidgetId, usize)> {
        let id = self.hit(point)?.id?;
        Some((id, self.position_in(id, point, measurer)?))
    }

    /// Posizione nel testo di un campo, anche se il puntatore ne è uscito.
    pub fn position_in(
        &self,
        id: WidgetId,
        point: Point,
        measurer: &dyn TextMeasurer,
    ) -> Option<usize> {
        let element = self.find(id).filter(|element| element.accepts_input())?;
        let Kind::Field { edit, .. } = &element.kind else {
            return None;
        };
        let text = edit.shown();
        let FieldText { visible, scroll } = field_text(&self.theme, element, element.rect);
        let place = point.x - visible.x + scroll;
        let style = style(&self.theme, TextRole::Body);
        let position = measurer.position(&text, place, style);
        Some(edit.actual_position(position))
    }

    /// Testo del campo indicato. `None` se il componente è di un altro tipo o non si può usare.
    pub fn edit(&self, id: WidgetId) -> Option<&TextEdit> {
        let element = self.find(id).filter(|element| element.accepts_input())?;
        match &element.kind {
            Kind::Field { edit, .. } => Some(edit),
            _ => None,
        }
    }

    /// Un livello modale trattiene l'input.
    pub fn is_modal(&self) -> bool {
        self.modal().is_some()
    }

    /// Componenti raggiungibili con la tastiera, nell'ordine di lettura.
    pub(crate) fn focusable(&self) -> impl Iterator<Item = &Element> {
        self.elements
            .iter()
            .filter(|element| element.is_focusable() && self.is_reachable(element.layer))
    }

    pub(crate) fn layer_at(&self, point: Point) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|layer| layer.rect.contains(point))
    }

    /// Componente interattivo sotto al puntatore. I livelli coprono quelli sottostanti anche
    /// dove sono vuoti.
    pub(crate) fn hit(&self, point: Point) -> Option<&Element> {
        let layer = self.layer_at(point)?;
        if !self.is_reachable(layer) {
            return None;
        }
        self.elements.iter().rev().find(|e| {
            e.layer == layer
                && e.id.is_some()
                && e.sensitive().contains(point)
                && e.clip.is_none_or(|clip| clip.contains(point))
        })
    }
}

/// Le icone crescono della metà rispetto al testo: al 200% del testo arrivano al 150%.
pub fn icon_factor(theme: &ResolvedTheme) -> f32 {
    1.0 + (theme.text_scale.factor() - 1.0) / 2.0
}

pub(crate) fn style(theme: &ResolvedTheme, role: TextRole) -> TextStyle {
    theme.text(match role {
        TextRole::Caption => base::TYPE_CAPTION,
        TextRole::Body => base::TYPE_BODY,
        TextRole::Label => base::TYPE_LABEL,
        TextRole::Heading => base::TYPE_HEADING,
        TextRole::Title => base::TYPE_TITLE,
    })
}

/// Riquadro colorato di un interruttore rapido.
pub(crate) fn tile_face(theme: &ResolvedTheme, rect: Rect) -> Rect {
    let factor = icon_factor(theme);
    let (width, height) = match theme.theme.quick_tile {
        QuickTile::TileInside => return rect,
        QuickTile::TileOutside => (TILE_FACE_WIDTH, TILE_FACE_HEIGHT),
        QuickTile::CircleOutside => (TILE_CIRCLE, TILE_CIRCLE),
    };
    let width = (width * factor).min(rect.width);
    Rect::new(
        rect.x + (rect.width - width) / 2.0,
        rect.y,
        width,
        height * factor,
    )
}

/// Inizio dei testi di un interruttore rapido, dal bordo superiore.
pub(crate) fn tile_text_top(theme: &ResolvedTheme) -> f32 {
    let factor = icon_factor(theme);
    match theme.theme.quick_tile {
        QuickTile::TileInside => (base::SPACE_3 + TILE_ICON * factor) + base::SPACE_1,
        QuickTile::TileOutside => TILE_FACE_HEIGHT * factor + 6.0,
        QuickTile::CircleOutside => TILE_CIRCLE * factor + 6.0,
    }
}

/// Inizio del nome di un elemento della griglia, dal bordo superiore.
pub(crate) fn grid_text_top(theme: &ResolvedTheme, size: f32) -> f32 {
    base::SPACE_1 + size * icon_factor(theme) + base::SPACE_1
}

/// Larghezza e altezza di un'immagine dentro ai limiti.
fn fitted(bitmap: &Bitmap, limit: (f32, f32)) -> (f32, f32) {
    let (width, height) = (f32::from(bitmap.width()), f32::from(bitmap.height()));
    let factor = (limit.0 / width).min(limit.1 / height).min(1.0);
    (width * factor, height * factor)
}

/// Icona e spazio attorno a una riga di un elenco di applicazioni.
pub(crate) const LIST_ICON: f32 = 32.0;
const LIST_PADDING: f32 = 6.0;

/// Cerchio di una scelta, e campione del suo colore.
pub(crate) const RADIO_SIZE: f32 = 18.0;

/// Inizio del nome di una scelta, dal bordo sinistro.
pub(crate) fn radio_text_left(theme: &ResolvedTheme, has_sample: bool) -> f32 {
    let circles = if has_sample { 2.0 } else { 1.0 };
    circles * (RADIO_SIZE * icon_factor(theme) + base::SPACE_2) + base::SPACE_2
}

/// Inizio del nome in una riga, dal bordo sinistro.
pub(crate) fn list_text_left(theme: &ResolvedTheme) -> f32 {
    base::SPACE_2 + LIST_ICON * icon_factor(theme) + base::SPACE_3
}

/// Sposta un menu accanto al componente che lo apre, dentro ad `area`.
fn below(menu: Rect, opener: Rect, area: Rect) -> Rect {
    let mut y = opener.bottom() + base::SPACE_1;
    if y + menu.height > area.bottom() {
        y = opener.y - base::SPACE_1 - menu.height;
    }
    // Se non entra a destra i bordi destri coincidono.
    let mut x = opener.x;
    if x + menu.width > area.right() {
        x = opener.right() - menu.width;
    }
    Rect {
        x: x.min(area.right() - menu.width).max(area.x),
        y: y.min(area.bottom() - menu.height).max(area.y),
        ..menu
    }
}

/// Dove si colloca un componente.
#[derive(Clone, Copy)]
struct Place {
    parent: Option<usize>,
    layer: usize,
    clip: Option<Rect>,
}

struct Metrics<'a> {
    theme: &'a ResolvedTheme,
    measurer: &'a dyn TextMeasurer,
}

impl Metrics<'_> {
    fn style(&self, role: TextRole) -> TextStyle {
        style(self.theme, role)
    }

    fn text_width(&self, text: &str, role: TextRole) -> f32 {
        ceil(self.measurer.width(text, self.style(role)))
    }

    /// Altezza di un controllo a una riga: cresce con il testo.
    fn control(&self, minimum: f32) -> f32 {
        minimum.max(self.style(TextRole::Body).line_height + 12.0)
    }

    fn icon(&self) -> f32 {
        ICON * icon_factor(self.theme)
    }

    fn status(&self, element: &Node) -> Option<String> {
        match (&element.kind, &element.availability) {
            (
                Kind::Field {
                    error: Some(message),
                    ..
                },
                _,
            )
            | (_, Availability::Error(message) | Availability::Unavailable(message)) => {
                Some(message.clone())
            }
            (_, Availability::Busy) => Some("In corso…".into()),
            (Kind::Tile { on, .. }, Availability::Ready) => {
                Some(if *on { "Attivo" } else { "Disattivato" }.into())
            }
            _ => None,
        }
    }

    fn status_lines(&self, node: &Node, width: f32) -> Vec<String> {
        self.status(node).map_or_else(Vec::new, |text| {
            wrap(
                self.measurer,
                &text,
                self.style(TextRole::Caption),
                width.max(1.0),
            )
        })
    }

    fn tile_text_width(&self, width: f32) -> f32 {
        match self.theme.theme.quick_tile {
            QuickTile::TileInside => width - 2.0 * base::SPACE_2,
            QuickTile::TileOutside | QuickTile::CircleOutside => width,
        }
    }

    fn content_width(&self, node: &Node, available: f32) -> f32 {
        let icon = self.icon();
        let width = match &node.kind {
            Kind::Container(Direction::Row) => {
                let gaps = node.gap * node.children.len().saturating_sub(1) as f32;
                let children: f32 = node
                    .children
                    .iter()
                    .map(|child| self.width(child, available))
                    .sum();
                children + gaps + 2.0 * node.padding
            }
            Kind::Container(Direction::Column) => {
                let inner = available - 2.0 * node.padding;
                let widest = node
                    .children
                    .iter()
                    .map(|child| match child.width {
                        Length::Fill => 0.0,
                        _ => self.width(child, inner),
                    })
                    .fold(0.0, f32::max);
                widest + 2.0 * node.padding
            }
            Kind::Text { text, role, .. } => self.text_width(text, *role),
            Kind::Image { bitmap, limit, .. } => fitted(bitmap, *limit).0,
            Kind::Grid { grid, cell, .. } => {
                let cells = |row: &Vec<GridRun>| row.last().map_or(0, |run| run.column + run.cells);
                f32::from(grid.rows.iter().map(cells).max().unwrap_or(0)) * cell.width
            }
            Kind::Icon { size, .. } | Kind::Ring { size, .. } => size * icon_factor(self.theme),
            Kind::Button {
                icon_only: true, ..
            } => base::SIZE_HIT_MIN * icon_factor(self.theme),
            Kind::Button { label, icon: i, .. } => {
                let icon = i.map_or(0.0, |_| icon + base::SPACE_2);
                self.text_width(label, TextRole::Label) + icon + 2.0 * base::SPACE_4
            }
            Kind::DockItem { size, .. } => *size,
            Kind::Separator => 1.0,
            Kind::Grip { .. }
            | Kind::Scroll { .. }
            | Kind::Page { .. }
            | Kind::Switch { .. }
            | Kind::Radio { .. }
            | Kind::Tile { .. }
            | Kind::Slider { .. }
            | Kind::Field { .. }
            | Kind::NavItem { .. }
            | Kind::GridItem { .. }
            | Kind::Preview { .. }
            | Kind::ListItem { .. }
            | Kind::MenuItem { .. } => available,
        };
        width.min(available)
    }

    fn width(&self, node: &Node, available: f32) -> f32 {
        match node.width {
            Length::Fixed(width) => width.min(available),
            Length::Fill => available,
            Length::Content => self.content_width(node, available),
        }
    }

    fn height(&self, node: &Node, width: f32) -> f32 {
        if let Length::Fixed(height) = node.height {
            return height;
        }
        let caption = self.style(TextRole::Caption).line_height;
        match &node.kind {
            Kind::Container(Direction::Row) => {
                let inner = width - 2.0 * node.padding;
                let widths = self.row_widths(node, inner);
                node.children
                    .iter()
                    .zip(widths)
                    .map(|(child, width)| self.height(child, width))
                    .fold(0.0, f32::max)
                    + 2.0 * node.padding
            }
            Kind::Container(Direction::Column) => {
                let inner = width - 2.0 * node.padding;
                let gaps = node.gap * node.children.len().saturating_sub(1) as f32;
                let children: f32 = node
                    .children
                    .iter()
                    .map(|child| self.height(child, self.column_width(node, child, inner)))
                    .sum();
                children + gaps + 2.0 * node.padding
            }
            Kind::Text {
                text,
                role,
                wrap: true,
                ..
            } => {
                let style = self.style(*role);
                wrap(self.measurer, text, style, width).len() as f32 * style.line_height
            }
            Kind::Text { role, .. } => self.style(*role).line_height,
            Kind::Image { bitmap, limit, .. } => fitted(bitmap, *limit).1,
            Kind::Grid { grid, cell, .. } => grid.rows.len() as f32 * cell.height,
            // Occupa solo lo spazio che avanza.
            Kind::Page { .. } => 0.0,
            Kind::Icon { size, .. } | Kind::Ring { size, .. } => size * icon_factor(self.theme),
            Kind::Button {
                icon_only: true, ..
            } => base::SIZE_HIT_MIN * icon_factor(self.theme),
            Kind::Button { .. }
            | Kind::MenuItem { .. }
            | Kind::Switch { .. }
            | Kind::Radio { .. } => {
                let status = self.status_lines(node, width).len() as f32;
                self.control(base::SIZE_CONTROL) + status * caption
            }
            Kind::NavItem { .. } => self.control(base::SIZE_NAV_ITEM),
            Kind::Slider { .. } => {
                let status = self.status_lines(node, width).len() as f32;
                base::SIZE_HIT_MIN.max(self.style(TextRole::Caption).line_height) + status * caption
            }
            Kind::Field { .. } => {
                let status = self.status_lines(node, width).len() as f32;
                let gap = if status > 0.0 { base::SPACE_1 } else { 0.0 };
                self.control(base::SIZE_CONTROL) + gap + status * caption
            }
            Kind::Tile { label, .. } => {
                let inner = self.tile_text_width(width);
                let style = self.style(TextRole::Caption);
                let lines = wrap(self.measurer, label, style, inner).len()
                    + self.status_lines(node, inner).len();
                let bottom = match self.theme.theme.quick_tile {
                    QuickTile::TileInside => base::SPACE_2,
                    _ => 0.0,
                };
                tile_text_top(self.theme) + lines as f32 * caption + bottom
            }
            Kind::Preview { height, .. } => height + preview_frame(self.theme),
            Kind::GridItem { label, size, .. } => {
                let style = self.style(TextRole::Caption);
                let inner = width - 2.0 * base::SPACE_1;
                let lines = wrap(self.measurer, label, style, inner)
                    .len()
                    .min(GRID_LINES);
                grid_text_top(self.theme, *size) + lines as f32 * caption + base::SPACE_1
            }
            Kind::ListItem { detail, .. } => {
                let body = self.style(TextRole::Body).line_height;
                let detail = if detail.is_empty() { 0.0 } else { caption };
                let icon = LIST_ICON * icon_factor(self.theme);
                (body + detail).max(icon) + 2.0 * LIST_PADDING
            }
            Kind::DockItem { size, .. } => *size,
            Kind::Grip { .. } => base::SIZE_HIT_MIN,
            Kind::Scroll { .. } => self.scroll_extent(node, width),
            Kind::Separator => 1.0,
        }
    }

    fn row_widths(&self, node: &Node, inner: f32) -> Vec<f32> {
        let gaps = node.gap * node.children.len().saturating_sub(1) as f32;
        let mut rest = (inner - gaps).max(0.0);
        let mut widths = vec![0.0; node.children.len()];
        let mut elastic = 0;
        for (child, width) in node.children.iter().zip(&mut widths) {
            if child.width == Length::Fill {
                elastic += 1;
            } else {
                *width = self.width(child, rest);
                rest -= *width;
            }
        }
        for (child, width) in node.children.iter().zip(&mut widths) {
            if child.width == Length::Fill {
                *width = rest / elastic as f32;
            }
        }
        widths
    }

    fn column_width(&self, node: &Node, child: &Node, inner: f32) -> f32 {
        match child.width {
            Length::Content if node.align == Align::Stretch && !is_text_control(child) => inner,
            _ => self.width(child, inner),
        }
    }

    fn place(&self, node: &Node, rect: Rect, place: Place, elements: &mut Vec<Element>) {
        let index = elements.len();
        let extent = match node.kind {
            Kind::Scroll { .. } => self.scroll_extent(node, rect.width),
            _ => 0.0,
        };
        let mut kind = node.kind.clone();
        if let Kind::Scroll { offset, .. } = &mut kind {
            // Il contenuto può essersi accorciato, o la zona allungata.
            *offset = offset.clamp(0.0, (extent - rect.height).max(0.0));
        }
        let (lines, status, field) = self.texts(node, rect.width);
        elements.push(Element {
            id: node.id,
            kind,
            surface: node.surface,
            rect,
            lines,
            status,
            field,
            disabled: node.disabled,
            availability: node.availability.clone(),
            parent: place.parent,
            layer: place.layer,
            clip: place.clip,
            extent,
        });
        let place = Place {
            parent: Some(index),
            ..place
        };
        let direction = match node.kind {
            Kind::Container(direction) => direction,
            Kind::Scroll { .. } => {
                let offset = elements[index].scroll_offset();
                let clip = place.clip.map_or(rect, |outer| outer.intersection(rect));
                let place = Place {
                    clip: Some(clip),
                    ..place
                };
                let content = Rect {
                    y: snap(rect.y - offset),
                    width: (rect.width - SCROLL_BAR).max(0.0),
                    height: extent,
                    ..rect
                };
                for child in &node.children {
                    self.place(child, content, place, elements);
                }
                return;
            }
            _ => return,
        };
        let inner = rect.inset(node.padding);
        match direction {
            Direction::Row => {
                let mut x = inner.x;
                for (child, width) in node.children.iter().zip(self.row_widths(node, inner.width)) {
                    let height = if child.height == Length::Fill
                        || node.align == Align::Stretch
                        || child.kind == Kind::Separator
                    {
                        inner.height
                    } else {
                        self.height(child, width)
                    };
                    let y = match node.align {
                        Align::Center => inner.y + (inner.height - height) / 2.0,
                        Align::Start | Align::Stretch => inner.y,
                    };
                    let rect = Rect::new(snap(x), snap(y), width, height);
                    self.place(child, rect, place, elements);
                    x += width + node.gap;
                }
            }
            Direction::Column => {
                let widths: Vec<f32> = node
                    .children
                    .iter()
                    .map(|child| self.column_width(node, child, inner.width))
                    .collect();
                let gaps = node.gap * node.children.len().saturating_sub(1) as f32;
                let mut rest = inner.height - gaps;
                let mut elastic = 0;
                let mut heights = Vec::with_capacity(widths.len());
                for (child, width) in node.children.iter().zip(&widths) {
                    if child.height == Length::Fill {
                        elastic += 1;
                        heights.push(None);
                    } else {
                        let height = self.height(child, *width);
                        rest -= height;
                        heights.push(Some(height));
                    }
                }
                let share = rest.max(0.0) / elastic.max(1) as f32;
                let mut y = inner.y;
                for ((child, width), height) in node.children.iter().zip(widths).zip(heights) {
                    let height = height.unwrap_or(share);
                    let x = match node.align {
                        Align::Center => inner.x + (inner.width - width) / 2.0,
                        Align::Start | Align::Stretch => inner.x,
                    };
                    let rect = Rect::new(snap(x), snap(y), width, height);
                    self.place(child, rect, place, elements);
                    y += height + node.gap;
                }
            }
        }
    }

    /// Altezza del contenuto di una zona scorrevole.
    fn scroll_extent(&self, node: &Node, width: f32) -> f32 {
        let width = (width - SCROLL_BAR).max(0.0);
        node.children
            .iter()
            .map(|child| self.height(child, width))
            .fold(0.0, f32::max)
    }

    /// Righe principali, righe di stato e posizioni in un campo.
    fn texts(&self, node: &Node, width: f32) -> (Vec<String>, Vec<String>, FieldPlaces) {
        let one = |text: &str, role: TextRole, maximum: f32| {
            vec![fit(self.measurer, text, self.style(role), maximum.max(0.0))]
        };
        let icon = self.icon();
        let mut field = FieldPlaces::default();
        let mut status_width = width;
        let lines = match &node.kind {
            Kind::Text {
                text,
                role,
                wrap: true,
                ..
            } => wrap(self.measurer, text, self.style(*role), width),
            Kind::Text { text, role, .. } => one(text, *role, width),
            Kind::Button {
                icon_only: true, ..
            }
            | Kind::Container(_)
            | Kind::Icon { .. }
            | Kind::Ring { .. }
            | Kind::Image { .. }
            | Kind::Grid { .. }
            | Kind::Page { .. }
            | Kind::DockItem { .. }
            | Kind::Grip { .. }
            | Kind::Scroll { .. }
            | Kind::Separator => Vec::new(),
            Kind::Button { label, icon: i, .. } => {
                let icon = i.map_or(0.0, |_| icon + base::SPACE_2);
                one(label, TextRole::Label, width - icon - 2.0 * base::SPACE_4)
            }
            Kind::Switch { label, .. } => one(
                label,
                TextRole::Body,
                width - SWITCH_WIDTH * icon_factor(self.theme) - base::SPACE_3,
            ),
            Kind::Radio { label, sample, .. } => one(
                label,
                TextRole::Body,
                width - radio_text_left(self.theme, sample.is_some()),
            ),
            Kind::Tile { label, .. } => {
                status_width = self.tile_text_width(width);
                wrap(
                    self.measurer,
                    label,
                    self.style(TextRole::Caption),
                    status_width,
                )
            }
            Kind::ListItem { label, detail, .. } => {
                let left = list_text_left(self.theme);
                let maximum = width - left - base::SPACE_2;
                let mut lines = one(label, TextRole::Body, maximum);
                if !detail.is_empty() {
                    lines.extend(one(detail, TextRole::Caption, maximum));
                }
                lines
            }
            Kind::Preview { label, .. } => {
                one(label, TextRole::Caption, width - 2.0 * base::SPACE_2)
            }
            Kind::GridItem { label, .. } => {
                let maximum = width - 2.0 * base::SPACE_1;
                let style = self.style(TextRole::Caption);
                let mut lines = wrap(self.measurer, label, style, maximum);
                if lines.len() > GRID_LINES {
                    // L'ultima riga visibile raccoglie il resto e si accorcia.
                    let rest = lines.split_off(GRID_LINES - 1).join(" ");
                    lines.extend(one(&rest, TextRole::Caption, maximum));
                }
                lines
            }
            Kind::Slider {
                value, value_text, ..
            } => match node.availability {
                Availability::Unavailable(_) => vec!["n/d".into()],
                _ => vec![slider_value(*value, value_text.as_deref())],
            },
            Kind::Field {
                edit, placeholder, ..
            } => {
                let style = self.style(TextRole::Body);
                let shown = edit.shown();
                let [caret, anchor] = edit.shown_ends();
                let selected = caret.min(anchor)..caret.max(anchor);
                field = FieldPlaces {
                    caret: self.measurer.caret(&shown, caret, style),
                    selected: self.measurer.spans(&shown, selected, style),
                    rtl_width: edit.is_rtl().then(|| self.measurer.width(&shown, style)),
                };
                if edit.text().is_empty() {
                    one(placeholder, TextRole::Body, width - 2.0 * base::SPACE_3)
                } else {
                    // Il testo lungo scorre sotto al cursore: lo ritaglia il disegno.
                    vec![shown]
                }
            }
            Kind::NavItem { label, .. } => one(
                label,
                TextRole::Body,
                width - icon - 2.0 * base::SPACE_2 - base::SPACE_3,
            ),
            Kind::MenuItem { label, shortcut } => {
                let taken = shortcut.as_ref().map_or(0.0, |s| {
                    self.text_width(s, TextRole::Caption) + base::SPACE_4
                });
                let mut lines = one(label, TextRole::Body, width - taken - 2.0 * base::SPACE_3);
                lines.extend(shortcut.clone());
                lines
            }
        };
        (lines, self.status_lines(node, status_width), field)
    }
}

/// Valore scritto accanto a un cursore e letto dalle tecnologie assistive.
pub(crate) fn slider_value(value: f32, text: Option<&str>) -> String {
    text.map_or_else(|| format!("{}%", (value * 100.0 + 0.5) as u8), String::from)
}

/// Altezza di un'anteprima oltre a quella dell'immagine: spazio attorno e nome.
fn preview_frame(theme: &ResolvedTheme) -> f32 {
    3.0 * base::SPACE_2 + theme.text(base::TYPE_CAPTION).line_height
}

/// Dove va disegnata l'immagine di un [`Node::preview`] che occupa `rect`.
pub fn preview_area(theme: &ResolvedTheme, rect: Rect) -> Rect {
    Rect::new(
        rect.x + base::SPACE_2,
        rect.y + base::SPACE_2,
        (rect.width - 2.0 * base::SPACE_2).max(0.0),
        (rect.height - preview_frame(theme)).max(0.0),
    )
}

/// Quanto l'icona di un [`Node::dock_window`] esce dal riquadro, e spazio che la separa dalla finestra.
const BADGE_OUTSIDE: f32 = 3.0;
const BADGE_GAP: f32 = 2.0;

/// Icona dell'applicazione in un [`Node::dock_window`] che occupa `rect`.
pub(crate) fn dock_badge(rect: Rect, size: f32) -> Rect {
    let place = |end: f32| end + BADGE_OUTSIDE - size;
    Rect::new(place(rect.right()), place(rect.bottom()), size, size)
}

/// Dove va disegnata la finestra di un [`Node::dock_window`] che occupa `rect`, e lato dell'angolo in basso a destra da
/// lasciare all'icona, che misura `size`.
pub fn dock_window_area(rect: Rect, size: f32) -> (Rect, f32) {
    let area = rect.inset(1.0);
    (area, area.right() - dock_badge(rect, size).x + BADGE_GAP)
}

/// Un pulsante in colonna resta largo quanto il suo testo.
fn is_text_control(node: &Node) -> bool {
    matches!(
        node.kind,
        Kind::Button { .. } | Kind::Icon { .. } | Kind::Ring { .. }
    )
}

/// Allinea ai pixel logici interi, per bordi nitidi. Le coordinate negative capitano solo a
/// finestre in parte fuori dallo schermo.
pub(crate) fn snap(value: f32) -> f32 {
    if value >= 0.0 {
        (value + 0.5) as i32 as f32
    } else {
        (value - 0.5) as i32 as f32
    }
}

fn ceil(value: f32) -> f32 {
    let whole = value as i32 as f32;
    if whole < value { whole + 1.0 } else { whole }
}
