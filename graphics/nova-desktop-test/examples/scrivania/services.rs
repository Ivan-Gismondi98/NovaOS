//! Preferenze e permessi di una sessione finta, come li danno i servizi veri negli scenari `impostazioni`,
//! `impostazioni-rete` e `impostazioni-suoni`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use nova_app_manifest::{Kind, Manifest, Platform, Version};
use nova_audio_protocol::{AUTOMATIC, Device, Use};
use nova_backup_control::{CopyId, Item, Request as BackupRequest, State as BackupState};
use nova_browser::Secret;
use nova_clock_protocol::network::{Failure as TimeFailure, State as NetworkTime};
use nova_device_access_protocol::Card;
use nova_file_choice::{Chosen, Request as FileRequest, Wanted};
use nova_file_chooser::Owner;
use nova_intelligence::{
    Assistant, Choice as IntelligenceChoice, Engine, News, Passage, Permits, Window as Asker,
};
use nova_intelligence_protocol::engine::{
    Ending, Question as ModelQuestion, Reason, Reply as ModelReply,
};
use nova_intelligence_protocol::{
    Client, Failure as ModelFailure, Memory, Model as LanguageModel, Reply as IntelligenceReply,
    Request as IntelligenceRequest, Source,
};
use nova_net_protocol::Status;
use nova_net_protocol::names::State as NamesState;
use nova_net_simulator::sites::REVOKED;
use nova_net_simulator::{time, tls};
use nova_package::{MAX_HEAD, Package, SecretKey};
use nova_package_protocol::{Application, Refusal as PackageRefusal};
use nova_permissions::firewall::{self, Firewall, NameServer, Place, Router};
use nova_permissions::{Evaluation, Profile, Resource, Rule, rule};
use nova_preferences::{Gestures, Preferences, TimeZone};
use nova_sound::{Direction, Name};
use nova_system_sounds::protocol::{Outcome, Request};
use nova_system_sounds::{Catalog, Preferences as SoundPreferences, Volume, Wave};
use nova_update_protocol::{Refusal as UpdateRefusal, Versions};
use nova_update_search_control::{
    Activity, Choice, Found, Outcome as SearchOutcome, State as Search,
};
use nova_vpn_protocol::{Failure as VpnFailure, Phase, State as VpnState, Summary};
use nova_wifi_protocol::{Failure as WifiFailure, Phase as WifiPhase, Security};
use rusty_settings::Services as _;
use rusty_settings::{
    BackupContents, CardChange, CardError, CardList, Connection, Entry, FirewallChange, Grant,
    Installation, NearNetwork, PackageError, PackageFile, Page, Permission, Question, Refusal,
    Role, SavedNetwork, SavedVpn, SearchChange, SearchError, Sounds, UpdateError, UpdateFile, User,
    VpnChange, VpnError, Vpns, WRONG_SOUND, Wifi, WifiChange, facts, heard,
};
use rusty_shot::Places;

use crate::browser;
use crate::cards::{Cards, Model};
use crate::copies::Copies;
use crate::files;
use crate::session::{BROWSER, STORE, TERMINAL, TOOLS};
use crate::shell;

/// Indirizzi con cui il computer si presenta a una rete: uno solo per lei, e quello della scheda.
const OWN_ADDRESS: [u8; 6] = [0x02, 0x4e, 0x4f, 0x56, 0x41, 0x01];
pub(crate) const OWN_ADDRESS_TEXT: &str = "Indirizzo 02:4E:4F:56:41:01";
const CARD_ADDRESS: [u8; 6] = [0x52, 0x54, 0x00, 0x4e, 0x4f, 0x56];
const CATALOG: &str = include_str!("../../../../assets/audio/catalogo.txt");

/// Password di mario, come in `src/program.rs`.
pub(crate) const MARIO: &str = "cavallo batteria graffetta";
/// Password di anna, scelta dalle prove del servizio delle identità.
pub(crate) const PASSWORD: &str = "sole in terrazza";

/// Password delle reti del router, in `network/nova-wifi-router`.
pub(crate) const WIFI_PASSWORD: &str = "buonasera a tutti";

struct World {
    /// Assente senza la radio.
    wifi: Option<Wifi>,
    preferences: Preferences,
    is_changed: bool,
    gestures: Gestures,
    profiles: BTreeMap<String, String>,
    is_restored: bool,
    applications: Vec<Entry>,
    /// Quello dei Controlli rapidi.
    volume: Option<Volume>,
    /// Dispositivo con cui ascoltare, scelto dall'utente.
    speakers: u32,
    sounds: SoundPreferences,
    /// Che cosa serve a un'applicazione, con il suo nome, finché la finestra per scegliere un file non si apre.
    request: Option<(&'static str, FileRequest)>,
    /// Sito per cui il browser vuole una password, e ciò che l'utente ha scelto.
    password_site: Option<String>,
    credentials: Option<Option<(Secret, Secret)>>,
    /// Pagina delle impostazioni chiesta dal launcher.
    page: Option<Page>,
    /// Che cosa ha deciso l'utente.
    chosen: Option<Option<Chosen>>,
    /// Come [`Self::chosen`], per un file da salvare.
    saved: Option<Option<String>>,
    user: User,
    /// Come li crea `prepare`, in `src/program.rs`.
    users: Vec<User>,
    password: String,
    asks_password: bool,
    answer: Option<Result<(), Refusal>>,
    connection: Connection,
    /// Minuti dal 1970, regolati da un amministratore o dall'orologio del computer.
    now: u64,
    first: u64,
    time_source: TimeSource,
    copies: Copies,
    vpns: Vpns,
    updates: Updates,
    cards: Cards,
    packages: Vec<Application>,
    package: PackageChoice,
    assistant: Assistant<Thinker>,
}

impl World {
    /// Il server dei nomi è quello simulato: con il nome di un altro mostra il certificato sbagliato.
    fn reach_names(&mut self) {
        let firewall = self.connection.firewall.as_ref();
        let server = firewall.and_then(Firewall::names);
        let state = server.map_or(NamesState::Plain, |server| {
            if server.name == tls::VALID {
                NamesState::Ready
            } else {
                NamesState::Certificate
            }
        });
        if let Some(status) = &mut self.connection.status {
            status.names = state;
        }
    }

