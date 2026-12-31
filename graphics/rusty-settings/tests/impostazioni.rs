//! Ciò che le impostazioni mostrano e chiedono, senza il sistema.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_app_manifest::{Kind, Manifest, Platform, Version};
use nova_audio_protocol::{AUTOMATIC, Device, Use};
use nova_backup_control::{
    Activity, Content, CopyId, Disk, Failure, Item, ItemKind, Outcome as BackupOutcome,
    Request as BackupRequest, Saved, State,
};
use nova_clock_protocol::network::{Failure as TimeFailure, State as NetworkTime};
use nova_device_access_protocol::{
    Card, Failure as CardFailure, Function, Known, MAX_FUNCTIONS, State as CardState,
};
use nova_display_protocol::{
    Button, Configuration, EventKind, KeyboardLayout, Modifiers, Point, Scale, ScreenInfo, Size,
    TransparencyCost,
};
use nova_file_choice::{Chosen, Wanted};
use nova_intelligence::{
    Assistant, Choice as IntelligenceChoice, Engine, News, Passage, Permits, Window as Asker,
};
use nova_intelligence_protocol::engine::{
    Ending, Question as ModelQuestion, Reason, Reply as ModelReply,
};
use nova_intelligence_protocol::{
    Client, Failure as ModelFailure, Memory, Model, Reply as IntelligenceReply,
    Request as IntelligenceRequest, Source,
};
use nova_interaction::Operation;
use nova_net_protocol::Status;
use nova_net_protocol::names::State as NamesState;
use nova_package::{SecretKey, hand_over};
use nova_package_protocol::{Application, Refusal as PackageRefusal};
use nova_permissions::Resource;
use nova_permissions::firewall::{Firewall, Place, Router, Rule};
use nova_preferences::{Appearance, Gestures, Preferences, Transparency};
use nova_sound::{Direction, Name};
use nova_system_sounds::protocol::{Outcome, Request};
use nova_system_sounds::{Catalog, Preferences as SoundPreferences, Preset, Profile, Volume};
use nova_ui::Application as _;
use nova_ui::View;
use nova_ui::core::{Role, SemanticNode, Toggled};
use nova_ui::theme::MinuteOfDay;
use nova_update_protocol::{Refusal as UpdateRefusal, Versions};
use nova_update_search_control::{
    Activity as SearchActivity, Choice, Failure as SearchFailure, Found, Outcome as SearchOutcome,
    State as SearchState,
};
use nova_vpn_protocol::{Failure as VpnFailure, Phase, Summary};
use nova_wifi_protocol::{Failure as WifiFailure, Phase as WifiPhase, Security};
use rusty_settings::{
    BackupContents, CardChange, CardError, CardList, Connection, EVENTS, Entry, Event,
    FirewallChange, Grant, Installation, NearNetwork, PackageError, PackageFile, Page, Permission,
    Question, Refusal, SavedNetwork, SavedVpn, SearchChange, SearchError, Services, Settings,
    Sounds, UpdateError, UpdateFile, User, VpnChange, VpnError, Vpns, WRONG_SOUND, Wifi,
    WifiChange, heard, list_profiles, read_profile, save_profile,
};

const CATALOG: &str = include_str!("../../../assets/audio/catalogo.txt");

/// Ciò che i servizi finti ricordano.
#[derive(Default)]
struct World {
    preferences: Preferences,
    gestures: Gestures,
    /// Nome e testo dei profili salvati.
    profiles: Vec<(String, String)>,
    applications: Vec<Entry>,
    changes: usize,
    volume: Option<Volume>,
    devices: Vec<Device>,
    sounds: SoundPreferences,
    /// Finestra per scegliere un file: che cosa accetta, e che cosa ha deciso l'utente.
    wanted: Option<Wanted>,
    chosen: Option<Option<Chosen>>,
    /// Chiesta da un altro programma.
    page: Option<Page>,
    /// Contenuti usati al posto dei suoni.
    files: Vec<(String, Vec<u8>)>,
    /// Eventi ascoltati.
    heard: Vec<String>,
    /// Ciò che succede quando si ascolta un suono.
    outcome: Option<Outcome>,
    user: Option<User>,
    /// Installa senza password.
    is_trusted: bool,
    /// Presenti finché vale il permesso di gestirli.
    users: Option<Vec<User>>,
    /// Password attuale e nuova, come chieste al servizio.
    asked: Option<(String, String)>,
    answer: Option<Result<(), Refusal>>,
    connection: Connection,
    /// Assenti se la sessione non le può usare.
    vpns: Option<Vpns>,
    wifi: Option<Wifi>,
    wifi_changes: Vec<String>,
    vpn_changes: Vec<VpnChange>,
    /// Perché il servizio della VPN rifiuta ogni modifica.
    vpn_error: Option<VpnError>,
    /// Assenti se la sessione non le può usare.
    cards: Option<CardList>,
    /// L'elenco è cambiato, e la pagina non lo sa ancora.
    card_changes: Vec<CardChange>,
    /// Perché il sistema rifiuta ogni modifica.
    card_error: Option<CardError>,
    /// Assenti se il disco non contiene due versioni.
    versions: Option<Versions>,
    /// La finestra per scegliere una versione è aperta.
    is_choosing_update: bool,
    chosen_update: Option<Result<Option<UpdateFile>, UpdateError>>,
    /// File che si può installare.
    update: Option<UpdateFile>,
    /// Perché l'installazione non comincia.
    update_error: Option<UpdateError>,
    installation: Option<Installation>,
    is_stopped: bool,
    /// Assente se il programma che cerca le nuove versioni non risponde.
    search: Option<SearchState>,
    search_changes: Vec<SearchChange>,
    /// Perché rifiuta ogni richiesta.
    search_error: Option<SearchError>,
    /// Assenti se il servizio dei pacchetti non risponde.
    packages: Option<Vec<Application>>,
    is_choosing_package: bool,
    chosen_package: Option<Result<Option<PackageFile>, PackageError>>,
    /// Applicazione che si può installare.
    package: Option<PackageFile>,
    package_error: Option<PackageError>,
    package_installation: Option<Installation<PackageError>>,
    removed: Vec<String>,
    /// Assente se il servizio dell'intelligenza artificiale non risponde.
    assistant: Option<Assistant<Computer>>,
    /// Secondi dal 1970, con la correzione.
    date: u64,
    /// Assente se il servizio dell'orologio non risponde.
    correction: Option<i64>,
    network_time: Option<NetworkTime>,
    /// Perché il firewall e l'orologio rifiutano le modifiche.
    refusal: Option<Refusal>,
    /// Assente se il servizio delle copie non risponde.
    backups: Option<State>,
    backup_items: BTreeMap<&'static str, Vec<Item>>,
    backup_contents: BackupContents,
    /// Richieste sulle copie, come le stampa Rust.
    backup_requests: Vec<String>,
    /// Volte in cui i file ripristinati sono arrivati nei documenti.
    kept: u32,
    /// Motivo con cui rifiutano ogni richiesta.
    fault: Option<&'static str>,
}

/// Il computer visto dal servizio dell'intelligenza artificiale, con un modello che dice ciò che vuole la prova.
#[derive(Clone, Default)]
struct Computer(Rc<RefCell<Models>>);

#[derive(Default)]
struct Models {
    installed: Vec<Model>,
    news: VecDeque<News>,
    is_running: bool,
}

struct Program(Computer);

impl nova_intelligence::System for Computer {
    type Engine = Program;

    fn models(&mut self) -> Vec<Model> {
        self.0.borrow().installed.clone()
    }

    fn choice(&mut self) -> IntelligenceChoice {
        IntelligenceChoice::default()
    }

    fn keep(&mut self, _choice: &IntelligenceChoice) -> io::Result<()> {
        Ok(())
    }

    fn start(&mut self, _model: &Model) -> Result<Program, ModelFailure> {
        self.0.borrow_mut().is_running = true;
        Ok(Program(self.clone()))
    }

    fn clock(&mut self) -> u64 {
        0
    }

    fn permits(&mut self) -> Permits {
        Permits::default()
    }

    fn keep_permits(&mut self, _permits: &Permits) -> io::Result<()> {
        Ok(())
    }

    fn memories(&mut self) -> Vec<Memory> {
        Vec::new()
    }

    fn keep_memories(&mut self, _memories: &[Memory]) -> io::Result<()> {
        Ok(())
    }

    fn watch(&mut self) {}

    fn read(&mut self, source: Source, _question: &str) -> Option<Passage> {
        let title = source.title();
        Some(Passage {
            title: title.into(),
            text: title.into(),
        })
    }
}

impl Engine for Program {
    fn ask(&mut self, _question: &ModelQuestion) -> io::Result<()> {
        Ok(())
    }

    fn news(&mut self) -> Option<News> {
        self.0.0.borrow_mut().news.pop_front()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.0.0.borrow_mut().is_running = false;
    }
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<World>>);

impl Services for Fake {
    fn user(&mut self) -> Result<User, String> {
        let world = self.0.borrow();
        let user = world.user.clone();
        user.ok_or_else(|| world.fault.unwrap_or("nessuno").into())
    }

    fn asks_password(&mut self) -> bool {
        !self.0.borrow().is_trusted
    }

    fn ask(&mut self, question: &Question<'_>) {
        let text = |text: &str| text.to_owned();
        self.0.borrow_mut().asked = Some(match *question {
            Question::ChangePassword { old, new } => (text(old), text(new)),
            Question::Administer { password } => (text("amministra"), text(password)),
            Question::Create {
                name,
                password,
                role,
            } => (format!("crea {name} {role:?}"), text(password)),
            Question::SetRole { name, role } => (format!("ruolo {name}"), format!("{role:?}")),
            Question::Replace { name, password } => (format!("sostituisci {name}"), text(password)),
            Question::Delete { name } => (text("elimina"), text(name)),
            Question::SetAsksPassword(asks) => (text("chiedi"), asks.to_string()),
        });
    }

    fn users(&mut self) -> Result<Vec<User>, Refusal> {
        let world = self.0.borrow();
        world.users.clone().ok_or(Refusal::Expired)
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.0.borrow_mut().answer.take()
    }

    fn preferences(&mut self) -> Result<Preferences, String> {
        let world = self.0.borrow();
        world
            .fault
            .map_or(Ok(world.preferences), |fault| Err(fault.into()))
    }

    fn change(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        world.preferences = world.preferences.changed(text).unwrap();
        world.changes += 1;
        Ok(())
    }

    fn gestures(&mut self) -> Result<Gestures, String> {
        let world = self.0.borrow();
        world
            .fault
            .map_or(Ok(world.gestures.clone()), |fault| Err(fault.into()))
    }

    fn change_gestures(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        world.gestures = world.gestures.changed(text).unwrap();
        world.changes += 1;
        Ok(())
    }

    fn profiles(&mut self) -> Result<Vec<String>, String> {
        let world = self.0.borrow();
        Ok(world
            .profiles
            .iter()
            .map(|(name, _)| name.clone())
            .collect())
    }

    fn read_profile(&mut self, name: &str) -> Result<String, String> {
        let world = self.0.borrow();
        let found = world.profiles.iter().find(|(own, _)| own == name);
        Ok(found.unwrap().1.clone())
    }

    fn save_profile(&mut self, name: &str, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.profiles.push((name.into(), text.into()));
        Ok(())
    }

    fn applications(&mut self) -> Vec<Entry> {
        self.0.borrow().applications.clone()
    }

