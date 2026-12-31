//! Ciò che la finestra mostra. I testi della pagina portano sempre scritto da dove vengono.

use nova_browser_network::{Reason, Refusal};
use nova_engine_client::{Area, Question};
use nova_ui::core::{
    Align, ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::TITLE;
use crate::address::shown;
use crate::browser::{Asked, Browser, Cause, Notice, Panel, Safety, Shown, plain};
use crate::downloads;
use crate::find;
use crate::history;
use crate::pages;
use crate::passwords::{self, ASK_PASSWORD};
use crate::permits;
use crate::settings;
use crate::shield::{self, OPEN_ANYWAY};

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
/// Chiede di nuovo la pagina di un sito.
pub const RETRY: WidgetId = WidgetId::new("browser.riprova");
/// Cancella i dati dei siti.
pub const CLEAR: WidgetId = WidgetId::new("browser.cancella");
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
/// Una scheda, con il suo numero, e il pulsante che la chiude.
pub const TAB: WidgetId = WidgetId::new("browser.scheda");
pub const CLOSE_TAB: WidgetId = WidgetId::new("browser.chiudi-scheda");
pub const SETTINGS: WidgetId = WidgetId::new("browser.impostazioni");
pub const HISTORY: WidgetId = WidgetId::new("browser.cronologia");
/// Nega le notifiche a un sito.
/// Aggiunge la pagina ai preferiti, o la toglie.
pub const STAR: WidgetId = WidgetId::new("browser.stella");
/// Un preferito nella pagina iniziale, e il pulsante che lo toglie.
pub const FAVORITE: WidgetId = WidgetId::new("browser.preferito");
pub const UNFAVORITE: WidgetId = WidgetId::new("browser.togli-preferito");
/// Pagina iniziale, quando contiene anche i preferiti.
pub const START_LIST: WidgetId = WidgetId::new("browser.inizio");
/// Toglie l'ingrandimento della scheda.
pub const ZOOM: WidgetId = WidgetId::new("browser.ingrandimento");
pub const REFUSE: WidgetId = WidgetId::new("browser.nega");
pub const NEW_TAB: WidgetId = WidgetId::new("browser.nuova-scheda");
const STATUS: WidgetId = WidgetId::new("browser.stato");

const DIALOG_WIDTH: f32 = 420.0;
/// Colonna della pagina iniziale e degli avvisi, con il testo al 100%.
const TEXT_WIDTH: f32 = 560.0;
/// Larghezza minima di un menu.
const MENU_WIDTH: f32 = 180.0;
/// Larghezza di una scheda, se c'è posto, e quella sotto alla quale si chiude solo quella aperta.
const TAB_WIDTH: f32 = 220.0;
const NARROW_TAB: f32 = 120.0;
const MIN_TAB_WIDTH: f32 = 72.0;
const NEW_TAB_WIDTH: f32 = 130.0;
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
    let tabs_height = row_height(scale) + base::SPACE_1;
    let content = match &browser.tab.shown {
        Shown::Start => show_start(browser, width, scale),
        Shown::Settings => settings::show(browser, width, scale),
        Shown::History => history::show(browser, width, scale),
        Shown::Page => Node::page(
            PAGE,
            match browser.tab.page.title.as_str() {
                "" => "Pagina".into(),
                title => format!("Pagina «{title}»"),
            },
            browser.tab.page.picture.clone(),
            f32::from(browser.space.1) / 100.0,
        ),
        Shown::Notice(notice) => show_notice(notice, width, scale),
    };
    let root = Node::column([
        show_tabs(browser, width, scale).height(Length::Fixed(tabs_height)),
        show_bar(browser).height(Length::Fixed(bar_height)),
        content,
    ])
    .align(Align::Stretch);
    let area = Rect::new(0.0, 0.0, width, height);
    let mut layers = vec![Layer::new(WINDOW, TITLE, area, root)];
    if browser.tab.shown == Shown::Page && browser.tab.is_coming() {
        let text = if browser.is_ready() {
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
    if let Some(found) = browser.find() {
        layers.push(find::show(found, tabs_height + bar_height, width, scale));
    }
    if let Some(offer) = browser.offer() {
        // Sotto alla ricerca, se è aperta.
        let below = match browser.find() {
            Some(_) => bar_height + base::SPACE_1,
            None => 0.0,
        };
        let top = tabs_height + bar_height + below;
        layers.push(passwords::show(offer, top, width, scale));
    }
    let state = browser.downloads.current.as_ref();
    layers.extend(state.and_then(|download| downloads::show_state(download, width, height, scale)));
    let dialog_width = (DIALOG_WIDTH * scale).min(width - 2.0 * base::SPACE_4);
    if let Some(remark) = browser.remark {
        layers.push(dialog(
            TITLE,
            vec![Node::paragraph(remark, TextRole::Body)],
            vec![Node::button(CONFIRM, "Ho capito", ButtonStyle::Primary)],
            dialog_width,
        ));
    } else if let Some(download) = browser.downloads.asked() {
        layers.push(downloads::show_question(download, dialog_width));
    } else if let Some(asked) = browser.question() {
        layers.push(match &asked.question {
            Question::Choice { .. } => {
                let top = tabs_height + bar_height;
                let space = Rect::new(0.0, top, width, height - top);
                show_choices(browser, asked, space, scale)
            }
            _ => show_question(browser, asked, dialog_width),
        });
    } else if let Some(panel) = browser.panel {
        layers.extend(match panel {
            Panel::Shield => shield::show_panel(browser, dialog_width),
            Panel::Permits => permits::show_panel(browser, dialog_width),
        });
    }
    layers
}

/// Le schede. Con molte aperte si restringono, poi si vedono quelle attorno alla scelta.
fn show_tabs(browser: &Browser, width: f32, scale: f32) -> Node {
    let new_width = NEW_TAB_WIDTH * scale;
    let room = width - 2.0 * base::SPACE_1 - new_width;
    let fitting = (room / (MIN_TAB_WIDTH * scale + base::SPACE_1)).max(1.0) as usize;
    let count = browser.tabs().count();
    let shown = count.min(fitting);
    let place = browser.tabs().position(|tab| tab.number == browser.visible);
    let first = place
        .unwrap_or(0)
        .saturating_sub(shown / 2)
        .min(count - shown);
    let tab_width = (TAB_WIDTH * scale).min(room / shown as f32 - base::SPACE_1);
    let mut nodes: Vec<Node> = browser
        .tabs()
        .skip(first)
        .take(shown)
        .map(|tab| {
            let is_open = tab.number == browser.visible;
            let name = cut(&plain(&tab.name()));
            let mut nodes = vec![Node::nav_item(
                TAB.item(tab.number),
                "document",
                name.clone(),
                is_open,
            )];
            if is_open || tab_width >= NARROW_TAB * scale {
                let id = CLOSE_TAB.item(tab.number);
                nodes.push(Node::icon_button(id, "close", format!("Chiudi «{name}»")));
            }
            Node::row(nodes)
                .align(Align::Center)
                .width(Length::Fixed(tab_width))
        })
        .collect();
    nodes.push(
        Node::button(NEW_TAB, "Nuova scheda", ButtonStyle::Secondary)
            .width(Length::Fixed(new_width)),
    );
    Node::row(nodes)
        .padding(base::SPACE_1)
        .gap(base::SPACE_1)
        .align(Align::Center)
        .width(Length::Fill)
}

fn show_bar(browser: &Browser) -> Node {
    let is_page = browser.tab.shown == Shown::Page;
    let reload = if browser.tab.is_loading && is_page {
        Node::icon_button(RELOAD, "close", "Interrompi")
    } else {
        Node::icon_button(RELOAD, "refresh", "Ricarica").disabled(!is_page)
    };
    let mut nodes = vec![
        Node::icon_button(BACK, "arrow-left", "Indietro").disabled(!browser.can_go_back()),
        Node::icon_button(FORWARD, "arrow-right", "Avanti").disabled(!browser.can_go_forward()),
        reload,
    ];
    // Lo dice il browser, accanto all'indirizzo: la pagina non può scrivere qui.
    match browser.safety() {
        Safety::Unknown => {}
        Safety::Encrypted => {
            nodes.push(Node::icon("lock", 16.0));
            nodes.push(Node::text("Cifrata", TextRole::Label));
        }
        Safety::Plain => nodes.push(Node::text("Non sicura", TextRole::Label)),
    }
    nodes.push(Node::field(
        ADDRESS,
        "Indirizzo",
        "Scrivi un indirizzo o che cosa cercare",
        &browser.tab.address,
    ));
    nodes.extend(shield::show_button(browser));
    nodes.extend(permits::show_button(browser));
    if is_page && browser.zoom() != browser.choices.zoom() {
        let label = format!("{}%", browser.zoom());
        nodes.push(Node::button(ZOOM, label, ButtonStyle::Secondary));
    }
    if browser.passwords.vault.is_some() {
        let name = "Usa una password di RustyVault";
        nodes.push(
            Node::icon_button(ASK_PASSWORD, "key", name).disabled(!browser.can_ask_password()),
        );
    }
    let star = if browser.is_favorite() {
        Node::icon_button(STAR, "star", "Togli dai preferiti").style(ButtonStyle::Primary)
    } else {
        Node::icon_button(STAR, "star", "Aggiungi ai preferiti")
            .disabled(!browser.can_be_favorite())
    };
    nodes.push(star);
    nodes.push(Node::icon_button(
        SETTINGS,
        "settings",
        "Impostazioni del browser",
    ));
    Node::row(nodes)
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
    let keeps_cookies = browser.choices.keeps_cookies() && browser.cookies.can_last();
    let state = match (browser.is_ready(), keeps_cookies) {
        (false, _) => "Il motore che disegna le pagine si sta preparando.",
        (true, true) => "Pronto. Resti nei siti in cui hai fatto l'accesso, se lo prevedono.",
        (true, false) => "Pronto. Cookie e dati dei siti spariscono quando chiudi la finestra.",
    };
    let favorites = show_favorites(browser);
    let has_favorites = !favorites.is_empty();
    let nodes = [
        vec![
            title,
            Node::paragraph(
                format!(
                    "Scrivi in alto l'indirizzo di un sito, oppure che cosa cercare con {}: parte solo quando premi Invio.",
                    browser.choices.search().name
                ),
                TextRole::Body,
            ),
        ],
        favorites,
        vec![
            Node::text("Pagine di prova, senza rete", TextRole::Caption),
            Node::column(pages.collect::<Vec<_>>()).width(Length::Fill),
            Node::row([
                Node::button(HISTORY, "Cronologia", ButtonStyle::Secondary),
                Node::button(CLEAR, "Cancella i dati dei siti", ButtonStyle::Secondary),
            ])
            .gap(base::SPACE_2),
            Node::text(state, TextRole::Caption),
        ],
    ]
    .concat();
    if !has_favorites {
        return centered(nodes, width, scale);
    }
    // I preferiti possono non stare nella finestra.
    let column = Node::column(nodes)
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .width(Length::Fixed(
            (TEXT_WIDTH * scale + 2.0 * base::SPACE_4).min(width),
        ));
    let column = Node::column([column])
        .align(Align::Center)
        .width(Length::Fill);
    Node::scroll(START_LIST, "Pagina iniziale", browser.start_scroll, column)
}

fn show_favorites(browser: &Browser) -> Vec<Node> {
    let favorites = browser.choices.favorites();
    if favorites.is_empty() {
        return Vec::new();
    }
    let rows = (0..).zip(favorites).map(|(index, favorite)| {
        let address = cut(&plain(&shown(&favorite.address)));
        let name = if favorite.title.is_empty() {
            address.clone()
        } else {
            favorite.title.clone()
        };
        let remove = format!("Togli «{name}» dai preferiti");
        Node::row([
            Node::list_item(FAVORITE.item(index), "star", name, address).symbol(),
            Node::icon_button(UNFAVORITE.item(index), "trash", remove),
        ])
        .gap(base::SPACE_1)
        .align(Align::Center)
        .width(Length::Fill)
    });
    vec![
        Node::text("Preferiti", TextRole::Caption),
        Node::column(rows.collect::<Vec<_>>()).width(Length::Fill),
    ]
}

fn show_notice(notice: &Notice, width: f32, scale: f32) -> Node {
    let (title, text) = match notice {
        Notice::Missing(address) => (
            "Questa pagina non esiste",
            format!(
                "«{}» non è tra le pagine di NOVA Browser.",
                cut(&plain(&shown(address)))
            ),
        ),
        Notice::Lost(address, cause) => {
            let (title, text) = explain(*cause);
            (
                title,
                format!(
                    "«{}» non è stato aperto. {text}",
                    cut(&plain(&shown(address)))
                ),
            )
        }
        Notice::Suspect(address, suspicion) => shield::explain(address, suspicion),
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
    if let Notice::Lost(..) = notice {
        buttons.push(Node::button(RETRY, "Riprova", ButtonStyle::Primary));
    }
    let is_suspect = matches!(notice, Notice::Suspect(..));
    buttons.push(Node::button(
        RETURN,
        "Torna indietro",
        if is_suspect {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        },
    ));
    if is_suspect {
        buttons.push(Node::button(
            OPEN_ANYWAY,
            "Apri comunque",
            ButtonStyle::Secondary,
        ));
    }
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

/// Titolo e spiegazione. Nessuno dei due offre di continuare comunque.
fn explain(cause: Cause) -> (&'static str, &'static str) {
    let reason = match cause {
        Cause::Stopped => {
            return (
                "Hai interrotto la pagina",
                "Puoi chiederla di nuovo quando vuoi.",
            );
        }
        Cause::Broken => {
            return (
                "La risposta si è interrotta",
                "Il sito ha chiuso la connessione prima di finire, o ha mandato una risposta che non si può leggere.",
            );
        }
        Cause::Network(reason) => reason,
    };
    match reason {
        Reason::Forbidden => (
            "NOVA Browser non può usare Internet",
            "Non ha il permesso, e nulla è stato inviato. Puoi darglielo nelle Impostazioni, in «Permessi delle applicazioni», e poi riaprirlo.",
        ),
        Reason::Offline => (
            "Il computer non è collegato a Internet",
            "Controlla il cavo o la rete, poi riprova.",
        ),
        Reason::Stopped => (
            "La rete si è fermata",
            "Chiudi e riapri NOVA Browser per usarla di nuovo.",
        ),
        Reason::Unknown => (
            "Questo sito non esiste",
            "Nessuno conosce questo nome. Controlla di averlo scritto bene.",
        ),
        Reason::Silent => (
            "Il sito non risponde",
            "Può essere spento o troppo occupato. Riprova tra qualche minuto.",
        ),
        Reason::Closed => (
            "Il sito non accetta la connessione",
            "Il server c'è, ma ha rifiutato. Riprova tra qualche minuto.",
        ),
        Reason::Local => (
            "Questo indirizzo è nella tua rete",
            "NOVA Browser non apre il router e gli altri dispositivi di casa, così nessuna pagina può raggiungerli.",
        ),
        Reason::Unsafe(refusal) => (
            "La connessione non è sicura",
            match refusal {
                Refusal::Expired => {
                    "Il certificato che dimostra chi è il sito è scaduto. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::NotYetValid => {
                    "Il certificato che dimostra chi è il sito non vale ancora. Controlla la data e l'ora del computer. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::OtherName => {
                    "Il server ha presentato il certificato di un altro sito: qualcuno potrebbe volersi mettere al suo posto. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::UnknownAuthority => {
                    "Nessuno di cui ci si può fidare garantisce per questo sito: qualcuno potrebbe volersi mettere al suo posto. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::Forged => {
                    "Il certificato del sito non è autentico: qualcuno potrebbe volersi mettere al suo posto. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::Revoked => {
                    "Chi garantiva per questo sito ha revocato il suo certificato, per esempio perché qualcuno ne ha rubato la chiave. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::TooOld => {
                    "Il sito usa solo cifrature vecchie, che non proteggono più. Nulla di ciò che hai scritto è stato inviato."
                }
                Refusal::Protocol => {
                    "La cifratura non è riuscita, o qualcuno ha alterato i dati lungo la strada. Nulla di ciò che hai scritto è stato inviato."
                }
            },
        ),
    }
}

/// Le prime lettere, se sono troppe.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_MESSAGE) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

pub(crate) fn dialog(title: &str, mut nodes: Vec<Node>, buttons: Vec<Node>, width: f32) -> Layer {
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
    if asked.question == Question::Notifications {
        return ask_notifications(browser, width);
    }
    let (message, is_alert) = match &asked.question {
        Question::Alert(message) => (message, true),
        Question::Confirm(message) | Question::Text { message, .. } => (message, false),
        Question::Choice { .. } | Question::Notifications => {
            unreachable!("si mostrano altrove")
        }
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

/// La fa il browser: il testo non è della pagina.
fn ask_notifications(browser: &Browser, width: f32) -> Layer {
    let site = browser.secure_site().unwrap_or_default();
    let text = format!(
        "«{}» le mostrerà accanto a quelle delle applicazioni, finché NOVA Browser è aperto. Puoi cambiare idea nelle impostazioni del browser.",
        cut(&plain(&site))
    );
    let buttons = vec![
        Node::button(CONFIRM, "Consenti", ButtonStyle::Secondary),
        Node::button(REFUSE, "Non consentire", ButtonStyle::Primary),
    ];
    dialog(
        "Consentire le notifiche di questo sito?",
        vec![Node::paragraph(text, TextRole::Body)],
        buttons,
        width,
    )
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