    /// Installa un'applicazione, o la aggiorna.
    fn add_package(&mut self, manifest: Manifest) {
        self.packages.retain(|known| known.name != manifest.name);
        self.packages.push(Application {
            version: manifest.version,
            kind: manifest.kind,
            ..package(&manifest.name)
        });
        self.applications
            .retain(|known| known.name != manifest.name);
        let permissions = manifest.permissions.into_iter();
        self.applications.push(Entry {
            name: manifest.name,
            title: manifest.title,
            permissions: permissions
                .map(|permission| Permission {
                    resource: permission.resource,
                    reason: permission.reason,
                    grant: match rule(Profile::Standard, permission.resource) {
                        Rule::Automatic => Grant::Allowed,
                        _ => Grant::Undecided,
                    },
                })
                .collect(),
        });
        self.applications
            .sort_by(|one, other| one.title.cmp(&other.title));
    }
}

/// I server dell'ora simulati da `nova-net-simulator`, `time.rs`, e che cosa succede scegliendoli.
const TIME_SERVERS: [TimeSource; 6] = [
    TimeSource(time::MUTE, Some(Err(TimeFailure::Network))),
    TimeSource(tls::REFUSED[2], Some(Err(TimeFailure::Certificate))),
    TimeSource(REVOKED, Some(Err(TimeFailure::Certificate))),
    TimeSource(time::FORGED, Some(Err(TimeFailure::Forged))),
    TimeSource(time::ABSURD, Some(Err(TimeFailure::TooFar))),
    TimeSource(tls::VALID, Some(Ok(()))),
];

/// I server da cui viene la data, e com'è andata.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TimeSource(&'static str, Option<Result<(), TimeFailure>>);

impl TimeSource {
    /// Quello scelto prima della prova, che non risponde.
    pub(crate) const MUTE: Self = TIME_SERVERS[0];
    /// Minuti di cui è avanti l'ora del server rispetto a quella del computer, come in `tools/nova-dev`, `network.rs`.
    const AHEAD: u64 = 120;
}

/// Grandezza del modello delle prove, e la frase che dice sempre: [`crate::check`] non li può conoscere.
const MODEL_SIZE: u64 = 117_888;
const ANSWER: &str = "Rispondo da questo computer senza rete";

/// Un modello che non si può leggere.
const BROKEN: &str = "rovinato";

/// I modelli dello scenario `intelligenza`, che `tools/nova-dev`, `intelligence.rs`, installa.
struct Thinker;

/// Risponde appena qualcuno legge la risposta.
#[derive(Default)]
struct Thought(VecDeque<ModelReply>);

impl nova_intelligence::System for Thinker {
    type Engine = Thought;

    fn models(&mut self) -> Vec<LanguageModel> {
        let model = |name: &str, title: &str, size| LanguageModel {
            name: name.into(),
            title: title.into(),
            size,
        };
        vec![
            model("prova", "Modello di prova", MODEL_SIZE),
            model(BROKEN, "Modello rovinato", 17),
        ]
    }

    fn choice(&mut self) -> IntelligenceChoice {
        IntelligenceChoice::default()
    }

    fn keep(&mut self, _choice: &IntelligenceChoice) -> io::Result<()> {
        Ok(())
    }

    fn start(&mut self, model: &LanguageModel) -> Result<Thought, ModelFailure> {
        let is_broken = model.name == BROKEN;
        let reply = if is_broken {
            ModelReply::Refused(Reason::Model)
        } else {
            ModelReply::Ready
        };
        Ok(Thought([reply].into()))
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
        let title = match source {
            Source::Documents => "Nomi dei documenti",
            other => other.title(),
        };
        Some(Passage {
            title: title.into(),
            text: title.into(),
        })
    }
}

impl Engine for Thought {
    fn ask(&mut self, question: &ModelQuestion) -> io::Result<()> {
        let number = question.number;
        self.0.push_back(ModelReply::Part(number, ANSWER.into()));
        self.0.push_back(ModelReply::End(number, Ending::Complete));
        Ok(())
    }

    fn news(&mut self) -> Option<News> {
        self.0.pop_front().map(News::Reply)
    }
}

/// L'applicazione che si sta scegliendo o installando.
#[derive(Default)]
struct PackageChoice {
    /// Cartella delle immagini attese: vedere [`files::package`].
    output: PathBuf,
    is_choosing: bool,
    chosen: Option<Result<Option<PackageFile>, PackageError>>,
    file: Option<PackageFile>,
    installation: Option<Installation<PackageError>>,
}

/// La versione che si sta scegliendo o installando.
#[derive(Default)]
struct Updates {
    versions: Option<Versions>,
    is_choosing: bool,
    chosen: Option<Result<Option<UpdateFile>, UpdateError>>,
    file: Option<UpdateFile>,
    installation: Option<Installation>,
    /// Assente se il computer non ha due versioni del sistema.
    search: Option<Search>,
}

#[derive(Clone)]
pub(crate) struct Services(Rc<RefCell<World>>);

impl Services {
    /// Pagina che le impostazioni devono mostrare.
    pub(crate) fn show_page(&self, page: Page) {
        self.0.borrow_mut().page = Some(page);
    }