    fn windowed(&mut self) -> Vec<(String, String)> {
        let world = self.0.borrow();
        let installed = world.applications.iter();
        let mut found: Vec<_> = installed
            .map(|entry| (entry.name.clone(), entry.title.clone()))
            .collect();
        found.push(("impostazioni".into(), "Impostazioni".into()));
        found.sort_by(|(_, one), (_, other)| one.cmp(other));
        found
    }

    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        let mut entries = world.applications.iter_mut();
        let entry = entries.find(|entry| entry.name == name).unwrap();
        let mut permissions = entry.permissions.iter_mut();
        let permission = permissions.find(|permission| permission.resource == resource);
        permission.unwrap().grant = if is_allowed {
            Grant::Allowed
        } else {
            Grant::Denied
        };
        Ok(())
    }

    fn volume(&mut self) -> Option<Volume> {
        self.0.borrow().volume
    }

    fn set_volume(&mut self, volume: Volume) -> Option<Volume> {
        let mut world = self.0.borrow_mut();
        if world.fault.is_some() {
            return None;
        }
        world.changes += 1;
        world.volume = Some(volume);
        world.volume
    }

    fn sound_devices(&mut self) -> Vec<Device> {
        self.0.borrow().devices.clone()
    }

    fn choose_sound_device(&mut self, direction: Direction, number: u32) -> bool {
        let mut world = self.0.borrow_mut();
        let is_known = world.devices.iter().any(|device| device.number == number);
        if number != AUTOMATIC && !is_known {
            return false;
        }
        let mut is_first = true;
        for device in &mut world.devices {
            let (own, used) = (device.number, used_for(device, direction));
            if *used == Use::Absent {
                continue;
            }
            *used = if number == own {
                Use::Chosen
            } else if number == AUTOMATIC && is_first {
                Use::Automatic
            } else {
                Use::Available
            };
            is_first = false;
        }
        true
    }

    fn sounds(&mut self) -> Result<Sounds, String> {
        let world = self.0.borrow();
        if let Some(fault) = world.fault {
            return Err(fault.into());
        }
        let catalog = Catalog::parse(CATALOG).unwrap();
        let events = catalog.sounds().iter();
        Ok(Sounds {
            profile: world.sounds.profile(),
            volume: world.sounds.volume,
            events: events
                .map(|sound| (sound.id.into(), world.sounds.is_enabled(sound)))
                .collect(),
            replaced: world.sounds.replaced().map(Into::into).collect(),
        })
    }

    fn change_sounds(&mut self, request: &Request<'_>) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.changes += 1;
        let catalog = Catalog::parse(CATALOG).unwrap();
        match *request {
            Request::SetProfile(profile) => world.sounds.select(profile),
            Request::SetVolume(volume) => world.sounds.volume = volume,
            Request::SetEnabled { id, is_enabled } => {
                let sound = catalog.find(id).unwrap();
                world.sounds.set_enabled(sound, is_enabled).unwrap();
            }
            Request::Restore(id) => {
                let sound = catalog.find(id).unwrap();
                world.sounds.set_replaced(sound, false).unwrap();
            }
            Request::Reset => world.sounds = SoundPreferences::default(),
            _ => panic!("richiesta inattesa: {request:?}"),
        }
        Ok(())
    }

    fn listen(&mut self, id: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.heard.push(id.into());
        heard(world.outcome.unwrap_or(Outcome::Played))
    }

    fn replace_sound(&mut self, id: &str, content: &[u8]) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if !content.starts_with(b"RIFF") {
            return Err(WRONG_SOUND.into());
        }
        let catalog = Catalog::parse(CATALOG).unwrap();
        let sound = catalog.find(id).unwrap();
        world.sounds.set_replaced(sound, true).unwrap();
        world.files.push((id.into(), content.into()));
        Ok(())
    }

    fn choose_file(&mut self, wanted: &Wanted) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if world.wanted.is_some() {
            return Err("La finestra è già aperta.".into());
        }
        world.wanted = Some(wanted.clone());
        Ok(())
    }

    fn chosen_file(&mut self) -> Option<Option<Chosen>> {
        let mut world = self.0.borrow_mut();
        let chosen = world.chosen.take()?;
        world.wanted = None;
        Some(chosen)
    }

    fn wanted_page(&mut self) -> Option<Page> {
        self.0.borrow_mut().page.take()
    }

    fn network(&mut self) -> Connection {
        self.0.borrow().connection.clone()
    }

    fn change_firewall(&mut self, change: &FirewallChange) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        if let Some(refusal) = world.refusal {
            return Err(refusal);
        }
        let firewall = world.connection.firewall.as_mut().unwrap();
        match change.clone() {
            FirewallChange::SetPlace(router, place) => firewall.set_place(router, place),
            FirewallChange::Add(rule) => firewall.add(rule, true),
            FirewallChange::Remove(rule) => firewall.remove(&rule),
            FirewallChange::SetNames(server) => {
                firewall.set_names(server);
                Ok(())
            }
        }
        .unwrap();
        Ok(())
    }

    fn vpns(&mut self) -> Option<Vpns> {
        self.0.borrow().vpns.clone()
    }

    fn wifi(&mut self) -> Option<Wifi> {
        self.0.borrow().wifi.clone()
    }

    fn change_wifi(&mut self, change: WifiChange<'_>) -> Result<(), WifiFailure> {
        let mut world = self.0.borrow_mut();
        let name = |ssid: &[u8]| String::from_utf8(ssid.into()).unwrap();
        let text = match change {
            WifiChange::Search => return Ok(()),
            WifiChange::Connect {
                ssid,
                password,
                is_hidden,
            } => format!("collega {} {password:?} {is_hidden}", name(ssid)),
            WifiChange::ConnectSaved(ssid) => format!("torna a {}", name(ssid)),
            WifiChange::Disconnect => "scollega".into(),
            WifiChange::Forget(ssid) => format!("dimentica {}", name(ssid)),
            WifiChange::ChooseAddress { ssid, is_card } => {
                format!("indirizzo {} {is_card}", name(ssid))
            }
        };
        world.wifi_changes.push(text);
        let wifi = world.wifi.as_mut().unwrap();
        match change {
            WifiChange::Connect { ssid, .. } | WifiChange::ConnectSaved(ssid) => {
                wifi.phase = WifiPhase::Joining;
                wifi.ssid = ssid.into();
            }
            WifiChange::Disconnect => {
                wifi.phase = WifiPhase::Idle;
                wifi.ssid.clear();
            }
            WifiChange::Forget(ssid) => wifi.saved.retain(|saved| saved.ssid != ssid),
            WifiChange::ChooseAddress { ssid, is_card } => {
                let saved = wifi.saved.iter_mut().find(|saved| saved.ssid == ssid);
                *saved.unwrap() = stored(&name(ssid), is_card);
            }
            WifiChange::Search => {}
        }
        Ok(())
    }

    fn describe_vpn(&mut self, id: u32) -> Option<Summary> {
        (id == 1).then(summary)
    }

    fn change_vpn(&mut self, change: VpnChange) -> Result<(), VpnError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = world.vpn_error {
            return Err(error);
        }
        world.vpn_changes.push(change);
        let vpns = world.vpns.as_mut().unwrap();
        match change {
            VpnChange::Connect(id) => {
                vpns.state.phase = Phase::Connected;
                vpns.state.active = Some(id);
                vpns.state.is_exclusive = true;
            }
            VpnChange::Disconnect => vpns.state = nova_vpn_protocol::State::default(),
            VpnChange::Remove(id) => vpns.entries.retain(|vpn| vpn.id != id),
        }
        Ok(())
    }

    fn prepare_vpn(&mut self, content: &[u8]) -> Result<Summary, VpnError> {
        if content == b"[Interface]" {
            Ok(summary())
        } else {
            Err(VpnError::Invalid(Some(3)))
        }
    }

    fn add_vpn(&mut self, name: &str) -> Result<(), VpnError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = world.vpn_error {
            return Err(error);
        }
        let entries = &mut world.vpns.as_mut().unwrap().entries;
        if entries.iter().any(|vpn| vpn.name == name) {
            return Err(VpnError::Refused(VpnFailure::Name));
        }
        entries.push(SavedVpn {
            id: entries.len() as u32 + 1,
            name: name.into(),
        });
        Ok(())
    }

    fn cards(&mut self) -> Option<CardList> {
        self.0.borrow().cards.clone()
    }

    fn change_cards(&mut self, change: CardChange) -> Result<(), CardError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = world.card_error {
            return Err(error);
        }
        world.card_changes.push(change);
        let list = world.cards.as_mut().unwrap();
        let (id, state) = match change {
            CardChange::Allow { card, .. } => (card, CardState::Allowed),
            CardChange::Refuse(card) | CardChange::Stop(card) => (card, CardState::Refused),
            CardChange::Revoke(card) => (card, CardState::Closing),
            CardChange::Forget(serial) => {
                list.known.retain(|known| known.serial != serial);
                return Ok(());
            }
        };
        let mut cards = list.connected.iter_mut();
        cards.find(|card| card.id == id).unwrap().state = state;
        Ok(())
    }

    fn versions(&mut self) -> Option<Versions> {
        self.0.borrow().versions
    }

    fn choose_update(&mut self) -> Result<(), String> {
        self.0.borrow_mut().is_choosing_update = true;
        Ok(())
    }

    fn chosen_update(&mut self) -> Option<Result<Option<UpdateFile>, UpdateError>> {
        let mut world = self.0.borrow_mut();
        let chosen = world.chosen_update.take()?;
        world.update = chosen.clone().ok().flatten();
        Some(chosen)
    }

    fn forget_update(&mut self) {
        self.0.borrow_mut().update = None;
    }

    fn install_update(&mut self) -> Result<(), UpdateError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = world.update_error {
            return Err(error);
        }
        world.update.take().unwrap();
        world.installation = Some(Installation::Running(0));
        Ok(())
    }

    fn installation(&mut self) -> Installation {
        self.0.borrow().installation.unwrap()
    }

    fn intelligence(&mut self, request: &IntelligenceRequest) -> Option<IntelligenceReply> {
        let mut world = self.0.borrow_mut();
        let assistant = world.assistant.as_mut()?;
        let window = Asker {
            number: 1,
            client: Client::Settings,
        };
        Some(assistant.answer(window, request.clone(), Instant::now()))
    }

    fn search(&mut self) -> Option<SearchState> {
        self.0.borrow().search
    }

    fn change_search(&mut self, change: SearchChange) -> Result<(), SearchError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = world.search_error {
            return Err(error);
        }
        world.search_changes.push(change);
        let state = world.search.as_mut().unwrap();
        match change {
            SearchChange::SetDaily(true) => state.choice = Choice::Daily,
            SearchChange::SetDaily(false) => state.choice = Choice::Off,
            SearchChange::Search => state.activity = SearchActivity::Searching,
            SearchChange::Install => {
                state.activity = SearchActivity::Installing { done: 0, total: 0 };
            }
            SearchChange::Stop => {}
        }
        Ok(())
    }

    fn stop_update(&mut self) {
        self.0.borrow_mut().is_stopped = true;
    }

    fn packages(&mut self) -> Option<Vec<Application>> {
        self.0.borrow().packages.clone()
    }

    fn choose_package(&mut self) -> Result<(), String> {
        self.0.borrow_mut().is_choosing_package = true;
        Ok(())
    }

    fn chosen_package(&mut self) -> Option<Result<Option<PackageFile>, PackageError>> {
        let mut world = self.0.borrow_mut();
        let chosen = world.chosen_package.take()?;
        world.package = chosen.clone().ok().flatten();
        Some(chosen)
    }

    fn forget_package(&mut self) {
        self.0.borrow_mut().package = None;
    }

    fn install_package(&mut self) -> Result<(), PackageError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = &world.package_error {
            return Err(error.clone());
        }
        world.package.take().unwrap();
        world.package_installation = Some(Installation::Running(0));
        Ok(())
    }

    fn package_installation(&mut self) -> Installation<PackageError> {
        self.0.borrow().package_installation.clone().unwrap()
    }

    fn stop_package(&mut self) {
        self.0.borrow_mut().is_stopped = true;
    }

    fn remove_package(&mut self, name: &str) -> Result<(), PackageError> {
        let mut world = self.0.borrow_mut();
        if let Some(error) = &world.package_error {
            return Err(error.clone());
        }
        world.applications.retain(|entry| entry.name != name);
        world.removed.push(name.into());
        Ok(())
    }

    fn date(&mut self) -> u64 {
        self.0.borrow().date
    }

    fn is_date_corrected(&mut self) -> Option<bool> {
        self.0.borrow().correction.map(|correction| correction != 0)
    }

    fn set_date(&mut self, date: Option<u64>) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        if let Some(refusal) = world.refusal {
            return Err(refusal);
        }
        let correction = world.correction.unwrap();
        let first = world.date.cast_signed() - correction;
        let new = date.map_or(0, |date| date.cast_signed() - first);
        world.correction = Some(new);
        world.date = (first + new).cast_unsigned();
        Ok(())
    }

    fn network_time(&mut self) -> Option<NetworkTime> {
        self.0.borrow().network_time.clone()
    }

    fn set_time_servers(&mut self, servers: &str) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        if let Some(refusal) = world.refusal {
            return Err(refusal);
        }
        world.network_time = Some(NetworkTime {
            servers: servers.into(),
            outcome: None,
        });
        Ok(())
    }

    fn backups(&mut self) -> Option<State> {
        self.0.borrow().backups
    }

    fn backup_contents(&mut self) -> BackupContents {
        self.0.borrow().backup_contents.clone()
    }

    fn backup_items(&mut self, _: CopyId, folder: &str) -> Option<Vec<Item>> {
        self.0.borrow().backup_items.get(folder).cloned()
    }

    fn change_backups(&mut self, request: &BackupRequest<'_>) -> bool {
        let mut world = self.0.borrow_mut();
        world.backup_requests.push(format!("{request:?}"));
        world.fault.is_none()
    }

    fn keep_restored(&mut self) -> bool {
        self.0.borrow_mut().kept += 1;
        true
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        vec![("Versione".into(), "1.2.3".into())]
    }
}

/// Finestra delle impostazioni.
struct Window {
    world: Rc<RefCell<World>>,
    settings: Settings,
    view: View,
}

impl Window {
    fn new(world: World) -> Self {
        let fake = Fake(Rc::new(RefCell::new(world)));
        let world = fake.0.clone();
        let mut window = Self {
            world,
            settings: Settings::new(Box::new(fake)),
            view: View::new(true).unwrap(),
        };
        window.style("");
        // Alta abbastanza da mostrare ogni pagina intera.
        window.resize(860, 1400);
        window
    }

    fn style(&mut self, text: &str) {
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let preferences = Preferences::default().changed(text).unwrap();
        self.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.settings, event);
        self.view.invalidate();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.settings)
    }

    fn node(&mut self, role: Role, name: &str) -> SemanticNode {
        let nodes = self.nodes();
        let mut found = nodes
            .iter()
            .filter(|node| node.role == role && node.name == name);
        match found.next() {
            Some(node) => node.clone(),
            None => panic!("{name} assente da {nodes:#?}"),
        }
    }

    fn has(&mut self, name: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(name))
    }

    fn click_at(&mut self, x: f32, y: f32) {
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (x * unit) as i32,
            y: (y * unit) as i32,
        };
        let time = Duration::ZERO;
        self.send(EventKind::PointerMoved { time, position });
        for is_pressed in [true, false] {
            self.send(EventKind::PointerButton {
                time,
                button: Button::Primary,
                is_pressed,
            });
        }
    }

    fn click(&mut self, role: Role, name: &str) {
        let center = self.node(role, name).bounds.center();
        self.click_at(center.x, center.y);
    }

    /// Preme un punto di un cursore, da 0 a 1. Comprende il valore scritto accanto.
    fn slide(&mut self, name: &str, value: f32) {
        let bounds = self.node(Role::Slider, name).bounds;
        self.click_at(bounds.x + bounds.width * value, bounds.center().y);
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.send(EventKind::Text(letter));
        }
    }

    fn enter(&mut self) {
        self.press(0x28);
    }

    fn press(&mut self, code: u16) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
            });
        }
    }

    fn preferences(&self) -> Preferences {
        self.world.borrow().preferences
    }
}

fn entry(name: &str, permissions: &[(Resource, Grant)]) -> Entry {
    Entry {
        name: name.to_lowercase(),
        title: name.into(),
        permissions: permissions
            .iter()
            .map(|(resource, grant)| Permission {
                resource: *resource,
                reason: format!("Serve a {name}."),
                grant: *grant,
            })
            .collect(),
    }
}

#[test]
fn every_choice_is_saved_at_once() {
    let mut window = Window::new(World::default());
    assert_eq!(window.settings.page(), Page::Look);
    assert!(!window.has("Chiara dalle"));
    window.click(Role::Radio, "Automatica");
    assert_eq!(window.preferences().appearance, Appearance::Automatic);
    window.slide("Scura dalle", 0.5);
    assert_eq!(window.preferences().dark_from.minutes() % 15, 0);
    window.slide("Scura dalle", 0.0);
    assert_eq!(window.preferences().dark_from.minutes(), 0);
    window.click(Role::Radio, "NOVA Deep Blue");
    window.click(Role::Radio, "Viola");
    window.click(Role::Switch, "Contrasto aumentato");
    window.click(Role::Switch, "Lettore dello schermo");
    window.slide("Dimensione del testo", 0.5);
    let percent = window.preferences().text_scale.percent();
    assert!(
        (101..200).contains(&percent) && percent.is_multiple_of(5),
        "{percent}"
    );
    window.slide("Dimensione del testo", 0.99);
    window.click(Role::Radio, "Ridotte");
    let expected = "tema-scuro = deep-blue\naspetto = automatico\nscuro-dalle = 00:00\ncolore = #8250df\n\
                    contrasto = aumentato\ntesto = 200%\nmovimento = ridotto\nlettore-schermo = acceso";
    assert_eq!(
        window.preferences(),
        Preferences::default().changed(expected).unwrap()
    );
    // Il servizio non riceve ciò che vale già.
    let changes = window.world.borrow().changes;
    window.click(Role::Radio, "Ridotte");
    assert_eq!(window.world.borrow().changes, changes);

    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.preferences(), Preferences::default());
}

#[test]
fn another_program_can_ask_for_a_page() {
    let mut window = Window::new(World::default());
    assert!(!window.settings.work());
    window.world.borrow_mut().page = Some(Page::Time);
    assert!(window.settings.work());
    assert_eq!(window.settings.page(), Page::Time);
    assert!(!window.settings.work());
}

#[test]
fn a_page_resets_only_its_own_choices() {
    let mut window = Window::new(World::default());
    window.click(Role::Radio, "Scura");
    window.click(Role::NavigationItem, "Scrivania");
    window.click(Role::Radio, "A sinistra");
    window.click(Role::Button, "Ripristina i valori iniziali");
    let expected = Preferences::default().changed("aspetto = scuro").unwrap();
    assert_eq!(window.preferences(), expected);
}

#[test]
fn window_buttons_can_move_to_the_right() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Scrivania");
    let left = "A sinistra del titolo";
    assert_eq!(window.node(Role::Radio, left).selected, Some(true));
    window.click(Role::Radio, "A destra del titolo");
    assert!(window.preferences().has_buttons_on_right);
    window.click(Role::Radio, left);
    assert_eq!(window.preferences(), Preferences::default());
}

#[test]
fn any_color_can_be_written() {
    let mut window = Window::new(World::default());
    let label = "Altro colore";
    window.click(Role::TextField, label);
    window.write("#12345");
    window.enter();
    assert!(window.node(Role::TextField, label).invalid);
    assert_eq!(window.preferences().accent, None);
    window.write("6");
    assert!(!window.node(Role::TextField, label).invalid);
    window.enter();
    let expected = Preferences::default().changed("colore = #123456").unwrap();
    assert_eq!(window.preferences(), expected);
}

#[test]
fn a_failed_change_goes_back_and_says_why() {
    let mut window = Window::new(World::default());
    let reason = "Il disco è pieno.";
    window.world.borrow_mut().fault = Some(reason);
    window.click(Role::Radio, "Scura");
    assert_eq!(window.settings.problem(), Some(reason));
    assert!(window.has(reason));
    assert_eq!(window.node(Role::Radio, "Chiara").selected, Some(true));
    window.world.borrow_mut().fault = None;
    window.click(Role::Radio, "Scura");
    assert_eq!(window.settings.problem(), None);
    assert_eq!(window.node(Role::Radio, "Scura").selected, Some(true));
}

#[test]
fn without_the_service_nothing_is_invented() {
    let mut window = Window::new(World {
        fault: Some("Non risponde."),
        ..World::default()
    });
    assert!(window.has("Le preferenze non sono disponibili."));
    assert!(window.nodes().iter().all(|node| node.role != Role::Radio));
    window.world.borrow_mut().fault = None;
    window.click(Role::Button, "Riprova");
    assert_eq!(window.node(Role::Radio, "Chiara").selected, Some(true));
}

#[test]
fn permissions_change_one_at_a_time() {
    let mut window = Window::new(World {
        applications: vec![
            entry("Agenda", &[]),
            entry(
                "Ricette",
                &[
                    (Resource::Network, Grant::Undecided),
                    (Resource::Microphone, Grant::Allowed),
                    (Resource::Screen, Grant::SessionOnly),
                ],
            ),
        ],
        ..World::default()
    });
    window.click(Role::NavigationItem, "Applicazioni e permessi");
    assert!(window.has("Non chiede permessi."));
    assert!(window.has("Serve a Ricette. Non hai ancora scelto."));
    window.click(Role::Switch, "Usare la rete");
    window.click(Role::Switch, "Ascoltare dal microfono");
    // Si concede solo quando l'applicazione lo chiede.
    window.click(Role::Switch, "Leggere lo schermo");
    let grants = |window: &Window| -> Vec<Grant> {
        let permissions = &window.settings.applications()[1].permissions;
        permissions
            .iter()
            .map(|permission| permission.grant)
            .collect()
    };
    assert_eq!(
        grants(&window),
        [Grant::Allowed, Grant::Denied, Grant::SessionOnly]
    );
    window.world.borrow_mut().fault = Some("Non salvata.");
    window.click(Role::Switch, "Usare la rete");
    assert_eq!(grants(&window)[0], Grant::Allowed);
    assert_eq!(window.settings.problem(), Some("Non salvata."));
}

fn events() -> impl Iterator<Item = (&'static str, &'static Event)> {
    let groups = EVENTS.iter();
    groups.flat_map(|group| group.events.iter().map(|event| (group.title, event)))
}

/// Gli eventi sono quelli del catalogo, con i nomi e i gruppi dell'elenco fornito con i suoni.
#[test]
fn every_sound_has_its_name_and_group() {
    let catalog = Catalog::parse(CATALOG).unwrap();
    let list = include_str!("../../../docs/audio/suoni/NOVA_SOUND_CATALOG.csv");
    for sound in catalog.sounds() {
        let mut found = events().filter(|(_, event)| event.id == sound.id);
        let (group, event) = found.next().unwrap();
        assert!(found.next().is_none(), "{} ripetuto", sound.id);
        let line = list
            .lines()
            .find(|line| line.contains(&format!("audio/{},", sound.file)))
            .unwrap();
        assert!(line.contains(group), "{line}: {group}");
        assert!(line.contains(event.name), "{line}: {}", event.name);
    }
    assert_eq!(events().count(), catalog.sounds().len());
}

