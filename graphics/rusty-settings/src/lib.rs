//! RustySettings: le impostazioni di chi usa il computer.
//!
//! Ogni scelta vale subito. [`Services`] la porta ai servizi del sistema, e la pagina mostra sempre ciò che loro hanno
//! accettato: se una modifica non riesce, torna com'era e l'utente legge perché.

#![forbid(unsafe_code)]

mod account;
mod backups;
mod cards;
mod clock;
mod copy_contents;
mod gestures;
#[cfg(target_os = "nova")]
mod installation;
mod intelligence;
mod network;
mod network_time;
mod online;
mod own_gestures;
mod packages;
mod pages;
mod profiles;
mod screens;
mod services;
mod shortcuts;
mod sounds;
#[cfg(target_os = "nova")]
mod system;
mod unlock;
mod updates;
mod users;
mod vpn;
mod wifi;
mod zone;

use std::time::Duration;

use nova_audio_protocol::Device;
use nova_interaction::Interaction;
use nova_preferences::{Gestures, Preferences};
use nova_ui::Application;
use nova_ui::core::{
    Action, Align, Layer, Length, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{DockSize, MinuteOfDay, ResolvedTheme, base};
use nova_ui::{ScreenInfo, TransparencyCost};

use account::Account;
pub use account::{AGAIN, CHANGE, NEW, OLD, Question, Refusal, Role, User};
pub use backups::{BackupContents, CONFIRM_DISK, NOW, RECOVERY_KEY, WRITTEN, copy_id, disk_id};
pub use cards::{CardChange, CardError, CardList};
pub use clock::{DAY, SET, TIME};
pub use gestures::{gesture_id, press_id, profile_id, title_click_id};
pub use intelligence::QUESTION;
use network::Network;
pub use network::{Connection, FirewallChange};
pub use network_time::{FOLLOW, LEAVE, SERVERS};
pub use nova_settings_index::Page;
pub use online::{SearchChange, SearchError};
pub use packages::{PackageError, PackageFile};
pub use pages::permission_id;
use pages::{
    CHOICES, COLOR, COLORS, CONTRAST, Choice, DARK_FROM, DOCK_SIZE, LIGHT_FROM, OTHER_COLOR,
    READER, RESET, STEP, TEXT_SIZE,
};
pub use profiles::{PROFILE_NAME, list_profiles, read_profile, save_profile, saved_profile_id};
pub use services::{Entry, Grant, Permission, Services, Sounds, WRONG_SOUND, facts, heard};
use shortcuts::Choosing;
pub use shortcuts::{KEY, shortcut_id};
use sounds::{COMPUTER_VOLUME, VOLUME};
pub use sounds::{EVENTS, Event, Group};
#[cfg(target_os = "nova")]
pub use system::{System, options};
pub use updates::{InstallError, Installation, UpdateError, UpdateFile, Version};
pub use vpn::{SavedVpn, VPN_NAME, VpnChange, VpnError, Vpns};
pub use wifi::{NearNetwork, SavedNetwork, Wifi, WifiChange};
pub use zone::{PLACE, zone_id};

pub const TITLE: &str = "Impostazioni";
/// Dimensioni della finestra, in punti.
pub const SIZE: (u32, u32) = (860, 600);
pub const MINIMUM: (u32, u32) = (620, 420);

const WINDOW: WidgetId = WidgetId::new("finestra");
pub const SEARCH: WidgetId = WidgetId::new("cerca");
pub const PAGE: WidgetId = WidgetId::new("pagina");
const RESULT: WidgetId = WidgetId::new("risultato");
const CONTENT: WidgetId = WidgetId::new("contenuto");
const LIST: WidgetId = WidgetId::new("elenco");
/// Ore e minuti si scelgono a passi di un quarto d'ora.
const QUARTERS: f32 = 95.0;

pub struct Settings {
    services: Box<dyn Services>,
    page: Page,
    /// Ultime accettate dal servizio. Assenti se non risponde.
    preferences: Option<Preferences>,
    gestures: Option<Gestures>,
    /// Testo su cui provare il doppio clic.
    trial: TextEdit,
    /// Gesto di cui si sceglie l'operazione.
    assigning: Option<Interaction>,
    own_gestures: own_gestures::View,
    choosing: Option<Choosing>,
    profiles: profiles::Profiles,
    applications: Vec<Entry>,
    /// Identificativo e nome di ogni applicazione che può avere gesti propri.
    windowed: Vec<(String, String)>,
    facts: Vec<(String, String)>,
    /// Schermi in uso. Nessuno finché il servizio grafico non risponde.
    screens: Vec<ScreenInfo>,
    /// Assente finché il servizio grafico non risponde.
    cost: Option<TransparencyCost>,
    /// Assenti se il servizio non risponde, o finché la loro pagina non è stata aperta.
    sounds: Option<Sounds>,
    computer_volume: sounds::ComputerVolume,
    sound_devices: Vec<Device>,
    /// L'utente deve confermare di voler perdere le scelte sui suoni.
    is_resetting_sounds: bool,
    /// Identificatore dell'evento per cui l'utente sta scegliendo un file.
    replacing: Option<&'static str>,
    /// Colore scritto dall'utente.
    color: TextEdit,
    color_error: Option<String>,
    search: TextEdit,
    /// Luogo cercato tra i fusi orari.
    place: TextEdit,
    /// Che cosa non è riuscito.
    problem: Option<String>,
    scroll: f32,
    /// Lo stesso, per l'elenco delle pagine.
    list_scroll: f32,
    account: Account,
    network: Network,
    vpn: vpn::View,
    wifi: wifi::View,
    updates: updates::View,
    online: online::View,
    packages: packages::View,
    intelligence: intelligence::View,
    cards: cards::View,
    clock: clock::Clock,
    network_time: network_time::View,
    backups: backups::Backups,
}

impl Settings {
    pub fn new(services: Box<dyn Services>) -> Self {
        let mut settings = Self {
            services,
            page: Page::Look,
            preferences: None,
            gestures: None,
            trial: TextEdit::with_text(gestures::TRIAL_TEXT),
            assigning: None,
            own_gestures: own_gestures::View::default(),
            choosing: None,
            profiles: profiles::Profiles::default(),
            applications: Vec::new(),
            windowed: Vec::new(),
            facts: Vec::new(),
            screens: Vec::new(),
            cost: None,
            sounds: None,
            computer_volume: sounds::ComputerVolume::default(),
            sound_devices: Vec::new(),
            is_resetting_sounds: false,
            replacing: None,
            color: TextEdit::default(),
            color_error: None,
            search: TextEdit::default(),
            place: TextEdit::default(),
            problem: None,
            scroll: 0.0,
            list_scroll: 0.0,
            account: Account::new(),
            network: Network::default(),
            vpn: vpn::View::default(),
            wifi: wifi::View::default(),
            updates: updates::View::default(),
            online: online::View::default(),
            packages: packages::View::default(),
            intelligence: intelligence::View::default(),
            cards: cards::View::default(),
            clock: clock::Clock::default(),
            network_time: network_time::View::default(),
            backups: backups::Backups::default(),
        };
        settings.read_gestures();
        settings.read_preferences();
        settings.applications = settings.services.applications();
        settings.windowed = settings.services.windowed();
        settings.facts = settings.services.facts();
        settings
    }

    #[must_use]
    pub fn page(&self) -> Page {
        self.page
    }

    #[must_use]
    pub fn preferences(&self) -> Option<&Preferences> {
        self.preferences.as_ref()
    }

    #[must_use]
    pub fn gestures(&self) -> Option<&Gestures> {
        self.gestures.as_ref()
    }

    #[must_use]
    pub fn applications(&self) -> &[Entry] {
        &self.applications
    }

    /// Che cosa non è riuscito, se l'ultima modifica è stata rifiutata.
    #[must_use]
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn read_preferences(&mut self) {
        match self.services.preferences() {
            Ok(preferences) => self.preferences = Some(preferences),
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Chiede una modifica e, se riesce, la mostra.
    fn change(&mut self, text: &str) {
        let Some(preferences) = &self.preferences else {
            // Il servizio può essere tornato.
            self.problem = None;
            self.read_preferences();
            return;
        };
        // Trascinare un cursore produce molti valori uguali.
        if preferences.changed(text) == Ok(*preferences) {
            return;
        }
        match self.services.change(text) {
            Ok(()) => {
                self.problem = None;
                if let Ok(changed) = preferences.changed(text) {
                    self.preferences = Some(changed);
                }
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    fn change_color(&mut self) {
        let text = self.color.text().trim().to_lowercase();
        let text = format!("colore = #{}", text.trim_start_matches('#'));
        let is_valid = Preferences::default().changed(&text).is_ok();
        if is_valid {
            self.change(&text);
        } else {
            let example = "Scrivi un colore con sei cifre, come #1f6feb.";
            self.color_error = Some(example.into());
        }
    }

    fn change_permission(&mut self, application: usize, index: usize) {
        let Some(entry) = self.applications.get(application) else {
            return;
        };
        let Some(permission) = entry.permissions.get(index) else {
            return;
        };
        let is_allowed = permission.grant != Grant::Allowed;
        let result = self
            .services
            .choose(&entry.name, permission.resource, is_allowed);
        self.problem = result.err();
        // Lo stato vero è quello del servizio, che ha anche regole proprie.
        self.applications = self.services.applications();
    }

    /// Mostra una pagina, come se l'utente l'avesse scelta dall'elenco.
    pub fn open(&mut self, page: Page) {
        self.leave_update();
        self.leave_package();
        self.page = page;
        self.scroll = 0.0;
        self.assigning = None;
        self.own_gestures = own_gestures::View::default();
        self.choosing = None;
        self.profiles = profiles::Profiles::default();
        self.problem = None;
        self.search = TextEdit::default();
        self.place = TextEdit::default();
        self.is_resetting_sounds = false;
        self.account.is_unlocked = false;
        match page {
            Page::Gestures => self.windowed = self.services.windowed(),
            Page::Applications => self.open_applications(),
            Page::Intelligence => self.open_intelligence(),
            Page::Sounds => {
                self.read_computer_audio();
                self.read_sounds();
            }
            Page::Account => self.open_account(),
            Page::Network => self.open_network(),
            Page::Wifi => self.open_wifi(),
            Page::Vpn => self.open_vpn(),
            Page::Updates => self.open_updates(),
            Page::Cards => self.open_cards(),
            Page::Time => self.open_clock(),
            Page::Backups => self.open_backups(),
            _ => {}
        }
    }

    fn sidebar(&self, scale: f32) -> Node {
        let field = Node::field(SEARCH, "Cerca", "Cerca", &self.search).leading_icon("search");
        let mut nodes = Vec::new();
        if self.search.text().trim().is_empty() {
            nodes.extend((0..).zip(Page::ALL).map(|(index, page)| {
                Node::nav_item(
                    PAGE.item(index),
                    page.icon(),
                    page.title(),
                    page == self.page,
                )
            }));
        } else {
            let found = nova_settings_index::find(self.search.text());
            if found.is_empty() {
                nodes.push(Node::paragraph(
                    "Nessuna impostazione trovata.",
                    TextRole::Body,
                ));
            }
            nodes.extend((0..).zip(found).map(|(index, (name, page))| {
                Node::nav_item(RESULT.item(index), page.icon(), name, false)
            }));
        }
        let list = Node::column(nodes).gap(base::SPACE_2).width(Length::Fill);
        // Con il testo grande le voci non entrano tutte.
        let list = Node::scroll(LIST, "Pagine", self.list_scroll, list);
        Node::column([field, list])
            .padding(base::SPACE_3)
            .gap(base::SPACE_2)
            .width(Length::Fixed(SIDEBAR * (0.4 + 0.6 * scale)))
            .surface(Surface::Sidebar)
    }

    fn content(&self, theme: &ResolvedTheme, width: f32) -> Node {
        let mut nodes = vec![Node::text(self.page.title(), TextRole::Title)];
        nodes.extend(self.show_page(theme, width - 2.0 * base::SPACE_4));
        let column = Node::column(nodes)
            .padding(base::SPACE_1)
            .gap(base::SPACE_3);
        // Si vede da qualunque punto della pagina.
        let problem = self.problem.as_ref().map(|problem| {
            Node::row([
                Node::icon("info", 20.0),
                Node::paragraph(problem.as_str(), TextRole::Body),
            ])
            .gap(base::SPACE_2)
        });
        let scroll = Node::scroll(CONTENT, self.page.title(), self.scroll, column);
        Node::column(problem.into_iter().chain([scroll]).collect::<Vec<_>>())
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .width(Length::Fill)
    }
}

/// Larghezza dell'elenco delle pagine con il testo al 100%.
const SIDEBAR: f32 = 220.0;

/// Ora scelta con un cursore da 0 a 1.
fn time(value: f32) -> Option<MinuteOfDay> {
    let quarters = (value.clamp(0.0, 1.0) * QUARTERS).round() as u16;
    MinuteOfDay::new((quarters / 4) as u8, (quarters % 4 * 15) as u8)
}

fn show_time(time: MinuteOfDay) -> String {
    format!("{:02}:{:02}", time.minutes() / 60, time.minutes() % 60)
}

impl Application for Settings {
    fn shows_screens(&self) -> bool {
        true
    }

    fn screens_changed(&mut self, screens: &[ScreenInfo], cost: TransparencyCost) {
        self.screens = screens.to_vec();
        // Senza schermi non c'è nulla da misurare.
        self.cost = Some(cost).filter(|cost| !cost.with.is_zero());
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let scale = theme.text_scale.factor();
        let rest = width - SIDEBAR * (0.4 + 0.6 * scale);
        let root =
            Node::row([self.sidebar(scale), self.content(theme, rest)]).align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        let mut layers = vec![Layer::new(WINDOW, TITLE, area, root)];
        if self.page == Page::Account {
            layers.extend(self.show_user_dialog(theme, width));
        }
        layers
    }

    fn act(&mut self, action: Action) {
        if self.act_on_shortcuts(&action)
            || self.act_on_profiles(&action)
            || self.act_on_gestures(&action)
            || self.act_on_unlock(&action)
            || self.act_on_network(&action)
            || self.act_on_wifi(&action)
            || self.act_on_vpn(&action)
            || self.act_on_updates(&action)
            || self.act_on_search(&action)
            || self.act_on_packages(&action)
            || self.act_on_intelligence(&action)
            || self.act_on_cards(&action)
            || self.act_on_clock(&action)
            || self.act_on_network_time(&action)
            || self.act_on_backups(&action)
            || self.act_on_account(&action)
            || self.act_on_zone(&action)
        {
            return;
        }
        match action {
            Action::Activate(id) => self.activate(id),
            Action::SetValue(TEXT_SIZE, value) => {
                // Passi del 5%.
                let percent = 100 + STEP * (value * 100.0 / f32::from(STEP)).round() as u16;
                self.change(&format!("testo = {percent}%"));
            }
            Action::SetValue(DOCK_SIZE, value) => {
                self.change(&format!(
                    "dimensione-dock = {}%",
                    DockSize::at(value).percent()
                ));
            }
            Action::SetValue(id @ (LIGHT_FROM | DARK_FROM), value) => {
                let name = if id == LIGHT_FROM { "chiaro" } else { "scuro" };
                if let Some(time) = time(value) {
                    self.change(&format!("{name}-dalle = {}", show_time(time)));
                }
            }
            Action::SetValue(VOLUME, value) => self.change_volume(value),
            Action::SetValue(COMPUTER_VOLUME, value) => self.change_computer_volume(value),
            Action::Edit(SEARCH, command) => {
                self.search.apply(command);
            }
            Action::Submit(SEARCH) => {
                if let Some((_, page)) = nova_settings_index::find(self.search.text()).first() {
                    self.open(*page);
                }
            }
            Action::Edit(OTHER_COLOR, command) => {
                self.color.apply(command);
                self.color_error = None;
            }
            Action::Submit(OTHER_COLOR) => self.change_color(),
            Action::Scroll(CONTENT, offset) => self.scroll = offset,
            Action::Scroll(LIST, offset) => self.list_scroll = offset,
            _ => {}
        }
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        self.account_focus()
    }

    fn pause(&self) -> Option<Duration> {
        let pauses = [
            self.account_pause(),
            self.network_pause(),
            self.vpn_pause(),
            self.wifi_pause(),
            self.updates_pause(),
            self.search_pause(),
            self.packages_pause(),
            self.intelligence_pause(),
            self.backups_pause(),
            self.volume_pause(),
            self.network_time_pause(),
        ];
        pauses.into_iter().flatten().min()
    }

    fn work(&mut self) -> bool {
        // Vanno eseguite tutte.
        let is_new = self.work_on_network()
            | self.work_on_vpn()
            | self.work_on_wifi()
            | self.work_on_updates()
            | self.work_on_search()
            | self.work_on_packages()
            | self.work_on_intelligence()
            | self.work_on_cards()
            | self.work_on_backups()
            | self.work_on_network_time()
            | self.work_on_computer_audio()
            | self.work_on_replaced_sound();
        let is_new = self.work_on_account() || is_new;
        let wanted = self.services.wanted_page();
        if let Some(page) = wanted {
            self.open(page);
        }
        is_new || wanted.is_some()
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        // Con un'altra pagina aperta nessuno leggerebbe l'elenco, e l'avviso resterebbe acceso.
        let cards = (self.page == Page::Cards).then(|| self.services.cards_handle());
        let handles = self.services.handles();
        handles.into_iter().chain(cards.flatten()).collect()
    }
}

impl Settings {
    fn activate(&mut self, id: WidgetId) {
        if self.page == Page::Sounds && self.activate_sound(id) {
            return;
        }
        let at =
            |list: WidgetId, count: usize| (0..count).find(|index| id == list.item(*index as u32));
        if let Some(index) = at(PAGE, Page::ALL.len()) {
            self.open(Page::ALL[index]);
            return;
        }
        let found = nova_settings_index::find(self.search.text());
        if let Some(index) = at(RESULT, found.len()) {
            self.open(found[index].1);
            return;
        }
        if let Some(index) = at(COLOR, COLORS.len()) {
            self.change(&format!("colore = {}", COLORS[index].1));
            return;
        }
        for Choice {
            id, name, values, ..
        } in CHOICES
        {
            if let Some(index) = at(*id, values.len()) {
                self.change(&format!("{name} = {}", values[index].0));
                return;
            }
        }
        if id == CONTRAST {
            let is_increased = self
                .preferences
                .is_some_and(|preferences| preferences.increased_contrast);
            let value = if is_increased { "normale" } else { "aumentato" };
            self.change(&format!("contrasto = {value}"));
        } else if id == READER {
            let is_on = self
                .preferences
                .is_some_and(|preferences| preferences.reads_aloud);
            let value = if is_on { "spento" } else { "acceso" };
            self.change(&format!("lettore-schermo = {value}"));
        } else if id == RESET {
            self.change(pages::initial(self.page));
            self.color = TextEdit::default();
        } else {
            for (application, entry) in self.applications.iter().enumerate() {
                let indices = 0..entry.permissions.len();
                let index = indices
                    .into_iter()
                    .find(|index| id == permission_id(application, *index));
                if let Some(index) = index {
                    self.change_permission(application, index);
                    return;
                }
            }
        }
    }
}