    /// Le applicazioni chiedono ciò che `tools/nova-dev`, `create_desktop`, scrive nei loro manifesti.
    pub(crate) fn new(preferences: Preferences, name: &str, now: u64, first: u64) -> Self {
        let permission = |resource, reason: &str| Permission {
            resource,
            reason: reason.into(),
            grant: Grant::Undecided,
        };
        let entry = |name: &str, title: &str, permissions| Entry {
            name: name.into(),
            title: title.into(),
            permissions,
        };
        let recipes = vec![
            permission(Resource::Network, "Cerca ricette nuove."),
            permission(Resource::Microphone, "Scrive le ricette sotto dettatura."),
        ];
        let mut applications = vec![
            entry("appunti", "Appunti", Vec::new()),
            entry("ricette", "Ricette", recipes),
        ];
        let terminal = vec![
            permission(
                Resource::Documents,
                "Leggere i tuoi documenti con i comandi che scrivi.",
            ),
            permission(
                Resource::DocumentChanges,
                "Creare, spostare ed eliminare documenti con i comandi che scrivi.",
            ),
        ];
        if shell::is_installed() {
            applications.push(entry(TERMINAL, "RustyTerminal", terminal));
        }
        if std::env::args().nth(2).as_deref() == Some("terminale-strumenti") {
            let network = permission(Resource::Network, "Scaricare ciò che chiedi.");
            applications.push(entry(TOOLS, "Strumenti", vec![network]));
        }
        if browser::is_installed() {
            let internet = permission(Resource::Network, "Aprire i siti e cercare.");
            // Le applicazioni ordinarie possono avvisare senza chiederlo.
            let notices = Permission {
                resource: Resource::Notifications,
                reason: "Mostrare le notifiche dei siti a cui lo consenti.".into(),
                grant: Grant::Allowed,
            };
            applications.push(entry(BROWSER, nova_browser::TITLE, vec![internet, notices]));
        }
        Self(Rc::new(RefCell::new(World {
            wifi: None,
            preferences,
            is_changed: false,
            gestures: Gestures::default(),
            profiles: BTreeMap::new(),
            is_restored: false,
            applications,
            volume: None,
            speakers: AUTOMATIC,
            sounds: SoundPreferences::default(),
            request: None,
            password_site: None,
            credentials: None,
            page: None,
            chosen: None,
            saved: None,
            user: User {
                name: name.into(),
                role: match name {
                    crate::session::GUEST => Role::Guest,
                    "mario" => Role::Administrator,
                    _ => Role::Standard,
                },
            },
            users: [
                ("mario", Role::Administrator),
                ("anna", Role::Standard),
                ("luca", Role::Standard),
            ]
            .map(|(name, role)| User {
                name: name.into(),
                role,
            })
            .into(),
            asks_password: true,
            password: match name {
                "mario" => MARIO,
                _ => PASSWORD,
            }
            .into(),
            answer: None,
            connection: Connection {
                status: Some(status()),
                firewall: Some(Firewall::default()),
            },
            now,
            first,
            time_source: TimeSource::default(),
            copies: Copies::default(),
            vpns: Vpns::default(),
            updates: Updates::default(),
            packages: ["appunti", "ricette"].map(package).into(),
            package: PackageChoice::default(),
            assistant: Assistant::new(Thinker, Instant::now()),
            cards: Cards::default(),
        })))
    }

    /// Permessi dichiarati da un'applicazione, con il motivo.
    pub(crate) fn declared(&self, name: &str) -> Vec<(Resource, String)> {
        let world = self.0.borrow();
        let entries = world.applications.iter();
        entries
            .filter(|entry| entry.name == name)
            .flat_map(|entry| &entry.permissions)
            .map(|permission| (permission.resource, permission.reason.clone()))
            .collect()
    }

    /// Permessi ancora da chiedere. Come `services/nova-permissions` per un'applicazione installata.
    pub(crate) fn evaluate(&self, name: &str) -> Evaluation {
        let world = self.0.borrow();
        let mut evaluation = Evaluation::default();
        let entries = world.applications.iter();
        for permission in entries
            .filter(|entry| entry.name == name)
            .flat_map(|entry| &entry.permissions)
        {
            match permission.grant {
                Grant::Allowed => evaluation.allowed.insert(permission.resource),
                Grant::Denied => evaluation.denied.insert(permission.resource),
                _ => evaluation.ask.insert(permission.resource),
            }
        }
        evaluation
    }

    /// Il server dei nomi scelto prima che cominci la sessione.
    pub(crate) fn use_names(&self, server: &str) {
        let mut world = self.0.borrow_mut();
        if let Some(firewall) = &mut world.connection.firewall {
            firewall.set_names(NameServer::parse(&format!("10.0.2.2 {server}")));
        }
        world.reach_names();
    }

    /// Le protezioni scelte da mario valgono anche per chi entra dopo.
    pub(crate) fn protect(&self) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        let firewall = world.connection.firewall.as_mut();
        let firewall = firewall.ok_or(Refusal::Unavailable)?;
        let rule =
            firewall::Rule::parse("standard/ricette uscita * * * *").ok_or(Refusal::Unavailable)?;
        apply(firewall, FirewallChange::SetPlace(ROUTER, Place::Private))?;
        apply(firewall, FirewallChange::Add(rule))
    }

    /// Come usa i gesti il servizio grafico.
    pub(crate) fn gestures(&self) -> Gestures {
        let world = self.0.borrow();
        if world.is_restored {
            Gestures::default()
        } else {
            world.gestures.clone()
        }
    }

    /// Ciò che è salvato non cambia.
    pub(crate) fn restore_gestures(&self) {
        self.0.borrow_mut().is_restored = true;
    }

    /// Collega il disco delle copie, che può contenere quelle di un altro utente.
    pub(crate) fn plug_copies(&self, is_used: bool) {
        self.0.borrow_mut().copies.plug(is_used);
    }

    pub(crate) fn plug_card(&self, model: Model) {
        self.0.borrow_mut().cards.plug(model);
    }

    pub(crate) fn unplug_card(&self, model: Model) {
        self.0.borrow_mut().cards.unplug(model);
    }

    /// Vero una sola volta per ogni cambiamento dell'elenco, come l'avviso del sistema.
    pub(crate) fn are_cards_new(&self) -> bool {
        self.0.borrow_mut().cards.have_changed()
    }

