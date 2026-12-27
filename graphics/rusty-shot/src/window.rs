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
pub const CLOSE: WidgetId = WidgetId::new("chiudi");
const SCREEN: WidgetId = WidgetId::new("schermo");

/// Ciò che sta sotto l'anteprima, con il testo al 100%.
const BELOW: f32 = 92.0;
/// Anteprima più bassa che si riconosca ancora.
const LOWEST: f32 = 120.0;

enum State {
    Ready,
    Saved(String),
    Failed(&'static str),
}

pub struct Shot {
    /// Una per ogni schermo, o il motivo per cui non ce ne sono.
    pictures: Result<Vec<Picture>, &'static str>,
    chosen: usize,
    folder: PathBuf,
    state: State,
    scroll: f32,
    is_finished: bool,
}

impl Shot {
    #[must_use]
    pub fn new(pictures: Result<Vec<Picture>, &'static str>, folder: PathBuf) -> Self {
        Self {
            pictures,
            chosen: 0,
            folder,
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
            Err(error) => State::Failed(match error.kind() {
                ErrorKind::StorageFull => {
                    "Non c'è abbastanza spazio. Libera un po' di spazio e riprova."
                }
                _ => "L'immagine non si può salvare. Riprova.",
            }),
        };
    }

    fn show_state(&self) -> Node {
        let text = match (&self.pictures, &self.state) {
            (Err(reason), _) => (*reason).into(),
            (_, State::Failed(reason)) => (*reason).into(),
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
        let count = self.pictures.as_ref().map_or(0, Vec::len);
        if count > 1 {
            nodes.extend((0..count).map(|index| {
                let label = format!("Schermo {}", index + 1);
                Node::radio(SCREEN.item(index as u32), label, self.chosen == index)
            }));
        }
        nodes.push(Node::spacer().height(Length::Content));
        let is_done = self.picture().is_none() || matches!(self.state, State::Saved(_));
        if is_done {
            nodes.push(Node::button(CLOSE, "Chiudi", ButtonStyle::Primary));
        } else {
            nodes.push(Node::button(CLOSE, "Scarta", ButtonStyle::Secondary));
            nodes.push(Node::button(SAVE, "Salva", ButtonStyle::Primary));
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
            State::Saved(_) => (2, CLOSE),
            State::Ready | State::Failed(_) => (1, SAVE),
        })
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }
}
