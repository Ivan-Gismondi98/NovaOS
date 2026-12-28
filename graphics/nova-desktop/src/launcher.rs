//! Launcher: ricerca di applicazioni e impostazioni, applicazioni preferite, recenti e installate, uscita.

use nova_preferences::{Component, Group, Movable};
use nova_ui::core::{
    ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::layers::{BORDER, LOG_OUT, MENU, RESTART, SHUT_DOWN, with_icon};
use crate::{Installed, State, search};

pub(crate) const SEARCH: WidgetId = WidgetId::new("cerca");
pub(crate) const LIST: WidgetId = WidgetId::new("elenco");
/// Applicazione nell'elenco, tra le preferite e tra le recenti.
pub(crate) const FOUND: WidgetId = WidgetId::new("trovata");
pub(crate) const FAVORITE: WidgetId = WidgetId::new("preferita");
pub(crate) const RECENT: WidgetId = WidgetId::new("recente");
/// Impostazione trovata.
pub(crate) const SETTING: WidgetId = WidgetId::new("impostazione-trovata");
/// Aggiunge un'applicazione alle preferite, o la toglie.
pub(crate) const PIN: WidgetId = WidgetId::new("nel-dock");
/// Dimentica le applicazioni recenti.
pub(crate) const FORGET: WidgetId = WidgetId::new("dimentica");

const COLUMNS: usize = 5;

pub(crate) fn layer(state: &State, theme: &ResolvedTheme) -> Layer {
    let field = Node::field(
        SEARCH,
        "Cerca",
        "Cerca applicazioni e impostazioni",
        &state.search,
    )
    .leading_icon("search");
    let sections = if state.search.text().trim().is_empty() {
        all(state)
    } else {
        found(state)
    };
    let list = Node::column(sections).gap(base::SPACE_2);
    let button = |id, label, icon| {
        let button = Node::button(id, label, ButtonStyle::Plain);
        match icon {
            Some(icon) => button.leading_icon(icon),
            None => button,
        }
    };
    let leave = Node::row([
        button(LOG_OUT, "Esci", None),
        Node::spacer(),
        button(RESTART, "Riavvia", Some("refresh")),
        button(SHUT_DOWN, "Spegni", Some("power")),
    ]);
    let root = Node::column([
        field,
        Node::scroll(LIST, "Applicazioni", state.scroll, list),
        Node::separator(),
        leave,
    ])
    .gap(base::SPACE_3)
    .padding(base::SPACE_4)
    .surface(Surface::Panel);
    // L'altezza non segue il testo: su uno schermo basso il pannello uscirebbe, e l'elenco scorre.
    let free = (state.width - 2.0 * base::SPACE_4).max(1.0);
    let width = (base::SIZE_LAUNCHER_WIDTH * theme.text_scale.factor()).min(free);
    let area = Rect::new(BORDER, BORDER, width, base::SIZE_LAUNCHER_HEIGHT);
    Layer::new(MENU, "Applicazioni", area, root).modality(Modality::Popup)
}

fn all(state: &State) -> Vec<Node> {
    if state.installed.is_empty() {
        return vec![Node::paragraph(
            "Non ci sono ancora applicazioni installate.",
            TextRole::Body,
        )];
    }
    let mut sections = chosen(state);
    sections.push(Node::text("Tutte le applicazioni", TextRole::Label));
    sections.push(rows(state, 0..state.installed.len()));
    sections
}

/// Applicazioni preferite e recenti, se l'utente le vuole vedere e nel suo ordine.
pub(crate) fn chosen(state: &State) -> Vec<Node> {
    let mut sections = Vec::new();
    for movable in state.order().of(Group::Launcher) {
        if movable == Movable::Favorites
            && state.shows(Component::Favorites)
            && let Some(grid) = grid(state, FAVORITE, state.applications.favorites())
        {
            sections.push(Node::text("Preferite", TextRole::Label));
            sections.push(grid);
        }
        if movable == Movable::Recent
            && state.shows(Component::Recent)
            && let Some(grid) = grid(state, RECENT, state.applications.recent())
        {
            sections.push(Node::row([
                Node::text("Recenti", TextRole::Label),
                Node::spacer(),
                Node::button(FORGET, "Cancella recenti", ButtonStyle::Plain),
            ]));
            sections.push(grid);
        }
    }
    sections
}

fn found(state: &State) -> Vec<Node> {
    let found = search(&state.installed, state.search.text());
    let settings = state.found_settings();
    if found.is_empty() && settings.is_empty() {
        let text = format!("Nessun risultato per «{}».", state.search.text().trim());
        return vec![Node::paragraph(text, TextRole::Body)];
    }
    let mut sections = Vec::new();
    if !found.is_empty() {
        sections.push(rows(state, found));
    }
    if !settings.is_empty() {
        sections.push(Node::text("Impostazioni", TextRole::Label));
        let rows = (0..).zip(settings).map(|(index, (name, page))| {
            Node::list_item(SETTING.item(index), page.icon(), name, page.title()).symbol()
        });
        sections.push(Node::column(rows.collect::<Vec<_>>()));
    }
    sections
}

/// Icone con il nome sotto. `None` se nessuna di queste applicazioni è installata.
fn grid(state: &State, list: WidgetId, names: &[String]) -> Option<Node> {
    let mut items: Vec<Node> = names
        .iter()
        .filter_map(|name| {
            let index = state.find(name)?;
            let installed = &state.installed[index];
            let title = installed.title.as_str();
            let id = list.item(index as u32);
            let size = base::SIZE_DOCK_ICON;
            Some(with_icon(installed, |icon| {
                Node::grid_item(id, icon, size, title, false)
            }))
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    // Una riga incompleta ha le stesse colonne delle altre.
    let rest = items.len().next_multiple_of(COLUMNS) - items.len();
    items.extend((0..rest).map(|_| Node::row([]).width(Length::Fill)));
    let rows: Vec<Node> = items.chunks(COLUMNS).map(Node::row).collect();
    Some(Node::column(rows))
}

fn rows(state: &State, indices: impl IntoIterator<Item = usize>) -> Node {
    let row = |index: usize| {
        let installed = &state.installed[index];
        let Installed {
            name,
            title,
            description,
            ..
        } = installed;
        let is_favorite = state.applications.is_favorite(name);
        let (action, style) = if is_favorite {
            (format!("Togli {title} dal dock"), ButtonStyle::Primary)
        } else {
            (format!("Aggiungi {title} al dock"), ButtonStyle::Plain)
        };
        let id = index as u32;
        Node::row([
            with_icon(installed, |icon| {
                Node::list_item(FOUND.item(id), icon, title.as_str(), description.as_str())
            }),
            Node::icon_button(PIN.item(id), "pin", action).style(style),
        ])
        .gap(base::SPACE_1)
    };
    Node::column(indices.into_iter().map(row).collect::<Vec<_>>())
}