    /// Le stesse schede, per la scrivania.
    pub(crate) fn connected_cards(&self) -> Vec<Card> {
        self.0.borrow().cards.list.connected.clone()
    }

    pub(crate) fn set_versions(&self, versions: Versions) {
        self.0.borrow_mut().updates.versions = Some(versions);
    }

    pub(crate) fn set_search(&self, search: Search) {
        self.0.borrow_mut().updates.search = Some(search);
    }

    /// La stessa ricerca, per la scrivania.
    pub(crate) fn update_search(&self) -> Option<Search> {
        self.0.borrow().updates.search
    }

    /// Le stesse VPN, per i Controlli rapidi.
    pub(crate) fn quick_vpns(&self) -> nova_desktop::Vpns {
        let world = self.0.borrow();
        let entries = world.vpns.entries.iter();
        nova_desktop::Vpns {
            entries: entries.map(|vpn| (vpn.id, vpn.name.clone())).collect(),
            state: world.vpns.state,
        }
    }

    /// Le reti del router, in `network/nova-wifi-router`.
    pub(crate) fn use_radio(&self, connected: Option<&str>) {
        let networks = [
            ("", Security::Wpa2),
            ("NOVA aperta", Security::Open),
            ("NOVA diretta", Security::Wpa3),
            ("NOVA prova", Security::Wpa2),
            ("NOVA tre", Security::Wpa3),
        ];
        self.0.borrow_mut().wifi = Some(Wifi {
            phase: match connected {
                Some(_) => WifiPhase::Connected,
                None => WifiPhase::Idle,
            },
            failure: None,
            is_searching: false,
            ssid: connected.unwrap_or_default().into(),
            networks: networks
                .map(|(name, security)| NearNetwork {
                    ssid: name.into(),
                    signal: -50,
                    security,
                })
                .into(),
            saved: Vec::new(),
        });
    }

    pub(crate) fn is_wifi_connected(&self) -> Option<bool> {
        let world = self.0.borrow();
        let wifi = world.wifi.as_ref()?;
        Some(wifi.phase == WifiPhase::Connected)
    }

    /// Lo stesso Wi-Fi, per i Controlli rapidi.
    pub(crate) fn quick_wifi(&self) -> Option<nova_desktop::Wifi> {
        let world = self.0.borrow();
        let wifi = world.wifi.as_ref()?;
        let near = wifi.networks.iter().map(|network| &network.ssid);
        Some(nova_desktop::Wifi {
            phase: wifi.phase,
            failure: wifi.failure,
            ssid: wifi.ssid.clone(),
            known: near
                .filter(|ssid| wifi.saved.iter().any(|saved| saved.ssid == **ssid))
                .cloned()
                .collect(),
        })
    }

    /// Dove trovare le applicazioni da installare.
    pub(crate) fn set_output(&self, output: PathBuf) {
        self.0.borrow_mut().package.output = output;
    }

    pub(crate) fn is_choosing_package(&self) -> bool {
        self.0.borrow().package.is_choosing
    }

    /// Le applicazioni come le ha lasciate mario nello scenario `impostazioni-applicazioni`.
    pub(crate) fn inherit_packages(&mut self) -> Result<(), String> {
        let output = self.0.borrow().package.output.clone();
        let file = open_package(files::package(&output, files::NEW_DIARY), "", 0);
        self.0.borrow_mut().package.file = file.ok();
        self.install_package()
            .and_then(|()| self.remove_package("appunti"))
            .map_err(|error| format!("{error:?}"))
    }

    /// Aggiunge RustyStore, con il permesso del suo manifesto.
    pub(crate) fn add_store(&self) {
        self.0.borrow_mut().applications.push(Entry {
            name: STORE.into(),
            title: rusty_store::TITLE.into(),
            permissions: vec![Permission {
                resource: Resource::Network,
                reason: "Scaricare le applicazioni dagli archivi che aggiungi.".into(),
                grant: Grant::Undecided,
            }],
        });
    }

    pub(crate) fn add_package(&self, manifest: Manifest) {
        self.0.borrow_mut().add_package(manifest);
    }

    pub(crate) fn is_administrator(&self) -> bool {
        self.0.borrow().user.role == Role::Administrator
    }

    /// Identificativo e nome delle applicazioni installate.
    pub(crate) fn installed(&self) -> Vec<(String, String)> {
        let world = self.0.borrow();
        let entries = world.applications.iter();
        entries
            .map(|entry| (entry.name.clone(), entry.title.clone()))
            .collect()
    }

    /// Minuti dal 1970.
    pub(crate) fn now(&self) -> u64 {
        self.0.borrow().now
    }

    pub(crate) fn time_source(&self) -> TimeSource {
        self.0.borrow().time_source
    }

    pub(crate) fn set_time_source(&self, source: TimeSource) {
        self.0.borrow_mut().time_source = source;
    }

    /// Un'applicazione chiede dove salvare un file.
    pub(crate) fn ask_place(&self, owner: &'static str, name: &str, file: &[u8]) {
        let file = Chosen {
            name: name.into(),
            content: file.into(),
        };
        self.0.borrow_mut().request = Some((owner, FileRequest::Save(file)));
    }

    /// Una richiesta della finestra con questo numero.
    pub(crate) fn ask_model(
        &self,
        number: u32,
        client: Client,
        request: &IntelligenceRequest,
    ) -> Option<IntelligenceReply> {
        let assistant = &mut self.0.borrow_mut().assistant;
        let window = Asker { number, client };
        Some(assistant.answer(window, request.clone(), Instant::now()))
    }

    /// Un'applicazione chiede un file da leggere.
    pub(crate) fn ask_file(&self, owner: &'static str, wanted: Wanted) {
        self.0.borrow_mut().request = Some((owner, FileRequest::Open(wanted)));
    }

    /// Il file scelto, o niente se l'utente ha rinunciato.
    pub(crate) fn take_chosen(&self) -> Option<Option<Chosen>> {
        self.0.borrow_mut().chosen.take()
    }

