//! Notifiche: avviso nell'angolo, elenco e scelte dell'utente.

use std::time::Duration;

use nova_display_protocol::Notification;
use nova_ui::core::{
    ButtonStyle, Layer, Length, Modality, Node, Rect, Surface, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use nova_settings_index::Page;

use crate::State;
use crate::layers::{BORDER, MENU, with_icon};

/// Avviso di una nuova notifica.
pub const BANNER: WidgetId = WidgetId::new("avviso");
/// Pulsante della barra che apre l'elenco.
pub(crate) const NOTIFICATIONS: WidgetId = WidgetId::new("notifiche");
pub(crate) const NOTIFICATION_LIST: WidgetId = WidgetId::new("elenco-notifiche");
pub(crate) const QUIET: WidgetId = WidgetId::new("non-disturbare");
pub(crate) const CLEAR: WidgetId = WidgetId::new("cancella-notifiche");
/// Con il numero della notifica: apre l'applicazione, la toglie dall'elenco, silenzia l'applicazione.
pub(crate) const OPEN: WidgetId = WidgetId::new("apri-notifica");
pub(crate) const DISMISS: WidgetId = WidgetId::new("togli-notifica");
pub(crate) const MUTE: WidgetId = WidgetId::new("silenzia");
/// Come i primi due, nell'avviso.
pub(crate) const BANNER_OPEN: WidgetId = WidgetId::new("avviso-apri");
pub(crate) const BANNER_CLOSE: WidgetId = WidgetId::new("avviso-chiudi");

/// Notifiche nell'elenco, al massimo, e quante di una sola applicazione. Le più vecchie cedono il posto.
const MAX_ALL: usize = 50;
const MAX_EACH: usize = 10;
/// Per quanto tempo resta un avviso.
pub(crate) const SHOWN: Duration = Duration::from_secs(8);
/// Un'applicazione ne può mostrare [`MAX_BANNERS`] in questo tempo. Le altre arrivano soltanto nell'elenco.
const PERIOD: Duration = Duration::from_secs(30);
const MAX_BANNERS: usize = 3;
const ICON: f32 = 20.0;
const WIDTH: f32 = 340.0;
const LIST_WIDTH: f32 = 380.0;

/// Chi ha qualcosa da dire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Il sistema stesso: un'applicazione non può indicarlo.
    System,
    /// Con il nome dato dal gestore delle applicazioni, non dall'applicazione.
    Application(String),
}

/// Notifica nell'elenco.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Non si ripete.
    pub number: u32,
    pub source: Source,
    pub title: String,
    pub text: String,
    /// Ora di arrivo.
    pub time: String,
    /// Identificativo dell'applicazione a cui si riferisce, se si conosce.
    pub application: Option<String>,
}

impl Entry {
    /// Vengono dalla stessa applicazione, anche avviata più volte, o entrambe dal sistema.
    fn has_same_sender(&self, other: &Self) -> bool {
        self.source == other.source
            && (self.source == Source::System || self.application == other.application)
    }
}

/// Notifiche ricevute durante la sessione. Non restano sul disco: possono contenere cose private.
#[derive(Debug, Default)]
pub(crate) struct Received {
    /// Dalla più recente.
    pub(crate) entries: Vec<Entry>,
    last_number: u32,
    /// Quante l'utente non ha ancora visto nell'elenco.
    unseen: usize,
    /// Notifica mostrata nell'angolo, e fino a quando.
    banner: Option<(Entry, Duration)>,
    /// Avvisi recenti: programma e istante.
    shown: Vec<(u32, Duration)>,
}

impl Received {
    fn add(&mut self, mut entry: Entry) -> Entry {
        self.last_number += 1;
        entry.number = self.last_number;
        let same = |other: &Entry| other.has_same_sender(&entry);
        if self.entries.iter().filter(|other| same(other)).count() == MAX_EACH
            && let Some(last) = self.entries.iter().rposition(same)
        {
            self.entries.remove(last);
        }
        self.entries.insert(0, entry.clone());
        self.entries.truncate(MAX_ALL);
        self.unseen = (self.unseen + 1).min(self.entries.len());
        entry
    }

