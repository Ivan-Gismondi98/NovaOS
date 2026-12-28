//! Ciò che la finestra mostra. I testi della pagina portano sempre scritto da dove vengono.

use nova_engine_client::{Area, Question};
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::TITLE;
use crate::browser::{Asked, Browser, Notice, Shown, plain};
use crate::pages;

const WINDOW: WidgetId = WidgetId::new("browser");
pub const BACK: WidgetId = WidgetId::new("browser.indietro");
pub const FORWARD: WidgetId = WidgetId::new("browser.avanti");
pub const RELOAD: WidgetId = WidgetId::new("browser.ricarica");
pub const ADDRESS: WidgetId = WidgetId::new("browser.indirizzo");
pub const PAGE: WidgetId = WidgetId::new("browser.pagina");
/// Una pagina proposta all'inizio.
pub const LISTED: WidgetId = WidgetId::new("browser.proposta");
/// Lascia un avviso.
pub const RETURN: WidgetId = WidgetId::new("browser.torna");
pub const REOPEN: WidgetId = WidgetId::new("browser.riapri");
pub(crate) const DIALOG: WidgetId = WidgetId::new("browser.domanda");
pub const ANSWER: WidgetId = WidgetId::new("browser.risposta");
pub const CONFIRM: WidgetId = WidgetId::new("browser.conferma");
pub const CANCEL: WidgetId = WidgetId::new("browser.annulla");
/// Non riceve altre domande da questa pagina.
pub const MUTE: WidgetId = WidgetId::new("browser.basta");
pub(crate) const MENU: WidgetId = WidgetId::new("browser.menu");
/// Una voce del menu della pagina.
pub const CHOICE: WidgetId = WidgetId::new("browser.voce");
const STATUS: WidgetId = WidgetId::new("browser.stato");

const DIALOG_WIDTH: f32 = 420.0;
/// Colonna della pagina iniziale e degli avvisi, con il testo al 100%.
const TEXT_WIDTH: f32 = 560.0;
/// Larghezza minima di un menu.
const MENU_WIDTH: f32 = 180.0;
/// Lettere di un messaggio della pagina: di più coprirebbero i pulsanti.
const MAX_MESSAGE: usize = 400;

/// Una riga di comandi con il testo ingrandito di `scale`.
fn row_height(scale: f32) -> f32 {
    base::SIZE_CONTROL * scale.max(1.0)
}

