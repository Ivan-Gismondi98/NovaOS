//! Web Shield nella finestra: quanto protegge, su quali siti no, e i siti dal nome sospetto aperti lo stesso.

use std::collections::{BTreeMap, BTreeSet};

use nova_engine_client::{Command, MAX_HOST, MAX_SITES};
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, TextRole, WidgetId};
use nova_ui::theme::base;
use nova_web_shield::{ALL_KINDS, BALANCED, Kind, Suspicion, is_program, site, suspect};

use crate::address::server;
use crate::browser::{Browser, plain};
use crate::view::{CANCEL, dialog};

/// Che cosa ha fatto per la pagina che si vede.
pub const SHIELD: WidgetId = WidgetId::new("browser.scudo");
/// Lo spegne o lo riaccende per il sito che si vede.
pub const PROTECT: WidgetId = WidgetId::new("browser.scudo.sito");
/// Uno dei [`MODES`].
pub const MODE: WidgetId = WidgetId::new("browser.scudo.modo");
/// Uno dei generi della modalità personalizzata.
pub const KIND: WidgetId = WidgetId::new("browser.scudo.genere");
/// Toglie un sito da quelli senza protezione, o da quelli dal nome sospetto.
pub const PROTECT_AGAIN: WidgetId = WidgetId::new("browser.scudo.di-nuovo");
pub const DISTRUST: WidgetId = WidgetId::new("browser.scudo.dimentica");
/// Apre un sito dal nome sospetto.
pub const OPEN_ANYWAY: WidgetId = WidgetId::new("browser.apri-comunque");

pub(crate) const MODE_COUNT: usize = 3;
/// Nome nel file, nome per l'utente e che cosa fa.
const MODES: [(&str, &str, &str); MODE_COUNT] = [
    (
        "equilibrata",
        "Equilibrata",
        "ferma pubblicità e statistiche di altri siti",
    ),
    (
        "severa",
        "Severa",
        "ferma anche social network e programmi aggiunti; alcune pagine possono perdere qualche parte",
    ),
    (
        "personalizzata",
        "Personalizzata",
        "scegli che cosa fermare",
    ),
];
const CUSTOM: usize = 2;

pub(crate) const KIND_COUNT: usize = 4;
const KINDS: [(Kind, &str); KIND_COUNT] = [
    (Kind::Ads, "Pubblicità"),
    (Kind::Statistics, "Statistiche su chi visita i siti"),
    (Kind::Social, "Pulsanti e riquadri dei social network"),
    (Kind::Loaders, "Servizi che caricano i programmi di altri"),
];

pub(crate) const PLAIN_PASSWORD: &str = "Questa pagina non è cifrata: chi sta lungo la strada può leggere la password che scrivi. Non usarne una che vale anche altrove.";

/// Righe con i nomi di chi è stato fermato.
const MAX_ROWS: usize = 5;
/// Nomi diversi che si ricordano per una pagina.
const MAX_NAMES: usize = 64;

/// Ciò che l'utente ha scelto.
pub(crate) struct Shield {
    /// Posto in [`MODES`].
    mode: usize,
    /// Generi fermati dalla modalità personalizzata.
    kinds: u8,
    /// Siti senza protezione.
    open: BTreeSet<String>,
    /// Siti dal nome sospetto che l'utente ha voluto aprire.
    trusted: BTreeSet<String>,
}

impl Default for Shield {
    fn default() -> Self {
        Self {
            mode: 0,
            kinds: BALANCED,
            open: BTreeSet::new(),
            trusted: BTreeSet::new(),
        }
    }
}

fn insert(sites: &mut BTreeSet<String>, site: &str) {
    let is_name = !site.is_empty()
        && site.len() <= MAX_HOST
        && !site.contains(|letter: char| letter.is_control() || letter.is_whitespace());
    if is_name && sites.len() < MAX_SITES {
        sites.insert(site.into());
    }
}

impl Shield {
    /// Legge una riga delle scelte. Ciò che non si capisce si ignora.
    pub(crate) fn read(&mut self, name: &str, value: &str) {
        match name {
            "protezione" => {
                let place = MODES.iter().position(|(key, ..)| *key == value);
                self.mode = place.unwrap_or_default();
            }
            "ferma" => {
                let kinds = value.parse().ok().filter(|kinds| *kinds <= ALL_KINDS);
                self.kinds = kinds.unwrap_or(BALANCED);
            }
            "senza-protezione" => insert(&mut self.open, value),
            "nome-accettato" => insert(&mut self.trusted, value),
            _ => {}
        }
    }

