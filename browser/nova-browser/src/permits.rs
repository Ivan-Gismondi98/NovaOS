//! Che cosa può fare un sito: suono, altre schede, file e accesso ricordato, oltre alle notifiche. Decide il browser, che non
//! deve fidarsi del motore. Vedere `docs/decisions/0372-permessi-per-sito.md`.

use std::collections::{BTreeMap, BTreeSet};

use nova_engine_client::{MAX_HOST, MAX_SITES};
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::address::site;
use crate::browser::{Browser, plain};
use crate::view::{CANCEL, dialog};

/// Che cosa può fare il sito che si vede.
pub const PERMITS: WidgetId = WidgetId::new("browser.permessi");
/// Uno dei [`KINDS`], per il sito che si vede.
pub const PERMIT: WidgetId = WidgetId::new("browser.permessi.scelta");
/// Le notifiche del sito che si vede.
pub const PERMIT_NOTIFICATIONS: WidgetId = WidgetId::new("browser.permessi.notifiche");
/// Torna a permettere tutto a un sito delle impostazioni.
pub const PERMIT_AGAIN: WidgetId = WidgetId::new("browser.permessi.di-nuovo");

/// Ciò che un sito può fare finché l'utente non glielo vieta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Permit {
    Sound,
    Tabs,
    Files,
    Memory,
}

const KIND_COUNT: usize = 4;
/// Nome nel file, domanda per l'utente e nome breve.
pub(crate) const KINDS: [(Permit, &str, &str, &str); KIND_COUNT] = [
    (Permit::Sound, "senza-suono", "Farsi sentire", "suono"),
    (
        Permit::Tabs,
        "senza-schede",
        "Aprire altre schede, anche dai collegamenti",
        "altre schede",
    ),
    (
        Permit::Files,
        "senza-file",
        "Darti file da scaricare",
        "file",
    ),
    (
        Permit::Memory,
        "senza-accesso",
        "Ricordare chi sei dopo la chiusura",
        "accesso ricordato",
    ),
];

impl Permit {
    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// I divieti dell'utente. Il sito è il nome registrato, che vale anche per i server che finiscono così.
#[derive(Default)]
pub(crate) struct Permits(BTreeMap<String, u8>);

impl Permits {
    /// Legge una riga delle scelte. Vero se è una di queste.
    pub(crate) fn read(&mut self, name: &str, value: &str) -> bool {
        let Some((permit, ..)) = KINDS.iter().find(|(_, key, ..)| *key == name) else {
            return false;
        };
        let is_name = !value.is_empty()
            && value.len() <= MAX_HOST
            && !value.contains(|letter: char| letter.is_control() || letter.is_whitespace());
        if is_name && (self.0.len() < MAX_SITES || self.0.contains_key(value)) {
            *self.0.entry(value.into()).or_default() |= permit.bit();
        }
        true
    }

    pub(crate) fn write(&self) -> String {
        let mut text = String::new();
        for (site, denied) in &self.0 {
            for (permit, key, ..) in KINDS {
                if denied & permit.bit() != 0 {
                    text.push_str(&format!("{key} = {site}\n"));
                }
            }
        }
        text
    }

    pub(crate) fn allows(&self, site: &str, permit: Permit) -> bool {
        self.0
            .get(site)
            .is_none_or(|denied| denied & permit.bit() == 0)
    }

    /// Falso se non c'è posto per un altro sito.
    pub(crate) fn switch(&mut self, site: &str, permit: Permit) -> bool {
        if self.0.len() >= MAX_SITES && !self.0.contains_key(site) {
            return false;
        }
        let denied = self.0.entry(site.into()).or_default();
        *denied ^= permit.bit();
        if *denied == 0 {
            self.0.remove(site);
        }
        true
    }

    /// Il sito a cui appartiene un pulsante delle impostazioni torna a poter fare tutto.
    pub(crate) fn forget(&mut self, id: WidgetId) -> bool {
        let mut sites = (0..).zip(self.0.keys());
        let site = sites.find(|(index, _)| id == PERMIT_AGAIN.item(*index));
        let site = site.map(|(_, site)| site.clone());
        site.is_some_and(|site| self.0.remove(&site).is_some())
    }

    /// I siti che non devono ricordare chi li visita.
    pub(crate) fn forgetful(&self) -> BTreeSet<String> {
        let sites = self.0.iter();
        sites
            .filter(|(_, denied)| *denied & Permit::Memory.bit() != 0)
            .map(|(site, _)| site.clone())
            .collect()
    }
}

/// Che cosa una pagina ha provato a fare senza poterlo.
#[derive(Clone, Copy, Default)]
pub(crate) struct Refused {
    pub(crate) tabs: u32,
    pub(crate) files: u32,
}

impl Refused {
    fn describe(self) -> Option<String> {
        let count = |count, one: &str, more: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{count} {more}")),
        };
        let parts = [
            count(self.tabs, "scheda", "schede"),
            count(self.files, "file", "file"),
        ];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" e "))
    }
}

