//! La finestra: anteprima, salvataggio e chiusura.

use std::io::ErrorKind;
use std::path::PathBuf;

use nova_ui::core::{Action, Align, ButtonStyle, Layer, Length, Node, Rect, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{Application, size};

use crate::picture::Picture;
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
const SCREEN: WidgetId = WidgetId::new("schermo");

/// Ciò che sta sotto l'anteprima, con il testo al 100%.
const BELOW: f32 = 92.0;
/// Anteprima più bassa che si riconosca ancora.
const LOWEST: f32 = 120.0;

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
    /// L'utente sta scegliendo dove salvare.
    Asking,
    /// Salvata in Immagini.
    Saved(String),
    /// Salvata dove voleva l'utente.
    SavedElsewhere(String),
    Failed(String),
}

pub struct Shot {
    /// Una per ogni schermo, o il motivo per cui non ce ne sono.
    pictures: Result<Vec<Picture>, &'static str>,
    chosen: usize,
    folder: PathBuf,
    places: Box<dyn Places>,
    state: State,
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
            folder,
            places,
            state: State::Ready,
            scroll: 0.0,
            is_finished: false,
        }
    }

    fn picture(&self) -> Option<&Picture> {
        self.pictures.as_ref().ok()?.get(self.chosen)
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
        let Ok(pictures) = &self.pictures else {
            return;
        };
        let Some(picture) = pictures.get(self.chosen) else {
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
        Node::paragraph(text, TextRole::Body).width(Length::Fill)
    }

    fn show_buttons(&self) -> Node {
        let mut nodes = Vec::new();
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
        Some(Node::image(picture.preview.clone(), label, shown))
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
            Action::Activate(id) => {
                let count = self.pictures.as_ref().map_or(0, Vec::len);
                if let Some(index) = (0..count).find(|index| id == SCREEN.item(*index as u32)) {
                    self.chosen = index;
                    self.state = State::Ready;
                }
            }
            Action::Scroll(PREVIEW, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(match self.state {
            _ if self.picture().is_none() => (1, CLOSE),
            State::Saved(_) | State::SavedElsewhere(_) => (2, CLOSE),
            State::Asking => (1, CLOSE),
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
