//! Cercare un testo nella pagina. Lo cerca il motore: qui stanno ciò che si scrive e quanti sono i risultati.

use nova_engine_client::MAX_FOUND;
use nova_ui::core::{
    Align, Layer, Length, Modality, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::base;

const PANEL: WidgetId = WidgetId::new("browser.ricerca");
pub const FIND: WidgetId = WidgetId::new("browser.cerca");
pub const FIND_NEXT: WidgetId = WidgetId::new("browser.cerca-dopo");
pub const FIND_PREVIOUS: WidgetId = WidgetId::new("browser.cerca-prima");
pub const FIND_CLOSE: WidgetId = WidgetId::new("browser.cerca-chiudi");

const WIDTH: f32 = 440.0;

/// Ricerca aperta in una scheda.
#[derive(Default)]
pub(crate) struct Find {
    pub(crate) text: TextEdit,
    /// Posizione di quello selezionato, da 1, e quanti sono. Assente finché non si è cercato in questa pagina.
    pub(crate) found: Option<(u32, u32)>,
}

impl Find {
    /// Il testo per il motore. Oltre un certo punto non conta.
    pub(crate) fn wanted(&self) -> String {
        let text = self.text.text();
        text[..text.floor_char_boundary(MAX_FOUND)].into()
    }

    fn state(&self) -> String {
        match self.found {
            _ if self.text.text().trim().is_empty() => String::new(),
            None => String::new(),
            Some((0, _)) => "Nessuno".into(),
            Some((place, count)) => format!("{place} di {count}"),
        }
    }
}

/// Riquadro in alto a destra, sopra alla pagina.
pub(crate) fn show(find: &Find, top: f32, width: f32, scale: f32) -> Layer {
    let own_width = (WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    let is_useless = find.text.text().trim().is_empty() || find.found == Some((0, 0));
    let root = Node::row([
        Node::field(FIND, "Cerca nella pagina", "Cerca nella pagina", &find.text),
        Node::text(find.state(), TextRole::Caption),
        Node::icon_button(FIND_PREVIOUS, "arrow-left", "Risultato precedente").disabled(is_useless),
        Node::icon_button(FIND_NEXT, "arrow-right", "Risultato successivo").disabled(is_useless),
        Node::icon_button(FIND_CLOSE, "close", "Chiudi la ricerca"),
    ])
    .padding(base::SPACE_2)
    .gap(base::SPACE_2)
    .align(Align::Center)
    .width(Length::Fill)
    .surface(Surface::Panel);
    let area = Rect::new(
        width - own_width - base::SPACE_4,
        top + base::SPACE_2,
        own_width,
        base::SIZE_CONTROL * scale.max(1.0) + 2.0 * base::SPACE_2,
    );
    let mut layer = Layer::new(PANEL, "Ricerca nella pagina", area, root);
    layer.modality = Modality::None;
    layer
}