    /// Con quale nome l'utente ha salvato il file, o niente se ha rinunciato.
    pub(crate) fn take_saved(&self) -> Option<Option<String>> {
        self.0.borrow_mut().saved.take()
    }

    /// Sito per cui il browser vuole una password.
    pub(crate) fn take_password_site(&self) -> Option<String> {
        self.0.borrow_mut().password_site.take()
    }

    /// La finestra delle password è chiusa: senza una voce l'utente ha rinunciato.
    pub(crate) fn finish_password(&self) {
        self.0.borrow_mut().credentials.get_or_insert(None);
    }

    pub(crate) fn has_credentials(&self) -> bool {
        self.0.borrow().credentials.is_some()
    }

    /// La finestra da aprire.
    pub(crate) fn take_request(&self) -> Option<(&'static str, FileRequest)> {
        self.0.borrow_mut().request.take()
    }

    /// La finestra è chiusa: senza un file l'utente ha rinunciato.
    pub(crate) fn finish_choice(&self, is_saving: bool) {
        let mut world = self.0.borrow_mut();
        if is_saving {
            world.saved.get_or_insert(None);
        } else if std::mem::take(&mut world.updates.is_choosing) {
            world.updates.chosen.get_or_insert(Ok(None));
        } else if std::mem::take(&mut world.package.is_choosing) {
            world.package.chosen.get_or_insert(Ok(None));
        } else {
            world.chosen.get_or_insert(None);
        }
    }

    pub(crate) fn has_saved(&self) -> bool {
        self.0.borrow().saved.is_some()
    }

    pub(crate) fn has_chosen(&self) -> bool {
        let world = self.0.borrow();
        world.chosen.is_some() || world.updates.chosen.is_some() || world.package.chosen.is_some()
    }

    pub(crate) fn time_zone(&self) -> TimeZone {
        self.0.borrow().preferences.time_zone
    }

    /// Preferenze, se loro o la data sono cambiate dall'ultima volta.
    pub(crate) fn take_change(&self) -> Option<Preferences> {
        let mut world = self.0.borrow_mut();
        std::mem::take(&mut world.is_changed).then_some(world.preferences)
    }
}

/// Indirizzi che la rete simulata assegna: vedere `network/nova-net-simulator`.
fn status() -> Status {
    Status {
        is_connected: true,
        address: Some(([10, 0, 2, 0x56].into(), 24)),
        router: Some([10, 0, 2, 2].into()),
        name_servers: [Some([10, 0, 2, 2].into()), None, None],
        addresses_v6: [None; 2],
        router_card: Some(ROUTER.0),
        names: NamesState::Plain,
    }
}

const ROUTER: Router = Router([2, 0, 0, 0, 0, 1]);

fn apply(firewall: &mut Firewall, change: FirewallChange) -> Result<(), Refusal> {
    match change {
        FirewallChange::SetPlace(router, place) => firewall.set_place(router, place),
        FirewallChange::Add(rule) => firewall.add(rule, true),
        FirewallChange::Remove(rule) => firewall.remove(&rule),
        FirewallChange::SetNames(server) => {
            firewall.set_names(server);
            Ok(())
        }
    }
    .map_err(|_| Refusal::Unavailable)
}

/// Come le crea `tools/nova-dev`.
fn package(name: &str) -> Application {
    Application {
        name: name.into(),
        version: Version {
            major: 1,
            minor: 0,
            patch: 0,
        },
        kind: Kind::Application,
        platform: Platform::Nova,
        key: Some(SecretKey::new(&[1; 32]).public()),
    }
}

/// Come `rusty-settings`, `installation.rs`.
fn open_package(path: PathBuf, name: &str, length: u64) -> Result<PackageFile, PackageError> {
    let mut data = fs::read(path).map_err(|_| PackageError::Unreadable)?;
    data.truncate(MAX_HEAD);
    let head = data
        .first_chunk()
        .and_then(|prefix| nova_package::head_length(prefix).ok());
    let head = head.and_then(|length| data.get(..length));
    let package = Package::parse(head.unwrap_or_default()).map_err(|_| PackageError::Format)?;
    Ok(PackageFile {
        name: name.into(),
        length,
        key: package.key,
        manifest: package.manifest,
    })
}

impl Owner for Services {
    /// Come `rusty-settings`, `installation.rs`.
    fn offer(&mut self, name: &str, length: u64) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if world.package.is_choosing {
            let package = &mut world.package;
            let chosen = open_package(files::package(&package.output, name), name, length);
            package.file = chosen.clone().ok();
            package.chosen = Some(chosen.map(Some));
            return Ok(());
        }
        let updates = &mut world.updates;
        let file = UpdateFile {
            name: name.into(),
            length,
            version: [1, 1, 0],
        };
        let is_version = name != files::RUINED;
        updates.file = is_version.then(|| file.clone());
        updates.chosen = Some(updates.file.clone().map(Some).ok_or(UpdateError::Format));
        Ok(())
    }

    fn serve(&mut self, _: File) {}

    fn send(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().chosen = Some(Some(Chosen {
            name: name.into(),
            content: content.into(),
        }));
        Ok(())
    }

    fn saved(&mut self, name: &str) {
        self.0.borrow_mut().saved = Some(Some(name.into()));
    }

    fn give_path(&mut self, _: &str) -> Result<(), String> {
        Err("percorso non previsto".into())
    }

    fn is_gone(&self) -> bool {
        false
    }
}

impl nova_browser::Keeper for Services {
    fn ask(&mut self, name: &str, content: &[u8]) -> Result<(), &'static str> {
        self.ask_place(nova_browser::TITLE, name, content);
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<String>> {
        self.0.borrow_mut().saved.take()
    }
}

impl nova_browser::Vault for Services {
    fn ask(&mut self, origin: &str) -> Result<(), &'static str> {
        self.0.borrow_mut().password_site = Some(origin.into());
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<(Secret, Secret)>> {
        self.0.borrow_mut().credentials.take()
    }
}

