//! Impostazioni del browser: motore di ricerca, dati dei siti, notifiche e Web Shield.

use nova_engine_client::Site;
use nova_ui::core::{Align, ButtonStyle, Length, Node, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::browser::{Browser, plain};
use crate::choices::{SEARCHES, next_zoom};
use crate::permits;
use crate::shield;

pub const SETTINGS_LIST: WidgetId = WidgetId::new("browser.impostazioni.elenco");
pub const SEARCH: WidgetId = WidgetId::new("browser.ricerca");
/// Grandezza di tutte le pagine.
pub const SMALLER: WidgetId = WidgetId::new("browser.piu-piccole");
pub const LARGER: WidgetId = WidgetId::new("browser.piu-grandi");
/// Un motore per ogni sito.
pub const ISOLATE: WidgetId = WidgetId::new("browser.motori-separati");
/// I cookie restano dopo la chiusura.
pub const KEEP_COOKIES: WidgetId = WidgetId::new("browser.conserva-cookie");
/// Che cosa eliminare: cookie, dati e copie.
pub const TRACE: WidgetId = WidgetId::new("browser.traccia");
pub const FORGET: WidgetId = WidgetId::new("browser.elimina");
pub const FORGET_SITE: WidgetId = WidgetId::new("browser.elimina-sito");
/// Permesso di un sito di mostrare notifiche, e pulsante che lo dimentica.
pub const NOTIFICATIONS: WidgetId = WidgetId::new("browser.notifiche");
pub const ASK_AGAIN: WidgetId = WidgetId::new("browser.chiedi-ancora");

/// Larghezza del contenuto, in punti.
const WIDTH: f32 = 640.0;

pub(crate) fn show(browser: &Browser, width: f32, scale: f32) -> Node {
    let nodes = [
        vec![Node::text("Impostazioni di NOVA Browser", TextRole::Title)],
        show_searches(browser),
        show_traces(browser),
        show_notifications(browser),
        show_zoom(browser),
        show_isolation(browser),
        shield::show_settings(browser),
        permits::show_settings(browser),
    ]
    .concat();
    let column = Node::column(nodes)
        .gap(base::SPACE_2)
        .padding(base::SPACE_4)
        .width(Length::Fixed((WIDTH * scale).min(width)));
    let column = Node::column([column])
        .align(Align::Center)
        .width(Length::Fill);
    Node::scroll(
        SETTINGS_LIST,
        "Impostazioni",
        browser.settings_scroll,
        column,
    )
}

fn show_searches(browser: &Browser) -> Vec<Node> {
    let mut nodes = vec![
        Node::text("Motore di ricerca", TextRole::Heading),
        Node::paragraph(
            "Riceve ciò che scrivi nella barra quando non è un indirizzo, e solo quando premi Invio.",
            TextRole::Caption,
        ),
    ];
    let chosen = browser.choices.search().name;
    for (index, search) in (0..).zip(&SEARCHES) {
        let label = format!("{}: {}", search.name, search.detail);
        nodes.push(Node::radio(
            SEARCH.item(index),
            label,
            search.name == chosen,
        ));
    }
    nodes
}

fn show_zoom(browser: &Browser) -> Vec<Node> {
    let zoom = browser.choices.zoom();
    let button = |id, text, is_larger| {
        Node::button(id, text, ButtonStyle::Secondary).disabled(next_zoom(zoom, is_larger) == zoom)
    };
    vec![
        Node::text("Grandezza delle pagine", TextRole::Heading),
        Node::paragraph(
            "Per una scheda sola: Ctrl e +, Ctrl e −. Con Ctrl e 0 torna questa.",
            TextRole::Caption,
        ),
        Node::row([
            button(SMALLER, "Più piccole", false),
            Node::text(format!("{zoom}%"), TextRole::Body),
            button(LARGER, "Più grandi", true),
        ])
        .gap(base::SPACE_3)
        .align(Align::Center),
    ]
}

fn show_isolation(browser: &Browser) -> Vec<Node> {
    let is_wanted = browser.choices.isolates();
    let detail = match (is_wanted, browser.is_isolated()) {
        (true, true) | (false, false) => {
            "Un sito che riuscisse a controllare il proprio motore non trova lì le pagine e i cookie degli altri. Usa più memoria, e un sito nuovo può impiegare un momento in più."
        }
        _ if browser.can_isolate() => "La scelta vale dalla prossima apertura di NOVA Browser.",
        _ => "Questo computer ha poca memoria libera: per ora i siti stanno insieme.",
    };
    vec![
        Node::text("Separazione dei siti", TextRole::Heading),
        Node::paragraph(detail, TextRole::Caption),
        Node::switch(ISOLATE, "Un motore per ogni sito", is_wanted),
    ]
}

fn show_traces(browser: &Browser) -> Vec<Node> {
    let traces = browser.traces;
    let mut nodes = vec![
        Node::text("Dati dei siti", TextRole::Heading),
        Node::paragraph(
            if browser.cookies.can_last() {
                "Sul disco vanno solo i cookie con una scadenza, cifrati. Il resto sparisce quando chiudi la finestra. Qui puoi eliminarli prima, senza chiudere le schede."
            } else {
                "Spariscono quando chiudi la finestra: per conservare i cookie servono i tuoi segreti, che ora non sono aperti. Qui puoi eliminarli prima, senza chiudere le schede."
            },
            TextRole::Caption,
        ),
        Node::switch(
            KEEP_COOKIES,
            "Resta nei siti in cui hai fatto l'accesso, anche dopo la chiusura",
            browser.choices.keeps_cookies() && browser.cookies.can_last(),
        )
        .disabled(!browser.cookies.can_last()),
        Node::text("Che cosa eliminare", TextRole::Label),
        Node::switch(
            TRACE.item(0),
            "Cookie: esci dai siti in cui hai fatto l'accesso",
            traces.cookies,
        ),
        Node::switch(TRACE.item(1), "Dati salvati dalle pagine", traces.data),
        Node::switch(
            TRACE.item(2),
            "Copie di pagine e immagini (cache), di tutti i siti",
            traces.copies,
        ),
    ];
    let is_empty = !(traces.cookies || traces.data || traces.copies);
    nodes.push(
        Node::row([
            Node::button(FORGET, "Elimina per tutti i siti", ButtonStyle::Primary)
                .disabled(is_empty || !browser.is_ready()),
            Node::text(browser.outcome, TextRole::Caption),
        ])
        .gap(base::SPACE_3)
        .align(Align::Center),
    );
    if browser.sites.is_empty() {
        nodes.push(Node::text(
            "Nessun sito ha salvato qualcosa.",
            TextRole::Body,
        ));
    }
    for (index, site) in (0..).zip(&browser.sites) {
        nodes.push(show_site(index, site));
    }
    nodes
}

fn show_site(index: u32, site: &Site) -> Node {
    let detail = match (site.has_cookies, site.has_data) {
        (true, true) => "Cookie e dati",
        (true, false) => "Cookie",
        _ => "Dati",
    };
    let name = plain(&site.name);
    Node::row([
        Node::text(name.clone(), TextRole::Body).width(Length::Fill),
        Node::text(detail, TextRole::Caption),
        Node::icon_button(
            FORGET_SITE.item(index),
            "trash",
            format!("Elimina cookie e dati di {name}"),
        ),
    ])
    .gap(base::SPACE_3)
    .align(Align::Center)
    .width(Length::Fill)
}

fn show_notifications(browser: &Browser) -> Vec<Node> {
    let mut nodes = vec![
        Node::text("Notifiche dei siti", TextRole::Heading),
        Node::paragraph(
            "Un sito le può mostrare solo se glielo hai permesso, e finché NOVA Browser è aperto.",
            TextRole::Caption,
        ),
    ];
    let sites = browser.choices.notifications();
    if sites.is_empty() {
        nodes.push(Node::text("Nessun sito lo ha chiesto.", TextRole::Body));
    }
    for (index, (site, can_notify)) in (0..).zip(sites) {
        let name = plain(site);
        nodes.push(
            Node::row([
                Node::switch(NOTIFICATIONS.item(index), name.clone(), *can_notify),
                Node::icon_button(
                    ASK_AGAIN.item(index),
                    "trash",
                    format!("Dimentica la scelta per {name}"),
                ),
            ])
            .gap(base::SPACE_3)
            .align(Align::Center)
            .width(Length::Fill),
        );
    }
    nodes
}
