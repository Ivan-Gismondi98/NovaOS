//! Elenco di tutte le applicazioni, che si apre dal dock.

use nova_ui::core::{Layer, Length, Modality, Node, Rect, Surface, TextRole, icon_factor};
use nova_ui::theme::{ResolvedTheme, base};

use crate::launcher::{FOUND, LIST, SEARCH};
use crate::layers::{BORDER, MENU, with_icon};
use crate::{State, search};

const COLUMNS: usize = 5;
const WIDTH: f32 = 560.0;
const ICON: f32 = 56.0;
/// Altezza dell'elenco, al massimo: su uno schermo basso il pannello non deve uscire, e l'elenco scorre.
const MAX_HEIGHT: f32 = 340.0;

/// Applicazioni da mostrare, dalla prima: tutte in ordine alfabetico, o quelle trovate dalla più pertinente.
pub(crate) fn listed(state: &State) -> Vec<usize> {
    let text = state.search.text();
    if text.trim().is_empty() {
        (0..state.installed.len()).collect()
    } else {
        search(&state.installed, text)
    }
}

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Layer {
    let field =
        Node::field(SEARCH, "Cerca", "Cerca un'applicazione", &state.search).leading_icon("search");
    let listed = listed(state);
    let content = if listed.is_empty() {
        let text = match state.search.text().trim() {
            "" => "Non ci sono ancora applicazioni installate.".into(),
            text => format!("Nessun risultato per «{text}»."),
        };
        Node::paragraph(text, TextRole::Body)
    } else {
        grid(state, &listed)
    };
    // Due righe di nome per ogni icona. L'altezza non cambia mentre si cerca.
    let caption = theme.text(base::TYPE_CAPTION).line_height;
    let row = ICON * icon_factor(theme) + 2.0 * caption + 2.0 * base::SPACE_2;
    let rows = state.installed.len().div_ceil(COLUMNS).max(1) as f32;
    let height = (rows * (row + base::SPACE_2) - base::SPACE_2).min(MAX_HEIGHT);
    let root = Node::column([
        Node::text("Applicazioni", TextRole::Heading),
        field,
        Node::scroll(LIST, "Applicazioni", state.scroll, content).height(Length::Fixed(height)),
    ])
    .gap(base::SPACE_3)
    .padding(base::SPACE_4)
    .surface(Surface::Panel);
    let free = (state.width - 2.0 * base::SPACE_4).max(1.0);
    let width = (WIDTH * theme.text_scale.factor()).min(free);
    let area = Rect::new(BORDER, BORDER, width, 0.0);
    Layer::new(MENU, "Applicazioni", area, root).modality(Modality::Popup)
}

fn grid(state: &State, listed: &[usize]) -> Node {
    let rows = listed.chunks(COLUMNS).map(|row| {
        let items = row.iter().map(|index| {
            let installed = &state.installed[*index];
            let id = FOUND.item(*index as u32);
            with_icon(installed, |icon| {
                Node::grid_item(id, icon, ICON, installed.title.as_str(), false)
            })
        });
        // Una riga incompleta ha le stesse colonne delle altre.
        let empty = (row.len()..COLUMNS).map(|_| Node::row([]).width(Length::Fill));
        Node::row(items.chain(empty).collect::<Vec<_>>())
    });
    Node::column(rows.collect::<Vec<_>>()).gap(base::SPACE_2)
}