impl nova_password_chooser::Owner for Services {
    fn give(&mut self, user: &str, password: &str) -> Result<(), String> {
        let secret = |text: &str| Secret::new(text.into());
        self.0.borrow_mut().credentials = Some(Some((secret(user), secret(password))));
        Ok(())
    }

    fn is_gone(&self) -> bool {
        false
    }
}

impl Places for Services {
    fn ask(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        self.ask_place(rusty_shot::TITLE, name, file);
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<String>> {
        self.take_saved()
    }
}

impl rusty_settings::Services for Services {
    fn preferences(&mut self) -> Result<Preferences, String> {
        Ok(self.0.borrow().preferences)
    }

    fn change(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let changed = world.preferences.changed(text);
        world.preferences = changed.map_err(|error| format!("{error:?}"))?;
        world.is_changed = true;
        Ok(())
    }

    fn gestures(&mut self) -> Result<Gestures, String> {
        Ok(self.0.borrow().gestures.clone())
    }

    fn change_gestures(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let changed = world.gestures.changed(text);
        world.gestures = changed.map_err(|error| format!("{error:?}"))?;
        Ok(())
    }

    fn profiles(&mut self) -> Result<Vec<String>, String> {
        Ok(self.0.borrow().profiles.keys().cloned().collect())
    }

    fn read_profile(&mut self, name: &str) -> Result<String, String> {
        let world = self.0.borrow();
        world.profiles.get(name).cloned().ok_or("assente".into())
    }

    fn save_profile(&mut self, name: &str, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.profiles.insert(name.into(), text.into());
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
        let entries = world.applications.iter_mut();
        let permissions = entries
            .filter(|entry| entry.name == name)
            .flat_map(|entry| &mut entry.permissions);
        for permission in permissions.filter(|permission| permission.resource == resource) {
            permission.grant = if is_allowed {
                Grant::Allowed
            } else {
                Grant::Denied
            };
        }
        Ok(())
    }

    /// Come `audio/nova-sound-manager`.
    fn volume(&mut self) -> Option<Volume> {
        self.0.borrow().volume
    }

    fn set_volume(&mut self, volume: Volume) -> Option<Volume> {
        self.0.borrow_mut().volume = Some(volume);
        Some(volume)
    }

    /// Le due schede di `tools/nova-dev`, `vm.rs`. Quelle virtuali non hanno un nome.
    fn sound_devices(&mut self) -> Vec<Device> {
        let world = self.0.borrow();
        if world.volume.is_none() {
            return Vec::new();
        }
        let device = |number, capture| Device {
            number,
            playback: match world.speakers {
                AUTOMATIC if number == 1 => Use::Automatic,
                speakers if speakers == number => Use::Chosen,
                _ => Use::Available,
            },
            capture,
            is_removable: false,
            name: Name::EMPTY,
        };
        vec![device(1, Use::Absent), device(2, Use::Automatic)]
    }

    fn choose_sound_device(&mut self, _direction: Direction, number: u32) -> bool {
        self.0.borrow_mut().speakers = number;
        true
    }

    fn sounds(&mut self) -> Result<Sounds, String> {
        let world = self.0.borrow();
        let catalog = Catalog::parse(CATALOG).map_err(|error| format!("{error:?}"))?;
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
        let sounds = &mut self.0.borrow_mut().sounds;
        match *request {
            Request::SetProfile(profile) => sounds.select(profile),
            Request::SetVolume(volume) => sounds.volume = volume,
            Request::SetEnabled { id, is_enabled } => {
                let catalog = Catalog::parse(CATALOG).map_err(|error| format!("{error:?}"))?;
                let sound = catalog.find(id).ok_or("evento sconosciuto")?;
                sounds
                    .set_enabled(sound, is_enabled)
                    .map_err(|error| format!("{error:?}"))?;
            }
            Request::Reset => *sounds = SoundPreferences::default(),
            _ => return Err("richiesta inattesa".into()),
        }
        Ok(())
    }

    fn listen(&mut self, _: &str) -> Result<(), String> {
        heard(if self.0.borrow().sounds.is_silent() {
            Outcome::Disabled
        } else {
            Outcome::Played
        })
    }

    /// Come `audio/nova-sound-manager`.
    fn replace_sound(&mut self, id: &str, content: &[u8]) -> Result<(), String> {
        Wave::parse(content).map_err(|_| WRONG_SOUND)?;
        let catalog = Catalog::parse(CATALOG).map_err(|error| format!("{error:?}"))?;
        let sound = catalog.find(id).ok_or("evento sconosciuto")?;
        let sounds = &mut self.0.borrow_mut().sounds;
        let replaced = sounds.set_replaced(sound, true);
        replaced.map_err(|error| format!("{error:?}"))
    }

    fn choose_file(&mut self, wanted: &Wanted) -> Result<(), String> {
        self.0.borrow_mut().request = Some(("Impostazioni", FileRequest::Open(wanted.clone())));
        Ok(())
    }

    fn chosen_file(&mut self) -> Option<Option<Chosen>> {
        self.0.borrow_mut().chosen.take()
    }

    fn wanted_page(&mut self) -> Option<Page> {
        self.0.borrow_mut().page.take()
    }

    fn user(&mut self) -> Result<User, String> {
        Ok(self.0.borrow().user.clone())
    }

    fn versions(&mut self) -> Option<Versions> {
        self.0.borrow().updates.versions
    }

    fn choose_update(&mut self) -> Result<(), String> {
        let wanted = Wanted::new(&["nova"], 1).ok_or("richiesta errata")?;
        let world = &mut *self.0.borrow_mut();
        world.request = Some(("Impostazioni", FileRequest::OpenParts(wanted)));
        world.updates.is_choosing = true;
        Ok(())
    }

    fn chosen_update(&mut self) -> Option<Result<Option<UpdateFile>, UpdateError>> {
        self.0.borrow_mut().updates.chosen.take()
    }