fn open_sounds(world: World) -> Window {
    let mut window = Window::new(world);
    // Alta abbastanza da mostrare i 40 eventi.
    window.resize(860, 3000);
    window.click(Role::NavigationItem, "Suoni");
    window
}

#[test]
fn sounds_are_chosen_together_and_one_by_one() {
    let mut window = open_sounds(World::default());
    let radio = |window: &mut Window, name| window.node(Role::Radio, name).selected;
    let switch = |window: &mut Window, name| window.node(Role::Switch, name).toggled;
    assert_eq!(radio(&mut window, "Standard"), Some(true));
    assert_eq!(switch(&mut window, "Apertura finestra"), Some(Toggled::Off));
    window.click(Role::Radio, "Completo");
    assert_eq!(switch(&mut window, "Apertura finestra"), Some(Toggled::On));
    // Cambiare un evento passa al profilo personalizzato.
    window.click(Role::Switch, "Connessione di rete persa");
    assert_eq!(
        switch(&mut window, "Connessione di rete persa"),
        Some(Toggled::Off)
    );
    assert_eq!(radio(&mut window, "Personalizzato"), Some(true));
    window.slide("Suoni di sistema", 0.42);
    window.click(Role::Switch, "Silenzia i suoni di sistema");
    let mut expected = SoundPreferences::default();
    expected.select(Profile::Preset(Preset::Complete));
    let catalog = Catalog::parse(CATALOG).unwrap();
    let sound = catalog.find("rete.persa").unwrap();
    expected.set_enabled(sound, false).unwrap();
    expected.volume = Volume::new(50, true).unwrap();
    assert_eq!(window.world.borrow().sounds, expected);
    // Il servizio non riceve ciò che vale già.
    let changes = window.world.borrow().changes;
    window.slide("Suoni di sistema", 0.42);
    assert_eq!(window.world.borrow().changes, changes);
}

#[test]
fn the_computer_volume_is_separate_from_system_sounds() {
    let mut window = open_sounds(World::default());
    assert!(window.has("manca un'uscita audio"));
    window.world.borrow_mut().volume = Volume::new(80, false);
    window.click(Role::NavigationItem, "Scrivania");
    window.click(Role::NavigationItem, "Suoni");
    let sounds = window.world.borrow().sounds.clone();
    window.click(Role::Switch, "Silenzia tutto");
    assert_eq!(window.world.borrow().volume, Volume::new(80, true));
    window.slide("Tutto il computer", 0.42);
    let changed = window.world.borrow().volume.unwrap();
    assert!(changed.is_muted && changed.level() == 50);
    assert_eq!(window.world.borrow().sounds, sounds);
    // Se il servizio non risponde resta quello di prima, e si dice.
    window.world.borrow_mut().fault = Some("fermo");
    window.click(Role::Switch, "Silenzia tutto");
    assert!(window.has("Il volume non è cambiato"));
    assert_eq!(window.world.borrow().volume, Some(changed));
}

fn used_for(device: &mut Device, direction: Direction) -> &mut Use {
    match direction {
        Direction::Playback => &mut device.playback,
        Direction::Capture => &mut device.capture,
    }
}

const fn device(number: u32, playback: Use, capture: Use, is_removable: bool) -> Device {
    Device {
        number,
        playback,
        capture,
        is_removable,
        name: Name::EMPTY,
    }
}

#[test]
fn speakers_can_be_chosen_when_there_are_more_than_one() {
    let mut headphones = device(3, Use::Automatic, Use::Absent, true);
    headphones.name = Name::new("Cuffie da studio".chars());
    let devices = vec![
        headphones,
        device(1, Use::Available, Use::Absent, false),
        device(2, Use::Available, Use::Automatic, false),
    ];
    let mut window = open_sounds(World {
        devices,
        ..World::default()
    });
    assert!(window.has("Altoparlanti e cuffie"));
    assert!(window.has("Scelta automatica: Cuffie da studio"));
    // C'è un solo microfono: non c'è niente da scegliere.
    assert!(!window.has("Microfono"));
    window.click(Role::Radio, "Audio del computer (2)");
    let used = |window: &Window| {
        let world = window.world.borrow();
        let devices = world.devices.iter();
        devices.map(|device| device.playback).collect::<Vec<_>>()
    };
    let chosen = [Use::Available, Use::Available, Use::Chosen];
    assert_eq!(used(&window), chosen);
    assert_eq!(window.world.borrow().devices[2].capture, Use::Automatic);
    // Il dispositivo è stato tolto dopo aver disegnato la pagina.
    window.world.borrow_mut().devices.remove(0);
    window.click(Role::Radio, "Cuffie da studio");
    assert!(window.has("Il dispositivo non è cambiato"));
    assert!(!window.has("Cuffie da studio"));
    window.click(Role::Radio, "Scelta automatica");
    assert_eq!(used(&window), [Use::Automatic, Use::Available]);
    assert!(window.has("Scelta automatica: Audio del computer"));
    assert!(!window.has("Il dispositivo non è cambiato"));
}

#[test]
fn sounds_are_reset_only_after_a_confirmation() {
    let mut window = open_sounds(World::default());
    window.click(Role::Radio, "Minimal");
    let chosen = window.world.borrow().sounds.clone();
    window.click(Role::Button, "Ripristina i valori iniziali");
    window.click(Role::Button, "Annulla");
    assert_eq!(window.world.borrow().sounds, chosen);
    window.click(Role::Button, "Ripristina i valori iniziali");
    // Un'altra pagina annulla la richiesta.
    window.click(Role::NavigationItem, "Scrivania");
    window.click(Role::NavigationItem, "Suoni");
    assert!(!window.has("Vuoi perdere"));
    window.click(Role::Button, "Ripristina i valori iniziali");
    window.click(Role::Button, "Ripristina");
    assert_eq!(window.world.borrow().sounds, SoundPreferences::default());
}

#[test]
fn a_sound_that_cannot_be_heard_is_explained() {
    let mut window = open_sounds(World::default());
    window.click(Role::Button, "Ascolta: Spegnimento");
    assert_eq!(window.world.borrow().heard, ["alimentazione.spegnimento"]);
    assert_eq!(window.settings.problem(), None);
    for (outcome, reason) in [
        (Outcome::Unavailable, "manca un'uscita audio"),
        (Outcome::Disabled, "in silenzio"),
        (Outcome::Limited, "troppi suoni"),
    ] {
        window.world.borrow_mut().outcome = Some(outcome);
        window.click(Role::Button, "Ascolta: Spegnimento");
        assert!(window.has(reason), "{outcome:?}");
    }
}

#[test]
fn a_sound_is_replaced_with_a_chosen_file() {
    const LOST: &str = "Usa un tuo file: Connessione di rete persa";
    const BACK: &str = "Torna al suono originale: Connessione di rete persa";
    let mut window = open_sounds(World::default());
    let decide = |window: &mut Window, content: Option<&[u8]>| {
        window.world.borrow_mut().chosen = Some(content.map(|content| Chosen {
            name: "mio.wav".into(),
            content: content.into(),
        }));
        assert!(window.settings.work());
        window.view.invalidate();
    };
    window.click(Role::Button, LOST);
    let wanted = window.world.borrow().wanted.clone().unwrap();
    assert!(wanted.accepts("Campanello.WAV") && !wanted.accepts("lettera.txt"));
    assert_eq!(wanted.max_length() as usize, nova_system_sounds::MAX_FILE);
    // La finestra è una sola.
    window.click(Role::Button, "Usa un tuo file: Spegnimento");
    assert!(window.has("La finestra è già aperta."));

    // L'utente rinuncia, poi sceglie un file che non è un suono.
    decide(&mut window, None);
    assert!(window.world.borrow().files.is_empty());
    window.click(Role::Button, LOST);
    assert_eq!(window.settings.problem(), None);
    decide(&mut window, Some(b"testo"));
    assert_eq!(window.settings.problem(), Some(WRONG_SOUND));

    window.click(Role::Button, LOST);
    decide(&mut window, Some(b"RIFF..."));
    assert_eq!(window.settings.problem(), None);
    let expected = ("rete.persa".to_owned(), b"RIFF...".to_vec());
    assert_eq!(window.world.borrow().files, [expected]);
    window.click(Role::Button, BACK);
    assert_eq!(window.world.borrow().sounds.replaced().count(), 0);
    window.node(Role::Button, LOST);
}

#[test]
fn without_the_sound_service_the_page_says_so() {
    let mut window = open_sounds(World {
        fault: Some("Non risponde."),
        ..World::default()
    });
    assert!(window.has("I suoni di sistema non sono disponibili."));
    assert!(window.nodes().iter().all(|node| node.role != Role::Switch));
    window.world.borrow_mut().fault = None;
    window.click(Role::Button, "Riprova");
    assert_eq!(window.settings.problem(), None);
    assert_eq!(window.node(Role::Radio, "Standard").selected, Some(true));
}

#[test]
fn search_leads_to_the_right_page() {
    let mut window = Window::new(World::default());
    window.click(Role::TextField, "Cerca");
    window.write("PERMÉSSI rete");
    assert!(!window.has("Informazioni"));
    window.enter();
    assert_eq!(window.settings.page(), Page::Applications);
    // Cercando di nuovo si ricomincia.
    window.click(Role::TextField, "Cerca");
    window.write("versione");
    window.click(Role::NavigationItem, "Versione di NOVA OS");
    assert_eq!(window.settings.page(), Page::About);
    assert!(window.has("1.2.3"));
    window.click(Role::TextField, "Cerca");
    window.write("xyz");
    assert!(window.has("Nessuna impostazione trovata."));
}

/// Con il testo al 200% e la finestra più piccola ogni scelta resta raggiungibile.
#[test]
fn large_text_fits_in_the_smallest_window() {
    let mut window = connected(rusty_settings::Role::Administrator);
    let (width, height) = rusty_settings::MINIMUM;
    window.style("testo = 200%");
    window.resize(width, height);
    for page in [
        "Aspetto",
        "Suoni",
        "Scrivania",
        "Schermi ed energia",
        "Interazione e gesti",
        "Tastiera",
        "Applicazioni e permessi",
        "Rete",
        "VPN",
        "Account",
        "Data e ora",
        "Informazioni",
    ] {
        window.click(Role::NavigationItem, page);
        for node in window.nodes() {
            let right = node.bounds.x + node.bounds.width;
            assert!(
                right <= width as f32 + 0.5,
                "{page}: {} esce: {:?}",
                node.name,
                node.bounds
            );
        }
        // Un cursore ha tutta la riga per sé, quindi il suo nome si legge intero.
        for slider in window.nodes() {
            let least = 0.3 * width as f32;
            assert!(
                slider.role != Role::Slider || slider.bounds.width > least,
                "{page}: {} {:?}",
                slider.name,
                slider.bounds
            );
        }
    }
}

#[test]
fn the_cost_of_transparency_is_shown_with_its_effect() {
    let mut window = Window::new(World::default());
    assert!(!window.has("ogni immagine"));
    let cost = |with| TransparencyCost {
        without: Duration::from_micros(2_310),
        with: Duration::from_micros(with),
        limit: Duration::from_micros(3_472),
    };
    let measured = |window: &mut Window, cost| {
        window.settings.screens_changed(&[], cost);
        window.view.invalidate();
    };
    measured(&mut window, cost(3_080));
    assert!(window.has("richiede 3,1 ms invece di 2,3 ms: 0,8 ms in più."));
    assert!(window.has("Auto la accende perché non supera 3,5 ms"));
    measured(&mut window, cost(9_000));
    assert!(window.has("Auto la spegne perché supera 3,5 ms"));

    window.click(Role::Radio, "Accesa");
    assert_eq!(
        window.settings.preferences().unwrap().transparency,
        Transparency::On
    );
    assert!(window.has("6,7 ms in più.") && !window.has("Auto la"));
}

#[test]
fn every_screen_is_described() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Schermi ed energia");
    assert!(window.has("Le caratteristiche degli schermi non sono disponibili."));
    let screen = |index, (width, height), refresh, scale| ScreenInfo {
        index,
        size: Size::new(width, height).unwrap(),
        refresh,
        scale: Scale::new(scale).unwrap(),
    };
    let screens = [
        screen(0, (3840, 2160), 143_998, 150),
        screen(1, (1280, 800), 0, 100),
    ];
    let cost = TransparencyCost {
        without: Duration::from_millis(1),
        with: Duration::from_millis(2),
        limit: Duration::from_millis(3),
    };
    window.settings.screens_changed(&screens, cost);
    window.view.invalidate();
    for text in [
        "Schermo 1",
        "3840 × 2160",
        "144 Hz",
        "150%",
        "Schermo 2",
        "Non dichiarata",
    ] {
        assert!(window.has(text), "{text}");
    }
    window.click(Role::Radio, "125%");
    assert_eq!(window.preferences().zoom, 125);
    // Uno dei due è stato scollegato.
    window.settings.screens_changed(&screens[..1], cost);
    window.view.invalidate();
    assert!(!window.has("Schermo 2"));
}

#[test]
fn a_gesture_gets_another_operation() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    assert_eq!(window.node(Role::Radio, "Standard").selected, Some(true));
    window.click(Role::Button, "3 dita verso l'alto: Nessuna azione");
    window.click(Role::Radio, "Applicazioni");
    let up = Gestures::swipes().next().unwrap();
    assert_eq!(
        window.world.borrow().gestures.operation(up),
        Operation::Launcher
    );
    window.click(Role::Button, "Fatto");
    window.node(Role::Button, "3 dita verso l'alto: Applicazioni");
    // Un altro profilo toglie la modifica.
    window.click(Role::Radio, "Minimal");
    window.node(Role::Button, "3 dita verso l'alto: Nessuna azione");
    window.click(Role::Switch, "Solo gesti semplici");
    window.click(Role::Switch, "Scorrimento naturale");
    let button = window.node(Role::Button, "3 dita verso l'alto: Nessuna azione");
    assert!(button.disabled);
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.world.borrow().gestures, Gestures::default());
}

#[test]
fn a_gesture_differs_in_one_application() {
    let mut window = Window::new(World {
        applications: vec![entry("Agenda", &[]), entry("Ricette", &[])],
        ..World::default()
    });
    let up = Gestures::swipes().next().unwrap();
    window.click(Role::NavigationItem, "Interazione e gesti");
    window.click(Role::Button, "Scegli un'applicazione…");
    window.click(Role::Button, "Indietro");
    window.click(Role::Button, "Scegli un'applicazione…");
    window.click(Role::Button, "Ricette");
    window.click(
        Role::Button,
        "3 dita verso l'alto: come altrove (Nessuna azione)",
    );
    let elsewhere = "Come altrove (Nessuna azione)";
    assert_eq!(window.node(Role::Radio, elsewhere).selected, Some(true));
    window.click(Role::Radio, "Applicazioni");
    let own = |window: &Window| {
        let name = &window.settings.applications()[1].name;
        window.world.borrow().gestures.own_operation(name, up)
    };
    assert_eq!(own(&window), Some(Operation::Launcher));
    assert_eq!(
        window.world.borrow().gestures.operation(up),
        Operation::Nothing
    );
    window.click(Role::Radio, elsewhere);
    assert_eq!(own(&window), None);
    window.click(Role::Radio, "Notifiche");
    window.click(Role::Button, "Fatto");
    window.node(Role::Button, "3 dita verso l'alto: Notifiche");
    window.click(Role::Button, "Fatto");

    // Un profilo salvato dice anche in quale applicazione cambierebbe qualcosa.
    window.click(Role::Button, "Profili salvati");
    window.fill(&[("Nome del profilo", "ricette")]);
    window.click(Role::Button, "Salva");
    window.click(Role::Button, "Fatto");
    window.click(Role::Button, "Ricette: 1 gesto");
    window.click(Role::Button, "Tutti come altrove");
    assert_eq!(own(&window), None);
    window.click(Role::Button, "Fatto");
    window.click(Role::Button, "Profili salvati");
    window.click(Role::Button, "ricette");
    let change = "3 dita verso l'alto in Ricette: Notifiche. Adesso: come altrove.";
    assert!(window.has(change));
    window.click(Role::Button, "Usa questo profilo");
    assert_eq!(own(&window), Some(Operation::Notifications));

    // Senza l'applicazione il gesto resta, e si può togliere.
    window.world.borrow_mut().applications.pop();
    window.click(Role::NavigationItem, "Applicazioni e permessi");
    window.click(Role::NavigationItem, "Interazione e gesti");
    let name = window.world.borrow().gestures.applications()[0]
        .0
        .to_owned();
    window.click(Role::Button, &format!("{name}, non installata: 1 gesto"));
    window.click(Role::Button, "Tutti come altrove");
    assert_eq!(window.world.borrow().gestures, Gestures::default());
}