    pub(crate) fn remove(&mut self, number: u32) {
        self.entries.retain(|entry| entry.number != number);
        self.unseen = self.unseen.min(self.entries.len());
        self.banner.take_if(|(shown, _)| shown.number == number);
    }

    fn find(&self, number: u32) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.number == number)
    }

    /// Falso se questo programma ne ha già mostrate troppe.
    fn may_show(&mut self, program: u32, now: Duration) -> bool {
        self.shown
            .retain(|(_, time)| now.saturating_sub(*time) < PERIOD);
        let count = self.shown.iter().filter(|(other, _)| *other == program);
        let is_allowed = count.count() < MAX_BANNERS;
        if is_allowed {
            self.shown.push((program, now));
        }
        is_allowed
    }
}

/// Un'applicazione può avere un nome che la fa sembrare parte del sistema: chi legge deve accorgersene.
fn is_misleading(title: &str) -> bool {
    let title: String = title
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    ["novaos", "sistema"]
        .iter()
        .any(|name| title.contains(name))
}

impl State {
    pub(crate) fn notified(&mut self, notification: &Notification) {
        let program = notification.application;
        let running = self.running.iter().find(|(id, _)| *id == program);
        let application = running.map(|(_, name)| name.clone());
        let is_muted = application
            .as_ref()
            .is_some_and(|name| self.notifications.is_muted(name));
        let entry = Entry {
            number: 0,
            source: Source::Application(notification.name.as_str().into()),
            title: notification.message.title.as_str().into(),
            text: notification.message.text.as_str().into(),
            time: self.time.clone(),
            application,
        };
        let entry = self.received.add(entry);
        if !is_muted && self.received.may_show(program, self.now) {
            self.show_banner(entry, "notifiche.ordinaria");
        }
    }

    /// Il sistema avvisa l'utente. `application` è quella di cui parla. Restituisce il numero della notifica.
    pub(crate) fn warn(&mut self, title: String, text: &str, application: Option<String>) -> u32 {
        self.warn_with(title, text, application, Some("notifiche.avviso"))
    }

    /// Come [`Self::warn`], con un altro suono. Senza un suono arriva solo nell'elenco.
    pub(crate) fn warn_with(
        &mut self,
        title: String,
        text: &str,
        application: Option<String>,
        sound: Option<&'static str>,
    ) -> u32 {
        let entry = self.received.add(Entry {
            number: 0,
            source: Source::System,
            title,
            text: text.into(),
            time: self.time.clone(),
            application,
        });
        let number = entry.number;
        if let Some(sound) = sound {
            self.show_banner(entry, sound);
        }
        number
    }

    fn show_banner(&mut self, entry: Entry, sound: &'static str) {
        // Con l'elenco aperto la si vede già.
        if !self.notifications.is_quiet && !self.is_list_open() {
            self.received.banner = Some((entry, self.now + SHOWN));
            self.play(sound);
        }
    }

    fn is_list_open(&self) -> bool {
        self.menu == Some(crate::Menu::Notifications)
    }

    /// Notifica mostrata nell'angolo.
    #[must_use]
    pub fn banner(&self) -> Option<&Entry> {
        self.received.banner.as_ref().map(|(entry, _)| entry)
    }

    /// Quando l'avviso attuale scompare, o vanno riletti i controlli rapidi.
    #[must_use]
    pub fn next_change(&self) -> Option<Duration> {
        self.banner_end()
            .into_iter()
            .chain(self.next_reading())
            .chain(self.hold_end())
            .chain(self.hold_frame())
            .chain(self.zoom_frame())
            .chain(self.peek_change())
            .min()
    }

    /// Quando l'avviso attuale scompare.
    #[must_use]
    pub fn banner_end(&self) -> Option<Duration> {
        self.received.banner.as_ref().map(|(_, end)| *end)
    }