    fn forget_update(&mut self) {
        self.0.borrow_mut().updates.file = None;
    }

    /// Finisce subito: quanto è già copiato cambia da una prova all'altra, e non si guarda.
    fn install_update(&mut self) -> Result<(), UpdateError> {
        let updates = &mut self.0.borrow_mut().updates;
        let file = updates.file.take().ok_or(UpdateError::Unreadable)?;
        let result = if file.name == files::ALTERED {
            Err(UpdateError::Refused(UpdateRefusal::Signature))
        } else {
            if let Some(versions) = &mut updates.versions {
                versions.ready = Some(file.version);
            }
            Ok(())
        };
        updates.installation = Some(Installation::Ended(result));
        Ok(())
    }

    fn installation(&mut self) -> Installation {
        let state = self.0.borrow_mut().updates.installation.take();
        state.unwrap_or(Installation::Running(0))
    }

    fn stop_update(&mut self) {}

    fn intelligence(&mut self, request: &IntelligenceRequest) -> Option<IntelligenceReply> {
        self.ask_model(1, Client::Settings, request)
    }

    /// Uno scaricamento finisce appena qualcuno l'ha visto cominciare, come [`Self::install_update`].
    fn search(&mut self) -> Option<Search> {
        let updates = &mut self.0.borrow_mut().updates;
        let seen = updates.search;
        if let (Some(search), Some(versions)) = (&mut updates.search, &mut updates.versions)
            && search.activity != Activity::Idle
            && let Some(found) = search.found.take()
        {
            versions.ready = Some(found.version);
            search.activity = Activity::Idle;
            search.outcome = Some(SearchOutcome::Installed(found.version));
            search.revision += 1;
        }
        seen
    }

    /// Una ricerca finisce subito.
    fn change_search(&mut self, change: SearchChange) -> Result<(), SearchError> {
        let world = &mut *self.0.borrow_mut();
        let output = &world.package.output;
        let search = world.updates.search.as_mut();
        let search = search.ok_or(SearchError::Unavailable)?;
        match change {
            SearchChange::SetDaily(false) => search.choice = Choice::Off,
            SearchChange::SetDaily(true) => {
                search.choice = Choice::Daily;
                search.last_search = Some(world.now * 60);
                search.found = Some(Found {
                    version: [1, 1, 0],
                    length: files::version_length(output).map_err(|_| SearchError::Refused)?,
                });
                search.outcome = Some(SearchOutcome::Found);
            }
            SearchChange::Install => search.activity = Activity::Installing { done: 0, total: 0 },
            SearchChange::Search | SearchChange::Stop => return Err(SearchError::Unavailable),
        }
        search.revision += 1;
        Ok(())
    }

    fn packages(&mut self) -> Option<Vec<Application>> {
        Some(self.0.borrow().packages.clone())
    }

    fn choose_package(&mut self) -> Result<(), String> {
        let wanted = Wanted::new(&["nova"], 1).ok_or("richiesta errata")?;
        let world = &mut *self.0.borrow_mut();
        world.request = Some(("Impostazioni", FileRequest::OpenParts(wanted)));
        world.package.is_choosing = true;
        Ok(())
    }

    fn chosen_package(&mut self) -> Option<Result<Option<PackageFile>, PackageError>> {
        self.0.borrow_mut().package.chosen.take()
    }

    fn forget_package(&mut self) {
        self.0.borrow_mut().package.file = None;
    }

    /// Finisce subito, come [`Self::install_update`].
    fn install_package(&mut self) -> Result<(), PackageError> {
        let world = &mut *self.0.borrow_mut();
        let file = world.package.file.take().ok_or(PackageError::Unreadable)?;
        let result = if file.name == files::DAMAGED {
            Err(PackageError::Refused(PackageRefusal::Package))
        } else {
            world.add_package(file.manifest);
            Ok(())
        };
        world.package.installation = Some(Installation::Ended(result));
        Ok(())
    }

    fn package_installation(&mut self) -> Installation<PackageError> {
        let state = self.0.borrow_mut().package.installation.take();
        state.unwrap_or(Installation::Running(0))
    }

    fn stop_package(&mut self) {}

    fn remove_package(&mut self, name: &str) -> Result<(), PackageError> {
        let world = &mut *self.0.borrow_mut();
        world.packages.retain(|known| known.name != name);
        world.applications.retain(|known| known.name != name);
        Ok(())
    }

    fn asks_password(&mut self) -> bool {
        self.0.borrow().asks_password
    }

    fn ask(&mut self, question: &Question<'_>) {
        let mut world = self.0.borrow_mut();
        let person = |name: &str, role| User {
            name: name.into(),
            role,
        };
        let is_right = match *question {
            Question::ChangePassword { old, .. } => world.password == old,
            Question::Administer { password } => world.password == password,
            _ => true,
        };
        let place = |users: &[User], name: &str| users.iter().position(|user| user.name == name);
        match *question {
            Question::ChangePassword { new, .. } if is_right => world.password = new.into(),
            Question::Create { name, role, .. } => world.users.push(person(name, role)),
            Question::SetRole { name, role } => {
                if let Some(index) = place(&world.users, name) {
                    world.users[index].role = role;
                }
            }
            Question::SetAsksPassword(asks) => world.asks_password = asks,
            Question::Delete { name } => {
                if let Some(index) = place(&world.users, name) {
                    world.users.remove(index);
                }
            }
            _ => {}
        }
        world.answer = Some(if is_right {
            Ok(())
        } else {
            Err(Refusal::Wrong)
        });
    }

    fn users(&mut self) -> Result<Vec<User>, Refusal> {
        Ok(self.0.borrow().users.clone())
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.0.borrow_mut().answer.take()
    }

    fn cards(&mut self) -> Option<CardList> {
        let world = self.0.borrow();
        (world.user.role != Role::Guest).then(|| world.cards.list.clone())
    }