#[test]
fn a_saved_profile_shows_its_changes_before_being_used() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    window.click(Role::Button, "3 dita verso l'alto: Nessuna azione");
    window.click(Role::Radio, "Applicazioni");
    window.click(Role::Button, "Fatto");
    window.click(Role::Button, "Profili salvati");
    assert!(window.has("Non ne hai ancora."));

    window.fill(&[("Nome del profilo", "ufficio/1")]);
    window.click(Role::Button, "Salva");
    assert!(window.world.borrow().profiles.is_empty());
    window.click(Role::TextField, "Nome del profilo");
    for _ in 0..12 {
        window.press(0x2a);
    }
    window.write("ufficio 1");
    window.click(Role::Button, "Salva");
    assert!(window.has("Il profilo è salvato."));
    window.click(Role::Button, "ufficio 1");
    assert!(window.has("È uguale alle scelte di adesso."));
    assert!(window.node(Role::Button, "Usa questo profilo").disabled);
    window.click(Role::Button, "Annulla");
    window.click(Role::Button, "Fatto");

    window.click(Role::Radio, "macOS-like");
    window.click(Role::Slider, "Durata delle pressioni");
    let assistance = window.world.borrow().gestures.assistance();
    window.click(Role::Button, "Profili salvati");
    window.click(Role::Button, "ufficio 1");
    for text in [
        "Profilo di partenza: Standard. Adesso: macOS-like.",
        "Scorrimento naturale: spento. Adesso: acceso.",
        "3 dita verso l'alto: Applicazioni. Adesso: Nessuna azione.",
    ] {
        assert!(window.has(text), "{text}");
    }
    // Guardarlo non cambia nulla.
    assert!(window.world.borrow().gestures.natural_scroll());
    window.click(Role::Button, "Usa questo profilo");
    assert_eq!(window.node(Role::Radio, "Standard").selected, Some(true));
    window.node(Role::Button, "3 dita verso l'alto: Applicazioni");
    assert_eq!(window.world.borrow().gestures.assistance(), assistance);
}

#[test]
fn an_altered_profile_cannot_be_used() {
    let text = "versione = 1\nprofilo = standard\ngesto = swipe:3:su spegni-tutto\n";
    let mut window = Window::new(World {
        profiles: vec![("ricevuto".into(), text.into())],
        ..World::default()
    });
    window.click(Role::NavigationItem, "Interazione e gesti");
    window.click(Role::Button, "Profili salvati");
    window.click(Role::Button, "ricevuto");
    assert!(window.has("Non si può usare. La riga 3 non è valida."));
    assert!(window.node(Role::Button, "Usa questo profilo").disabled);
}

#[test]
fn profiles_are_files_that_are_never_replaced() {
    let folder = std::env::temp_dir().join(format!("nova-profili-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let text = Gestures::default().to_profile();
    save_profile(&folder, "casa", &text).unwrap();
    save_profile(&folder, "Altro", &text).unwrap();
    assert!(save_profile(&folder, "casa", "").is_err());
    assert_eq!(read_profile(&folder, "casa").as_ref(), Ok(&text));
    // Ciò che non è un profilo, e una scrittura interrotta.
    fs::write(folder.join("foto.png"), "").unwrap();
    fs::write(folder.join(".rustyfiles-incompleto-profilo"), "").unwrap();
    fs::create_dir(folder.join("cartella.txt")).unwrap();
    assert_eq!(
        list_profiles(&folder),
        Ok(vec!["Altro".into(), "casa".into()])
    );
    fs::write(folder.join("lungo.txt"), "a".repeat(5000)).unwrap();
    assert!(read_profile(&folder, "lungo").is_err());
    fs::write(folder.join("dati.txt"), [0xff, 0xfe]).unwrap();
    assert!(read_profile(&folder, "dati").is_err());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_long_press_gets_another_operation_and_time() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    window.click(Role::Button, "Pressione prolungata: Modifica disposizione");
    window.click(Role::Radio, "Controlli rapidi");
    window.click(Role::Button, "Fatto");
    let slider = window.node(Role::Slider, "Tempo della pressione");
    assert_eq!(slider.value.as_deref(), Some("3,00 s"));
    window.click(Role::Slider, "Tempo della pressione");
    let (operation, time) = window.world.borrow().gestures.presses().next().unwrap();
    assert_eq!(operation, Operation::QuickControls);
    assert!(time > 3000 && time.is_multiple_of(500), "{time}");
    window.click(Role::Button, "Pressione prolungata: Controlli rapidi");
    window.click(Role::Radio, "Nessuna azione");
    window.click(Role::Button, "Fatto");
    assert!(window.node(Role::Slider, "Tempo della pressione").disabled);
    assert_eq!(window.world.borrow().gestures.presses().next(), None);

    assert!(window.node(Role::Slider, "Tempo in più").disabled);
    window.click(Role::Button, "Continuando a premere: Nessuna azione");
    window.click(Role::Radio, "Notifiche");
    window.click(Role::Button, "Fatto");
    window.slide("Tempo in più", 0.0);
    let presses: Vec<_> = window.world.borrow().gestures.presses().collect();
    assert_eq!(presses, [(Operation::Notifications, time + 500)]);
}

#[test]
fn times_and_movements_can_be_eased_and_tried() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    for label in ["Durata delle pressioni", "Movimento tollerato"] {
        let slider = window.node(Role::Slider, label);
        assert_eq!(slider.value.as_deref(), Some("100%"));
        window.click(Role::Slider, label);
    }
    let assistance = window.world.borrow().gestures.assistance();
    assert!(assistance.time_percent > 200 && assistance.time_percent.is_multiple_of(25));
    assert_eq!(assistance.time_percent, assistance.movement_percent);

    assert!(window.has("Provalo qui."));
    let field = window.node(Role::TextField, "Prova del doppio clic").bounds;
    for _ in 0..2 {
        window.click_at(field.x + 20.0, field.y + field.height / 2.0);
    }
    assert!(window.has("Hai scelto «Fai»."));
    // Il testo non si può cambiare.
    window.send(EventKind::Text('a'));
    assert!(window.has("Hai scelto «Fai»."));
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.world.borrow().gestures, Gestures::default());
}

#[test]
fn operations_reached_only_with_a_gesture_are_reported() {
    let gestures = Gestures::default();
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    // Nel profilo Standard ogni operazione ha anche un tasto.
    assert!(gestures.engine().unwrap().profile().warnings().is_empty());
    let nodes = window.nodes();
    assert!(
        !nodes
            .iter()
            .any(|node| node.name.contains("solo con un gesto"))
    );
}

const OLD: &str = "Password attuale";
const NEW: &str = "Password nuova";
const AGAIN: &str = "Ripeti la password nuova";
const CHANGE: &str = "Cambia password";