pub(crate) fn layers(
    browser: &Browser,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
) -> Vec<Layer> {
    let scale = theme.text_scale.factor();
    let bar_height = row_height(scale) + 2.0 * base::SPACE_2;
    let content = match &browser.shown {
        Shown::Start => show_start(browser, width, scale),
        Shown::Page => Node::page(
            PAGE,
            match browser.page.title.as_str() {
                "" => "Pagina".into(),
                title => format!("Pagina «{title}»"),
            },
            browser.page.picture.clone(),
            f32::from(browser.space.1) / 100.0,
        ),
        Shown::Notice(notice) => show_notice(notice, width, scale),
    };
    let root = Node::column([show_bar(browser).height(Length::Fixed(bar_height)), content])
        .align(Align::Stretch);
    let area = Rect::new(0.0, 0.0, width, height);
    let mut layers = vec![Layer::new(WINDOW, TITLE, area, root)];
    if browser.shown == Shown::Page && browser.page.picture.is_none() {
        let text = if browser.is_ready {
            "Apro la pagina…"
        } else {
            "Preparo il motore delle pagine…"
        };
        let mut layer = Layer::dialog(
            STATUS,
            "Attesa",
            (DIALOG_WIDTH * scale).min(width - 2.0 * base::SPACE_4),
            Node::column([Node::text(text, TextRole::Body)])
                .align(Align::Center)
                .padding(base::SPACE_4)
                .surface(Surface::Panel),
        );
        layer.modality = Modality::None;
        layers.push(layer);
    }
    let dialog_width = (DIALOG_WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    if let Some(remark) = browser.remark {
        layers.push(dialog(
            TITLE,
            vec![Node::paragraph(remark, TextRole::Body)],
            vec![Node::button(CONFIRM, "Ho capito", ButtonStyle::Primary)],
            dialog_width,
        ));
    } else if let Some(asked) = browser.question() {
        layers.push(match &asked.question {
            Question::Choice { .. } => {
                let space = Rect::new(0.0, bar_height, width, height - bar_height);
                show_choices(browser, asked, space, scale)
            }
            _ => show_question(browser, asked, dialog_width),
        });
    }
    layers
}

fn show_bar(browser: &Browser) -> Node {
    let is_page = browser.shown == Shown::Page;
    let reload = if browser.is_loading && is_page {
        Node::icon_button(RELOAD, "close", "Interrompi")
    } else {
        Node::icon_button(RELOAD, "refresh", "Ricarica").disabled(!is_page)
    };
    Node::row([
        Node::icon_button(BACK, "arrow-left", "Indietro").disabled(!browser.can_go_back()),
        Node::icon_button(FORWARD, "arrow-right", "Avanti").disabled(!browser.can_go_forward()),
        reload,
        Node::field(
            ADDRESS,
            "Indirizzo",
            "Scrivi un indirizzo",
            &browser.address,
        ),
    ])
    .padding(base::SPACE_2)
    .gap(base::SPACE_1)
    .align(Align::Center)
    .width(Length::Fill)
}

/// Colonna al centro della finestra, dove non c'è una pagina.
fn centered(nodes: Vec<Node>, width: f32, scale: f32) -> Node {
    let text_width = (TEXT_WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    let column = Node::column(nodes)
        .gap(base::SPACE_3)
        .width(Length::Fixed(text_width));
    Node::column([Node::spacer(), column, Node::spacer(), Node::spacer()])
        .align(Align::Center)
        .width(Length::Fill)
        .height(Length::Fill)
}

fn show_start(browser: &Browser, width: f32, scale: f32) -> Node {
    let title = Node::row([
        Node::picture("browser", 48.0 * scale),
        Node::text(TITLE, TextRole::Title).width(Length::Fill),
    ])
    .gap(base::SPACE_3)
    .align(Align::Center)
    .width(Length::Fill);
    let pages = pages::LISTED.iter().enumerate();
    let pages = pages.map(|(index, (_, name, detail))| {
        Node::list_item(LISTED.item(index as u32), "document", *name, *detail).symbol()
    });
    let state = if browser.is_ready {
        "Pronto. Nulla di ciò che fai qui viene conservato o inviato."
    } else {
        "Il motore che disegna le pagine si sta preparando."
    };
    centered(
        vec![
            title,
            Node::paragraph(
                "Questa versione apre le pagine di prova che contiene. I siti arrivano con la prossima tappa.",
                TextRole::Body,
            ),
            Node::column(pages.collect::<Vec<_>>()).width(Length::Fill),
            Node::text(state, TextRole::Caption),
        ],
        width,
        scale,
    )
}

fn show_notice(notice: &Notice, width: f32, scale: f32) -> Node {
    let (title, text) = match notice {
        Notice::Site(address) => (
            "I siti arrivano con la prossima tappa",
            format!(
                "Questa versione di NOVA Browser non usa la rete: «{}» non è stato aperto e nessuna richiesta è partita.",
                cut(&plain(address))
            ),
        ),
        Notice::Words(text) => (
            "Non è un indirizzo",
            format!(
                "«{}» non sembra l'indirizzo di un sito, come esempio.it. NOVA Browser non cerca ciò che scrivi e non lo invia a nessuno.",
                cut(&plain(text))
            ),
        ),
        Notice::Missing(address) => (
            "Questa pagina non esiste",
            format!(
                "«{}» non è tra le pagine di NOVA Browser.",
                cut(&plain(&crate::address::shown(address)))
            ),
        ),
        Notice::Sending => (
            "La pagina voleva inviare dati",
            "Questa versione di NOVA Browser non invia nulla: i dati sono rimasti sul computer."
                .into(),
        ),
        Notice::Broken(reason) => (
            "La pagina si è chiusa",
            format!("{reason} Le altre applicazioni non ne risentono."),
        ),
        Notice::Crashed => (
            "La pagina si è interrotta",
            "Ciò che avevi scritto nella pagina è andato perso.".into(),
        ),
    };
    let mut buttons = Vec::new();
    if matches!(notice, Notice::Broken(_) | Notice::Crashed) {
        buttons.push(Node::button(REOPEN, "Riapri", ButtonStyle::Primary));
    }
    buttons.push(Node::button(
        RETURN,
        "Torna indietro",
        ButtonStyle::Secondary,
    ));
    centered(
        vec![
            Node::paragraph(title, TextRole::Title),
            Node::paragraph(text, TextRole::Body),
            Node::row(buttons).gap(base::SPACE_2),
        ],
        width,
        scale,
    )
}

/// Le prime lettere, se sono troppe.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_MESSAGE) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

fn dialog(title: &str, mut nodes: Vec<Node>, buttons: Vec<Node>, width: f32) -> Layer {
    nodes.insert(0, Node::paragraph(title, TextRole::Heading));
    let mut row = vec![Node::spacer().height(Length::Content)];
    row.extend(buttons);
    nodes.push(Node::row(row).gap(base::SPACE_2).width(Length::Fill));
    let root = Node::column(nodes)
        .padding(base::SPACE_4)
        .gap(base::SPACE_3)
        .surface(Surface::Panel);
    Layer::dialog(DIALOG, title, width, root)
}

fn show_question(browser: &Browser, asked: &Asked, width: f32) -> Layer {
    let (message, is_alert) = match &asked.question {
        Question::Alert(message) => (message, true),
        Question::Confirm(message) | Question::Text { message, .. } => (message, false),
        Question::Choice { .. } => unreachable!("i menu si mostrano altrove"),
    };
    let mut nodes = vec![Node::paragraph(
        format!("«{}»", cut(&plain(message))),
        TextRole::Body,
    )];
    if matches!(asked.question, Question::Text { .. }) {
        nodes.push(Node::field(ANSWER, "Risposta", "Risposta", &asked.value));
    }
    if browser.can_mute() {
        nodes.push(Node::button(
            MUTE,
            "Non mostrare altre domande di questa pagina",
            ButtonStyle::Plain,
        ));
    }
    let mut buttons = vec![Node::button(CONFIRM, "OK", ButtonStyle::Primary)];
    if !is_alert {
        buttons.push(Node::button(CANCEL, "Annulla", ButtonStyle::Secondary));
    }
    dialog("La pagina dice:", nodes, buttons, width)
}

/// Menu di una pagina, accanto al suo campo e dentro lo spazio della pagina: non copre mai la barra.
fn show_choices(browser: &Browser, asked: &Asked, space: Rect, scale: f32) -> Layer {
    let Question::Choice {
        area,
        is_multiple,
        choices,
    } = &asked.question
    else {
        unreachable!("le altre domande si mostrano altrove");
    };
    let mut rows = Vec::new();
    for (index, choice) in choices.iter().enumerate() {
        let id = CHOICE.item(index as u32);
        let label = match plain(&choice.label) {
            label if label.is_empty() => "(senza nome)".into(),
            label => label,
        };
        let node = if choice.is_title {
            Node::row([Node::text(label, TextRole::Caption)])
                .padding(base::SPACE_2)
                .align(Align::Center)
        } else if *is_multiple {
            Node::switch(id, label, choice.is_selected).disabled(choice.is_disabled)
        } else {
            Node::radio(id, label, choice.is_selected).disabled(choice.is_disabled)
        };
        rows.push(
            node.width(Length::Fill)
                .height(Length::Fixed(row_height(scale))),
        );
    }
    let mut wanted = rows.len() as f32 * row_height(scale) + 2.0 * base::SPACE_2;
    let list = Node::column(rows).width(Length::Fill);
    let mut nodes = vec![Node::scroll(MENU, "Voci", asked.scroll, list).height(Length::Fill)];
    if *is_multiple {
        nodes.push(
            Node::button(CONFIRM, "Fatto", ButtonStyle::Primary)
                .width(Length::Fill)
                .height(Length::Fixed(row_height(scale))),
        );
        wanted += row_height(scale) + base::SPACE_2;
    }
    let root = Node::column(nodes)
        .padding(base::SPACE_2)
        .gap(base::SPACE_2)
        .surface(Surface::Panel);
    let rect = beside(
        *area,
        f32::from(browser.space.1) / 100.0,
        wanted,
        space,
        scale,
    );
    Layer::new(MENU, "Scelte della pagina", rect, root).modality(Modality::Popup)
}

/// Sotto a un campo della pagina, o sopra se lì c'è più spazio.
fn beside(area: Area, pixels: f32, height: f32, space: Rect, scale: f32) -> Rect {
    let bottom = space.y + space.height;
    let start = |at: i16| f32::from(at) / pixels;
    // Il campo può essere in parte fuori: conta quello che si vede.
    let top = (space.y + start(area.start.y)).clamp(space.y, bottom);
    let end = (top + f32::from(area.height) / pixels).min(bottom);
    let (above, below) = (top - space.y, bottom - end);
    let is_below = below >= height || below >= above;
    let height = height.min(if is_below { below } else { above });
    // Almeno due righe, anche sopra al campo.
    let height = height.max(row_height(scale) * 2.0).min(space.height);
    let width = (f32::from(area.width) / pixels)
        .max(MENU_WIDTH * scale)
        .min(space.width);
    let x = start(area.start.x).clamp(0.0, space.width - width);
    let y = if is_below { end } else { top - height };
    Rect::new(x, y.clamp(space.y, bottom - height), width, height)
}