    /// Dalla più recente.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.received.entries
    }

    /// Tempo trascorso dall'avvio della scrivania.
    pub fn set_now(&mut self, now: Duration) {
        self.now = now;
        self.received.banner.take_if(|(_, end)| *end <= now);
        self.read_controls();
        self.ask_about_search();
        self.update_peek();
    }

    /// L'elenco si è aperto.
    pub(crate) fn see_all(&mut self) {
        self.received.unseen = 0;
        self.received.banner = None;
    }

    /// L'avviso è stato letto, o l'utente non lo vuole vedere.
    pub(crate) fn hide_banner(&mut self) -> Option<Entry> {
        self.received.banner.take().map(|(entry, _)| entry)
    }

    /// Apre l'applicazione di cui parla una notifica dell'elenco.
    pub(crate) fn open_entry(&mut self, number: u32) {
        if let Some(entry) = self.received.find(number).cloned() {
            self.open_application(&entry);
        }
    }

    /// Apre l'applicazione di cui parla una notifica, che così è stata letta.
    pub(crate) fn open_application(&mut self, entry: &Entry) {
        self.received.remove(entry.number);
        if self.is_about_card(entry.number) && self.has_settings() {
            self.open_setting(Page::Cards);
            return;
        }
        if self.is_about_version(entry.number) && self.has_settings() {
            self.open_setting(Page::Updates);
            return;
        }
        if let Some(index) = entry.application.as_ref().and_then(|name| self.find(name)) {
            self.close_menu();
            self.use_application(index);
        }
    }

    pub(crate) fn mute_entry(&mut self, number: u32) {
        let entry = self.received.find(number);
        if let Some(name) = entry.and_then(|entry| entry.application.clone()) {
            self.notifications.toggle_muted(&name);
        }
    }

    /// Icona e nome di chi avvisa.
    fn header(&self, entry: &Entry) -> [Node; 2] {
        let icon = |index: Option<usize>| match index {
            Some(index) => with_icon(&self.installed[index], |icon| Node::picture(icon, ICON)),
            None => Node::picture("application", ICON),
        };
        let name = match &entry.source {
            Source::System => {
                let symbol = Node::picture("simbolo-semplificato", ICON);
                return [symbol, Node::text("NOVA OS", TextRole::Caption).secondary()];
            }
            Source::Application(title) if is_misleading(title) => {
                format!("Applicazione «{title}»")
            }
            Source::Application(title) => title.clone(),
        };
        let index = entry.application.as_ref().and_then(|name| self.find(name));
        [icon(index), Node::text(name, TextRole::Caption).secondary()]
    }

    fn can_open(&self, entry: &Entry) -> bool {
        let name = entry.application.as_ref();
        name.is_some_and(|name| self.find(name).is_some())
    }
}

fn texts(entry: &Entry) -> impl Iterator<Item = Node> {
    let title = Node::paragraph(entry.title.as_str(), TextRole::Label);
    let text =
        (!entry.text.is_empty()).then(|| Node::paragraph(entry.text.as_str(), TextRole::Body));
    [title].into_iter().chain(text)
}

/// Pulsante della barra. Il numero delle notifiche nuove si legge anche senza guardare l'icona.
pub(crate) fn button(state: &State) -> Node {
    let is_quiet = state.notifications.is_quiet;
    let icon = if is_quiet { "moon" } else { "bell" };
    match state.received.unseen {
        0 if is_quiet => Node::icon_button(NOTIFICATIONS, icon, "Notifiche, Non disturbare"),
        0 => Node::icon_button(NOTIFICATIONS, icon, "Notifiche"),
        1 => Node::button(NOTIFICATIONS, "1 nuova", ButtonStyle::Plain).leading_icon(icon),
        count => {
            let label = format!("{count} nuove");
            Node::button(NOTIFICATIONS, label, ButtonStyle::Plain).leading_icon(icon)
        }
    }
}

pub(crate) fn free_width(state: &State, theme: &ResolvedTheme, width: f32) -> f32 {
    let free = (state.width - 2.0 * base::SPACE_4).max(1.0);
    (width * theme.text_scale.factor()).min(free)
}