    pub(crate) fn write(&self) -> String {
        let mut text = format!(
            "protezione = {}\nferma = {}\n",
            MODES[self.mode].0, self.kinds
        );
        for (name, sites) in [
            ("senza-protezione", &self.open),
            ("nome-accettato", &self.trusted),
        ] {
            for site in sites {
                text.push_str(&format!("{name} = {site}\n"));
            }
        }
        text
    }

    /// Ciò che il motore deve fermare.
    pub(crate) fn command(&self) -> Command {
        Command::Shield {
            kinds: match self.mode {
                0 => BALANCED,
                CUSTOM => self.kinds,
                _ => ALL_KINDS,
            },
            allowed: self.open.iter().cloned().collect(),
        }
    }

    pub(crate) fn protects(&self, host: &str) -> bool {
        !self.open.contains(site(host))
    }

    pub(crate) fn switch(&mut self, host: &str) {
        let site = site(host);
        if !self.open.remove(site) {
            insert(&mut self.open, site);
        }
    }

    pub(crate) fn set_mode(&mut self, mode: usize) {
        self.mode = mode.min(CUSTOM);
    }

    pub(crate) fn switch_kind(&mut self, place: usize) {
        self.kinds ^= KINDS[place].0.bit();
    }

    pub(crate) fn has_kinds(&self) -> bool {
        self.mode == CUSTOM
    }

    /// Toglie il sito a cui appartiene un pulsante delle impostazioni. Falso se non è uno di quelli.
    pub(crate) fn forget(&mut self, id: WidgetId) -> bool {
        for (list, sites) in [
            (PROTECT_AGAIN, &mut self.open),
            (DISTRUST, &mut self.trusted),
        ] {
            let mut found = (0..).zip(sites.iter());
            let site = found.find(|(index, _)| id == list.item(*index));
            if let Some(site) = site.map(|(_, site)| site.clone()) {
                return sites.remove(&site);
            }
        }
        false
    }

    pub(crate) fn trust(&mut self, host: &str) {
        insert(&mut self.trusted, host);
    }

    /// Che cosa c'è di strano nel nome di questo sito, sapendo quali l'utente conosce già.
    pub(crate) fn suspect(&self, host: &str, known: &BTreeSet<String>) -> Option<Suspicion> {
        if self.trusted.contains(host) {
            return None;
        }
        suspect(host, known.iter().map(String::as_str))
    }
}

/// Richieste di una pagina che non sono partite.
#[derive(Default)]
pub(crate) struct Blocked {
    hosts: BTreeMap<String, u32>,
    count: u32,
}

impl Blocked {
    pub(crate) fn add(&mut self, host: &str) {
        self.count = self.count.saturating_add(1);
        let host = plain(host);
        if self.hosts.len() < MAX_NAMES || self.hosts.contains_key(&host) {
            let count = self.hosts.entry(host).or_default();
            *count = count.saturating_add(1);
        }
    }

    fn describe(&self) -> String {
        match self.count {
            0 => "Nessuna richiesta fermata".into(),
            1 => "1 richiesta fermata".into(),
            count => format!("{count} richieste fermate"),
        }
    }
}

/// Il pulsante della barra, se si vede la pagina di un sito.
pub(crate) fn show_button(browser: &Browser) -> Option<Node> {
    let host = browser.shown_host()?;
    Some(if browser.shield().protects(&host) {
        let label = format!("Web Shield: {}", browser.tab.blocked.describe());
        Node::icon_button(SHIELD, "shield-check", label)
    } else {
        Node::icon_button(SHIELD, "shield", "Web Shield: spento su questo sito")
    })
}

/// Che cosa ha fatto per la pagina.
pub(crate) fn show_panel(browser: &Browser, width: f32) -> Option<Layer> {
    let host = browser.shown_host()?;
    let shield = browser.shield();
    let is_on = shield.protects(&host);
    let blocked = &browser.tab.blocked;
    let mut nodes = vec![Node::paragraph(
        if is_on {
            format!("{} in questa pagina.", blocked.describe())
        } else {
            "Su questo sito non ferma nulla.".into()
        },
        TextRole::Body,
    )];
    let mut hosts: Vec<_> = blocked.hosts.iter().collect();
    hosts.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
    let more = hosts.len().saturating_sub(MAX_ROWS);
    for (host, count) in hosts.into_iter().take(MAX_ROWS) {
        nodes.push(
            Node::row([
                Node::text(host.clone(), TextRole::Caption).width(Length::Fill),
                Node::text(count.to_string(), TextRole::Caption),
            ])
            .gap(base::SPACE_2)
            .width(Length::Fill),
        );
    }
    if more > 0 {
        nodes.push(Node::text(format!("e altri {more}"), TextRole::Caption));
    }
    let name = plain(site(&host));
    nodes.push(Node::switch(PROTECT, format!("Proteggi su {name}"), is_on));
    nodes.push(Node::paragraph(
        format!(
            "Se una parte della pagina manca, prova a spegnerlo: la pagina si ricarica. Modalità: {}, si cambia nelle impostazioni del browser.",
            MODES[shield.mode].1
        ),
        TextRole::Caption,
    ));
    let buttons = vec![Node::button(CANCEL, "Chiudi", ButtonStyle::Primary)];
    Some(dialog("Web Shield", nodes, buttons, width))
}

