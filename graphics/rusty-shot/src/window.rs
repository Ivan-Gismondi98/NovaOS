//! La finestra: anteprima, salvataggio e chiusura.

use std::io::ErrorKind;
use std::path::PathBuf;

use nova_ui::core::{
    Action, Align, Bitmap, ButtonStyle, Layer, Length, Node, Rect, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{Application, Drag, Shortcut, size};

use crate::picture::Picture;
use crate::region::Region;
use crate::save;

pub const TITLE: &str = "RustyShot";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (640, 480);
pub const MINIMUM: (u32, u32) = (420, 320);

const WINDOW: WidgetId = WidgetId::new("finestra");
/// L'anteprima, che scorre se il testo ingrandito non le lascia posto.
pub const PREVIEW: WidgetId = WidgetId::new("anteprima");
pub const SAVE: WidgetId = WidgetId::new("salva");
pub const SAVE_ELSEWHERE: WidgetId = WidgetId::new("salva-altrove");
pub const CLOSE: WidgetId = WidgetId::new("chiudi");
/// L'immagine, su cui si disegna il riquadro da conservare.
pub const PICTURE: WidgetId = WidgetId::new("immagine");
/// Comincia a scegliere una parte.
pub const CUT: WidgetId = WidgetId::new("ritaglia");
const KEEP: WidgetId = WidgetId::new("usa-la-parte");
const CANCEL: WidgetId = WidgetId::new("annulla");
const WHOLE: WidgetId = WidgetId::new("intera");
const SCREEN: WidgetId = WidgetId::new("schermo");

/// Ciò che sta sotto l'anteprima, con il testo al 100%.
const BELOW: f32 = 104.0;
/// Anteprima più bassa che si riconosca ancora.
const LOWEST: f32 = 120.0;

/// Codici USB HID.
const ESCAPE: u16 = 0x29;
const RIGHT: u16 = 0x4f;
const LEFT: u16 = 0x50;
const DOWN: u16 = 0x51;
const UP: u16 = 0x52;

/// Finestra di sistema con cui l'utente sceglie dove salvare.
pub trait Places {
    /// La apre. L'errore è una frase per l'utente.
    fn ask(&mut self, name: &str, file: &[u8]) -> Result<(), String>;

    /// Dopo [`Self::ask`], una volta sola: il nome del file salvato, o niente se l'utente ha rinunciato. Assente finché
    /// non decide.
    fn answer(&mut self) -> Option<Option<String>>;

    /// Da attendere insieme agli eventi della finestra.
    #[cfg(target_os = "nova")]
    fn handle(&self) -> Option<&nova_rt::ipc::Handle>;
}

enum State {
    Ready,
    /// L'utente sta scegliendo la parte da conservare.
    Cutting(Cutting),
    /// L'utente sta scegliendo dove salvare.
    Asking,
    /// Salvata in Immagini.
    Saved(String),
    /// Salvata dove voleva l'utente.
    SavedElsewhere(String),
    Failed(String),
}

struct Cutting {
    region: Region,
    /// L'anteprima con il riquadro.
    marked: Option<Bitmap>,
}

pub struct Shot {
    /// Una per ogni schermo, o il motivo per cui non ce ne sono.
    pictures: Result<Vec<Picture>, &'static str>,
    chosen: usize,
    /// Parte scelta dall'utente, da conservare al posto dell'immagine intera.
    part: Option<Picture>,
    folder: PathBuf,
    places: Box<dyn Places>,
    state: State,
    /// Quante volte la tastiera è tornata al pulsante che conferma il riquadro.
    confirmations: u32,
    scroll: f32,
    is_finished: bool,
}

impl Shot {
    #[must_use]
    pub fn new(
        pictures: Result<Vec<Picture>, &'static str>,
        folder: PathBuf,
        places: Box<dyn Places>,
    ) -> Self {
        Self {
            pictures,
            chosen: 0,
            part: None,
            folder,
            places,
            state: State::Ready,
            confirmations: 0,
            scroll: 0.0,
            is_finished: false,
        }
    }

    /// Quella da conservare.
    fn picture(&self) -> Option<&Picture> {
        self.part.as_ref().or_else(|| self.whole())
    }

    fn whole(&self) -> Option<&Picture> {
        self.pictures.as_ref().ok()?.get(self.chosen)
    }

    /// Mostra il riquadro indicato. Ciò che si sceglie è sempre una parte dell'immagine che si vede.
    fn mark(&mut self, region: Region) {
        if let Some(picture) = self.picture() {
            let marked = picture.mark(region);
            self.state = State::Cutting(Cutting { region, marked });
        }
    }

    fn cut(&mut self) {
        let State::Cutting(Cutting { region, .. }) = self.state else {
            return;
        };
        self.state = match self.picture().and_then(|picture| picture.cut(region)) {
            Some(part) => {
                self.part = Some(part);
                State::Ready
            }
            None => State::Failed("L'immagine non si può ritagliare. Riprova.".into()),
        };
    }

    fn save(&mut self) {
        let Some(picture) = self.picture() else {
            return;
        };
        self.state = match save(&self.folder, picture.file()) {
            Ok(name) => State::Saved(name),
            Err(error) => {
                let reason = match error.kind() {
                    ErrorKind::StorageFull => {
                        "Non c'è abbastanza spazio. Libera un po' di spazio e riprova."
                    }
                    _ => "L'immagine non si può salvare. Riprova.",
                };
                State::Failed(reason.into())
            }
        };
    }

    fn save_elsewhere(&mut self) {
        // Non con `picture`: qui serve anche `places`.
        let whole = self.pictures.as_ref().ok();
        let whole = whole.and_then(|all| all.get(self.chosen));
        let Some(picture) = self.part.as_ref().or(whole) else {
            return;
        };
        self.state = match self.places.ask("Schermo.png", picture.file()) {
            Ok(()) => State::Asking,
            Err(reason) => State::Failed(reason),
        };
    }

    fn is_saved(&self) -> bool {
        matches!(self.state, State::Saved(_) | State::SavedElsewhere(_))
    }

    fn show_state(&self) -> Node {
        let text = match (&self.pictures, &self.state) {
            (Err(reason), _) => (*reason).into(),
            (_, State::Failed(reason)) => reason.clone(),
            (_, State::Cutting(Cutting { region, .. })) => format!(
                "Trascina sull'immagine. Riquadro di {} x {} pixel, da {}, {}.",
                region.width, region.height, region.x, region.y
            ),
            (_, State::Asking) => "Scegli dove salvarla nell'altra finestra.".into(),
            (_, State::SavedElsewhere(name)) => format!("«{name}» è salvata dove hai scelto."),
            (_, State::Saved(name)) => format!("«{name}» è in Documenti, Immagini."),
            (_, State::Ready) => self.picture().map_or_else(String::new, |picture| {
                let bytes = size(picture.file.len() as u64);
                format!(
                    "{} x {} pixel, {bytes}. Non è ancora salvata.",
                    picture.width, picture.height
                )
            }),
        };
        let text = Node::paragraph(text, TextRole::Body).width(Length::Fill);
        let mut nodes = vec![text];
        if self.picture().is_some() && matches!(self.state, State::Ready | State::Failed(_)) {
            if self.part.is_some() {
                nodes.push(Node::button(WHOLE, "Intera", ButtonStyle::Secondary));
            }
            nodes.push(Node::button(CUT, "Ritaglia", ButtonStyle::Secondary));
        }
        Node::row(nodes)
            .gap(base::SPACE_2)
            .align(Align::Center)
            .width(Length::Fill)
    }

    fn show_buttons(&self) -> Node {
        let mut nodes = Vec::new();
        if matches!(self.state, State::Cutting(_)) {
            nodes.extend([
                Node::spacer().height(Length::Content),
                Node::button(CANCEL, "Annulla", ButtonStyle::Secondary),
                Node::button(KEEP, "Usa il riquadro", ButtonStyle::Primary),
            ]);
            return Node::row(nodes)
                .gap(base::SPACE_2)
                .align(Align::Center)
                .width(Length::Fill);
        }
        let is_asking = matches!(self.state, State::Asking);
        let count = self.pictures.as_ref().map_or(0, Vec::len);
        if count > 1 {
            nodes.extend((0..count).map(|index| {
                let label = format!("Schermo {}", index + 1);
                Node::radio(SCREEN.item(index as u32), label, self.chosen == index)
                    // La risposta riguarda l'immagine di adesso.
                    .disabled(is_asking)
            }));
        }
        nodes.push(Node::spacer().height(Length::Content));
        let is_done = self.picture().is_none() || self.is_saved();
        if is_done {
            nodes.push(Node::button(CLOSE, "Chiudi", ButtonStyle::Primary));
        } else {
            nodes.push(Node::button(CLOSE, "Scarta", ButtonStyle::Secondary));
            nodes.extend([
                Node::button(SAVE_ELSEWHERE, "Salva in…", ButtonStyle::Secondary)
                    .disabled(is_asking),
                Node::button(SAVE, "Salva", ButtonStyle::Primary).disabled(is_asking),
            ]);
        }
        Node::row(nodes)
            .gap(base::SPACE_2)
            .align(Align::Center)
            .width(Length::Fill)
    }

    /// L'anteprima più grande che entra in queste misure.
    fn show_preview(&self, width: f32, height: f32) -> Option<Node> {
        let picture = self.picture()?;
        let (from_width, from_height) = (picture.width as f32, picture.height as f32);
        let factor = (width / from_width).min(height.max(LOWEST) / from_height);
        let shown = (from_width * factor, from_height * factor);
        let label = if self.pictures.as_ref().is_ok_and(|all| all.len() > 1) {
            format!("Anteprima dello schermo {}", self.chosen + 1)
        } else {
            "Anteprima dello schermo".into()
        };
        Some(match &self.state {
            State::Cutting(Cutting { marked, .. }) => {
                let preview = marked.as_ref().unwrap_or(&picture.preview);
                Node::image(preview.clone(), label, shown).interactive(PICTURE)
            }
            _ => Node::image(picture.preview.clone(), label, shown),
        })
    }
}

impl Application for Shot {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        // Con il posto della barra di scorrimento.
        let inside = width - 2.0 * base::SPACE_4 - base::SPACE_3;
        let above = height - 2.0 * base::SPACE_4 - BELOW * theme.text_scale.factor();
        let mut nodes: Vec<_> = self.show_preview(inside, above).into_iter().collect();
        nodes.extend([self.show_state(), self.show_buttons()]);
        let all = Node::column(nodes)
            .gap(base::SPACE_3)
            .align(Align::Center)
            .width(Length::Fill);
        let root = Node::column([Node::scroll(PREVIEW, TITLE, self.scroll, all)])
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, TITLE, area, root)]
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(SAVE) => self.save(),
            Action::Activate(SAVE_ELSEWHERE) => self.save_elsewhere(),
            Action::Activate(CLOSE) => self.is_finished = true,
            Action::Activate(CUT) => {
                if let Some(picture) = self.picture() {
                    self.mark(Region::central((picture.width, picture.height)));
                }
            }
            // Dopo un clic sull'immagine, Invio deve ancora confermare.
            Action::Activate(PICTURE) => self.confirmations += 1,
            Action::Activate(KEEP) => self.cut(),
            Action::Activate(CANCEL) => self.state = State::Ready,
            Action::Activate(WHOLE) => {
                self.part = None;
                self.state = State::Ready;
            }
            Action::Activate(id) => {
                let count = self.pictures.as_ref().map_or(0, Vec::len);
                if let Some(index) = (0..count).find(|index| id == SCREEN.item(*index as u32)) {
                    self.chosen = index;
                    self.part = None;
                    self.state = State::Ready;
                }
            }
            Action::Scroll(PREVIEW, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn can_drag(&self, id: WidgetId) -> bool {
        id == PICTURE
    }

    fn touch_drags(&self, id: WidgetId) -> bool {
        id == PICTURE
    }

    fn drag(&mut self, drag: Drag) {
        let Drag::Moved {
            start, at, bounds, ..
        } = drag
        else {
            self.confirmations += 1;
            return;
        };
        let Some(picture) = self.picture() else {
            return;
        };
        let place = |point: nova_ui::core::Point| {
            (
                (point.x - bounds.x) / bounds.width.max(1.0),
                (point.y - bounds.y) / bounds.height.max(1.0),
            )
        };
        let size = (picture.width, picture.height);
        self.mark(Region::between(place(start), place(at), size));
    }

    /// Frecce: spostano il riquadro, e con Maiusc ne cambiano le dimensioni.
    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        let State::Cutting(Cutting { region, .. }) = self.state else {
            return false;
        };
        let steps = match shortcut.code {
            ESCAPE => {
                self.state = State::Ready;
                return true;
            }
            RIGHT => (1, 0),
            LEFT => (-1, 0),
            DOWN => (0, 1),
            UP => (0, -1),
            _ => return false,
        };
        if let Some(picture) = self.picture() {
            let size = (picture.width, picture.height);
            self.mark(if shortcut.modifiers.shift {
                region.resized(steps, size)
            } else {
                region.moved(steps, size)
            });
        }
        true
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(match self.state {
            _ if self.picture().is_none() => (1, CLOSE),
            State::Saved(_) | State::SavedElsewhere(_) => (2, CLOSE),
            State::Asking => (1, CLOSE),
            State::Cutting(_) => (3 + self.confirmations, KEEP),
            State::Ready | State::Failed(_) => (1, SAVE),
        })
    }

    fn work(&mut self) -> bool {
        let Some(answer) = self.places.answer() else {
            return false;
        };
        self.state = match answer {
            Some(name) => State::SavedElsewhere(name),
            None => State::Ready,
        };
        true
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        self.places.handle().into_iter().collect()
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }
}