/// Avviso nell'angolo.
pub(crate) fn banner(state: &State, theme: &ResolvedTheme) -> Option<Layer> {
    let entry = state.banner()?;
    let [icon, name] = state.header(entry);
    let close = Node::icon_button(BANNER_CLOSE, "close", "Chiudi l'avviso");
    let mut rows = vec![Node::row([icon, name, Node::spacer(), close]).gap(base::SPACE_2)];
    rows.extend(texts(entry));
    if state.can_open(entry) {
        rows.push(Node::row([
            Node::spacer(),
            Node::button(BANNER_OPEN, "Apri", ButtonStyle::Secondary),
        ]));
    }
    let root = Node::column(rows)
        .gap(base::SPACE_2)
        .padding(base::SPACE_3)
        .surface(Surface::Panel);
    let area = Rect::new(BORDER, BORDER, free_width(state, theme, WIDTH), 0.0);
    Some(Layer::new(BANNER, "Nuova notifica", area, root))
}

/// Tutte le notifiche, un'applicazione dopo l'altra.
pub(crate) fn list(state: &State, theme: &ResolvedTheme) -> Layer {
    let entries = state.entries();
    let mut senders: Vec<Vec<&Entry>> = Vec::new();
    for entry in entries {
        let same = |sender: &&mut Vec<&Entry>| sender[0].has_same_sender(entry);
        match senders.iter_mut().find(same) {
            Some(sender) => sender.push(entry),
            None => senders.push(vec![entry]),
        }
    }
    let mut sections: Vec<Node> = senders
        .iter()
        .map(|entries| section(state, entries))
        .collect();
    if sections.is_empty() {
        let text = "Nessuna notifica.";
        sections.push(Node::paragraph(text, TextRole::Body).secondary());
    }
    let content = Node::column(sections).gap(base::SPACE_4);
    let clear = Node::button(CLEAR, "Cancella tutte", ButtonStyle::Plain);
    let root = Node::column([
        Node::row([
            Node::text("Notifiche", TextRole::Heading),
            Node::spacer(),
            clear.disabled(entries.is_empty()),
        ]),
        Node::switch(QUIET, "Non disturbare", state.notifications.is_quiet),
        Node::separator(),
        Node::scroll(NOTIFICATION_LIST, "Notifiche", state.scroll, content),
    ])
    .gap(base::SPACE_3)
    .padding(base::SPACE_4)
    .surface(Surface::Panel);
    let area = Rect::new(
        BORDER,
        BORDER,
        free_width(state, theme, LIST_WIDTH),
        base::SIZE_LAUNCHER_HEIGHT,
    );
    Layer::new(MENU, "Notifiche", area, root).modality(Modality::Popup)
}

/// Notifiche di un'applicazione, o del sistema.
fn section(state: &State, entries: &[&Entry]) -> Node {
    let mut rows = Vec::new();
    if let Some(first) = entries.first() {
        let [icon, name] = state.header(first);
        let mut header = vec![icon, name, Node::spacer()];
        if let (Source::Application(_), Some(application)) = (&first.source, &first.application) {
            let is_muted = state.notifications.is_muted(application);
            let label = if is_muted { "Riattiva" } else { "Silenzia" };
            let id = MUTE.item(first.number);
            header.push(Node::button(id, label, ButtonStyle::Plain));
        }
        rows.push(Node::row(header).gap(base::SPACE_2));
    }
    rows.extend(entries.iter().map(|entry| card(state, entry)));
    Node::column(rows).gap(base::SPACE_2)
}

fn card(state: &State, entry: &Entry) -> Node {
    let mut rows: Vec<Node> = texts(entry).collect();
    let mut buttons = vec![
        Node::text(entry.time.as_str(), TextRole::Caption).secondary(),
        Node::spacer(),
    ];
    if state.can_open(entry) {
        let id = OPEN.item(entry.number);
        buttons.push(Node::button(id, "Apri", ButtonStyle::Plain));
    }
    let id = DISMISS.item(entry.number);
    buttons.push(Node::button(id, "Togli", ButtonStyle::Plain));
    rows.push(Node::row(buttons));
    Node::column(rows)
        .gap(base::SPACE_1)
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
}