/// La sua parte delle impostazioni.
pub(crate) fn show_settings(browser: &Browser) -> Vec<Node> {
    let shield = browser.shield();
    let mut nodes = vec![
        Node::text("Web Shield", TextRole::Heading),
        Node::paragraph(
            "Ferma le richieste con cui altri ti seguono da un sito all'altro, e avvisa se il nome di un sito può ingannare. Decide tutto questo computer: nessun indirizzo viene inviato. Non riconosce ogni tracciatore né ogni truffa.",
            TextRole::Caption,
        ),
    ];
    for (index, (_, name, detail)) in (0..).zip(MODES) {
        let label = format!("{name}: {detail}");
        nodes.push(Node::radio(
            MODE.item(index),
            label,
            index as usize == shield.mode,
        ));
    }
    if shield.has_kinds() {
        for (index, (kind, name)) in (0..).zip(KINDS) {
            let is_on = shield.kinds & kind.bit() != 0;
            nodes.push(Node::switch(KIND.item(index), name, is_on));
        }
    }
    for (sites, title, list, action) in [
        (
            &shield.open,
            "Siti senza protezione",
            PROTECT_AGAIN,
            "Proteggi di nuovo su",
        ),
        (
            &shield.trusted,
            "Siti dal nome sospetto che hai aperto",
            DISTRUST,
            "Avvisa di nuovo per",
        ),
    ] {
        if !sites.is_empty() {
            nodes.push(Node::text(title, TextRole::Label));
        }
        for (index, site) in (0..).zip(sites) {
            let name = plain(site);
            nodes.push(
                Node::row([
                    Node::text(name.clone(), TextRole::Body).width(Length::Fill),
                    Node::icon_button(list.item(index), "trash", format!("{action} {name}")),
                ])
                .gap(base::SPACE_3)
                .align(Align::Center)
                .width(Length::Fill),
            );
        }
    }
    nodes
}

/// Titolo e spiegazione di un nome sospetto.
pub(crate) fn explain(address: &str, suspicion: &Suspicion) -> (&'static str, String) {
    let host = server(address).map_or_else(String::new, |(server, _)| plain(&server.host));
    let end = "La pagina non è stata mostrata. Se sai di chi è puoi aprirla.";
    match suspicion {
        Suspicion::Resembles(site) => (
            "Questo sito somiglia a un altro",
            format!(
                "Stai aprendo «{host}», che non è «{site}». Chi inganna usa nomi quasi uguali per farsi dare password e dati. {end}"
            ),
        ),
        Suspicion::Pretends(site) => (
            "Questo sito non è di chi sembra",
            format!("Il nome «{host}» contiene quello di «{site}», ma è di qualcun altro. {end}"),
        ),
        Suspicion::MixedLetters(read) => (
            "Il nome di questo sito può ingannare",
            format!(
                "«{}» mescola lettere di alfabeti diversi che sembrano uguali. Il suo vero nome è «{host}». {end}",
                plain(read)
            ),
        ),
        Suspicion::Number => (
            "Questo sito non ha un nome",
            format!("«{host}» è solo un numero: non si può sapere di chi sia. {end}"),
        ),
    }
}

/// Avviso per un file, se dal nome è un programma, e se finge di essere altro.
pub(crate) fn warn_file(name: &str) -> Option<(&'static str, bool)> {
    use nova_web_shield::Program;
    Some(match is_program(name)? {
        Program::Plain => (
            "È un programma: può fare danni. Aprilo solo se ti fidi di chi lo dà.",
            false,
        ),
        Program::Disguised => (
            "Attenzione: il nome finge che sia un documento, ma è un programma. I file fatti così servono quasi sempre a ingannare.",
            true,
        ),
    })
}