fn account(role: rusty_settings::Role) -> Window {
    let user = User {
        name: "mario".into(),
        role,
    };
    let mut window = Window::new(World {
        user: Some(user),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Account");
    window
}

impl Window {
    fn fill(&mut self, fields: &[(&str, &str)]) {
        for (name, text) in fields {
            self.click(Role::TextField, name);
            self.write(text);
        }
    }

    fn answer(&mut self, answer: Result<(), Refusal>) {
        assert!(self.settings.pause().is_some());
        assert!(!self.settings.work(), "nessuna risposta");
        self.world.borrow_mut().answer = Some(answer);
        assert!(self.settings.work());
    }

    fn asked(&self) -> Option<(String, String)> {
        self.world.borrow_mut().asked.take()
    }
}

#[test]
fn the_password_changes_only_with_the_current_one() {
    let mut window = account(rusty_settings::Role::Administrator);
    assert!(window.has("mario") && window.has("Amministratore"));
    assert_eq!(window.settings.pause(), None);
    // Ciò che manca si dice senza disturbare il servizio.
    window.click(Role::Button, CHANGE);
    window.fill(&[(OLD, "vecchia password"), (NEW, "vecchia password")]);
    window.click(Role::Button, CHANGE);
    window.fill(&[(NEW, " due"), (AGAIN, "altra")]);
    window.click(Role::Button, CHANGE);
    assert_eq!(window.asked(), None);

    window.fill(&[(AGAIN, "")]);
    for _ in 0.."altra".len() {
        window.press(0x2A);
    }
    window.write("vecchia password due");
    window.enter();
    let expected = ("vecchia password", "vecchia password due");
    assert_eq!(window.asked(), Some((expected.0.into(), expected.1.into())));
    // Finché non arriva la risposta non parte un'altra richiesta.
    window.enter();
    assert_eq!(window.asked(), None);
    window.answer(Err(Refusal::Wrong));

    // Resta da riscrivere solo la password errata, dove si trova già il cursore.
    window.write("quella giusta");
    window.enter();
    let expected = ("quella giusta", "vecchia password due");
    assert_eq!(window.asked(), Some((expected.0.into(), expected.1.into())));
    window.answer(Ok(()));
    assert!(window.has("La password è cambiata"));
    // I campi sono di nuovo vuoti.
    window.click(Role::Button, CHANGE);
    assert_eq!(window.asked(), None);
}

#[test]
fn too_many_attempts_must_wait() {
    let mut window = account(rusty_settings::Role::Standard);
    window.fill(&[(OLD, "sbagliata"), (NEW, "una nuova"), (AGAIN, "una nuova")]);
    window.enter();
    assert!(window.asked().is_some());
    window.answer(Err(Refusal::Blocked(1)));
    window.write("ancora");
    window.enter();
    assert_eq!(window.asked(), None);
    // Cambiare pagina non toglie l'attesa.
    window.click(Role::NavigationItem, "Informazioni");
    window.click(Role::NavigationItem, "Account");
    assert!(window.settings.pause().is_some());
    std::thread::sleep(Duration::from_millis(1100));
    assert!(window.settings.work());
    assert_eq!(window.settings.pause(), None);
}

#[test]
fn passwords_are_forgotten_and_guests_have_none() {
    let mut window = account(rusty_settings::Role::Standard);
    window.fill(&[(OLD, "gatto"), (NEW, "canarino"), (AGAIN, "canarino")]);
    let texts = format!("{:?}", window.nodes());
    assert!(!texts.contains("gatto") && !texts.contains("canarino"));
    window.click(Role::NavigationItem, "Informazioni");
    window.click(Role::NavigationItem, "Account");
    window.click(Role::Button, CHANGE);
    assert_eq!(window.asked(), None);

    let mut window = account(rusty_settings::Role::Guest);
    assert!(window.has("Ospite") && !window.has(CHANGE));

    let mut window = Window::new(World {
        fault: Some("Il servizio degli utenti non risponde."),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Account");
    assert!(window.has("non è disponibile") && !window.has(CHANGE));
}

fn person(name: &str, role: rusty_settings::Role) -> User {
    User {
        name: name.into(),
        role,
    }
}

/// Pagina di mario, che può già gestire gli altri utenti.
fn managing() -> Window {
    use rusty_settings::Role::{Administrator, Standard};
    let mut window = account(Administrator);
    assert!(!window.has("anna"));
    window.fill(&[("La tua password", "quella di mario")]);
    window.enter();
    let expected = ("amministra".into(), "quella di mario".into());
    assert_eq!(window.asked(), Some(expected));
    let users = vec![person("mario", Administrator), person("anna", Standard)];
    window.world.borrow_mut().users = Some(users);
    window.answer(Ok(()));
    assert!(!window.has("La tua password"));
    window
}

#[test]
fn an_administrator_creates_users() {
    let mut window = managing();
    window.click(Role::Button, "Crea un utente…");
    window.click(Role::Button, "Crea");
    assert_eq!(window.asked(), None);
    window.fill(&[
        ("Nome", "luca"),
        ("Password", "montagna alta"),
        ("Ripeti la password", "montagna bassa"),
    ]);
    window.enter();
    assert_eq!(window.asked(), None);
    window.click(Role::Button, "Annulla");

    window.click(Role::Button, "Crea un utente…");
    window.fill(&[
        ("Nome", "luca"),
        ("Password", "montagna alta"),
        ("Ripeti la password", "montagna alta"),
    ]);
    window.click(Role::Switch, "Amministratore");
    window.click(Role::Button, "Crea");
    let expected = ("crea luca Administrator".into(), "montagna alta".into());
    assert_eq!(window.asked(), Some(expected));
    window.answer(Err(Refusal::Exists));
    assert!(window.has("Nuovo utente"));
    window.click(Role::Button, "Crea");
    window.asked().unwrap();
    let luca = person("luca", rusty_settings::Role::Administrator);
    window.world.borrow_mut().users.as_mut().unwrap().push(luca);
    window.answer(Ok(()));
    assert!(window.has("luca") && !window.has("Nuovo utente"));
}

#[test]
fn an_administrator_can_install_without_the_password() {
    let mut window = account(rusty_settings::Role::Administrator);
    let switch = "Chiedi la password per installare da RustyStore";
    window.click(Role::Switch, switch);
    window.click(Role::Button, "Non chiedere");
    assert_eq!(window.asked(), None);
    window.fill(&[("La tua password", "sbagliata")]);
    window.enter();
    let expected = ("amministra".into(), "sbagliata".into());
    assert_eq!(window.asked(), Some(expected));
    window.answer(Err(Refusal::Wrong));
    assert!(window.has("Installare senza password?"));
    assert!(window.has("riscrivi la tua password"));
    window.fill(&[("La tua password", "quella di mario")]);
    window.enter();
    window.asked().unwrap();
    window.world.borrow_mut().users = Some(Vec::new());
    window.answer(Ok(()));
    assert_eq!(window.asked(), Some(("chiedi".into(), "false".into())));
    window.answer(Ok(()));
    assert!(!window.has("Installare senza password?"));
    assert!(window.has("si installa senza password"));

    window.click(Role::Switch, switch);
    assert!(window.has("Chiedere la password?"));
    window.click(Role::Button, "Annulla");
    assert!(window.has("si installa senza password"));

    let mut window = account(rusty_settings::Role::Standard);
    assert!(!window.has(switch));
}

#[test]
fn an_administrator_manages_one_user_at_a_time() {
    let mut window = managing();
    // Senza una scelta non c'è nulla da fare, e su sé stessi non si agisce da qui.
    assert!(!window.has("Elimina…"));
    let nodes = window.nodes();
    let list = nodes.iter().filter(|node| node.role == Role::ListItem);
    assert_eq!(list.count(), 1);
    window.click(Role::ListItem, "anna");
    window.click(Role::Button, "Rendi amministratore");
    let expected = ("ruolo anna".into(), "Administrator".into());
    assert_eq!(window.asked(), Some(expected));
    window.answer(Ok(()));

    window.click(Role::Button, "Nuova password…");
    window.fill(&[
        ("Password nuova", "stelle di notte"),
        ("Ripeti la password", "stelle di notte"),
    ]);
    window.enter();
    let expected = ("sostituisci anna".into(), "stelle di notte".into());
    assert_eq!(window.asked(), Some(expected));
    window.answer(Ok(()));

    // Invio da solo non elimina.
    window.click(Role::Button, "Elimina…");
    window.enter();
    assert!(!window.has("Eliminare «anna»?"));
    assert_eq!(window.asked(), None);
    window.click(Role::Button, "Elimina…");
    window.click(Role::Button, "Elimina");
    assert_eq!(window.asked(), Some(("elimina".into(), "anna".into())));
    // Nel frattempo il permesso è scaduto: si ricomincia dalla password.
    window.answer(Err(Refusal::Expired));
    assert!(window.has("La tua password") && !window.has("anna"));
}

#[test]
fn only_administrators_see_other_users() {
    let mut window = account(rusty_settings::Role::Standard);
    assert!(!window.has("Altri utenti"));
}

const ROUTER: Router = Router([0x52, 0x55, 10, 0, 2, 2]);

/// Un computer collegato, con un'applicazione che usa la rete e una regola che questa pagina non sa creare.
fn connected(role: rusty_settings::Role) -> Window {
    let mut firewall = Firewall::default();
    let rule = Rule::parse("* ingresso pubblica udp 192.0.2.0/24 80-443").unwrap();
    firewall.add(rule, false).unwrap();
    let mut window = Window::new(World {
        applications: vec![
            entry("Appunti", &[(Resource::Notifications, Grant::Allowed)]),
            entry("Ricette", &[(Resource::Network, Grant::Allowed)]),
        ],
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        connection: Connection {
            status: Some(Status {
                is_connected: true,
                address: Some(([10, 0, 2, 15].into(), 24)),
                router: Some([10, 0, 2, 2].into()),
                router_card: Some(ROUTER.0),
                names: NamesState::default(),
                ..Status::default()
            }),
            firewall: Some(firewall),
        },
        ..World::default()
    });
    window.click(Role::NavigationItem, "Rete");
    window
}

fn unlock(window: &mut Window, answer: Result<(), Refusal>) {
    window.click(Role::TextField, "La tua password");
    window.write("cavallo");
    window.enter();
    let asked = window.world.borrow_mut().asked.take();
    assert_eq!(asked, Some(("amministra".into(), "cavallo".into())));
    window.world.borrow_mut().answer = Some(answer);
    assert!(window.settings.work());
    window.view.invalidate();
}

#[test]
fn an_administrator_protects_the_network() {
    let mut window = connected(rusty_settings::Role::Administrator);
    for text in ["Collegata", "10.0.2.15/24", "10.0.2.2"] {
        assert!(window.has(text), "{text}");
    }
    assert!(!window.has("Blocca Appunti"));
    assert!(window.has("Tutto il computer"));
    assert!(window.has(
        "Non può essere raggiunta nelle reti pubbliche, indirizzi 192.0.2.0/24, porte da 80 a 443, solo UDP. Fino al \
         prossimo avvio."
    ));
    // Senza password non cambia nulla.
    window.click(Role::Radio, "Privata");
    window.click(Role::Switch, "Blocca Ricette");
    let firewall = |window: &Window| window.world.borrow().connection.firewall.clone().unwrap();
    assert_eq!(firewall(&window).place(Some(ROUTER)), Place::Public);
    assert_eq!(firewall(&window).rules().len(), 1);
    unlock(&mut window, Err(Refusal::Wrong));
    let field = window.node(Role::TextField, "La tua password");
    assert_eq!(field.description.as_deref(), Some("Password errata"));
    unlock(&mut window, Ok(()));
    assert!(!window.has("La tua password"));

    window.click(Role::Radio, "Privata");
    assert_eq!(firewall(&window).place(Some(ROUTER)), Place::Private);
    window.click(Role::Switch, "Blocca Ricette");
    let rule = Rule::parse("standard/ricette uscita * * * *").unwrap();
    assert_eq!(firewall(&window).rules()[1], (rule, true));
    let switch = window.node(Role::Switch, "Blocca Ricette");
    assert_eq!(switch.toggled, Some(Toggled::On));
    window.click(Role::Switch, "Blocca Ricette");
    window.click(Role::Button, "Togli");
    assert!(firewall(&window).rules().is_empty());
    assert!(!window.has("Altri blocchi"));

    window.world.borrow_mut().refusal = Some(Refusal::Expired);
    window.click(Role::Radio, "Pubblica");
    let field = window.node(Role::TextField, "La tua password");
    assert!(field.invalid);
    assert_eq!(firewall(&window).place(Some(ROUTER)), Place::Private);
}

#[test]
fn an_administrator_chooses_who_translates_the_names() {
    const SERVER: &str = "Indirizzo e nome del server, come 9.9.9.9 dns.esempio.it";
    let mut window = connected(rusty_settings::Role::Administrator);
    let names = |window: &Window| {
        let world = window.world.borrow();
        let firewall = world.connection.firewall.as_ref().unwrap();
        firewall.names().map(ToString::to_string)
    };
    assert!(window.has("Spenti"));
    assert!(!window.has("Cifra i nomi"));
    unlock(&mut window, Ok(()));
    for wrong in ["", "9.9.9.9", "dns.esempio.it", "9.9.9.9 locale"] {
        fill(&mut window, SERVER, wrong);
        window.click(Role::Button, "Cifra i nomi");
        assert!(window.node(Role::TextField, SERVER).invalid, "{wrong}");
        assert_eq!(names(&window), None);
        for _ in wrong.chars() {
            window.press(0x2a);
        }
    }
    fill(&mut window, SERVER, " 9.9.9.9 Dns.Esempio.it");
    window.enter();
    assert_eq!(names(&window).as_deref(), Some("9.9.9.9 dns.esempio.it"));
    for (state, text) in [
        (NamesState::Waiting, "Mi sto collegando"),
        (NamesState::Ready, "non vede quali siti cerchi"),
        (NamesState::Unreachable, "nessun nome esce in chiaro"),
        (NamesState::Certificate, "non dimostra di essere"),
        (NamesState::Date, "Regolala in Data e ora"),
        (NamesState::Server, "Scegline un altro"),
    ] {
        if let Some(status) = &mut window.world.borrow_mut().connection.status {
            status.names = state;
        }
        std::thread::sleep(window.settings.pause().unwrap());
        window.settings.work();
        window.view.invalidate();
        assert!(window.has(text), "{text}");
    }
    window.click(Role::Button, "Spegni");
    assert_eq!(names(&window), None);
}

#[test]
fn others_only_look_at_the_network() {
    let mut window = connected(rusty_settings::Role::Standard);
    assert!(window.has("Solo un amministratore può cambiare queste scelte."));
    assert!(!window.has("La tua password"));
    window.click(Role::Radio, "Privata");
    window.click(Role::Button, "Togli");
    let firewall = window.world.borrow().connection.firewall.clone().unwrap();
    assert_eq!(firewall.rules().len(), 1);
    assert_eq!(firewall.place(Some(ROUTER)), Place::Public);
}

#[test]
fn an_open_page_follows_the_cable() {
    let mut window = connected(rusty_settings::Role::Standard);
    let pause = window.settings.pause().unwrap();
    assert!(pause > Duration::ZERO && pause <= Duration::from_secs(2));
    window.world.borrow_mut().connection.status = Some(Status::default());
    std::thread::sleep(pause);
    assert!(window.settings.work());
    window.view.invalidate();
    assert!(window.has("Cavo scollegato"));
    // Senza router la rete è pubblica e non si può scegliere altro.
    assert!(window.has("Finché non si riconosce il router, la rete resta pubblica."));
    window.world.borrow_mut().connection = Connection::default();
    window.click(Role::NavigationItem, "Aspetto");
    assert_eq!(window.settings.pause(), None);
    window.click(Role::NavigationItem, "Rete");
    assert!(window.has("Non c'è una scheda di rete utilizzabile"));
    assert!(window.has("Il servizio che protegge la rete non risponde."));
}

/// Una configurazione che NOVA OS non applica per intero.
fn summary() -> Summary {
    Summary {
        server: "vpn.example:51820".into(),
        addresses: vec!["10.9.0.2/32".into()],
        networks: (0..6).map(|index| format!("10.{index}.0.0/16")).collect(),
        name_servers: vec!["10.9.0.1".into()],
        is_exclusive: false,
        keepalive: Some(25),
        ignored: vec!["PostUp".into()],
    }
}

fn private(role: rusty_settings::Role, names: &[&str]) -> Window {
    let entries = (1..).zip(names).map(|(id, name)| SavedVpn {
        id,
        name: (*name).into(),
    });
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        vpns: Some(Vpns {
            entries: entries.collect(),
            ..Vpns::default()
        }),
        ..World::default()
    });
    window.click(Role::NavigationItem, "VPN");
    window
}

/// L'utente sceglie un file, o rinuncia.
fn give(window: &mut Window, content: Option<&[u8]>) {
    window.click(Role::Button, "Scegli il file");
    let wanted = window.world.borrow().wanted.clone().unwrap();
    assert!(wanted.accepts("casa.conf") && !wanted.accepts("casa.txt"));
    window.world.borrow_mut().chosen = Some(content.map(|content| Chosen {
        name: "Casa.conf".into(),
        content: content.into(),
    }));
    assert!(window.settings.work());
    window.view.invalidate();
}

#[test]
fn an_administrator_adds_a_vpn() {
    let mut window = private(rusty_settings::Role::Administrator, &[]);
    assert!(window.has("Nessuna in uso"));
    assert!(!window.has("Le tue VPN"));
    give(&mut window, None);
    assert!(window.has("Aggiungi una VPN"));
    give(&mut window, Some(b"altro"));
    assert!(window.has("Questo file non va bene: c'è un errore alla riga 3."));
    give(&mut window, Some(b"[Interface]"));
    for text in [
        "vpn.example:51820",
        "10.9.0.2/32",
        "10.0.0.0/16, 10.1.0.0/16, 10.2.0.0/16, 10.3.0.0/16 e altri 2",
        "10.9.0.1",
        "Uno ogni 25 secondi",
        "Il file contiene voci che NOVA OS non applica: PostUp. Nessun comando viene eseguito.",
    ] {
        assert!(window.has(text), "{text}");
    }
    // Il nome viene dal file. Senza password non si aggiunge nulla.
    assert!(window.node(Role::Button, "Aggiungi").disabled);
    unlock(&mut window, Ok(()));
    window.world.borrow_mut().vpn_error = Some(VpnError::Expired);
    window.click(Role::Button, "Aggiungi");
    assert!(window.node(Role::TextField, "La tua password").invalid);
    window.world.borrow_mut().vpn_error = None;
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Aggiungi");
    let vpns = window.world.borrow().vpns.clone().unwrap();
    assert_eq!(vpns.entries[0].name, "Casa");
    // Aggiungere non collega.
    assert_eq!(window.world.borrow().vpn_changes, []);
    assert!(window.has("Le tue VPN"));

    // Lo stesso nome due volte non va bene.
    give(&mut window, Some(b"[Interface]"));
    window.click(Role::Button, "Aggiungi");
    let field = window.node(Role::TextField, "Nome");
    let problem = "Questo nome è già usato, o non è valido";
    assert_eq!(field.description.as_deref(), Some(problem));
    // Il servizio è ripartito e non ricorda più il file.
    window.world.borrow_mut().vpn_error = Some(VpnError::Refused(VpnFailure::Request));
    window.click(Role::Button, "Aggiungi");
    assert!(window.has("La VPN non è stata aggiunta. Scegli di nuovo il file."));
    assert!(window.has("Scegli il file"));
}

#[test]
fn a_vpn_connects_and_is_removed_only_after_confirmation() {
    let mut window = private(rusty_settings::Role::Standard, &["Casa", "Ufficio"]);
    assert!(window.has("Solo un amministratore può aggiungere una VPN."));
    assert!(!window.has("Scegli il file"));
    window.click(Role::Button, "Collega");
    assert!(window.has("Casa: collegata"));
    assert!(window.has("Tutto il traffico passa dalla VPN. Se si interrompe, la rete si ferma."));
    // Quella in uso non si elimina, e un'altra deve attendere.
    assert!(window.node(Role::Button, "Elimina").disabled);
    assert!(window.node(Role::Button, "Collega").disabled);

    window.world.borrow_mut().vpns.as_mut().unwrap().state.phase = Phase::Silent;
    std::thread::sleep(window.settings.pause().unwrap());
    assert!(window.settings.work());
    window.view.invalidate();
    assert!(window.has("Casa: il server non risponde"));
    window.click(Role::Button, "Scollega");
    assert!(window.has("Nessuna in uso"));

    window.click(Role::Button, "Elimina");
    window.click(Role::Button, "Annulla");
    assert_eq!(
        window.world.borrow().vpns.as_ref().unwrap().entries.len(),
        2
    );
    window.click(Role::Button, "Elimina");
    window.click(Role::Button, "Elimina la VPN");
    assert_eq!(
        window.world.borrow().vpn_changes,
        [
            VpnChange::Connect(1),
            VpnChange::Disconnect,
            VpnChange::Remove(1)
        ]
    );
    assert!(!window.has("Casa"));

    window.world.borrow_mut().vpn_error = Some(VpnError::Refused(VpnFailure::NoNetwork));
    window.click(Role::Button, "Collega");
    assert!(window.has("La rete non permette di raggiungere il server."));
}

#[test]
fn a_failed_vpn_says_why_and_a_guest_has_none() {
    let mut window = private(rusty_settings::Role::Standard, &["Casa"]);
    {
        let mut world = window.world.borrow_mut();
        let state = &mut world.vpns.as_mut().unwrap().state;
        state.active = Some(1);
        state.failure = Some(VpnFailure::ServerName);
    }
    window.click(Role::NavigationItem, "VPN");
    assert!(window.has(
        "Casa non si è collegata. Il nome del server non si trova. Controlla la rete e riprova."
    ));
    let mut window = private(rusty_settings::Role::Guest, &[]);
    window.world.borrow_mut().vpns = None;
    window.click(Role::NavigationItem, "VPN");
    assert!(window.has("Un ospite non può usare le VPN."));
}

fn near(ssid: &str, signal: i8, security: Security) -> NearNetwork {
    NearNetwork {
        ssid: ssid.into(),
        signal,
        security,
    }
}

fn wireless(role: rusty_settings::Role, wifi: Option<Wifi>) -> Window {
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        wifi,
        ..World::default()
    });
    window.click(Role::NavigationItem, "Wi-Fi");
    window
}

/// Una rete conservata, con il proprio indirizzo o con quello della scheda.
fn stored(name: &str, is_card: bool) -> SavedNetwork {
    SavedNetwork {
        ssid: name.into(),
        address: Some(if is_card {
            [0x52, 0x54, 0, 0xab, 0xcd, 1]
        } else {
            [2, 0, 0, 0, 0, 0x1f]
        }),
        is_card,
    }
}

#[test]
fn a_saved_network_can_see_the_address_of_the_card() {
    let mut empty = stored("Nuova", false);
    empty.address = None;
    let wifi = Wifi {
        phase: WifiPhase::Idle,
        failure: None,
        is_searching: false,
        ssid: Vec::new(),
        networks: Vec::new(),
        saved: vec![stored("Casa", false), empty],
    };
    let mut window = wireless(rusty_settings::Role::Standard, Some(wifi));
    assert!(window.has("Indirizzo 02:00:00:00:00:1F"));
    assert!(window.has("Indirizzo non ancora scelto"));
    let label = "Usa l'indirizzo della scheda per Casa";
    window.click(Role::Switch, label);
    assert!(window.has("Indirizzo 52:54:00:AB:CD:01"));
    window.click(Role::Switch, label);
    assert!(window.has("Indirizzo 02:00:00:00:00:1F"));
    assert_eq!(
        window.world.borrow().wifi_changes,
        ["indirizzo Casa true", "indirizzo Casa false"]
    );
}

fn refresh(window: &mut Window) {
    std::thread::sleep(window.settings.pause().unwrap());
    window.settings.work();
    window.view.invalidate();
}

#[test]
fn a_wireless_network_is_chosen_with_its_password() {
    let wifi = Wifi {
        phase: WifiPhase::Idle,
        failure: None,
        is_searching: false,
        ssid: Vec::new(),
        networks: vec![
            near("Casa", -40, Security::Wpa3),
            near("Ufficio", -70, Security::Wpa2),
            near("Bar", -80, Security::Open),
            near("Vecchia", -80, Security::Obsolete),
            near("", -80, Security::Wpa2),
        ],
        saved: vec![stored("Ufficio", false)],
    };
    let mut window = wireless(rusty_settings::Role::Standard, Some(wifi));
    for text in [
        "Nessuna rete in uso",
        "Protetta con WPA3, segnale forte",
        "Protetta con WPA2, segnale medio",
        "Aperta, senza password, segnale debole",
        "Protezione superata: non si può usare, segnale debole",
        "C'è anche una rete che nasconde il proprio nome.",
        "Reti conservate",
    ] {
        assert!(window.has(text), "{text}");
    }

    // La prima è nuova: serve la password.
    window.click(Role::Button, "Collega");
    assert!(window.has("Collega a Casa"));
    window.fill(&[("Password della rete", "corta")]);
    window.click(Role::Button, "Collega");
    assert!(window.node(Role::TextField, "Password della rete").invalid);
    window.fill(&[("Password della rete", " e lunga")]);
    window.click(Role::Button, "Collega");
    assert!(window.has("Casa: collegamento in corso"));
    {
        let mut world = window.world.borrow_mut();
        assert_eq!(
            world.wifi_changes,
            ["collega Casa Some(\"corta e lunga\") false"]
        );
        world.wifi_changes.clear();
        let wifi = world.wifi.as_mut().unwrap();
        wifi.phase = WifiPhase::Idle;
        wifi.ssid.clear();
        wifi.failure = Some(WifiFailure::WrongPassphrase);
    }
    refresh(&mut window);
    assert!(window.has("Casa: collegamento non riuscito. La password non è quella giusta."));

    window.click(Role::Button, "Rete nascosta");
    window.click(Role::Button, "Collega");
    assert!(window.node(Role::TextField, "Nome della rete").invalid);
    window.fill(&[("Nome della rete", "Segreta")]);
    window.fill(&[("Password della rete", "buongiorno")]);
    window.click(Role::Button, "Collega");
    window.world.borrow_mut().wifi.as_mut().unwrap().phase = WifiPhase::Connected;
    refresh(&mut window);
    assert!(window.has("Segreta: collegata"));
    window.click(Role::Button, "Scollega");
    window.click(Role::Button, "Dimentica");
    assert!(!window.has("Reti conservate"));
    assert_eq!(
        window.world.borrow().wifi_changes,
        [
            "collega Segreta Some(\"buongiorno\") true",
            "scollega",
            "dimentica Ufficio"
        ]
    );
}

#[test]
fn a_known_network_needs_no_password_and_an_open_one_warns() {
    let mut wifi = Wifi {
        phase: WifiPhase::Idle,
        failure: None,
        is_searching: false,
        ssid: Vec::new(),
        networks: vec![near("Casa", -40, Security::Wpa2)],
        saved: vec![stored("Casa", false)],
    };
    let mut window = wireless(rusty_settings::Role::Standard, Some(wifi.clone()));
    window.click(Role::Button, "Collega");
    assert_eq!(window.world.borrow().wifi_changes, ["torna a Casa"]);

    // Una rete aperta con lo stesso nome può essere di chiunque.
    wifi.networks[0].security = Security::Open;
    let mut window = wireless(rusty_settings::Role::Standard, Some(wifi));
    window.click(Role::Button, "Collega");
    assert!(!window.has("Password della rete"));
    window.click(Role::Button, "Collega");
    assert_eq!(
        window.world.borrow().wifi_changes,
        ["collega Casa None false"]
    );

    let mut window = wireless(rusty_settings::Role::Standard, None);
    assert!(window.has("Non c'è una scheda Wi-Fi utilizzabile."));
    let mut window = wireless(rusty_settings::Role::Guest, None);
    assert!(window.has("Un ospite non può scegliere la rete Wi-Fi: vale per tutto il computer."));
}

fn functions(class: u8, subclass: u8) -> [Option<Function>; MAX_FUNCTIONS] {
    let mut functions = [None; MAX_FUNCTIONS];
    functions[0] = Some(Function {
        vendor: 0x1b36,
        model: 0x10,
        class,
        subclass,
    });
    functions
}

