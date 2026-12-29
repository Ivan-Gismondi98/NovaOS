//! Cronologia degli appunti: i testi copiati dall'ingresso, da incollare di nuovo.
//!
//! I testi interi restano nel servizio grafico. La scrivania ne riceve l'inizio quando l'utente li chiede, e il
//! pannello si apre quando ci sono tutti: il primo ha già la tastiera, e Invio lo incolla.

use nova_display_protocol::Copied;
use nova_ui::core::{Layer, Modality, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::launcher::LIST;
use crate::layers::{BORDER, MENU};
use crate::{Command, Menu, State};

const COPY: WidgetId = WidgetId::new("testo-copiato");

const WIDTH: f32 = 480.0;

impl State {
    pub(crate) fn toggle_copies(&mut self) {
        if self.menu == Some(Menu::Copies) {
            self.close_menu();
        } else {
            self.copies.clear();
            self.commands.push(Command::ListCopies);
        }
    }

    /// Un testo dell'elenco, o la sua fine.
    pub(crate) fn copied(&mut self, copied: Option<Copied>) {
        match copied {
            // Chi preme due volte la scorciatoia riceve l'elenco da capo.
            Some(copied) if self.copies.iter().any(|old| old.number == copied.number) => {}
            Some(copied) => self.copies.push(copied),
            None => self.call_menu(Menu::Copies),
        }
    }

    pub(crate) fn paste_copy(&mut self, id: WidgetId) -> bool {
        let mut copies = (0..).zip(&self.copies);
        let copied = copies.find(|(index, _)| id == COPY.item(*index));
        let Some((_, copied)) = copied.filter(|_| self.menu == Some(Menu::Copies)) else {
            return false;
        };
        // Il servizio restituisce anche la tastiera.
        self.commands.push(Command::PasteCopy(copied.number));
        self.menu = None;
        true
    }
}

/// `height` è quella della superficie. Senza, il pannello è alto quanto il suo contenuto.
pub(crate) fn layer(state: &State, theme: &ResolvedTheme, height: Option<f32>) -> Layer {
    let rows = (0..).zip(&state.copies).map(|(index, copied)| {
        let detail = match copied.lines {
            0 | 1 => String::new(),
            lines => format!("{lines} righe"),
        };
        Node::list_item(
            COPY.item(index),
            "document",
            copied.preview.as_str(),
            detail,
        )
        .symbol()
    });
    let rows: Vec<Node> = rows.collect();
    let note = |text| Node::paragraph(text, TextRole::Caption).secondary();
    let mut content = vec![Node::text("Cronologia degli appunti", TextRole::Heading)];
    if rows.is_empty() {
        let text = "Qui trovi i testi che copi o tagli, da incollare di nuovo.";
        content.push(Node::paragraph(text, TextRole::Body));
    } else {
        let list = Node::column(rows).gap(base::SPACE_1);
        content.push(match height {
            Some(_) => Node::scroll(LIST, "Testi copiati", state.scroll, list),
            None => list,
        });
    }
    content.push(note(
        "Le password non compaiono. L'elenco si svuota quando esci o spegni.",
    ));
    let root = Node::column(content)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Panel);
    let free = (state.width - 2.0 * base::SPACE_4).max(1.0);
    let width = (WIDTH * theme.text_scale.factor()).min(free);
    let height = height.map_or(0.0, |height| (height - 2.0 * BORDER).max(0.0));
    let area = Rect::new(BORDER, BORDER, width, height);
    Layer::new(MENU, "Cronologia degli appunti", area, root).modality(Modality::Popup)
}