/// Il pulsante della barra, se si vede la pagina di un sito.
pub(crate) fn show_button(browser: &Browser) -> Option<Node> {
    let host = browser.shown_host()?;
    let site = site(&browser.tab.page.address);
    let label = if let Some(refused) = browser.tab.refused.describe() {
        format!("Permessi del sito: non ammessi {refused}")
    } else if KINDS
        .iter()
        .all(|(permit, ..)| browser.choices.permits.allows(&site, *permit))
    {
        "Permessi del sito".into()
    } else {
        format!("Permessi del sito: limiti per {}", plain(&host))
    };
    Some(Node::icon_button(PERMITS, "sliders", label))
}

pub(crate) fn show_panel(browser: &Browser, width: f32) -> Option<Layer> {
    browser.shown_host()?;
    let site = site(&browser.tab.page.address);
    let mut nodes = vec![Node::paragraph(
        format!("Che cosa può fare {}:", plain(&site)),
        TextRole::Body,
    )];
    for (index, (permit, _, name, _)) in (0..).zip(KINDS) {
        let is_known = match permit {
            // Con un motore solo non si sa di quale pagina è un suono.
            Permit::Sound => browser.is_isolated(),
            Permit::Memory => browser.choices.keeps_cookies() && browser.cookies.can_last(),
            Permit::Tabs | Permit::Files => true,
        };
        let is_allowed = browser.choices.permits.allows(&site, permit);
        let is_on = is_allowed && (is_known || permit != Permit::Memory);
        nodes.push(Node::switch(PERMIT.item(index), name, is_on).disabled(!is_known));
    }
    let secure = browser.secure_site();
    let can_notify = secure
        .as_ref()
        .and_then(|host| browser.choices.can_notify(host));
    let notifications = Node::switch(
        PERMIT_NOTIFICATIONS,
        "Mostrare notifiche",
        can_notify == Some(true),
    );
    nodes.push(notifications.disabled(secure.is_none()));
    if let Some(refused) = browser.tab.refused.describe() {
        nodes.push(Node::paragraph(
            format!("In questa pagina non ammessi: {refused}."),
            TextRole::Caption,
        ));
    }
    nodes.push(Node::paragraph(
        "Fotocamera, microfono e posizione non li può usare nessun sito.",
        TextRole::Caption,
    ));
    let buttons = vec![Node::button(CANCEL, "Chiudi", ButtonStyle::Primary)];
    Some(dialog("Permessi del sito", nodes, buttons, width))
}

/// La sua parte delle impostazioni.
pub(crate) fn show_settings(browser: &Browser) -> Vec<Node> {
    let mut nodes = vec![
        Node::text("Permessi dei siti", TextRole::Heading),
        Node::paragraph(
            "Suono, altre schede, file e accesso ricordato si vietano a un sito dal pulsante accanto all'indirizzo. Qui trovi i siti con dei limiti.",
            TextRole::Caption,
        ),
    ];
    let sites = &browser.choices.permits.0;
    if sites.is_empty() {
        nodes.push(Node::text("Nessun sito ha limiti.", TextRole::Body));
    }
    for (index, (site, denied)) in (0..).zip(sites) {
        let name = plain(site);
        let names: Vec<_> = KINDS
            .iter()
            .filter(|(permit, ..)| denied & permit.bit() != 0)
            .map(|(.., name)| *name)
            .collect();
        nodes.push(
            Node::row([
                Node::text(name.clone(), TextRole::Body).width(Length::Fill),
                Node::text(format!("senza {}", names.join(", ")), TextRole::Caption),
                Node::icon_button(
                    PERMIT_AGAIN.item(index),
                    "trash",
                    format!("Togli i limiti di {name}"),
                ),
            ])
            .gap(base::SPACE_3)
            .align(Align::Center)
            .width(Length::Fill),
        );
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_return_after_closing_and_disappear_when_empty() {
        let mut permits = Permits::default();
        assert!(permits.switch("negozio.it", Permit::Sound));
        assert!(permits.switch("negozio.it", Permit::Memory));
        assert!(!permits.allows("negozio.it", Permit::Sound));
        assert!(
            permits.allows("negozio.it", Permit::Tabs) && permits.allows("a.it", Permit::Sound)
        );
        let text = permits.write();
        assert_eq!(
            text,
            "senza-suono = negozio.it\nsenza-accesso = negozio.it\n"
        );
        let mut read = Permits::default();
        for line in text.lines().chain(["senza-suono = ", "senza-file = a b"]) {
            let (name, value) = line.split_once(" = ").unwrap_or_default();
            assert!(read.read(name, value));
        }
        assert!(!read.read("cookie", "sì"));
        assert_eq!(read.0, permits.0);
        assert_eq!(read.forgetful().len(), 1);
        read.switch("negozio.it", Permit::Memory);
        assert!(read.forget(PERMIT_AGAIN.item(0)) && read.0.is_empty());
        for number in 0..2 * MAX_SITES {
            read.switch(&format!("{number}.it"), Permit::Files);
        }
        assert_eq!(read.0.len(), MAX_SITES);
    }
}