/// Un disco, con il numero indicato.
fn card(id: u32, state: CardState) -> Card {
    Card {
        id,
        state,
        has_serial: true,
        is_known: false,
        is_system: false,
        functions: functions(1, 8),
    }
}

fn plugged(role: rusty_settings::Role, cards: CardList) -> Window {
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        cards: Some(cards),
        ..World::default()
    });
    window.settings.open(Page::Cards);
    window
}

/// Il sistema ha cambiato lo stato di una scheda.
fn become_state(window: &mut Window, id: u32, state: CardState) {
    {
        let mut world = window.world.borrow_mut();
        let mut cards = world.cards.as_mut().unwrap().connected.iter_mut();
        cards.find(|card| card.id == id).unwrap().state = state;
    }
    assert!(window.settings.work());
    window.view.invalidate();
}

#[test]
fn a_new_card_stays_still_until_an_administrator_decides() {
    let list = CardList {
        connected: vec![card(1, CardState::Waiting)],
        known: Vec::new(),
    };
    let mut window = plugged(rusty_settings::Role::Administrator, list);
    assert!(window.has("Scheda da autorizzare"));
    assert!(window.has("Produttore 1b36, modello 0010"));
    assert_eq!(
        window.node(Role::Radio, "Non autorizzare").selected,
        Some(true)
    );
    window.click(Role::Button, "Conferma");
    assert_eq!(window.world.borrow().card_changes, [CardChange::Refuse(1)]);
    // Si può cambiare idea, ma per autorizzare serve la password.
    window.click(Role::Button, "Cambia scelta");
    window.click(Role::Radio, "Autorizza sempre");
    assert!(window.node(Role::Button, "Conferma").disabled);
    unlock(&mut window, Ok(()));
    window.world.borrow_mut().card_error = Some(CardError::Expired);
    window.click(Role::Button, "Conferma");
    assert!(window.node(Role::TextField, "La tua password").invalid);
    window.world.borrow_mut().card_error = Some(CardError::Refused(CardFailure::NotSaved));
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Conferma");
    assert!(window.has("L'elenco delle schede ricordate non si può scrivere."));
    window.world.borrow_mut().card_error = None;
    window.click(Role::Button, "Conferma");
    assert_eq!(
        window.world.borrow().card_changes[1..],
        [CardChange::Allow {
            card: 1,
            is_permanent: true
        }]
    );
    assert!(window.has("In uso"));
    assert!(!window.has("Scheda da autorizzare"));
}

#[test]
fn a_card_that_cannot_be_recognised_is_allowed_only_once() {
    let mut unknown = card(1, CardState::Waiting);
    unknown.has_serial = false;
    let list = CardList {
        connected: vec![unknown, card(2, CardState::NotIsolated)],
        known: Vec::new(),
    };
    let mut window = plugged(rusty_settings::Role::Administrator, list.clone());
    assert!(window.node(Role::Radio, "Autorizza sempre").disabled);
    assert!(window.has("Non ha un numero di serie"));
    assert!(window.has("Questo computer non può limitare la memoria"));
    window.click(Role::Radio, "Solo questa volta");
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Conferma");
    let change = window.world.borrow().card_changes[0];
    let expected = CardChange::Allow {
        card: 1,
        is_permanent: false,
    };
    assert_eq!(change, expected);
    // Gli altri utenti leggono soltanto.
    let mut window = plugged(rusty_settings::Role::Standard, list);
    assert!(window.has("Solo un amministratore può autorizzare una scheda o revocarla."));
    assert!(!window.has("Conferma"));
}

#[test]
fn an_allowed_card_is_revoked_after_a_confirmation() {
    let mut system = card(1, CardState::Allowed);
    system.is_system = true;
    let known = |serial, class| Known {
        serial,
        added: 0,
        functions: functions(class, 0),
    };
    let mut remembered = card(2, CardState::Allowed);
    remembered.is_known = true;
    remembered.functions = functions(2, 0);
    let list = CardList {
        connected: vec![system, remembered],
        known: vec![known(7, 2), known(8, 3)],
    };
    let mut window = plugged(rusty_settings::Role::Administrator, list);
    assert!(window.has("Contiene il disco del sistema: non si può fermare."));
    // Quella collegata compare una volta sola.
    let nodes = window.nodes();
    let names = nodes.iter().map(|node| node.name.as_str());
    let networks = names.filter(|name| *name == "Scheda di rete").count();
    assert_eq!(networks, 1);
    assert!(window.node(Role::Button, "Revoca").disabled);
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Revoca");
    window.click(Role::Button, "Annulla");
    window.click(Role::Button, "Revoca");
    window.click(Role::Button, "Revoca l'autorizzazione");
    assert!(window.has("Si sta chiudendo"));
    become_state(&mut window, 2, CardState::Stuck);
    assert!(window.has("le modifiche non ancora scritte sul disco si perdono"));
    window.click(Role::Button, "Ferma lo stesso");
    window.world.borrow_mut().cards.as_mut().unwrap().connected[1].is_known = false;
    window.click(Role::NavigationItem, "Schede collegate");
    unlock(&mut window, Ok(()));
    let nodes = window.nodes();
    let mut buttons = nodes.iter().filter(|node| node.name == "Revoca");
    let center = buttons.next_back().unwrap().bounds.center();
    window.click_at(center.x, center.y);
    window.click(Role::Button, "Revoca l'autorizzazione");
    assert_eq!(
        window.world.borrow().card_changes,
        [
            CardChange::Revoke(2),
            CardChange::Stop(2),
            CardChange::Forget(8)
        ]
    );
}

/// Pagina "Aggiornamenti" di un computer con la versione 1.0.0.
fn updating(role: rusty_settings::Role) -> Window {
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        versions: Some(Versions {
            active: [1, 0, 0],
            ready: None,
            failed: None,
        }),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Aggiornamenti");
    window
}

fn choose_update(window: &mut Window, chosen: Result<Option<UpdateFile>, UpdateError>) {
    window.click(Role::Button, "Scegli il file");
    assert!(window.world.borrow().is_choosing_update);
    window.world.borrow_mut().chosen_update = Some(chosen);
    assert!(window.settings.work());
    window.view.invalidate();
}

fn update_file(version: [u32; 3]) -> UpdateFile {
    UpdateFile {
        name: "sistema.nova".into(),
        length: 200,
        version,
    }
}

fn advance(window: &mut Window, installation: Installation) {
    window.world.borrow_mut().installation = Some(installation);
    std::thread::sleep(window.settings.pause().unwrap());
    assert!(window.settings.work());
    window.view.invalidate();
}

#[test]
fn an_administrator_installs_a_version_from_a_file() {
    let mut window = updating(rusty_settings::Role::Administrator);
    assert!(window.has("1.0.0"));
    choose_update(&mut window, Ok(None));
    choose_update(&mut window, Err(UpdateError::Format));
    let problem = "Questo file non va bene: non è una versione di NOVA OS, o è rovinato.";
    assert!(window.has(problem));
    choose_update(&mut window, Ok(Some(update_file([1, 0, 0]))));
    assert!(window.has("Questa versione non è più recente della 1.0.0, già in uso."));
    assert!(!window.has("La tua password"));
    window.click(Role::Button, "Annulla");
    // La finestra di sistema può lasciare il disco.
    assert_eq!(window.world.borrow().update, None);

    choose_update(&mut window, Ok(Some(update_file([1, 1, 0]))));
    assert!(window.has("1.1.0"));
    assert!(window.node(Role::Button, "Installa").disabled);
    unlock(&mut window, Ok(()));
    window.world.borrow_mut().update_error = Some(UpdateError::Expired);
    window.click(Role::Button, "Installa");
    assert!(window.node(Role::TextField, "La tua password").invalid);
    window.world.borrow_mut().update_error = None;
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Installa");
    assert!(window.has("Installo la 1.1.0: 0%"));
    // Continua anche con un'altra pagina aperta.
    window.click(Role::NavigationItem, "Informazioni");
    advance(&mut window, Installation::Running(100));
    window.click(Role::NavigationItem, "Aggiornamenti");
    assert!(window.has("Installo la 1.1.0: 50%"));
    window.world.borrow_mut().versions = Some(Versions {
        active: [1, 0, 0],
        ready: Some([1, 1, 0]),
        failed: None,
    });
    advance(&mut window, Installation::Ended(Ok(())));
    assert!(window.has("Pronta"));
    assert!(window.has("Scegli il file"));
}

#[test]
fn a_failed_installation_changes_nothing_and_says_why() {
    let mut window = updating(rusty_settings::Role::Administrator);
    for (error, problem) in [
        (
            UpdateError::Refused(UpdateRefusal::Signature),
            "Questo file non va bene: non è firmato da chi prepara NOVA OS. Non è stato installato.",
        ),
        (
            UpdateError::Unreadable,
            "Il file non si legge più: il disco può essere stato tolto. L'installazione è annullata.",
        ),
        (
            UpdateError::Stopped,
            "Installazione annullata. Il computer continua con la versione in uso.",
        ),
    ] {
        choose_update(&mut window, Ok(Some(update_file([2, 0, 0]))));
        if window.has("La tua password") {
            unlock(&mut window, Ok(()));
        }
        window.click(Role::Button, "Installa");
        window.click(Role::Button, "Annulla");
        assert!(window.world.borrow().is_stopped);
        advance(&mut window, Installation::Ended(Err(error)));
        assert!(window.has(problem), "{problem}");
        assert!(window.has("Scegli il file"));
    }
}

#[test]
fn others_only_see_the_versions() {
    let mut window = updating(rusty_settings::Role::Standard);
    assert!(window.has("Solo un amministratore può installare una versione."));
    assert!(!window.has("Scegli il file"));
    window.world.borrow_mut().versions = None;
    window.click(Role::NavigationItem, "Aggiornamenti");
    assert!(!window.has("Versione di NOVA OS"));
}

/// Come cambia la ricerca mentre la pagina è aperta.
fn follow_search(window: &mut Window, change: impl FnOnce(&mut SearchState)) {
    change(window.world.borrow_mut().search.as_mut().unwrap());
    std::thread::sleep(window.settings.pause().unwrap());
    assert!(window.settings.work());
    window.view.invalidate();
}

/// Pagina "Aggiornamenti" di un computer che sa dove cercare.
fn searching(role: rusty_settings::Role, found: Option<Found>) -> Window {
    let mut window = updating(role);
    window.world.borrow_mut().search = Some(SearchState {
        is_configured: true,
        found,
        ..SearchState::default()
    });
    window.click(Role::NavigationItem, "Aggiornamenti");
    window
}

const FOUND: Found = Found {
    version: [1, 2, 0],
    length: 3 << 20,
};

#[test]
fn the_search_waits_for_the_user_s_choice() {
    let mut window = updating(rusty_settings::Role::Standard);
    assert!(window.has("La ricerca delle nuove versioni non risponde."));
    window.world.borrow_mut().search = Some(SearchState::default());
    window.click(Role::NavigationItem, "Aggiornamenti");
    assert!(window.has("Questa copia di NOVA OS non sa ancora da dove scaricare"));
    assert!(!window.has("Cerca adesso"));

    let mut window = searching(rusty_settings::Role::Standard, None);
    let daily = "Cerca una volta al giorno";
    assert_eq!(window.node(Role::Switch, daily).toggled, Some(Toggled::Off));
    window.click(Role::Switch, daily);
    assert_eq!(window.node(Role::Switch, daily).toggled, Some(Toggled::On));
    window.click(Role::Switch, daily);
    window.click(Role::Button, "Cerca adesso");
    assert!(window.node(Role::Button, "Sto cercando").disabled);
    follow_search(&mut window, |state| {
        state.activity = SearchActivity::Idle;
        state.outcome = Some(SearchOutcome::Latest);
        state.last_search = Some(1_798_243_200);
    });
    assert!(window.has("Il computer ha già la versione più recente."));
    assert!(window.has("sab 26 dic 2026"));
    let expected = [
        SearchChange::SetDaily(true),
        SearchChange::SetDaily(false),
        SearchChange::Search,
    ];
    assert_eq!(window.world.borrow().search_changes, expected);

    window.world.borrow_mut().search_error = Some(SearchError::Refused);
    window.click(Role::Switch, daily);
    assert_eq!(window.node(Role::Switch, daily).toggled, Some(Toggled::Off));
    assert!(window.has("La scelta non si può conservare, quindi non è cambiata."));
}

#[test]
fn an_administrator_installs_the_version_found() {
    let mut window = searching(rusty_settings::Role::Administrator, Some(FOUND));
    assert!(window.has("1.2.0"));
    let install = "Scarica e installa";
    assert!(window.node(Role::Button, install).disabled);
    unlock(&mut window, Ok(()));
    window.click(Role::Button, install);
    assert!(window.has("Scarico e installo la nuova versione: 0%"));
    assert!(!window.has("Scegli il file"));
    let half = SearchActivity::Installing {
        done: 1 << 20,
        total: 2 << 20,
    };
    follow_search(&mut window, |state| state.activity = half);
    assert!(window.has("Scarico e installo la nuova versione: 50%"));
    window.click(Role::Button, "Annulla");
    follow_search(&mut window, |state| {
        state.activity = SearchActivity::Idle;
        state.outcome = Some(SearchOutcome::Failed(SearchFailure::Cancelled));
    });
    assert!(window.has("Scaricamento annullato. Il computer continua con la versione in uso."));

    window.click(Role::Button, install);
    follow_search(&mut window, |state| {
        state.activity = SearchActivity::Idle;
        state.outcome = Some(SearchOutcome::Failed(SearchFailure::Denied));
    });
    assert!(window.node(Role::TextField, "La tua password").invalid);

    unlock(&mut window, Ok(()));
    window.click(Role::Button, install);
    window.world.borrow_mut().versions = Some(Versions {
        active: [1, 0, 0],
        ready: Some(FOUND.version),
        failed: None,
    });
    follow_search(&mut window, |state| {
        state.activity = SearchActivity::Idle;
        state.outcome = Some(SearchOutcome::Installed(FOUND.version));
        state.found = None;
    });
    assert!(window.has("Pronta"));
    assert!(!window.has(install));
}

#[test]
fn others_cannot_install_the_version_found() {
    let mut window = searching(rusty_settings::Role::Standard, Some(FOUND));
    assert!(window.has("C'è una nuova versione"));
    assert!(window.has("Solo un amministratore può installare la nuova versione."));
    assert!(!window.has("Scarica e installa"));
}

const OWNER: [u8; 32] = [1; 32];
const STRANGER: [u8; 32] = [2; 32];

/// Pagina "Applicazioni e permessi" con le Ricette 1.0.0, firmate da [`OWNER`].
fn managing_applications(role: rusty_settings::Role) -> Window {
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        applications: vec![entry("Ricette", &[(Resource::Network, Grant::Allowed)])],
        packages: Some(vec![Application {
            name: "ricette".into(),
            version: Version::parse("1.0.0").unwrap(),
            kind: Kind::Application,
            platform: Platform::Nova,
            key: Some(SecretKey::new(&OWNER).public()),
        }]),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Applicazioni e permessi");
    window
}

fn package(name: &str, version: &str, key: [u8; 32], rest: &str) -> PackageFile {
    let manifest = format!(
        "identificativo = {}\nnome = {name}\nversione = {version}\neditore = Prova\n{rest}",
        name.to_lowercase()
    );
    PackageFile {
        name: "scelto.nova".into(),
        length: 200,
        key: SecretKey::new(&key).public(),
        manifest: Manifest::parse(&manifest).unwrap(),
    }
}

fn choose_package(window: &mut Window, chosen: Result<Option<PackageFile>, PackageError>) {
    window.click(Role::Button, "Scegli il file");
    assert!(std::mem::take(
        &mut window.world.borrow_mut().is_choosing_package
    ));
    window.world.borrow_mut().chosen_package = Some(chosen);
    assert!(window.settings.work());
    window.view.invalidate();
}

fn advance_package(window: &mut Window, installation: Installation<PackageError>) {
    window.world.borrow_mut().package_installation = Some(installation);
    std::thread::sleep(window.settings.pause().unwrap());
    assert!(window.settings.work());
    window.view.invalidate();
}

#[test]
fn an_isolated_engine_is_declared_before_installing() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    let browser = package("Pagine", "1.0.0", STRANGER, "motore = sì\n");
    choose_package(&mut window, Ok(Some(browser)));
    assert!(window.has("Pagine web"));
    assert!(window.has("Contiene un motore isolato, senza rete né documenti"));
}

