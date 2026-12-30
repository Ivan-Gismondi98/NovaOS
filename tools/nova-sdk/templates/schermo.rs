//! Legge lo schermo, ne mostra il colore medio e lo copia negli appunti. Il permesso `schermo` è in `applicazione.txt`.

use std::process::ExitCode;

use nova_app::screen::{self, CHANNELS, Screenshot};
use nova_app::ui::core::{
    Action, Bitmap, ButtonStyle, Layer, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Error, Window};

const WINDOW: WidgetId = WidgetId::new("finestra");
const READ: WidgetId = WidgetId::new("leggi");
const COPY: WidgetId = WidgetId::new("copia");
const NOTE: WidgetId = WidgetId::new("nota");

/// Lato più lungo dell'anteprima, in punti.
const PREVIEW: u16 = 320;

#[derive(Default)]
struct Colors {
    preview: Option<Bitmap>,
    color: Option<String>,
    copied: Option<String>,
    note: TextEdit,
    message: String,
}

/// Colore medio, come si scrive in una pagina web.
fn average(screen: &Screenshot) -> String {
    let mut sums = [0_u64; CHANNELS];
    for pixel in screen.pixels.chunks_exact(CHANNELS) {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += u64::from(*value);
        }
    }
    let count = (screen.pixels.len() / CHANNELS).max(1) as u64;
    let [red, green, blue, _] = sums.map(|sum| sum / count);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

impl Colors {
    fn read(&mut self) {
        match screen::capture() {
            Ok(screens) => {
                let first = screens.first();
                self.preview = first.and_then(|screen| screen.preview(PREVIEW));
                self.color = first.map(average);
            }
            Err(Error::Denied) => {
                self.message = "Consenti di leggere lo schermo nelle Impostazioni".into();
            }
            Err(error) => self.message = format!("Schermo non letto: {error}"),
        }
        if !self.message.is_empty() {
            // Finisce anche nel registro del sistema.
            eprintln!("{}", self.message);
        }
    }
}

impl Application for Colors {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let mut nodes = vec![Node::text("Colori dello schermo", TextRole::Heading)];
        if let (Some(preview), Some(color)) = (&self.preview, &self.color) {
            let limit = (PREVIEW.into(), PREVIEW.into());
            nodes.push(Node::image(preview.clone(), "Schermo letto", limit));
            nodes.push(Node::text(
                format!("Colore medio: {color}"),
                TextRole::Title,
            ));
        }
        nodes.push(
            Node::row([
                Node::button(READ, "Leggi lo schermo", ButtonStyle::Primary),
                Node::button(COPY, "Copia il colore", ButtonStyle::Secondary)
                    .disabled(self.color.is_none()),
            ])
            .gap(base::SPACE_2),
        );
        nodes.push(Node::field(NOTE, "Nota", "Incolla qui", &self.note));
        nodes.push(Node::paragraph(&self.message, TextRole::Body));
        let content = Node::column(nodes)
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Colori dello schermo", area, content)]
    }

    fn act(&mut self, action: Action) {
        self.message.clear();
        match action {
            Action::Activate(READ) => self.read(),
            Action::Activate(COPY) => {
                self.copied.clone_from(&self.color);
                self.message = "Copiato negli appunti".into();
            }
            Action::Edit(NOTE, command) => {
                self.note.apply(command);
            }
            _ => {}
        }
    }

    fn take_copied_text(&mut self) -> Option<String> {
        self.copied.take()
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Colori dello schermo",
        size: (460, 480),
        minimum: (400, 440),
    };
    match nova_app::run(&window, &mut Colors::default()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_average_color_is_copied_once() {
        let screen = Screenshot {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 16, 255, 1, 0, 16, 255],
        };
        let mut colors = Colors {
            color: Some(average(&screen)),
            ..Colors::default()
        };
        colors.act(Action::Activate(COPY));
        assert_eq!(colors.take_copied_text().as_deref(), Some("#800010"));
        assert_eq!(colors.take_copied_text(), None);
    }
}