    fn change_cards(&mut self, change: CardChange) -> Result<(), CardError> {
        let world = &mut *self.0.borrow_mut();
        world.cards.change(change, world.now * 60)
    }

    fn wifi(&mut self) -> Option<Wifi> {
        self.0.borrow().wifi.clone()
    }

    /// Senza attese: il servizio vero cerca e si collega in qualche secondo.
    fn change_wifi(&mut self, change: WifiChange<'_>) -> Result<(), WifiFailure> {
        let mut world = self.0.borrow_mut();
        let wifi = world.wifi.as_mut().ok_or(WifiFailure::NoRadio)?;
        match change {
            WifiChange::Search => return Ok(()),
            WifiChange::Connect { ssid, password, .. } => {
                if password != Some(WIFI_PASSWORD) {
                    wifi.failure = Some(WifiFailure::WrongPassphrase);
                    return Ok(());
                }
                wifi.saved.push(SavedNetwork {
                    ssid: ssid.into(),
                    address: Some(OWN_ADDRESS),
                    is_card: false,
                });
                wifi.ssid = ssid.into();
            }
            WifiChange::ConnectSaved(ssid) => wifi.ssid = ssid.into(),
            WifiChange::Disconnect => wifi.ssid.clear(),
            WifiChange::Forget(ssid) => {
                wifi.saved.retain(|saved| saved.ssid != ssid);
                return Ok(());
            }
            WifiChange::ChooseAddress { ssid, is_card } => {
                let mut saved = wifi.saved.iter_mut();
                let saved = saved.find(|saved| saved.ssid == ssid);
                let saved = saved.ok_or(WifiFailure::NotSaved)?;
                saved.is_card = is_card;
                saved.address = Some(if is_card { CARD_ADDRESS } else { OWN_ADDRESS });
                return Ok(());
            }
        }
        wifi.failure = None;
        wifi.phase = if wifi.ssid.is_empty() {
            WifiPhase::Idle
        } else {
            WifiPhase::Connected
        };
        Ok(())
    }

    fn vpns(&mut self) -> Option<Vpns> {
        let world = self.0.borrow();
        (world.user.role != Role::Guest).then(|| world.vpns.clone())
    }

    /// Il contenuto di `Casa.conf`.
    fn describe_vpn(&mut self, _: u32) -> Option<Summary> {
        Some(Summary {
            server: "vpn.prova:51820".into(),
            addresses: vec!["10.9.0.2/32".into(), "fd00:9::2/128".into()],
            networks: vec!["0.0.0.0/0".into(), "::/0".into()],
            name_servers: vec!["10.9.0.1".into()],
            is_exclusive: true,
            ..Summary::default()
        })
    }

    fn change_vpn(&mut self, change: VpnChange) -> Result<(), VpnError> {
        let vpns = &mut self.0.borrow_mut().vpns;
        match change {
            VpnChange::Connect(id) => {
                vpns.state = VpnState {
                    phase: Phase::Connected,
                    active: Some(id),
                    is_exclusive: true,
                    ..VpnState::default()
                };
            }
            VpnChange::Disconnect => vpns.state = VpnState::default(),
            VpnChange::Remove(id) => vpns.entries.retain(|vpn| vpn.id != id),
        }
        Ok(())
    }

    fn prepare_vpn(&mut self, _: &[u8]) -> Result<Summary, VpnError> {
        self.describe_vpn(0)
            .ok_or(VpnError::Refused(VpnFailure::Request))
    }

    fn add_vpn(&mut self, name: &str) -> Result<(), VpnError> {
        let entries = &mut self.0.borrow_mut().vpns.entries;
        entries.push(SavedVpn {
            id: entries.len() as u32 + 1,
            name: name.into(),
        });
        Ok(())
    }

    fn network(&mut self) -> Connection {
        self.0.borrow().connection.clone()
    }

    fn change_firewall(&mut self, change: &FirewallChange) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        let firewall = world.connection.firewall.as_mut();
        apply(firewall.ok_or(Refusal::Unavailable)?, change.clone())?;
        world.reach_names();
        Ok(())
    }

    fn date(&mut self) -> u64 {
        self.now() * 60
    }

    fn is_date_corrected(&mut self) -> Option<bool> {
        let world = self.0.borrow();
        Some(world.now != world.first)
    }

    fn set_date(&mut self, date: Option<u64>) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        world.now = date.map_or(world.first, |date| date / 60);
        world.is_changed = true;
        Ok(())
    }

    fn network_time(&mut self) -> Option<NetworkTime> {
        let TimeSource(servers, outcome) = self.0.borrow().time_source;
        Some(NetworkTime {
            servers: servers.into(),
            outcome,
        })
    }

    fn set_time_servers(&mut self, servers: &str) -> Result<(), Refusal> {
        let mut world = self.0.borrow_mut();
        let mut known = TIME_SERVERS.into_iter();
        let known = known.find(|TimeSource(name, _)| *name == servers);
        world.time_source = known.unwrap_or_default();
        let status = world.connection.status.unwrap_or_default();
        if !servers.is_empty() && status.names == NamesState::Certificate {
            // Il nome del server resta senza indirizzo.
            world.time_source.1 = Some(Err(TimeFailure::Network));
        }
        if world.time_source.1 == Some(Ok(())) {
            world.now = world.first + TimeSource::AHEAD;
            world.is_changed = true;
        }
        Ok(())
    }

    fn backups(&mut self) -> Option<BackupState> {
        Some(self.0.borrow().copies.state)
    }

    fn backup_contents(&mut self) -> BackupContents {
        self.0.borrow().copies.contents.clone()
    }

    fn backup_items(&mut self, _: CopyId, folder: &str) -> Option<Vec<Item>> {
        Some(crate::files::items(folder))
    }

    fn change_backups(&mut self, request: &BackupRequest<'_>) -> bool {
        let now = self.date();
        self.0.borrow_mut().copies.change(request, now)
    }

    fn keep_restored(&mut self) -> bool {
        true
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        facts("x86_64")
    }
}