#[test]
fn an_administrator_installs_an_application_from_a_file() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    assert!(window.has("Versione 1.0.0"));
    choose_package(&mut window, Ok(None));
    choose_package(&mut window, Err(PackageError::Format));
    let problem = "Questo file non va bene: non è un'applicazione per NOVA OS, o è stato alterato.";
    assert!(window.has(problem));

    let editor = package(
        "Editor",
        "2.0.0",
        STRANGER,
        "permesso = rete: Aggiornarsi.\npermesso = notifiche: Avvisarti.\n",
    );
    choose_package(&mut window, Ok(Some(editor)));
    assert!(window.has("Che cosa chiederà"));
    // La rete la decide chi usa l'applicazione, le notifiche no.
    assert!(window.has("Decide chi la usa, tranne dove è scritto altro."));
    let granted = "Avvisarti. Concesso dall'inizio: ognuno può toglierlo in questa pagina.";
    assert!(window.has(granted));
    assert!(window.has("Usare la rete"));
    assert!(window.has("Aggiornarsi."));
    // Le prime 16 cifre della chiave.
    let key = SecretKey::new(&STRANGER).public().to_string();
    let key = [&key[..4], &key[4..8], &key[8..12], &key[12..16]].join(" ");
    assert!(window.has(&key));
    assert!(window.node(Role::Button, "Installa").disabled);
    unlock(&mut window, Ok(()));
    window.world.borrow_mut().package_error = Some(PackageError::Expired);
    window.click(Role::Button, "Installa");
    assert!(window.node(Role::TextField, "La tua password").invalid);
    window.world.borrow_mut().package_error = None;
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Installa");
    // Continua anche con un'altra pagina aperta.
    window.click(Role::NavigationItem, "Informazioni");
    advance_package(&mut window, Installation::Running(100));
    window.click(Role::NavigationItem, "Applicazioni e permessi");
    assert!(window.has("Installo «Editor»: 50%"));
    let added = entry("Editor", &[]);
    window.world.borrow_mut().applications.push(added);
    advance_package(&mut window, Installation::Ended(Ok(())));
    assert!(window.has("«Editor» 2.0.0 è installata. Si apre dal launcher."));
    assert_eq!(window.settings.applications().len(), 2);
}

#[test]
fn an_update_shows_what_changes() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    let permissions = "permesso = rete: Cercare.\npermesso = microfono: Dettare.\n";
    let update = package("Ricette", "1.1.0", OWNER, permissions);
    choose_package(&mut window, Ok(Some(update)));
    assert!(window.has("1.1.0, al posto della 1.0.0"));
    assert!(window.has("Usare la rete"));
    assert!(window.has("Ascoltare dal microfono (nuovo)"));
    window.click(Role::Button, "Annulla");
    // La finestra di sistema può lasciare il disco.
    assert_eq!(window.world.borrow().package, None);

    let old = package("Ricette", "0.9.0", OWNER, "");
    let stranger = package("Ricette", "2.0.0", STRANGER, "");
    for (file, reason) in [
        (old, "È già installata la 1.0.0, più recente."),
        (
            stranger,
            "Questa applicazione porta il nome di una già usata su questo computer, ma l'ha firmata qualcun altro. \
             Non si può installare.",
        ),
    ] {
        choose_package(&mut window, Ok(Some(file)));
        assert!(window.has(reason), "{reason}");
        assert!(!window.has("La tua password"));
        assert!(window.node(Role::Button, "Installa").disabled);
        window.click(Role::Button, "Annulla");
    }

    // Una firma nuova che la precedente ha autorizzato.
    let [owner, heir] = [OWNER, STRANGER].map(|key| SecretKey::new(&key));
    let change = hand_over("ricette", &owner, &heir.public());
    let successor = package("Ricette", "2.0.0", STRANGER, &format!("{change}\n"));
    choose_package(&mut window, Ok(Some(successor)));
    assert!(window.has(
        "L'autore ha cambiato firma, e quella precedente lo conferma. I dati dell'applicazione restano."
    ));
}

#[test]
fn a_failed_package_changes_nothing_and_says_why() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    for (error, problem) in [
        (
            PackageError::Refused(PackageRefusal::Missing("motore".into())),
            "Prima serve un'altra applicazione, «motore», in una versione adatta.",
        ),
        (
            PackageError::Refused(PackageRefusal::Full),
            "Lo spazio sul disco non basta per questa applicazione.",
        ),
        (
            PackageError::Stopped,
            "Installazione annullata. Nulla è cambiato.",
        ),
    ] {
        choose_package(&mut window, Ok(Some(package("Editor", "1.0.0", OWNER, ""))));
        if window.has("La tua password") {
            unlock(&mut window, Ok(()));
        }
        window.click(Role::Button, "Installa");
        window.click(Role::Button, "Annulla");
        assert!(window.world.borrow().is_stopped);
        advance_package(&mut window, Installation::Ended(Err(error)));
        assert!(window.has(problem), "{problem}");
        assert!(window.has("Scegli il file"));
    }
}

#[test]
fn an_application_is_removed_only_after_a_confirmation() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    window.click(Role::Button, "Rimuovi Ricette…");
    assert!(window.has("Rimuovere «Ricette»?"));
    window.click(Role::Button, "Annulla");
    window.click(Role::Button, "Rimuovi Ricette…");
    assert!(window.node(Role::Button, "Rimuovi").disabled);
    unlock(&mut window, Ok(()));
    let needed = PackageRefusal::Needed("ricette".into());
    window.world.borrow_mut().package_error = Some(PackageError::Refused(needed));
    window.click(Role::Button, "Rimuovi");
    assert!(window.has("«Ricette» ne ha bisogno così com'è."));
    assert!(window.world.borrow().removed.is_empty());
    window.world.borrow_mut().package_error = None;
    window.click(Role::Button, "Rimuovi Ricette…");
    window.click(Role::Button, "Rimuovi");
    assert_eq!(window.world.borrow().removed, ["ricette"]);
    assert!(window.has("«Ricette» è stata rimossa."));
    assert!(window.has("Non ci sono applicazioni installate."));
}

#[test]
fn fonts_are_installed_and_removed_like_an_application() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    let fonts = || package("Coreano", "1.0.0", OWNER, "tipo = caratteri\n");
    choose_package(&mut window, Ok(Some(fonts())));
    assert!(window.has("Caratteri"));
    assert!(!window.has("Non chiede permessi."));
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Installa");
    let refused = PackageError::Refused(PackageRefusal::Publisher);
    advance_package(&mut window, Installation::Ended(Err(refused)));
    assert!(window.has(
        "Questi caratteri non vengono dal progetto NOVA OS, il solo che li può pubblicare. Non si possono installare."
    ));

    choose_package(&mut window, Ok(Some(fonts())));
    window.click(Role::Button, "Installa");
    {
        let mut world = window.world.borrow_mut();
        world.applications.push(entry("Coreano", &[]));
        world.packages.as_mut().unwrap().push(Application {
            name: "coreano".into(),
            version: Version::parse("1.0.0").unwrap(),
            kind: Kind::Fonts,
            platform: Platform::Nova,
            key: None,
        });
    }
    advance_package(&mut window, Installation::Ended(Ok(())));
    assert!(window.has(
        "I caratteri «Coreano» 1.0.0 sono installati. Li ricevono le applicazioni aperte da ora."
    ));
    assert!(window.has("Caratteri per tutte le applicazioni."));

    window.click(Role::Button, "Rimuovi Coreano…");
    assert!(window.has("Le applicazioni già aperte li conservano finché non le chiudi."));
    window.click(Role::Button, "Rimuovi");
    assert_eq!(window.world.borrow().removed, ["coreano"]);
    assert!(window.has("I caratteri «Coreano» sono stati rimossi."));
}

#[test]
fn others_only_choose_the_permissions() {
    let mut window = managing_applications(rusty_settings::Role::Standard);
    assert!(window.has("Solo un amministratore può installare e rimuovere applicazioni."));
    assert!(!window.has("Scegli il file"));
    assert!(!window.has("Rimuovi Ricette…"));
    window.click(Role::Switch, "Usare la rete");
    assert_eq!(
        window.settings.applications()[0].permissions[0].grant,
        Grant::Denied
    );
}

/// Pagina "Tastiera", mentre si sceglie la scorciatoia di un'operazione.
fn choosing(row: &str) -> Window {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Tastiera");
    window.click(Role::Button, row);
    window
}

#[test]
fn the_pointer_speed_is_chosen_and_restored() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Interazione e gesti");
    let speed = |window: &Window| window.world.borrow().gestures.pointer_speed();
    window.slide("Velocità del puntatore", 0.09);
    assert_eq!(speed(&window), 50);
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(speed(&window), 100);
}

#[test]
fn a_shortcut_is_moved_removed_and_restored() {
    let mut window = choosing("Applicazioni: Maiusc+Sistema+Spazio");
    // Finché manca il tasto non c'è niente da usare.
    assert!(window.node(Role::Button, "Usa questa").disabled);
    window.click(Role::Radio, "Ctrl+Alt");
    window.click(Role::TextField, "Lettera o cifra");
    // Resta solo l'ultimo tasto; ciò che non è una lettera o una cifra non conta.
    window.write("jK-");
    window.click(Role::Button, "Usa Ctrl+Alt+K");
    assert!(window.has("Applicazioni: Ctrl+Alt+K"));

    window.click(Role::Button, "Applicazioni: Ctrl+Alt+K");
    window.click(Role::Button, "Togli la scorciatoia");
    window.click(Role::Button, "Applicazioni: nessuna");
    assert!(!window.has("Togli la scorciatoia"));
    window.click(Role::Button, "Torna a Maiusc+Sistema+Spazio");
    assert!(window.has("Applicazioni: Maiusc+Sistema+Spazio"));
}

#[test]
fn the_keyboard_layout_is_chosen_and_restored() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Tastiera");
    let keyboard = |window: &Window| window.world.borrow().gestures.keyboard();
    window.click(Role::Radio, "Americana");
    assert_eq!(keyboard(&window), KeyboardLayout::American);
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(keyboard(&window), KeyboardLayout::Italian);
}

#[test]
fn a_shortcut_in_use_is_not_taken_away() {
    let mut window = choosing("Applicazioni: Maiusc+Sistema+Spazio");
    window.click(Role::TextField, "Lettera o cifra");
    window.write("b");
    window.enter();
    // La domanda resta aperta, e dice chi la usa.
    let field = window.node(Role::TextField, "Lettera o cifra");
    assert!(
        format!("{field:?}").contains("Sistema+B apre già «Barra»"),
        "{field:?}"
    );
    window.click(Role::Button, "Annulla");
    assert!(window.has("Applicazioni: Maiusc+Sistema+Spazio"));
    assert!(window.has("Barra: Sistema+B"));
}

#[test]
fn hints_follow_the_chosen_shortcut() {
    let mut window = choosing("Blocca lo schermo: Sistema+L");
    window.click(Role::Button, "Togli la scorciatoia");
    window.click(Role::Button, "Modifica disposizione: Sistema+E");
    window.click(Role::TextField, "Lettera o cifra");
    window.write("9");
    window.enter();
    window.click(Role::NavigationItem, "Scrivania");
    assert!(window.has("riordinare le applicazioni: Sistema+9."));
    assert!(!window.has("Per bloccarlo subito"));
    assert!(window.has("Un ospite non ha una password"));
}

#[test]
fn shortcuts_and_gestures_are_reset_apart() {
    let mut window = choosing("Applicazioni: Maiusc+Sistema+Spazio");
    window.click(Role::Button, "Togli la scorciatoia");
    window.click(Role::NavigationItem, "Interazione e gesti");
    window.click(Role::Switch, "Scorrimento naturale");
    window.click(Role::Button, "Ripristina i valori iniziali");
    let gestures = |window: &Window| window.world.borrow().gestures.clone();
    assert!(gestures(&window).is_customized());
    window.click(Role::NavigationItem, "Tastiera");
    assert!(window.has("Applicazioni: nessuna"));
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(gestures(&window), Gestures::default());
}

/// Con il testo al 200% e la finestra più piccola ogni scelta resta raggiungibile.
#[test]
fn choosing_a_shortcut_fits_in_the_smallest_window() {
    let mut window = choosing("Applicazioni: Maiusc+Sistema+Spazio");
    window.click(Role::Button, "Togli la scorciatoia");
    window.click(Role::Button, "Applicazioni: nessuna");
    let (width, height) = rusty_settings::MINIMUM;
    for text in ["", "testo = 200%"] {
        window.style(text);
        window.resize(width, height);
        for node in window.nodes() {
            let right = node.bounds.x + node.bounds.width;
            assert!(
                right <= width as f32 + 0.5,
                "{} {:?}",
                node.name,
                node.bounds
            );
        }
    }
}

#[test]
fn a_time_zone_is_found_by_city_or_country() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Data e ora");
    let rome = window.node(Role::Radio, "Roma, Italia");
    assert_eq!(rome.selected, Some(true));
    window.click(Role::TextField, "Cerca una città o un Paese");
    window.write("GIAPPO");
    assert!(
        !window
            .nodes()
            .iter()
            .any(|node| node.name == "Berlino, Germania")
    );
    window.click(Role::Radio, "Tokyo, Giappone");
    assert_eq!(window.preferences().time_zone.name(), "Asia/Tokyo");
    window.click(Role::TextField, "Cerca una città o un Paese");
    window.write("x");
    assert!(window.has("Nessun luogo trovato"));
    window.click(Role::Button, "Ripristina i valori iniziali");
    assert_eq!(window.preferences(), Preferences::default());
}

/// 26 dicembre 2026, 09:30 UTC. Il luogo iniziale è Roma: un'ora in più.
const DATE: u64 = 1_798_277_400;

