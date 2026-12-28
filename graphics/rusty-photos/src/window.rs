//! La finestra: un'immagine, come guardarla e come passare alle altre.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};
use std::{fs, io, mem};

use nova_pictures::{Limit, Loading, Step};
use nova_ui::core::{
    Action, Align, Bitmap, ButtonStyle, Layer, Length, Node, Point, Rect, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{Application, Drag, Pinch, Shortcut, fold};

use crate::crop::{Zone, crop, turn};

pub const TITLE: &str = "RustyPhotos";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (900, 640);
pub const MINIMUM: (u32, u32) = (420, 320);

const WINDOW: WidgetId = WidgetId::new("finestra");
pub const PICTURE: WidgetId = WidgetId::new("immagine");
pub const BACK: WidgetId = WidgetId::new("precedente");
pub const NEXT: WidgetId = WidgetId::new("successiva");
pub const SMALLER: WidgetId = WidgetId::new("riduci");
pub const FIT: WidgetId = WidgetId::new("adatta");
pub const LARGER: WidgetId = WidgetId::new("ingrandisci");
pub const TURN: WidgetId = WidgetId::new("ruota");

/// Pixel di un'immagine che restano in memoria, 24 MB: oltre viene ridotta.
const MAX_PIXELS: usize = 6_000_000;
/// Immagini di una cartella tra cui si passa.
const MAX_NAMES: usize = 10_000;
/// Ingrandimento massimo, rispetto ai pixel dell'immagine in memoria.
const MAX_ZOOM: f32 = 8.0;
const ZOOM_STEP: f32 = 1.25;
/// Ogni quanto si guarda se nella cartella ci sono immagini nuove.
const LOOK: Duration = Duration::from_secs(2);
/// Leggere i nomi non deve occupare più di una parte su tante del tempo.
const LOOK_SHARE: u32 = 50;
/// Parte della finestra percorsa da una freccia.
const PAN: f32 = 0.2;
/// Larghezza in cui i comandi stanno su una riga sola, e di una riga, con il testo al 100%.
const ONE_ROW: f32 = 640.0;
const ROW: f32 = 40.0;

enum Content {
    /// Nessuna immagine da mostrare, e perché.
    Nothing(&'static str),
    Loading(Loading),
    Ready(Bitmap),
}

/// Parte visibile già preparata, con ciò da cui dipende.
struct Shown {
    zone: Zone,
    zoom: f32,
    bitmap: Bitmap,
}

pub struct Photos {
    folder: PathBuf,
    names: Vec<String>,
    current: usize,
    content: Content,
    /// Larghezza e altezza dell'immagine nel file.
    size: (usize, usize),
    /// Punti per ogni pixel in memoria. Assente se l'immagine si adatta alla finestra.
    zoom: Option<f32>,
    /// Punto dell'immagine al centro della finestra, da 0 a 1.
    center: (f32, f32),
    /// Spazio per l'immagine nell'ultima finestra disegnata, e parte visibile.
    shown: RefCell<((f32, f32), Option<Shown>)>,
    /// Dove si trovava il puntatore che trascina.
    dragged: Option<Point>,
    /// Quando si guarda di nuovo che cosa contiene la cartella.
    next_look: Instant,
    look_every: Duration,
}

/// Immagini di una cartella, nell'ordine in cui si sfogliano, e quella modificata per ultima.
///
/// # Errors
///
/// Se la cartella non si legge.
pub fn names(folder: &Path) -> io::Result<(Vec<String>, Option<String>)> {
    let mut found = Vec::new();
    let mut last = None;
    for entry in fs::read_dir(folder)?.take(MAX_NAMES) {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Un nome che inizia con un punto è di un file di lavoro, per esempio di una copia non finita.
        if name.starts_with('.') || !is_picture(&name) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let time = metadata.modified().unwrap_or(UNIX_EPOCH);
        if last.as_ref().is_none_or(|(before, _)| *before < time) {
            last = Some((time, name.clone()));
        }
        found.push(name);
    }
    found.sort_by_cached_key(|name| (fold(name), name.clone()));
    Ok((found, last.map(|(_, name)| name)))
}

fn is_picture(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase());
    matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg"))
}

impl Photos {
    /// Mostra `name`, oppure l'ultima immagine della cartella.
    #[must_use]
    pub fn new(folder: PathBuf, name: Option<&str>) -> Self {
        let mut photos = Self {
            folder,
            names: Vec::new(),
            current: 0,
            content: Content::Nothing("In questa cartella non ci sono immagini JPEG o PNG."),
            size: (0, 0),
            zoom: None,
            center: (0.5, 0.5),
            shown: RefCell::default(),
            dragged: None,
            next_look: Instant::now(),
            look_every: LOOK,
        };
        let Ok((names, last)) = photos.read_names() else {
            photos.content = Content::Nothing("La cartella non si può leggere.");
            return photos;
        };
        photos.names = names;
        let wanted = name.map(String::from).or(last);
        photos.show(wanted);
        photos
    }

    /// Legge i nomi, e sceglie quando farlo di nuovo: una cartella lenta si guarda più di rado.
    fn read_names(&mut self) -> io::Result<(Vec<String>, Option<String>)> {
        let start = Instant::now();
        let result = names(&self.folder);
        self.look_every = (start.elapsed() * LOOK_SHARE).max(LOOK);
        self.next_look = Instant::now() + self.look_every;
        result
    }

    /// Segue ciò che è cambiato nella cartella. Vero se c'è qualcosa di nuovo da mostrare.
    pub fn look(&mut self) -> bool {
        // Una cartella che per un momento non si legge non fa sparire nulla.
        let Ok((mut names, last)) = self.read_names() else {
            return false;
        };
        let Some(current) = self.names.get(self.current).cloned() else {
            self.names = names;
            self.show(last);
            return !self.names.is_empty();
        };
        // Quella che si sta guardando resta, anche se il file non c'è più.
        self.current = names
            .iter()
            .position(|name| *name == current)
            .unwrap_or_else(|| {
                let place = names.partition_point(|name| fold(name) < fold(&current));
                names.insert(place, current);
                place
            });
        let has_changed = names != self.names;
        self.names = names;
        has_changed
    }

    fn show(&mut self, wanted: Option<String>) {
        if let Some(wanted) = wanted {
            let place = self.names.iter().position(|name| *name == wanted);
            // Il contenuto conta più del nome: il file richiesto si prova comunque.
            self.current = place.unwrap_or_else(|| {
                self.names.insert(0, wanted);
                0
            });
            self.open();
        }
    }

    fn open(&mut self) {
        let Some(path) = self
            .names
            .get(self.current)
            .map(|name| self.folder.join(name))
        else {
            return;
        };
        // La memoria della precedente serve a questa.
        self.content = Content::Nothing("");
        *self.shown.borrow_mut() = Default::default();
        self.fit();
        self.dragged = None;
        self.content = match nova_pictures::open(&path, Limit::Pixels(MAX_PIXELS)) {
            Some(Ok(loading)) => {
                self.size = loading.size();
                Content::Loading(loading)
            }
            Some(Err(reason)) => Content::Nothing(reason),
            None => Content::Nothing("Il file non si può leggere, o non è un'immagine JPEG o PNG."),
        };
    }

    /// Passa a un'altra immagine. Dopo l'ultima viene la prima.
    fn step(&mut self, backward: bool) {
        let count = self.names.len();
        if count > 1 {
            let step = if backward { count - 1 } else { 1 };
            self.current = (self.current + step) % count;
            self.open();
        }
    }

    fn picture(&self) -> Option<&Bitmap> {
        match &self.content {
            Content::Ready(picture) => Some(picture),
            _ => None,
        }
    }

    fn fit(&mut self) {
        (self.zoom, self.center) = (None, (0.5, 0.5));
    }

    /// Ingrandimento con cui l'immagine entra per intero in `area`. Una piccola non viene ingrandita.
    fn fitted(picture: &Bitmap, area: (f32, f32)) -> f32 {
        let (width, height) = (f32::from(picture.width()), f32::from(picture.height()));
        (area.0 / width).min(area.1 / height).min(1.0)
    }

    /// Ingrandimento con cui l'immagine si vede adesso.
    fn shown_zoom(&self) -> Option<f32> {
        let area = self.shown.borrow().0;
        let picture = self.picture()?;
        Some(self.zoom.unwrap_or_else(|| Self::fitted(picture, area)))
    }

    fn change_zoom(&mut self, factor: f32) {
        let area = self.shown.borrow().0;
        let Some(picture) = self.picture() else {
            return;
        };
        let least = Self::fitted(picture, area);
        let zoom = (self.zoom.unwrap_or(least) * factor).min(MAX_ZOOM);
        if zoom > least * 1.001 {
            self.zoom = Some(zoom);
            self.move_by(0.0, 0.0);
        } else {
            self.fit();
        }
    }

    /// Sposta l'immagine di questi punti, senza uscirne.
    fn move_by(&mut self, x: f32, y: f32) {
        let area = self.shown.borrow().0;
        let (Some(picture), Some(zoom)) = (self.picture(), self.zoom) else {
            return;
        };
        let place = |center: f32, by: f32, side: u16, area: f32| {
            let whole = f32::from(side) * zoom;
            // Metà della parte visibile, da 0 a 1.
            let half = (area / whole / 2.0).min(0.5);
            (center - by / whole).clamp(half, 1.0 - half)
        };
        self.center = (
            place(self.center.0, x, picture.width(), area.0),
            place(self.center.1, y, picture.height(), area.1),
        );
    }

    fn turn(&mut self) {
        let Some(picture) = self.picture() else {
            return;
        };
        if let Some(turned) = turn(picture) {
            self.content = Content::Ready(turned);
            self.size = (self.size.1, self.size.0);
            self.fit();
        }
    }

    /// Vero se l'immagine esce dalla finestra, e quindi si può spostare.
    fn is_larger(&self) -> bool {
        let area = self.shown.borrow().0;
        let (Some(picture), Some(zoom)) = (self.picture(), self.zoom) else {
            return false;
        };
        f32::from(picture.width()) * zoom > area.0 || f32::from(picture.height()) * zoom > area.1
    }

    fn show_picture(&self, area: (f32, f32)) -> Option<Node> {
        let picture = self.picture()?;
        let zoom = self.zoom.unwrap_or_else(|| Self::fitted(picture, area));
        let part = |side: u16, area: f32, center: f32| {
            let side = f32::from(side);
            let length = (area / zoom).min(side);
            (
                (center * side - length / 2.0).clamp(0.0, side - length),
                length,
            )
        };
        let (x, width) = part(picture.width(), area.0, self.center.0);
        let (y, height) = part(picture.height(), area.1, self.center.1);
        let zone = Zone {
            x,
            y,
            width,
            height,
        };
        let mut shown = self.shown.borrow_mut();
        shown.0 = area;
        let known = shown
            .1
            .take()
            .filter(|known| known.zone == zone && known.zoom == zoom);
        let bitmap = match known {
            Some(known) => known.bitmap,
            None => crop(picture, zone, zoom)?,
        };
        shown.1 = Some(Shown {
            zone,
            zoom,
            bitmap: bitmap.clone(),
        });
        let label = format!("Immagine {}", self.names[self.current]);
        let limit = (width * zoom, height * zoom);
        Some(Node::image(bitmap, label, limit).interactive(PICTURE))
    }

    /// Nome, posizione tra le altre, dimensioni e ingrandimento.
    fn describe(&self, area: (f32, f32)) -> String {
        let Some(name) = self.names.get(self.current) else {
            return String::new();
        };
        let mut text = name.clone();
        if self.names.len() > 1 {
            text += &format!(", {} di {}", self.current + 1, self.names.len());
        }
        if let Some(picture) = self.picture() {
            let (width, height) = self.size;
            let zoom = self.zoom.unwrap_or_else(|| Self::fitted(picture, area));
            // Rispetto ai pixel del file, che può essere stato ridotto.
            let zoom = zoom * f32::from(picture.width()) / width as f32;
            text += &format!(", {width} x {height} pixel, {:.0}%", zoom * 100.0);
        }
        text
    }

    fn show_commands(&self, area: (f32, f32), is_one_row: bool) -> Vec<Node> {
        let is_ready = self.picture().is_some();
        let many = self.names.len() > 1;
        let first = [
            Node::icon_button(BACK, "arrow-left", "Immagine precedente").disabled(!many),
            Node::icon_button(NEXT, "arrow-right", "Immagine successiva").disabled(!many),
            Node::text(self.describe(area), TextRole::Body).width(Length::Fill),
        ];
        let button = |id, label, is_possible: bool| {
            let node = Node::button(id, label, ButtonStyle::Secondary);
            let node = node.disabled(!is_ready || !is_possible);
            if is_one_row {
                node
            } else {
                node.width(Length::Fill)
            }
        };
        let is_largest = self.zoom.is_some_and(|zoom| zoom >= MAX_ZOOM);
        let second = [
            button(SMALLER, "Riduci", self.zoom.is_some()),
            button(FIT, "Adatta", self.zoom.is_some()),
            button(LARGER, "Ingrandisci", !is_largest),
            button(TURN, "Ruota", true),
        ];
        let row = |nodes: Vec<Node>| {
            Node::row(nodes)
                .gap(base::SPACE_2)
                .align(Align::Center)
                .width(Length::Fill)
        };
        if is_one_row {
            vec![row(first.into_iter().chain(second).collect())]
        } else {
            vec![row(first.into()), row(second.into())]
        }
    }
}

impl Application for Photos {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let scale = theme.text_scale.factor();
        let is_one_row = width >= ONE_ROW * scale;
        let rows = if is_one_row { 1.0 } else { 2.0 };
        let below = rows * (ROW * scale + base::SPACE_2);
        let area = (
            width - 2.0 * base::SPACE_3,
            (height - 2.0 * base::SPACE_3 - below).max(1.0),
        );
        let content = match &self.content {
            Content::Nothing(reason) => Some(Node::paragraph(*reason, TextRole::Body)),
            Content::Loading(_) => Some(Node::text("Apro l'immagine…", TextRole::Body)),
            Content::Ready(_) => self.show_picture(area),
        };
        let place = Node::column([
            Node::spacer(),
            Node::column(content.into_iter().collect::<Vec<_>>())
                .align(Align::Center)
                .width(Length::Fill),
            Node::spacer(),
        ])
        .width(Length::Fill)
        .height(Length::Fill);
        let mut nodes = vec![place];
        nodes.extend(self.show_commands(area, is_one_row));
        let root = Node::column(nodes)
            .padding(base::SPACE_3)
            .gap(base::SPACE_2)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, TITLE, area, root)]
    }

    fn act(&mut self, action: Action) {
        if let Action::Activate(id) = action {
            match id {
                BACK => self.step(true),
                NEXT => self.step(false),
                SMALLER => self.change_zoom(1.0 / ZOOM_STEP),
                FIT => self.fit(),
                LARGER => self.change_zoom(ZOOM_STEP),
                TURN => self.turn(),
                _ => {}
            }
        }
    }

    fn can_drag(&self, id: WidgetId) -> bool {
        id == PICTURE && self.is_larger()
    }

    fn can_pinch(&self, id: WidgetId) -> bool {
        id == PICTURE
    }

    fn pinch(&mut self, pinch: Pinch) {
        let Some(before) = self.shown_zoom() else {
            return;
        };
        self.change_zoom(pinch.factor);
        let factor = self.shown_zoom().unwrap_or(before) / before;
        // Il punto tra le dita resta tra le dita.
        let center = pinch.bounds.center();
        self.move_by(
            pinch.to.x - center.x - (pinch.from.x - center.x) * factor,
            pinch.to.y - center.y - (pinch.from.y - center.y) * factor,
        );
    }

    fn touch_drags(&self, id: WidgetId) -> bool {
        self.can_drag(id)
    }

    fn drag(&mut self, drag: Drag) {
        let before = self.dragged.take();
        if let Drag::Moved { at, .. } = drag {
            if let Some(before) = before {
                self.move_by(at.x - before.x, at.y - before.y);
            }
            self.dragged = Some(at);
        }
    }

    fn wheel(&mut self, id: WidgetId, amount: f32) -> bool {
        let is_picture = id == PICTURE;
        if is_picture && amount != 0.0 {
            self.change_zoom(if amount < 0.0 {
                ZOOM_STEP
            } else {
                1.0 / ZOOM_STEP
            });
        }
        is_picture
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some((1, if self.names.len() > 1 { NEXT } else { LARGER }))
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        if shortcut.modifiers.control || shortcut.modifiers.alt {
            return false;
        }
        let area = self.shown.borrow().0;
        let is_larger = self.is_larger();
        match shortcut.code {
            // Pag su, Pag giù.
            0x4b => self.step(true),
            0x4e => self.step(false),
            // Frecce: spostano l'immagine se esce dalla finestra, altrimenti passano a un'altra.
            0x50 if is_larger => self.move_by(area.0 * PAN, 0.0),
            0x4f if is_larger => self.move_by(-area.0 * PAN, 0.0),
            0x52 if is_larger => self.move_by(0.0, area.1 * PAN),
            0x51 if is_larger => self.move_by(0.0, -area.1 * PAN),
            0x50 => self.step(true),
            0x4f => self.step(false),
            // Più e meno, anche del tastierino. Il più cambia posto tra una disposizione e l'altra.
            0x2e | 0x30 | 0x57 => self.change_zoom(ZOOM_STEP),
            0x2d | 0x38 | 0x56 => self.change_zoom(1.0 / ZOOM_STEP),
            // 0, R.
            0x27 | 0x62 => self.fit(),
            0x15 => self.turn(),
            _ => return false,
        }
        true
    }

    fn pause(&self) -> Option<Duration> {
        Some(match self.content {
            Content::Loading(_) => Duration::ZERO,
            _ => self.look_every,
        })
    }

    fn work(&mut self) -> bool {
        self.content = match mem::replace(&mut self.content, Content::Nothing("")) {
            Content::Loading(loading) => match loading.step() {
                Ok(Step::More(loading)) => {
                    self.content = Content::Loading(loading);
                    return false;
                }
                Ok(Step::Done(picture)) => Content::Ready(picture),
                Err(reason) => Content::Nothing(reason),
            },
            other => {
                self.content = other;
                return Instant::now() >= self.next_look && self.look();
            }
        };
        true
    }

    fn title(&self) -> Option<&str> {
        self.names.get(self.current).map(String::as_str)
    }
}
