//! Applicazione di prova: un campo di testo che dà il titolo alla finestra.

#![forbid(unsafe_code)]

use nova_ui::Application;
use nova_ui::core::{Action, Layer, Node, Rect, Surface, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

/// Dimensioni della finestra, in punti.
pub const SIZE: (u32, u32) = (420, 220);
/// Con questo testo nel titolo di una finestra la scrivania di prova si interrompe.
pub const FAULT: &str = "guasto";
/// Interruzioni di seguito.
pub const FAULTS: u32 = 5;
/// Con questo testo l'applicazione non si chiude.
pub const DRAFT: &str = "bozza";

const NOTES: WidgetId = WidgetId::new("appunti");
const TITLE: WidgetId = WidgetId::new("titolo");

#[derive(Debug, Default)]
pub struct Notes {
    text: TextEdit,
}

impl Application for Notes {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let content = Node::column([
            Node::text("Appunti", TextRole::Heading),
            Node::field(TITLE, "Titolo", "Scrivi un titolo", &self.text),
            Node::paragraph(
                "Il titolo della finestra segue ciò che scrivi, e la scrivania lo mostra nel suo elenco.",
                TextRole::Body,
            ),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        [Layer::new(
            NOTES,
            "Appunti",
            Rect::new(0.0, 0.0, width, height),
            content,
        )]
        .into()
    }

    fn act(&mut self, action: Action) {
        if let Action::Edit(TITLE, command) = action {
            self.text.apply(command);
        }
    }

    fn close(&mut self) -> bool {
        self.text.text() != DRAFT
    }

    fn title(&self) -> Option<&str> {
        match self.text.text() {
            "" => None,
            text => Some(text),
        }
    }
}