fn clock(role: rusty_settings::Role) -> Window {
    let mut window = Window::new(World {
        user: Some(User {
            name: "mario".into(),
            role,
        }),
        date: DATE,
        correction: Some(0),
        network_time: Some(NetworkTime::default()),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Data e ora");
    window
}

fn fill(window: &mut Window, label: &str, text: &str) {
    window.click(Role::TextField, label);
    window.write(text);
}

const SERVERS: &str = "Server, come ora.esempio.it";
const DAY: &str = "Giorno, come 28/12/2026";
const TIME: &str = "Ora, come 14:05";

#[test]
fn an_administrator_sets_the_date_of_the_computer() {
    let mut window = clock(rusty_settings::Role::Administrator);
    let date = |window: &Window| window.world.borrow().date;
    assert!(window.has("Quella dell'orologio del computer"));
    assert!(!window.has("Regola"));
    unlock(&mut window, Err(Refusal::Wrong));
    let field = window.node(Role::TextField, "La tua password");
    assert_eq!(field.description.as_deref(), Some("Password errata"));
    unlock(&mut window, Ok(()));

    // Senza un'ora valida non cambia nulla.
    window.click(Role::Button, "Regola");
    let field = window.node(Role::TextField, TIME);
    assert_eq!(
        field.description.as_deref(),
        Some("Scrivi ore e minuti, come 14:05")
    );
    // Senza giorno resta oggi.
    fill(&mut window, TIME, "11:45");
    window.enter();
    assert_eq!(date(&window), DATE + 75 * 60);
    assert!(window.has("Regolata"));
    assert!(window.has("Data e ora sono regolate."));
    fill(&mut window, DAY, "30/2/2027");
    fill(&mut window, TIME, "0:05");
    window.click(Role::Button, "Regola");
    let field = window.node(Role::TextField, DAY);
    assert!(field.invalid);
    assert_eq!(date(&window), DATE + 75 * 60);

    window.click(Role::Button, "Usa l'orologio del computer");
    assert_eq!(date(&window), DATE);
    assert!(window.has("Quella dell'orologio del computer"));
    // In estate la differenza da UTC è di due ore.
    fill(&mut window, DAY, "1/7/2027");
    fill(&mut window, TIME, "0:05");
    window.enter();
    assert_eq!(date(&window), 1_814_400_000 - 2 * 3600 + 5 * 60);

    fill(&mut window, TIME, "12:00");
    for (refusal, label, problem) in [
        (Refusal::Date, DAY, "Scegli un anno dal 2020 al 2099"),
        (
            Refusal::Expired,
            "La tua password",
            "Il permesso è scaduto: riscrivi la password",
        ),
    ] {
        window.world.borrow_mut().refusal = Some(refusal);
        window.click(Role::Button, "Regola");
        let field = window.node(Role::TextField, label);
        assert_eq!(field.description.as_deref(), Some(problem));
    }
    // Cambiando pagina serve di nuovo la password.
    unlock(&mut window, Ok(()));
    window.click(Role::NavigationItem, "Rete");
    window.click(Role::NavigationItem, "Data e ora");
    assert!(window.has("La tua password"));
}

#[test]
fn others_only_choose_their_time_zone() {
    let mut window = clock(rusty_settings::Role::Standard);
    assert!(window.has("Solo un amministratore può regolare data e ora."));
    assert!(!window.has("La tua password"));
    window.click(Role::Radio, "Tokyo, Giappone");
    assert_eq!(window.preferences().time_zone.name(), "Asia/Tokyo");
    // Senza il servizio resta il fuso orario.
    window.world.borrow_mut().correction = None;
    window.click(Role::NavigationItem, "Data e ora");
    assert!(window.has("Il servizio dell'orologio non risponde."));
    assert!(window.has("Fuso orario"));
}

#[test]
fn the_time_comes_from_the_network_only_if_an_administrator_wants_it() {
    let servers = |window: &Window| {
        let world = window.world.borrow();
        world.network_time.as_ref().unwrap().servers.clone()
    };
    let mut window = clock(rusty_settings::Role::Administrator);
    assert!(window.has("Spenta: nessun server viene contattato"));
    assert!(!window.has("Accendi"));
    assert_eq!(window.settings.pause(), None);
    unlock(&mut window, Ok(()));
    for wrong in ["", "locale", "10.0.2.2", "a.it b.it c.it d.it"] {
        fill(&mut window, SERVERS, wrong);
        window.click(Role::Button, "Accendi");
        let field = window.node(Role::TextField, SERVERS);
        assert!(field.description.unwrap().contains("nome completo"));
        assert_eq!(servers(&window), "");
        for _ in wrong.chars() {
            window.press(0x2a);
        }
    }
    fill(&mut window, SERVERS, "Ora.Prova, altra.prova");
    window.enter();
    assert_eq!(servers(&window), "ora.prova altra.prova");
    assert!(window.has("ora.prova, altra.prova"));
    assert!(window.has("Sto chiedendo l'ora."));
    for (outcome, text) in [
        (Err(TimeFailure::Network), "Il server non risponde"),
        (Err(TimeFailure::Certificate), "non dimostra di essere"),
        (Err(TimeFailure::Date), "Regolala a mano"),
        (Err(TimeFailure::Forged), "Qualcuno ha cambiato la risposta"),
        (Err(TimeFailure::Server), "Il server non conosce l'ora"),
        (Err(TimeFailure::Disagreement), "non dicono la stessa ora"),
        (Err(TimeFailure::TooFar), "lontana più di un giorno"),
        (Ok(()), "La data in uso è quella del server."),
    ] {
        if let Some(state) = &mut window.world.borrow_mut().network_time {
            state.outcome = Some(outcome);
        }
        std::thread::sleep(window.settings.pause().unwrap());
        assert!(window.settings.work());
        window.view.invalidate();
        assert!(window.has(text), "{text}");
    }
    // Dopo cinque minuti serve di nuovo la password.
    window.world.borrow_mut().refusal = Some(Refusal::Expired);
    window.click(Role::Button, "Spegni");
    assert_eq!(servers(&window), "ora.prova altra.prova");
    window.world.borrow_mut().refusal = None;
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Spegni");
    assert_eq!(servers(&window), "");
    assert!(window.has("Spenta: nessun server viene contattato"));
}

/// Pagina delle copie con questi dischi e queste copie.
fn backups(state: State, disks: &[Content], copies: u16) -> Window {
    let disk = |(id, content): (u8, &Content)| Disk {
        id: [id; 16],
        name: format!("Disco {id}"),
        bytes: 64_000_000_000,
        content: *content,
    };
    let copy = |number: u16| Saved {
        id: [number.to_le_bytes()[0]; 12],
        // Il 27 dicembre 2026 alle 16:40 a Roma, poi un giorno prima per volta.
        time: 1_798_386_000 - u64::from(number) * 86400,
        files: 12,
        bytes: 3_400_000,
        skipped: 0,
    };
    let mut window = Window::new(World {
        backups: Some(state),
        backup_contents: BackupContents {
            disks: (1..).zip(disks).map(disk).collect(),
            copies: (0..copies).map(copy).collect(),
            recovery_key: None,
        },
        ..World::default()
    });
    window.click(Role::NavigationItem, "Copie di sicurezza");
    window
}

impl Window {
    /// Il servizio passa a un altro stato, e la pagina lo legge.
    fn backups_become(&mut self, state: State) {
        {
            let mut world = self.world.borrow_mut();
            let revision = world.backups.unwrap().revision + 1;
            world.backups = Some(State { revision, ..state });
        }
        std::thread::sleep(self.settings.pause().unwrap());
        assert!(self.settings.work());
        self.view.invalidate();
    }

    fn backup_requests(&self) -> Vec<String> {
        std::mem::take(&mut self.world.borrow_mut().backup_requests)
    }
}

#[test]
fn the_first_disk_for_copies_shows_its_recovery_key() {
    let state = State {
        unsuitable: 1,
        ..State::default()
    };
    let mut window = backups(state, &[Content::Nothing, Content::Unknown], 0);
    assert!(window.has("Disco non scelto"));
    assert!(window.has("1 altro volume collegato non può"));
    assert!(!window.has("Copia adesso"));
    window.click(Role::Button, "Usa questo disco");
    let created = format!("{:?}", BackupRequest::Create([1; 16]));
    assert_eq!(window.backup_requests(), [created]);
    let key = "ABCD-EFGH";
    window.world.borrow_mut().backup_contents.recovery_key = Some(key.into());
    let ready = State {
        has_archive: true,
        has_recovery_key: true,
        outcome: Some(BackupOutcome::Ready),
        ..State::default()
    };
    window.backups_become(ready);
    assert!(window.has(key));
    window.click(Role::Button, "L'ho scritta");
    assert_eq!(window.backup_requests(), ["ForgetRecoveryKey"]);
}

#[test]
fn copies_are_made_and_restored_on_request() {
    let state = State {
        has_archive: true,
        ..State::default()
    };
    let mut window = backups(state, &[Content::Own], 9);
    assert!(window.has("dom 27 dic 2026, 16:40"));
    window.click(Role::Button, "Copia adesso");
    assert_eq!(window.backup_requests(), ["BackUp"]);
    assert!(!window.has("sab 19 dic 2026, 16:40"));
    window.click(Role::Button, "Mostra tutte le 9 copie");
    assert!(window.has("sab 19 dic 2026, 16:40"));
    window.click(Role::Button, "Ripristina");
    let restored = BackupRequest::Restore([0; 12], "Copia del 2026-12-27 16.40");
    assert_eq!(window.backup_requests(), [format!("{restored:?}")]);
    // Finché lavora non accetta altro.
    window.backups_become(State {
        activity: Activity::Restoring,
        ..state
    });
    assert!(window.has("Non scollegare il disco"));
    window.click(Role::Button, "Copia adesso");
    assert!(window.backup_requests().is_empty());
    assert_eq!(window.world.borrow().kept, 0);
    window.backups_become(State {
        outcome: Some(BackupOutcome::Restored {
            files: 12,
            damaged: 1,
        }),
        ..state
    });
    assert!(window.has("12 file ripristinati in Documenti"));
    assert!(window.has("1 file non più leggibili"));
    assert_eq!(window.world.borrow().kept, 1);
}

#[test]
fn one_file_of_a_copy_can_be_restored() {
    let state = State {
        has_archive: true,
        ..State::default()
    };
    let listed = State {
        outcome: Some(BackupOutcome::Listed),
        ..state
    };
    let item = |name: &str, kind| Item {
        name: name.into(),
        kind,
    };
    let mut window = backups(state, &[Content::Own], 2);
    let file = ItemKind::File { bytes: 1500 };
    let photos = (0..230).map(|number| item(&format!("{number:03}.jpg"), file));
    window.world.borrow_mut().backup_items = BTreeMap::from([
        (
            "",
            vec![item("Viaggi", ItemKind::Folder), item("lettera.txt", file)],
        ),
        (
            "Viaggi",
            vec![item("Foto", ItemKind::Folder), item("mappa.txt", file)],
        ),
        ("Viaggi/Foto", photos.collect()),
    ]);
    window.click(Role::Button, "Sfoglia");
    let browsed = format!("{:?}", BackupRequest::Browse([0; 12]));
    assert_eq!(window.backup_requests(), [browsed]);
    window.backups_become(State {
        activity: Activity::Reading,
        ..state
    });
    assert!(window.has("Leggo la copia"));
    window.backups_become(listed);
    assert!(window.has("Copia di dom 27 dic 2026, 16:40"));
    window.click(Role::ListItem, "Viaggi");
    window.click(Role::ListItem, "mappa.txt");
    window.click(Role::Button, "Ripristina mappa.txt");
    let name = "Copia del 2026-12-27 16.40";
    let restored = BackupRequest::RestoreItem([0; 12], name, "Viaggi/mappa.txt");
    assert_eq!(window.backup_requests(), [format!("{restored:?}")]);
    window.backups_become(State {
        outcome: Some(BackupOutcome::Restored {
            files: 1,
            damaged: 0,
        }),
        ..state
    });
    assert!(window.has("1 file ripristinato in Documenti"));
    assert_eq!(window.world.borrow().kept, 1);

    window.click(Role::ListItem, "Foto");
    window.resize(860, 6000);
    assert!(window.has("Documenti, Viaggi, Foto"));
    assert!(window.has("099.jpg"));
    assert!(!window.has("100.jpg"));
    window.click(Role::Button, "Mostra 130 altre voci");
    assert!(window.has("199.jpg"));
    window.click(Role::Button, "Ripristina questa cartella");
    let restored = BackupRequest::RestoreItem([0; 12], name, "Viaggi/Foto");
    assert_eq!(window.backup_requests(), [format!("{restored:?}")]);
    window.click(Role::Button, "Cartella superiore");
    window.click(Role::Button, "Cartella superiore");
    window.click(Role::Button, "Ripristina tutto");
    let restored = BackupRequest::Restore([0; 12], name);
    assert_eq!(window.backup_requests(), [format!("{restored:?}")]);
    window.click(Role::Button, "Tutte le copie");
    assert!(window.has("Copie dei documenti"));

    // Una copia che non si legge, e un disco tolto mentre la si guarda.
    window.click(Role::Button, "Sfoglia");
    window.backups_become(State {
        outcome: Some(BackupOutcome::Failed(Failure::Damaged)),
        ..state
    });
    assert!(window.has("Le copie su questo disco sono danneggiate"));
    window.click(Role::Button, "Sfoglia");
    window.backups_become(listed);
    assert!(window.has("Ripristina tutto"));
    window.world.borrow_mut().backup_contents.copies.clear();
    window.backups_become(state);
    assert!(!window.has("Ripristina tutto"));
    assert!(window.has("Copie dei documenti"));
}

#[test]
fn another_disk_needs_a_confirmation_or_its_key() {
    let state = State {
        has_archive: true,
        ..State::default()
    };
    let mut window = backups(state, &[Content::Nothing, Content::Other], 0);
    assert!(window.has("Disco non collegato"));
    window.click(Role::Button, "Usa questo disco");
    assert!(window.backup_requests().is_empty());
    window.click(Role::Button, "Cambia disco");
    let created = format!("{:?}", BackupRequest::Create([1; 16]));
    assert_eq!(window.backup_requests(), [created]);
    window.click(Role::Button, "Riapri le copie");
    window.click(Role::TextField, "Chiave di recupero di queste copie");
    window.write("abcd efgh");
    window.enter();
    let adopted = format!("{:?}", BackupRequest::Adopt([2; 16], "abcd efgh"));
    assert_eq!(window.backup_requests(), [adopted]);
    window.backups_become(State {
        outcome: Some(BackupOutcome::Failed(Failure::WrongKey)),
        ..state
    });
    assert!(window.has("La chiave di recupero non è quella"));
}

#[test]
fn without_the_backup_service_the_page_says_so() {
    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Copie di sicurezza");
    assert!(window.has("Il servizio delle copie non risponde"));
    assert!(!window.has("Copia adesso"));
}

fn model(name: &str, title: &str) -> Model {
    Model {
        name: name.into(),
        title: title.into(),
        size: 1 << 30,
    }
}

/// Pagina "Intelligenza artificiale", con questi modelli installati.
fn thinking(installed: Vec<Model>) -> (Window, Computer) {
    let computer = Computer::default();
    computer.0.borrow_mut().installed = installed;
    let mut window = Window::new(World {
        assistant: Some(Assistant::new(computer.clone(), Instant::now())),
        ..World::default()
    });
    window.click(Role::NavigationItem, "Intelligenza artificiale");
    (window, computer)
}

fn say(window: &mut Window, computer: &Computer, replies: &[ModelReply]) {
    let news = replies.iter().cloned().map(News::Reply);
    computer.0.borrow_mut().news.extend(news);
    std::thread::sleep(window.settings.pause().unwrap());
    window.settings.work();
    window.view.invalidate();
}

const ENABLE: &str = "Intelligenza artificiale su questo computer";

#[test]
fn a_question_is_answered_on_this_computer() {
    let (mut window, computer) =
        thinking(vec![model("grande", "Grande"), model("piccolo", "Piccolo")]);
    assert!(!window.has("Prova con una domanda"));
    window.click(Role::Radio, "Piccolo, 1,0 GB");
    window.click(Role::Switch, ENABLE);
    assert!(window.node(Role::Button, "Chiedi").disabled);
    window.click(Role::TextField, "Domanda");
    window.write("Chi sei?");
    // Fin qui non è partito nulla.
    assert!(!computer.0.borrow().is_running && window.settings.pause().is_none());
    window.enter();
    assert!(window.has("Hai chiesto: Chi sei?"));
    assert!(window.has("Preparo il modello. La prima volta serve qualche secondo."));
    let part = |text: &str| ModelReply::Part(1, text.into());
    say(
        &mut window,
        &computer,
        &[ModelReply::Ready, part("Sono il ")],
    );
    assert!(window.has("Sta rispondendo."));
    let end = ModelReply::End(1, Ending::Complete);
    say(&mut window, &computer, &[part("modello.\n\nPiccolo."), end]);
    for text in [
        "Sono il modello.",
        "Piccolo.",
        "Può contenere errori: controlla ciò che conta.",
    ] {
        assert!(window.has(text), "{text}");
    }

    window.click(Role::Switch, ENABLE);
    assert!(!computer.0.borrow().is_running);
    assert!(!window.has("Prova con una domanda") && !window.has("Sono il modello."));
    assert!(window.settings.pause().is_none());
}

#[test]
fn an_answer_can_be_stopped_and_a_failure_is_explained() {
    let (mut window, computer) = thinking(vec![model("piccolo", "Piccolo")]);
    window.click(Role::Radio, "Piccolo, 1,0 GB");
    window.click(Role::Switch, ENABLE);
    let ask = |window: &mut Window| {
        window.click(Role::TextField, "Domanda");
        window.write("Chi sei?");
        window.click(Role::Button, "Chiedi");
    };
    ask(&mut window);
    window.click(Role::Button, "Ferma");
    assert!(window.has("Hai fermato la risposta."));
    ask(&mut window);
    say(
        &mut window,
        &computer,
        &[ModelReply::Refused(Reason::Memory)],
    );
    assert!(window.has(
        "La memoria libera non basta a questo modello. Chiudi qualche applicazione, o scegli un modello più piccolo."
    ));
    // Rimosso mentre la pagina era aperta.
    computer.0.borrow_mut().installed.clear();
    window.click(Role::NavigationItem, "Aspetto");
    window.click(Role::NavigationItem, "Intelligenza artificiale");
    assert!(!window.has("Prova con una domanda"));
}

#[test]
fn the_user_decides_what_can_be_read_and_remembered() {
    let (mut window, computer) = thinking(vec![model("piccolo", "Piccolo")]);
    window.click(Role::Radio, "Piccolo, 1,0 GB");
    assert!(!window.has("Che cosa può leggere"));
    window.click(Role::Switch, ENABLE);
    assert!(window.has("Che cosa può leggere") && !window.has("Domande ricordate"));
    let ask = |window: &mut Window, number, question: &str| {
        window.click(Role::TextField, "Domanda");
        window.write(question);
        window.enter();
        let replies = [
            ModelReply::Ready,
            ModelReply::Part(number, "Eccomi.".into()),
            ModelReply::End(number, Ending::Complete),
        ];
        say(window, &computer, &replies);
    };
    ask(&mut window, 1, "Che cosa rallenta?");
    assert!(window.has("Oltre alla domanda non ha letto nulla."));
    assert!(!window.has("Domande ricordate"));

    window.click(Role::Switch, "Stato del computer");
    assert!(window.has("Il permesso scade tra 60 minuti."));
    window.click(Role::Radio, "Finché non lo tolgo");
    window.click(Role::Switch, "Domande precedenti");
    assert!(window.has("Il permesso vale finché non lo togli."));
    ask(&mut window, 2, "E adesso?");
    assert!(window.has("Per rispondere ha letto: Stato del computer."));
    assert!(window.has("Domande ricordate"));
    ask(&mut window, 3, "E dopo?");
    assert!(window.has("Per rispondere ha letto: Stato del computer, Domande precedenti."));

    window.click(Role::Switch, "Stato del computer");
    window.click(Role::Button, "Dimentica «E adesso?»");
    assert!(window.has("Dimentica «E dopo?»"));
    // Anche da spenta si può vedere e cancellare ciò che ricorda.
    window.click(Role::Switch, ENABLE);
    assert!(!window.has("Che cosa può leggere"));
    window.click(Role::Button, "Dimentica tutto");
    assert!(!window.has("Domande ricordate"));
}

#[test]
fn without_models_the_page_says_where_they_come_from() {
    let (mut window, _) = thinking(Vec::new());
    assert!(window.has(
        "Non ci sono modelli installati. Un amministratore ne può installare uno da RustyStore o da un file."
    ));
    window.click(Role::Button, "Installa o rimuovi");
    assert_eq!(window.settings.page(), Page::Applications);

    let mut window = Window::new(World::default());
    window.click(Role::NavigationItem, "Intelligenza artificiale");
    assert!(window.has(
        "L'intelligenza artificiale non è disponibile. Chiudi e riapri le Impostazioni per riprovare."
    ));
}

#[test]
fn a_model_is_not_presented_as_an_application() {
    let mut window = managing_applications(rusty_settings::Role::Administrator);
    let file = package("Qwen", "1.0.0", OWNER, "tipo = modello\n");
    choose_package(&mut window, Ok(Some(file)));
    assert!(window.has("Modello") && !window.has("Non chiede permessi."));
    unlock(&mut window, Ok(()));
    window.click(Role::Button, "Installa");
    advance_package(&mut window, Installation::Ended(Ok(())));
    assert!(window.has(
        "Il modello «Qwen» 1.0.0 è installato. Si usa dalla pagina «Intelligenza artificiale»."
    ));
}
