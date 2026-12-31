//! Un computer finto con la vera scrivania e le vere regole delle finestre, che annota le azioni di chi lo usa.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};

use nova_app_protocol::{Controls, FilesPage, Network, Opening, System, Volume};
use nova_assistant::NovaAssistant;
use nova_desktop::{Command, DockLook, End, Finder, Installed, Part, State, Titles, WifiChange};
use nova_desktop_test::{CRASH, Notes, SIZE};
use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{
    Button, Cargo, Configuration, EventKind, Image, KeyboardLayout, Modifiers, Panel, Phase, Point,
    Request, ScreenInfo, Shortcut, Size, Speech, Title, TransparencyCost, WindowId,
};
use nova_file_chooser::Chooser;
use nova_input_manager::title_clicks;
use nova_interaction::{Direction, Interaction, Operation};
use nova_login::Purpose;
use nova_permissions::Resource;
use nova_preferences::{Applications, Preferences};
use nova_theme::MinuteOfDay;
use nova_ui::core::{Rect, Role};
use nova_ui::{Application, ClipboardRequest, View};
use nova_update_protocol::Versions;
use nova_update_search_control::{Activity, Choice, State as Search};
use nova_window_manager::{ClientId, Fill, MemoryId, WindowKey};
use rusty_disks::Repair;
use rusty_files::Files;
use rusty_monitor::Monitor;
use rusty_photos::Photos;
use rusty_security::Security;
use rusty_settings::{SearchChange, Services as _, Settings, VpnChange};
use rusty_store::Store;
use rusty_terminal::Terminal;
use rusty_vault::Vault;

use crate::assistant::Helper;
use crate::browser;
use crate::cards::Model;
use crate::comune::{self, Desk, Outcome};
use crate::copies;
use crate::disks::{self, Asked, Images, Opener};
use crate::files::{self, Sticks, Wanted};
use crate::linux::{self, Foreign};
use crate::login::{Exit, Guard};
use crate::monitor::{self, Measures};
use crate::security::Protections;
use crate::services::{Services, TimeSource};
use crate::shell::{Live, Wanted as WantedApplications};
use crate::shot;
use crate::store::{self, Shop};
use crate::terminal::Shell as Tools;
use crate::vault::{self, Safe};

const SCREEN: (u32, u32) = (1280, 800);
/// Millesimi di immagine al secondo, come dichiara la scheda di QEMU.
const REFRESH: u32 = 75_000;
/// Minuti da mezzanotte a quando la macchina virtuale si accende.
const START: u64 = 9 * 60 + 30;
/// Mezzanotte UTC del 26 dicembre 2026.
const DATE: u64 = 1_798_243_200;
/// Con il fuso orario iniziale.
const SHOWN: &str = "10:30";

/// Quando la macchina virtuale si accende, in minuti dal 1970. I certificati dei siti veri valgono pochi mesi: con loro
/// il giorno è oggi, come in `tools/nova-dev`, `desktop.rs`.
fn start() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let day = match now {
        Ok(now) if env::args().nth(2).as_deref() == Some("browser-veri") => now.as_secs() / 86_400,
        _ => DATE / 86_400,
    };
    day * 24 * 60 + START
}
const MINUTES: u64 = 6;
/// Con il motore vero di NOVA Browser, che in QEMU è lento.
const MANY_MINUTES: u64 = 20;
/// Con la voce naturale, che in emulazione prepara una frase in un quarto d'ora.
const NATURAL_VOICE_MINUTES: u64 = 40;
/// Applicazioni installate, che sono lo stesso programma.
pub(crate) const APPLICATIONS: [&str; 2] = ["appunti", "ricette"];
/// Applicazione del sistema, con la descrizione del suo manifesto.
pub(crate) const SETTINGS: &str = "impostazioni";
const SETTINGS_DESCRIPTION: &str = "Aspetto, scrivania, suoni e permessi delle applicazioni";
pub(crate) const FILES: &str = "rustyfiles";
const FILES_DESCRIPTION: &str = "Documenti, dischi esterni e Cestino";
pub(crate) const DISKS: &str = "rustydisks";
const DISKS_DESCRIPTION: &str = "Controlla e ripara i dischi esterni";
pub(crate) const ASSISTANT: &str = "nova-assistant";
const ASSISTANT_DESCRIPTION: &str = "Domande e comandi in italiano, senza rete";
pub(crate) const MONITOR: &str = "rustymonitor";
const MONITOR_DESCRIPTION: &str = "Processore e memoria usati da ogni applicazione";
pub(crate) const PHOTOS: &str = "rustyphotos";
const PHOTOS_DESCRIPTION: &str = "Fotografie e immagini";
pub(crate) const SECURITY: &str = "rustysecurity";
const SECURITY_DESCRIPTION: &str = "Protezioni del computer e registro delle operazioni";
pub(crate) const STORE: &str = "rustystore";
pub(crate) const VAULT: &str = "rustyvault";
const VAULT_DESCRIPTION: &str = "Conserva le tue password in un archivio cifrato";
const STORE_DESCRIPTION: &str = "Cerca, installa e aggiorna le applicazioni";
pub(crate) const SHOT: &str = "rustyshot";
const SHOT_DESCRIPTION: &str = "Immagini dello schermo";
pub(crate) const BROWSER: &str = "nova-browser";
const BROWSER_DESCRIPTION: &str = "Pagine web con un motore isolato";
/// Finestra di sistema per scegliere un file, che non è un'applicazione.
const CHOOSER: &str = "scelta-file";
const PASSWORD_CHOOSER: &str = "scelta-password";
/// Programmi per Linux, con la loro shell.
pub(crate) const TOOLS: &str = "strumenti";
/// La shell di NOVA OS.
pub(crate) const TERMINAL: &str = "rustyterminal";
const TERMINAL_DESCRIPTION: &str = "Comandi e programmi da usare con la tastiera";
/// Programma per Linux che apre una propria finestra.
pub(crate) const WINDOWS: &str = "finestre";
/// Le applicazioni vere di ArtCraft, al cui posto qui si apre Appunti.
pub(crate) const CRAFTS: [(&str, &str); 22] = [
    ("wordcraft", "WordCraft"),
    ("gridcraft", "GridCraft"),
    ("deckcraft", "DeckCraft"),
    ("pdfcraft", "PDFCraft"),
    ("photocraft", "PhotoCraft"),
    ("vectorcraft", "VectorCraft"),
    ("filmcraft", "FilmCraft"),
    ("lightcraft", "LightCraft"),
    ("effectcraft", "EffectCraft"),
    ("anicraft", "AniCraft"),
    ("designcraft", "DesignCraft"),
    ("figcraft", "FigCraft"),
    ("texturecraft", "TextureCraft"),
    ("materialcraft", "MaterialCraft"),
    ("soundcraft", "SoundCraft"),
    ("cadcraft", "CADCraft"),
    ("stencilcraft", "StencilCraft"),
    ("craft-anything", "Craft Anything"),
    ("notepadrr", "NotepadRR"),
    ("rscode", "RSCode"),
    ("codium", "VSCodium"),
    ("brave", "Brave"),
];
/// Claude Code vero, al cui posto qui si apre una shell finta.
pub(crate) const CLAUDE_CODE: &str = "claude-code";
/// Tempi inventati: servono solo a occupare lo spazio di quelli veri, che la prova non confronta.
const COST: TransparencyCost = TransparencyCost {
    without: Duration::from_micros(40_000),
    with: Duration::from_micros(50_000),
    limit: Duration::from_micros(6_667),
};
/// Con queste parole inizia il testo che li contiene.
const MEASURED: &str = "Su questo computer";
/// Unità di uno scatto della rotellina, come `SCROLL` di `nova-input-manager`.
const WHEEL: i32 = 48;
const NOW: Duration = Duration::ZERO;
/// L'ospite non ha una password, quindi non può bloccare lo schermo.
pub(crate) const GUEST: &str = "ospite";
/// Dura almeno quanto la pressione che apre Edit Mode.
const HOLD: Duration = Duration::from_secs(4);

/// Ciò che un programma disegna in una finestra.
pub(crate) struct Picture {
    pub(crate) window: WindowId,
    pub(crate) view: View,
    memory: Option<MemoryId>,
    size: Option<Size>,
    /// Ultima immagine consegnata, e dove.
    last: (Image, Vec<u8>),
    /// Programma per Linux, che disegna da sé.
    foreign: Option<Foreign>,
    /// Ciò che il servizio sa di poter lasciare uscire.
    cargo: Option<Cargo>,
}

impl Picture {
    pub(crate) fn new(window: WindowId, view: View) -> Self {
        Self {
            window,
            view,
            memory: None,
            size: None,
            last: (Image::First, Vec::new()),
            foreign: None,
            cargo: None,
        }
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.memory.is_some()
    }

    /// Porta l'immagine all'ultimo stato.
    pub(crate) fn draw(
        &mut self,
        desk: &mut Desk,
        client: ClientId,
        configuration: Option<Configuration>,
        app: &dyn Application,
    ) -> Outcome {
        if let Some(foreign) = &self.foreign {
            let pixels = foreign.pixels();
            return self.show(desk, client, configuration, &pixels);
        }
        self.view.invalidate();
        if let Some(text) = self.view.take_description(app) {
            let request = Request::Describe(self.window, Speech::new(&text));
            desk.request(client, &request)?;
        }
        let cargo = self.view.cargo(app);
        if cargo != self.cargo {
            self.cargo = cargo;
            desk.request(client, &Request::Carry(self.window, cargo))?;
        }
        self.view.draw(app)?;
        let pixels = self.view.image().ok_or("immagine assente")?.frame();
        let pixels = pixels.to_vec();
        self.show(desk, client, configuration, &pixels)
    }

    fn show(
        &mut self,
        desk: &mut Desk,
        client: ClientId,
        configuration: Option<Configuration>,
        pixels: &[u8],
    ) -> Outcome {
        match (configuration, self.memory) {
            (Some(configuration), _) => {
                self.size = configuration.size.scaled(configuration.scale);
                self.memory = Some(desk.show_in(client, self.window, configuration, pixels)?);
            }
            (None, Some(memory)) => {
                if self.last.1 == pixels {
                    return Ok(());
                }
                let image = match self.last.0 {
                    Image::First => Image::Second,
                    Image::Second => Image::First,
                };
                let size = self.size.ok_or("dimensioni")?;
                desk.show_again(client, self.window, memory, image, pixels, size)?;
                self.last = (image, pixels.to_vec());
                return Ok(());
            }
            (None, None) => return Err("finestra senza dimensioni".into()),
        }
        self.last = (Image::First, pixels.to_vec());
        Ok(())
    }
}

/// Applicazione aperta.
struct Running {
    number: u32,
    client: ClientId,
    picture: Picture,
    app: Box<dyn Application>,
    /// Identificativo e nome per l'utente.
    name: String,
    title: String,
    /// Schermo di cui l'applicazione è già informata.
    screen: Option<ScreenInfo>,
}

/// La scrivania collegata, come fa `program.rs` di `nova-desktop`.
struct Shell {
    client: ClientId,
    /// Nell'ordine di [`Part::ALL`].
    parts: [Option<(Picture, Panel, Size)>; Part::COUNT],
    style: Option<EventKind>,
    /// Dock che l'utente sta provando.
    preview: Option<DockLook>,
    last_window: u32,
    titles: Titles,
}

impl Shell {
    fn current_style(&self) -> Option<EventKind> {
        match (self.style, self.preview) {
            (Some(EventKind::Styled(appearance)), Some(look)) => {
                Some(EventKind::Styled(look.applied(appearance)))
            }
            (style, _) => style,
        }
    }
}

/// Parte della barra che contiene l'orologio.
#[derive(Default, PartialEq)]
struct Strip {
    left: u32,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Ciò che resta uguale quando cambia chi usa il computer.
#[derive(Clone, Copy)]
pub(crate) struct Computer {
    /// Rete, volume e versione, come li dicono i servizi.
    controls: Controls,
    search: Option<Search>,
    /// Minuti dal 1970, regolati da un amministratore o da [`start`].
    now: u64,
    time_source: TimeSource,
    /// Il firmware impone Secure Boot, e la macchina virtuale non può sospendersi.
    is_protected: bool,
}

impl Computer {
    /// Appena acceso, con le schede dello scenario `controlli`. `correction` sono i minuti aggiunti in precedenza da un
    /// amministratore.
    pub(crate) fn new(correction: u64) -> Self {
        Self {
            controls: Controls {
                network: Some(Network::Connected),
                volume: Volume::new(Volume::MAX, false),
                // Il disco di prova non ha due versioni del sistema.
                system: None,
            },
            search: None,
            now: start() + correction,
            time_source: TimeSource::default(),
            is_protected: false,
        }
    }

    /// Un computer che ha avviato una versione firmata, con Secure Boot attivo.
    pub(crate) fn with_secure_boot() -> Self {
        let mut computer = Self {
            is_protected: true,
            ..Self::new(0)
        };
        computer.controls.system = Some(System {
            version: [1, 0, 0],
            ready: None,
        });
        computer
    }

    /// Un computer che segue un server dell'ora che non risponde.
    pub(crate) fn with_mute_time_server() -> Self {
        Self {
            time_source: TimeSource::MUTE,
            ..Self::new(0)
        }
    }

    /// Un computer che può installare nuove versioni del sistema.
    pub(crate) fn with_versions() -> Self {
        let mut computer = Self::new(0);
        computer.controls.system = Some(System {
            version: [1, 0, 0],
            ready: None,
        });
        // Nessuno ha detto da dove scaricarle.
        computer.search = Some(Search {
            choice: Choice::Unasked,
            is_configured: false,
            activity: Activity::Idle,
            outcome: None,
            last_search: None,
            found: None,
            revision: 0,
        });
        computer
    }

    /// Come [`Self::with_versions`], con un server da cui scaricarle.
    pub(crate) fn with_search() -> Self {
        let mut computer = Self::with_versions();
        if let Some(search) = &mut computer.search {
            search.is_configured = true;
        }
        computer
    }

    /// Dice alle Impostazioni ciò che mostrano anche i Controlli rapidi.
    fn tell(&self, services: &mut Services) {
        services.set_time_source(self.time_source);
        if let Some(system) = self.controls.system {
            services.set_versions(Versions {
                active: system.version,
                ready: system.ready,
                failed: None,
            });
        }
        if let Some(search) = self.search {
            services.set_search(search);
        }
        if let Some(volume) = self.controls.volume {
            let volume = nova_system_sounds::Volume::new(volume.level(), volume.is_muted);
            volume.map(|volume| services.set_volume(volume));
        }
    }
}

/// Il computer di un utente.
pub(crate) struct Session {
    desk: Desk,
    state: State,
    shell: Option<Shell>,
    applications: Vec<Running>,
    last_number: u32,
    /// Tempo trascorso leggendo le domande sui permessi.
    time: Duration,
    pointer: (i32, i32),
    output: PathBuf,
    actions: String,
    pub(crate) name: &'static str,
    services: Services,
    measures: Measures,
    computer: Computer,
    /// La scrivania ha già letto lo stato della ricerca di nuove versioni.
    is_search_known: bool,
    /// Quanto sono durate finora le pressioni prolungate.
    held: Duration,
    pub(crate) has_stick: bool,
    /// Ci sono i dischi da riparare, al posto della chiavetta.
    has_disks: bool,
    has_pictures: bool,
    /// RustyFiles può chiedere di aprire RustyDisks.
    opener: Opener,
    /// Chieste dalla shell di NOVA OS.
    wanted: WantedApplications,
    /// Ciò che si è scelto nel dock o nella ricerca, e RustyFiles non ha ancora mostrato.
    page: Wanted,
    /// L'archivio di RustyVault, che resta quando la finestra si chiude.
    vault: vault::Stored,
    /// Volte in cui è stata disegnata la parte con l'orologio.
    clocks: u32,
    /// La voce naturale è in emulazione.
    pub(crate) is_natural_voice: bool,
    /// La parte con l'orologio, com'era l'ultima volta.
    clock: Strip,
    /// Come è finita la sessione.
    end: Option<End>,
    /// La schermata di accesso, finché nessuno è entrato o lo schermo è bloccato.
    guard: Option<Guard>,
    /// Password di chi usa il computer, con cui può sbloccare lo schermo.
    password: Option<&'static str>,
    /// Come è finita la schermata di accesso.
    exit: Option<Exit>,
}

/// Dove arriva un dito che in QEMU tocca il centro di questo punto. Lo schermo tattile ha una precisione sua, e di quanto
/// si ingrandisce un'immagine dipende anche dalle frazioni di punto.
/// Dove si rilascia ciò che si trascina.
#[derive(Clone, Copy)]
pub(crate) enum Target<'a> {
    /// Su un elemento del dock.
    Dock(&'a str),
    Place(i32, i32),
}

fn finger_at(x: i32, y: i32) -> Point {
    // Come `Interaction::fingers_apart` di `nova-dev`, poi il driver e il gestore dell'input.
    const TOUCH: i64 = 0x7fff;
    const DRIVER: i64 = 0xffff;
    let place = |value: i32, side: u32| {
        let side = i64::from(side);
        let raw = (2 * i64::from(value) + 1) * (TOUCH + 1) / (2 * side);
        let position = (raw * DRIVER + TOUCH / 2) / TOUCH;
        let last = side * i64::from(Point::UNIT) - 1;
        (last * position / DRIVER) as i32
    };
    Point {
        x: place(x, SCREEN.0),
        y: place(y, SCREEN.1),
    }
}

pub(crate) fn point(x: i32, y: i32) -> Point {
    Point {
        x: x * Point::UNIT,
        y: y * Point::UNIT,
    }
}

/// Falso per un computer che non può sospendersi, come una macchina virtuale ARM64.
pub(crate) fn has_suspension() -> bool {
    std::env::var_os("NOVA_SOSPENSIONE").is_none_or(|value| value != "assente")
}

/// Caratteri installati a parte, che `nova-dev` indica solo nello scenario che li prova.
fn extra_fonts() -> Outcome<&'static [&'static [u8]]> {
    static FONTS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    if let Some(fonts) = FONTS.get() {
        return Ok(fonts);
    }
    let files = std::env::var_os("NOVA_CARATTERI").unwrap_or_default();
    let fonts = std::env::split_paths(&files).filter(|file| !file.as_os_str().is_empty());
    let fonts = fonts.map(|file| std::fs::read(file).map(|font| &*font.leak()));
    let fonts = fonts.collect::<Result<_, _>>()?;
    Ok(FONTS.get_or_init(|| fonts))
}

/// Ciò che mostra la finestra di un programma che riceve i caratteri installati a parte.
fn view() -> Outcome<View> {
    let mut view = View::new(true)?;
    for font in extra_fonts()? {
        view.add_font(font);
    }
    Ok(view)
}

fn state(name: &str, applications: Applications, services: &Services, now: u64) -> State {
    let mut state = State::new(name);
    state.set_can_lock(name != GUEST);
    state.set_can_suspend(name != GUEST && has_suspension());
    if name != GUEST {
        state.offer_vpns();
        state.offer_wifi();
    }
    state.set_applications(applications);
    state.set_time(now);
    let installed = |name: &str, icon| Installed {
        name: name.into(),
        title: format!("{}{}", name[..1].to_uppercase(), &name[1..]),
        description: String::new(),
        icon,
        permissions: Vec::new(),
    };
    let [first, second] = APPLICATIONS;
    let mut notes = installed(first, None);
    if std::env::var_os("NOVA_CARATTERI").is_some() {
        // Lo stesso nome è in `tools/nova-dev`, `writings.rs`: vanno cambiati insieme.
        notes.title = "旅行ノート 여행".into();
    }
    let mut all = vec![
        notes,
        Installed {
            description: SETTINGS_DESCRIPTION.into(),
            ..installed(SETTINGS, Some("settings"))
        },
        installed(second, None),
    ];
    for name in [TOOLS, WINDOWS] {
        let mut favorites = state.applications().favorites().iter();
        if favorites.any(|favorite| favorite == name) {
            all.push(Installed {
                permissions: services.declared(name),
                ..installed(name, None)
            });
        }
    }
    for (name, title) in CRAFTS {
        if state.applications().favorites() == [name] {
            all.push(Installed {
                title: title.into(),
                ..installed(name, None)
            });
        }
    }
    if state.applications().favorites() == [CLAUDE_CODE] {
        all.push(Installed {
            title: "Claude Code".into(),
            ..installed(CLAUDE_CODE, None)
        });
    }
    // Solo negli scenari che le provano.
    for (name, title, description, icon) in [
        (BROWSER, nova_browser::TITLE, BROWSER_DESCRIPTION, "browser"),
        (
            ASSISTANT,
            nova_assistant::TITLE,
            ASSISTANT_DESCRIPTION,
            "assistant",
        ),
        (FILES, rusty_files::TITLE, FILES_DESCRIPTION, "files"),
        (DISKS, rusty_disks::TITLE, DISKS_DESCRIPTION, "disks"),
        (
            MONITOR,
            rusty_monitor::TITLE,
            MONITOR_DESCRIPTION,
            "system-monitor",
        ),
        (PHOTOS, rusty_photos::TITLE, PHOTOS_DESCRIPTION, "photos"),
        (
            SECURITY,
            rusty_security::TITLE,
            SECURITY_DESCRIPTION,
            "security",
        ),
        (SHOT, rusty_shot::TITLE, SHOT_DESCRIPTION, "screenshot"),
        (STORE, rusty_store::TITLE, STORE_DESCRIPTION, "store"),
        (TERMINAL, "RustyTerminal", TERMINAL_DESCRIPTION, "terminal"),
        (VAULT, rusty_vault::TITLE, VAULT_DESCRIPTION, "vault"),
    ] {
        let mut favorites = state.applications().favorites().iter();
        if favorites.any(|favorite| favorite == name) {
            all.push(Installed {
                title: title.into(),
                description: description.into(),
                permissions: services.declared(name),
                ..installed(name, Some(icon))
            });
        }
    }
    // Negli altri scenari il manifesto non dichiara permessi, e nessuno avvia Ricette dove li dichiara. In `launcher`
    // Ricette è da sola nel dock solo dopo averla usata.
    let is_new = state.applications().recent().is_empty();
    let has_shell = state.applications().favorites() == [TERMINAL];
    if has_shell || is_new && state.applications().favorites() == [second] {
        all[2].permissions = services.declared(second);
    }
    // Con le altre lettere alla fine, come la vera scrivania.
    all.sort_by_key(|installed| installed.title.starts_with(|first: char| !first.is_ascii()));
    state.set_installed(all);
    state
}

pub(crate) fn restyle(desk: &mut Desk, preferences: &Preferences, now: u64) -> Outcome {
    // Lo indica `nova-dev` quando la macchina virtuale usa il processore reale.
    let automatic = std::env::var_os("NOVA_TRASPARENZA").is_some();
    restyle_with(desk, preferences, now, automatic)
}

/// `automatic` è la trasparenza che il servizio grafico sceglie da solo.
fn restyle_with(desk: &mut Desk, preferences: &Preferences, now: u64, automatic: bool) -> Outcome {
    let quarters = nova_time_zone::utc_quarters(preferences.time_zone, now * 60);
    let minute = (now as i64 + 15 * i64::from(quarters)).rem_euclid(24 * 60);
    let time = MinuteOfDay::new((minute / 60) as u8, (minute % 60) as u8).ok_or("ora")?;
    let (theme, mut appearance) = preferences
        .at(time, automatic)
        .map_err(|error| format!("{error:?}"))?;
    appearance.utc_quarters = quarters;
    desk.restyle(theme, appearance)?;
    let style = nova_window_manager::Style {
        has_buttons_on_right: preferences.has_buttons_on_right,
        ..desk.windows.style()
    };
    desk.windows.set_style(style, appearance);
    Ok(())
}

/// Porta agli appunti la richiesta di una finestra, e restituisce il testo da incollare.
fn exchange(
    desk: &mut Desk,
    client: ClientId,
    request: Option<ClipboardRequest>,
) -> Outcome<Option<String>> {
    let failed = |_| "richiesta degli appunti rifiutata";
    let mut found = None;
    match request {
        Some(ClipboardRequest::Copy(text) | ClipboardRequest::CopyBriefly(text)) => {
            desk.windows
                .copy(client, None, || text.into_bytes())
                .map_err(failed)?;
        }
        Some(ClipboardRequest::Paste) => {
            let write = |text: &[u8]| found = Some(String::from_utf8_lossy(text).into_owned());
            desk.windows.paste(client, write).map_err(failed)?;
        }
        Some(ClipboardRequest::Give(text)) => {
            desk.windows
                .give_cargo(client, || text.into_bytes())
                .map_err(failed)?;
        }
        Some(ClipboardRequest::Receive) => {
            let write = |text: &[u8]| found = Some(String::from_utf8_lossy(text).into_owned());
            desk.windows.read_cargo(client, write).map_err(failed)?;
        }
        None => {}
    }
    Ok(found)
}

impl Session {
    pub(crate) fn start(
        name: &'static str,
        preferences: &str,
        applications: Applications,
        computer: Computer,
        output: PathBuf,
    ) -> Outcome<Self> {
        let mut desk = Desk::new()?;
        let preferences = Preferences::default()
            .changed(preferences)
            .map_err(|error| format!("{error:?}"))?;
        restyle(&mut desk, &preferences, computer.now)?;
        let zoom = preferences.zoom;
        let is_larger = desk.enlarge(zoom);
        let mut session = Self::new(desk, name, preferences, applications, computer, output);
        session.open()?;
        if is_larger {
            session.line(&format!("schermo-ingrandito {zoom}"));
        }
        Ok(session)
    }

    fn new(
        desk: Desk,
        name: &'static str,
        preferences: Preferences,
        applications: Applications,
        computer: Computer,
        output: PathBuf,
    ) -> Self {
        let mut services = Services::new(preferences, name, computer.now, start());
        computer.tell(&mut services);
        services.set_output(output.clone());
        let is_favorite = |wanted| applications.favorites().iter().any(|name| name == wanted);
        if is_favorite(STORE) {
            services.add_store();
        }
        let (has_disks, has_pictures) = (is_favorite(DISKS), is_favorite(PHOTOS));
        let mut state = state(name, applications, &services, computer.now);
        if computer.is_protected {
            state.set_can_suspend(false);
        }
        Self {
            desk,
            state,
            shell: None,
            applications: Vec::new(),
            last_number: 0,
            time: Duration::ZERO,
            pointer: (SCREEN.0 as i32 / 2, SCREEN.1 as i32 / 2),
            output,
            actions: String::new(),
            name,
            services,
            measures: Measures::default(),
            computer,
            is_search_known: false,
            held: Duration::ZERO,
            has_stick: !has_pictures,
            has_disks,
            has_pictures,
            opener: Opener::default(),
            wanted: WantedApplications::default(),
            page: Wanted::default(),
            vault: vault::Stored::default(),
            clocks: 0,
            is_natural_voice: false,
            clock: Strip::default(),
            end: None,
            guard: None,
            password: None,
            exit: None,
        }
    }

    /// La sessione parte e mostra la scrivania.
    fn open(&mut self) -> Outcome {
        self.line(&format!("attendi Scrivania di {}", self.name));
        self.connect()?;
        self.settle()?;
        self.write_clock()
    }

    /// Il computer acceso, prima che qualcuno entri. `user` è chi entrerà, con la sua password: manca se il computer
    /// non ha ancora utenti. `name` inizia i nomi delle immagini.
    pub(crate) fn start_at_login(
        name: &'static str,
        user: Option<(&str, &str)>,
        output: PathBuf,
    ) -> Outcome<Self> {
        let mut desk = Desk::new()?;
        let computer = Computer::new(0);
        if user.is_some() {
            restyle(&mut desk, &Preferences::default(), computer.now)?;
        } else {
            // Appena acceso, il servizio grafico non ha ancora ricevuto preferenze: non misura la trasparenza.
            restyle_with(&mut desk, &Preferences::default(), computer.now, false)?;
        }
        desk.windows.lock();
        let purpose = match user {
            Some(_) => Purpose::LogIn,
            None => Purpose::SetUp,
        };
        let guard = Guard::start(&mut desk, purpose, user)?;
        let mut session = Self::new(
            desk,
            name,
            Preferences::default(),
            Applications::default(),
            computer,
            output,
        );
        session.guard = Some(guard);
        session.line("attendi Schermata di accesso pronta");
        session.settle()?;
        Ok(session)
    }

    /// Il computer acceso, con i dati ancora cifrati con questa frase.
    pub(crate) fn start_at_phrase(
        name: &'static str,
        phrase: &str,
        output: PathBuf,
    ) -> Outcome<Self> {
        let mut desk = Desk::new()?;
        let computer = Computer::new(0);
        restyle_with(&mut desk, &Preferences::default(), computer.now, false)?;
        desk.windows.lock();
        let guard = Guard::start(&mut desk, Purpose::OpenData, Some(("", phrase)))?;
        let mut session = Self::new(
            desk,
            name,
            Preferences::default(),
            Applications::default(),
            computer,
            output,
        );
        session.guard = Some(guard);
        session.line("attendi Schermata di accesso pronta");
        session.settle()?;
        Ok(session)
    }

    /// La frase era giusta: i dati si aprono.
    pub(crate) fn end_at_phrase(self) -> Outcome<String> {
        if self.exit != Some(Exit::Entered) {
            return Err("i dati sono ancora cifrati".into());
        }
        Ok(self.actions)
    }

    /// Chi ha dato la password entra. `password` manca all'ospite, che non può bloccare lo schermo.
    pub(crate) fn enter(
        &mut self,
        name: &'static str,
        password: Option<&'static str>,
        preferences: &str,
        applications: Applications,
    ) -> Outcome {
        if self.exit.take() != Some(Exit::Entered) {
            return Err(format!("{name} non è entrato").into());
        }
        let preferences = Preferences::default()
            .changed(preferences)
            .map_err(|error| format!("{error:?}"))?;
        restyle(&mut self.desk, &preferences, self.computer.now)?;
        self.name = name;
        self.password = password;
        self.services = Services::new(preferences, name, self.computer.now, start());
        self.computer.tell(&mut self.services);
        self.state = state(name, applications, &self.services, self.computer.now);
        self.desk.windows.set_can_lock(password.is_some());
        self.desk.windows.unlock();
        self.open()
    }

    /// Accende il lettore prima dell'accesso. Il servizio grafico applica di nuovo l'aspetto iniziale, e misura la
    /// trasparenza.
    pub(crate) fn turn_reader_on(&mut self) -> Outcome {
        self.line("tasti ctrl meta_l ret");
        self.line("attendi Lettore dello schermo pronto");
        let preferences = Preferences {
            reads_aloud: true,
            ..Preferences::default()
        };
        restyle(&mut self.desk, &preferences, self.computer.now)?;
        self.settle()
    }

    /// Sistema+L.
    pub(crate) fn lock(&mut self) -> Outcome {
        self.line("tasti meta_l l");
        self.desk.windows.ask_lock();
        self.settle()
    }

    /// Nessuno usa il computer per un minuto: lo schermo si blocca e si spegne. Un tasto lo riaccende.
    pub(crate) fn rest(&mut self) -> Outcome {
        self.line("riposa 50");
        self.line("spento");
        self.line("tasti shift");
        self.desk.windows.ask_lock();
        self.settle()
    }

    /// La schermata di accesso si interrompe, dopo aver ricevuto la password che lo chiede, e ne parte un'altra.
    pub(crate) fn interrupt_guard(&mut self) -> Outcome {
        self.write(CRASH)?;
        self.line("tasti ret");
        self.line("attendi Lo schermo resta bloccato");
        self.guard
            .take()
            .ok_or("schermo non bloccato")?
            .close(&mut self.desk);
        self.start_guard()?;
        self.settle()
    }

    fn start_guard(&mut self) -> Outcome {
        let password = self.password.ok_or("utente senza password")?;
        let purpose = Purpose::Unlock(self.name.into());
        let user = Some((self.name, password));
        self.guard = Some(Guard::start(&mut self.desk, purpose, user)?);
        Ok(())
    }

    fn run_guard(&mut self) -> Outcome {
        if self.desk.windows.take_lock_request() {
            self.start_guard()?;
        }
        let Some(guard) = &mut self.guard else {
            return Ok(());
        };
        let Some(exit) = guard.run(&mut self.desk)? else {
            return Ok(());
        };
        if let Some(guard) = self.guard.take() {
            guard.close(&mut self.desk);
        }
        if self.shell.is_some() {
            self.desk.windows.unlock();
        } else {
            self.exit = Some(exit);
        }
        Ok(())
    }

    /// Il computer si è spento dalla schermata di accesso.
    pub(crate) fn end_at_login(self) -> Outcome<String> {
        if self.exit != Some(Exit::ShutDown) {
            return Err("il computer non si è spento".into());
        }
        Ok(self.actions)
    }

    /// Preme un pulsante della schermata di accesso.
    pub(crate) fn click_guard(&mut self, label: &str) -> Outcome {
        let guard = self.guard.as_mut().ok_or("schermo non bloccato")?;
        let (x, y) = guard.find(&self.desk, label)?;
        self.click_at(x, y)
    }

    /// Il servizio grafico si interrompe quando il puntatore arriva in quell'angolo, e ne parte un altro.
    pub(crate) fn interrupt_graphics(&mut self) -> Outcome {
        let (x, y) = (SCREEN.0 as i32 - 1, 0);
        self.point_at(x, y)?;
        self.actions
            .truncate(self.actions.trim_end().rfind('\n').map_or(0, |end| end + 1));
        self.line(&format!("guasto {x} {y}"));
        // Chi avvia il sistema consegna di nuovo le scelte dell'utente.
        self.desk
            .windows
            .set_keyboard(self.services.gestures().keyboard());
        Ok(())
    }

    /// Vero se si vede la barra, che contiene l'orologio.
    fn has_bar(&self) -> bool {
        self.shell.is_some() && self.guard.is_none()
    }

    pub(crate) fn line(&mut self, line: &str) {
        self.actions.push_str(line);
        self.actions.push('\n');
    }

    fn connect(&mut self) -> Outcome {
        let program = Program {
            rights: Rights {
                is_desktop: true,
                ..Rights::default()
            },
            ..Program::new("Scrivania")
        };
        let client = self
            .desk
            .windows
            .connect(program)
            .ok_or("troppi programmi")?;
        self.shell = Some(Shell {
            client,
            parts: [const { None }; Part::COUNT],
            style: None,
            preview: None,
            last_window: 0,
            titles: Titles::new(extra_fonts()?.to_vec(), true),
        });
        Ok(())
    }

    /// Fa avanzare tutti i programmi finché non cambia più nulla.
    fn settle(&mut self) -> Outcome {
        for _ in 0..8 {
            self.measure();
            self.run_applications()?;
            let volume = self.services.volume();
            let volume = volume.and_then(|volume| Volume::new(volume.level(), volume.is_muted));
            self.computer.controls.volume = volume;
            self.computer.time_source = self.services.time_source();
            if let Some(preferences) = self.services.take_change() {
                self.computer.now = self.services.now();
                self.state.set_time(self.computer.now);
                restyle(&mut self.desk, &preferences, self.computer.now)?;
                self.enlarge(preferences.zoom);
            }
            self.state.cards_read(&self.services.connected_cards());
            let search = self.services.update_search();
            if search != self.computer.search || !self.is_search_known {
                self.is_search_known = true;
                self.computer.search = search;
                if let Some(search) = search {
                    self.state.search_read(search);
                }
            }
            self.run_shell()?;
            self.run_guard()?;
            // La schermata di accesso può cambiarla, solo per chi scrive la password.
            if self.guard.is_none() {
                self.desk
                    .windows
                    .set_keyboard(self.services.gestures().keyboard());
            }
            self.desk.advance();
        }
        if let Some(text) = self.desk.windows.take_description() {
            let mut line = format!("Voce: «{}»", text.as_str());
            // Il registro del kernel taglia i messaggi più lunghi.
            line.truncate(line.floor_char_boundary(256));
            self.line(&format!("attendi {line}"));
        }
        Ok(())
    }

    fn enlarge(&mut self, zoom: u16) {
        if self.desk.enlarge(zoom) {
            let Point { x, y } = self.desk.windows.pointer_position();
            self.pointer = (x / Point::UNIT, y / Point::UNIT);
            let (x, y) = self.pointer;
            self.line(&format!("puntatore {x} {y}"));
        }
    }

    /// Dai punti ai pixel del primo schermo.
    fn pixels(&self, points: i32) -> i32 {
        let screen = self.desk.windows.screens().first();
        points * screen.map_or(100, |screen| i32::from(screen.scale.percent())) / 100
    }

    /// Aggiorna le misure, e chiude le applicazioni che RustyMonitor ha fermato.
    fn measure(&mut self) {
        for number in self.measures.take_stopped() {
            let mut applications = self.applications.iter();
            if let Some(index) = applications.position(|running| running.number == number) {
                let running = self.applications.remove(index);
                self.desk.windows.disconnect(running.client);
                self.state.ended(number, false);
            }
        }
        let running = self.applications.iter();
        let running = running.map(|running| {
            let Running {
                number,
                name,
                title,
                ..
            } = running;
            (*number, name.clone(), title.clone())
        });
        self.measures.set_running(running.collect());
        let mut applications = self.applications.iter_mut();
        if let Some(monitor) = applications.find(|running| running.name == MONITOR) {
            monitor.app.work();
        }
    }

    fn run_applications(&mut self) -> Outcome {
        let mut closed = Vec::new();
        let screen = self.desk.windows.screens().first().ok_or("schermo")?;
        let screen = ScreenInfo {
            index: 0,
            size: Size::new(SCREEN.0, SCREEN.1).ok_or("schermo")?,
            refresh: REFRESH,
            scale: screen.scale,
        };
        let has_new_disks = self.opener.has_new_disks();
        if has_new_disks {
            // RustyFiles guarda i dischi ogni due secondi.
            std::thread::sleep(Duration::from_secs(2));
        }
        for (index, running) in self.applications.iter_mut().enumerate() {
            if has_new_disks && running.name == FILES {
                running.app.work();
                running.picture.view.invalidate();
            }
            if running.app.shows_screens() && running.screen != Some(screen) {
                running.screen = Some(screen);
                running.app.screens_changed(&[screen], COST);
                running.picture.view.invalidate();
            }
            let mut configuration = None;
            for event in self.desk.events(running.client) {
                if event == EventKind::CloseRequested && running.app.close() {
                    closed.push(index);
                }
                if let EventKind::Configured(new) = event {
                    configuration = Some(new);
                }
                if let Some(foreign) = &mut running.picture.foreign {
                    foreign.handle(event);
                    let (requests, request) = foreign.take_requests();
                    for request in requests {
                        self.desk.request(running.client, &request)?;
                    }
                    if let Some(text) = exchange(&mut self.desk, running.client, request)? {
                        foreign.receive(&text);
                    }
                    continue;
                }
                running.picture.view.handle(&mut *running.app, event);
                if let Some(is_accepted) = running.picture.view.take_answer() {
                    let request = Request::AcceptCargo(running.picture.window, is_accepted);
                    self.desk.request(running.client, &request)?;
                }
                let request = running.picture.view.take_clipboard_request();
                if let Some(text) = exchange(&mut self.desk, running.client, request)? {
                    running.picture.view.paste(&mut *running.app, &text);
                }
            }
            if let Some(text) = running.app.take_copied_text() {
                let copied = Some(ClipboardRequest::Copy(text));
                exchange(&mut self.desk, running.client, copied)?;
            }
            let has_answer = match &*running.name {
                SETTINGS => self.services.has_chosen() || self.services.are_cards_new(),
                SHOT => self.services.has_saved(),
                BROWSER => self.services.has_saved() || self.services.has_credentials(),
                VAULT => self.services.has_saved() || self.services.has_chosen(),
                _ => false,
            };
            if has_answer {
                running.app.work();
                running.picture.view.invalidate();
            }
            if [TOOLS, TERMINAL, CLAUDE_CODE].contains(&&*running.name) {
                // Ciò che il programma ha appena scritto.
                running.app.work();
            }
            while let Some(pause) = running.app.pause()
                && pause < Duration::from_secs(1)
            {
                std::thread::sleep(pause);
                running.app.work();
            }
            running.picture.view.settle(&mut *running.app);
            running
                .picture
                .draw(&mut self.desk, running.client, configuration, &*running.app)?;
            if running.app.is_finished() && !closed.contains(&index) {
                closed.push(index);
            }
            while let Some(message) = running.app.take_notification() {
                self.desk
                    .request(running.client, &Request::Notify(message))?;
            }
            if let Some(title) = running.app.title() {
                let request = Request::SetTitle(running.picture.window, Title::new(title));
                self.desk.request(running.client, &request)?;
            }
        }
        for index in closed.into_iter().rev() {
            let running = self.applications.remove(index);
            self.desk.windows.disconnect(running.client);
            if running.name == CHOOSER {
                self.services
                    .finish_choice(running.title == nova_file_chooser::SAVE_TITLE);
            } else if running.name == PASSWORD_CHOOSER {
                self.services.finish_password();
            } else {
                self.state.ended(running.number, false);
            }
        }
        self.open_password_chooser()?;
        self.open_chooser()
    }

    /// Come `applications/nova-app-manager`, quando NOVA Browser chiede una password.
    fn open_password_chooser(&mut self) -> Outcome {
        let Some(site) = self.services.take_password_site() else {
            return Ok(());
        };
        let archives = Box::new(vault::Archives(Rc::clone(&self.vault)));
        let asker = Box::new(self.services.clone());
        let app = nova_password_chooser::Chooser::new(archives, nova_browser::TITLE, &site, asker);
        let app = app.ok_or("la pagina non è di un sito")?;
        let client = self.desk.windows.connect(Program::new("Password"));
        let client = client.ok_or("programmi")?;
        let size = |(width, height)| Size::new(width, height).ok_or("dimensioni");
        let request = Request::Open {
            window: comune::WINDOW,
            size: size(nova_password_chooser::SIZE)?,
            minimum: size(nova_password_chooser::MINIMUM)?,
            title: Title::new(nova_password_chooser::TITLE),
        };
        self.desk.request(client, &request)?;
        self.applications.push(Running {
            number: 0,
            client,
            picture: Picture::new(comune::WINDOW, View::new(true)?),
            app: Box::new(app),
            name: PASSWORD_CHOOSER.into(),
            title: nova_password_chooser::TITLE.into(),
            screen: None,
        });
        Ok(())
    }

    /// Come `applications/nova-app-manager`, quando un'applicazione chiede un file.
    fn open_chooser(&mut self) -> Outcome {
        let Some((owner, request)) = self.services.take_request() else {
            return Ok(());
        };
        let title = match &request {
            nova_file_choice::Request::Open(_) | nova_file_choice::Request::OpenParts(_) => {
                nova_file_chooser::TITLE
            }
            nova_file_choice::Request::Save(_) => nova_file_chooser::SAVE_TITLE,
            // Solo dei programmi per Linux, che qui non si eseguono.
            nova_file_choice::Request::OpenPath(_)
            | nova_file_choice::Request::SavePath(_)
            | nova_file_choice::Request::FolderPath => {
                return Err("percorso di un file non previsto".into());
            }
        };
        let place = self.output.join("file");
        let documents = match &request {
            nova_file_choice::Request::Open(wanted) if wanted.accepts(files::VPN.0) => {
                files::create_with_vpn(&place, self.name)?
            }
            nova_file_choice::Request::Open(wanted) if wanted.accepts(files::GOOD_COPY) => {
                files::create_with_copies(&place, self.name, &self.output)?
            }
            nova_file_choice::Request::OpenParts(_) if self.services.is_choosing_package() => {
                files::create_with_packages(&place, self.name, &self.output)?
            }
            nova_file_choice::Request::OpenParts(_) => {
                files::create_with_versions(&place, self.name, &self.output)?
            }
            nova_file_choice::Request::Open(_) => files::create_with_sounds(&place, self.name)?,
            _ => {
                let (documents, _) = files::create(&place, self.name)?;
                // Quella di RustyShot, creata durante la prova.
                if owner == rusty_shot::TITLE {
                    let pictures = documents.join("Immagini");
                    fs::create_dir(&pictures)?;
                    files::set_today(&pictures)?;
                }
                documents
            }
        };
        let services = self.services.clone();
        let disks = Box::new(Sticks::new(None, Opener::default(), Wanted::default()));
        let app = Chooser::new(documents, disks, owner, request, Box::new(services));
        let client = self.desk.windows.connect(Program::new("Scelta dei file"));
        let client = client.ok_or("programmi")?;
        let size = |(width, height)| Size::new(width, height).ok_or("dimensioni");
        let request = Request::Open {
            window: comune::WINDOW,
            size: size(nova_file_chooser::SIZE)?,
            minimum: size(nova_file_chooser::MINIMUM)?,
            title: Title::new(title),
        };
        self.desk.request(client, &request)?;
        self.applications.push(Running {
            number: 0,
            client,
            picture: Picture::new(comune::WINDOW, view()?),
            app: Box::new(app),
            name: CHOOSER.into(),
            title: title.into(),
            screen: None,
        });
        Ok(())
    }

    fn run_shell(&mut self) -> Outcome {
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        let client = shell.client;
        let mut configurations = [None; Part::COUNT];
        let events = self.desk.windows.events(client);
        self.desk.windows.sent(client, events.len());
        for event in events {
            if let EventKind::KeyboardSet { layout, other } = event.kind {
                self.state.set_layout(layout, other);
                continue;
            }
            match event.kind {
                EventKind::CargoOut(load) => {
                    self.state.cargo_out(load);
                    continue;
                }
                EventKind::CargoDropped => {
                    self.state.cargo_dropped();
                    continue;
                }
                _ => {}
            }
            if let EventKind::Called(shortcut) = event.kind {
                if let Some(part) = self.state.called(shortcut)
                    && let Some((picture, ..)) = &shell.parts[part as usize]
                {
                    let request = Request::TakeKeyboard(picture.window);
                    self.desk.request(client, &request)?;
                }
                continue;
            }
            let is_style = matches!(event.kind, EventKind::Styled(_));
            if is_style {
                shell.style = Some(event.kind);
                shell.preview = None;
            }
            for part in Part::ALL {
                let Some((picture, ..)) = &mut shell.parts[part as usize] else {
                    continue;
                };
                if !is_style && picture.window != event.window {
                    continue;
                }
                self.state.pressed(part, event.kind);
                picture.view.handle(&mut self.state.face(part), event.kind);
                let request = picture.view.take_clipboard_request();
                if let Some(text) = exchange(&mut self.desk, client, request)? {
                    picture.view.paste(&mut self.state.face(part), &text);
                }
                match event.kind {
                    EventKind::Configured(new) => {
                        configurations[part as usize] = Some(new);
                        if part == Part::Bar {
                            self.state.set_width(new.size.width() as f32);
                        }
                    }
                    EventKind::Focused(is_focused) if self.state.focused(part, is_focused) => {
                        picture.view.show_focus(&mut self.state.face(part));
                    }
                    _ => {}
                }
                self.state.observe(part, &mut picture.view);
            }
        }
        while let Some(news) = self.desk.windows.news(client) {
            self.desk.windows.news_sent(client, &news);
            self.state.apply(news);
        }
        if let Some((bar, ..)) = &shell.parts[Part::Bar as usize] {
            let style = bar.view.theme().text(nova_ui::theme::base::TYPE_LABEL);
            for (image, coverage) in shell.titles.draw(self.state.windows(), style) {
                self.desk
                    .windows
                    .draw_title(client, &image, || coverage)
                    .map_err(|_| "titolo rifiutato")?;
            }
        }
        // La macchina virtuale si guarda quando le icone del dock sono ferme.
        self.state.end_zoom();
        if let Some((part, event)) = self.state.check_hold()
            && let Some((picture, ..)) = &mut shell.parts[part as usize]
        {
            picture.view.handle(&mut self.state.face(part), event);
        }
        if self.state.needs_gestures() {
            self.state.set_gestures(self.services.gestures());
        }
        let folder = self.output.join("file");
        let (name, has_pictures) = (self.name, self.has_pictures);
        let create_documents = || files::create_all(&folder, name, has_pictures);
        for name in self.wanted.take() {
            self.state.open(Opening::parse(&name));
        }
        let mut commands = self.state.take_commands();
        let asked = self.opener.take();
        commands.extend(asked.as_ref().map(|asked| {
            Command::Launch(match asked {
                Asked::Disks => DISKS.into(),
                Asked::Picture(_) => PHOTOS.into(),
            })
        }));
        for command in commands {
            match command {
                Command::Activate(number) => {
                    self.desk.request(client, &Request::Activate(number))?;
                }
                Command::ShowDesktop(index) => {
                    self.desk.request(client, &Request::ShowDesktop(index))?;
                }
                Command::MoveToDesktop(number, index) => {
                    self.desk
                        .request(client, &Request::MoveToDesktop(number, index))?;
                }
                Command::TakeKeyboard(part) => {
                    if let Some((picture, ..)) = &shell.parts[part as usize] {
                        self.desk
                            .request(client, &Request::TakeKeyboard(picture.window))?;
                    }
                }
                Command::SwitchKeyboard => self.desk.request(client, &Request::SwitchKeyboard)?,
                Command::ListCopies => self.desk.request(client, &Request::ListCopies)?,
                Command::PasteCopy(number) => {
                    self.desk.request(client, &Request::PasteCopy(number))?;
                }
                Command::ReturnKeyboard => self.desk.request(client, &Request::ReturnKeyboard)?,
                Command::Evaluate(name) => {
                    let evaluation = self.services.evaluate(&name);
                    self.state.evaluated(&name, &evaluation);
                }
                Command::Choose {
                    name,
                    resource,
                    is_allowed,
                    ..
                } => self.services.choose(&name, resource, is_allowed)?,
                Command::Identify(id) => {
                    let mut applications = self.applications.iter();
                    let running = applications.find(|running| running.number == id);
                    let running = running.ok_or("applicazione sconosciuta")?;
                    self.state.started(id, running.name.clone());
                }
                launch @ (Command::Launch(_)
                | Command::OpenSettings(_)
                | Command::OpenTrash
                | Command::ShowDocument(_)
                | Command::ShowPicture(_)
                | Command::SearchDocuments(_)
                | Command::TidyDocuments(..)) => {
                    let page = match &launch {
                        Command::OpenTrash => Some(FilesPage::Trash),
                        Command::ShowDocument(path) => Some(FilesPage::Document(path)),
                        Command::SearchDocuments(text) => Some(FilesPage::Search(text)),
                        Command::TidyDocuments(order, folder) => {
                            Some(FilesPage::Tidy(*order, folder))
                        }
                        _ => None,
                    };
                    let page = page.map(|page| page.to_string());
                    if page.is_some() {
                        let mut applications = self.applications.iter_mut();
                        if let Some(open) = applications.find(|running| running.name == FILES) {
                            self.page.set(page);
                            open.app.work();
                            open.picture.view.invalidate();
                            self.state.launched(open.number);
                            continue;
                        }
                    }
                    let picture = match (&launch, &asked) {
                        (Command::ShowPicture(path), _) | (_, Some(Asked::Picture(path))) => {
                            Some(folder.join(self.name).join(path))
                        }
                        _ => None,
                    };
                    if let Command::OpenSettings(page) = launch {
                        self.services.show_page(page);
                        let mut applications = self.applications.iter_mut();
                        let open = applications.find(|running| running.name == SETTINGS);
                        if let Some(open) = open {
                            open.app.work();
                            open.picture.view.invalidate();
                            self.state.launched(open.number);
                            continue;
                        }
                    }
                    let name = match launch {
                        Command::Launch(name) => name,
                        Command::ShowPicture(_) => PHOTOS.into(),
                        _ if page.is_some() => FILES.into(),
                        _ => SETTINGS.into(),
                    };
                    if name == BROWSER && browser::engine().is_none() {
                        self.state.refused(nova_desktop::NO_ENGINE_MEMORY);
                        continue;
                    }
                    self.last_number += 1;
                    let number = self.last_number;
                    let (title, size_of_window, minimum) = match &*name {
                        SETTINGS => {
                            let minimum = rusty_settings::MINIMUM;
                            (rusty_settings::TITLE, rusty_settings::SIZE, minimum)
                        }
                        BROWSER => {
                            let minimum = nova_browser::MINIMUM;
                            (nova_browser::TITLE, nova_browser::SIZE, minimum)
                        }
                        ASSISTANT => {
                            let minimum = nova_assistant::MINIMUM;
                            (nova_assistant::TITLE, nova_assistant::SIZE, minimum)
                        }
                        DISKS => (rusty_disks::TITLE, rusty_disks::SIZE, rusty_disks::MINIMUM),
                        FILES => (rusty_files::TITLE, rusty_files::SIZE, rusty_files::MINIMUM),
                        MONITOR => {
                            let minimum = rusty_monitor::MINIMUM;
                            (rusty_monitor::TITLE, rusty_monitor::SIZE, minimum)
                        }
                        PHOTOS => {
                            let minimum = rusty_photos::MINIMUM;
                            (rusty_photos::TITLE, rusty_photos::SIZE, minimum)
                        }
                        SECURITY => {
                            let minimum = rusty_security::MINIMUM;
                            (rusty_security::TITLE, rusty_security::SIZE, minimum)
                        }
                        SHOT => (rusty_shot::TITLE, rusty_shot::SIZE, rusty_shot::MINIMUM),
                        STORE => (rusty_store::TITLE, rusty_store::SIZE, rusty_store::MINIMUM),
                        VAULT => (rusty_vault::TITLE, rusty_vault::SIZE, rusty_vault::MINIMUM),
                        WINDOWS => {
                            let size = |(width, height)| (width as u32, height as u32);
                            ("Finestre", size(linux::SIZE), size(linux::MINIMUM))
                        }
                        TERMINAL => {
                            let minimum = rusty_terminal::MINIMUM;
                            ("RustyTerminal", rusty_terminal::SIZE, minimum)
                        }
                        TOOLS => ("Strumenti", rusty_terminal::SIZE, rusty_terminal::MINIMUM),
                        CLAUDE_CODE => {
                            ("Claude Code", rusty_terminal::SIZE, rusty_terminal::MINIMUM)
                        }
                        _ => ("Appunti", SIZE, SIZE),
                    };
                    let shown = match &*name {
                        // Il titolo del suo manifesto, quello degli avvisi.
                        ASSISTANT | BROWSER => title.into(),
                        _ => format!("{}{}", name[..1].to_uppercase(), &name[1..]),
                    };
                    let program = Program {
                        number,
                        rights: Rights {
                            // Come le scelte che `tools/nova-dev` scrive sul disco.
                            can_notify: [APPLICATIONS[0], BROWSER].contains(&name.as_str()),
                            // Nel terminale incolla solo l'utente.
                            can_paste: [TOOLS, TERMINAL, CLAUDE_CODE].contains(&name.as_str()),
                            ..Rights::default()
                        },
                        application: Title::new(&name),
                        ..Program::new(&shown)
                    };
                    let client = self.desk.windows.connect(program).ok_or("programmi")?;
                    let size = |(width, height)| Size::new(width, height).ok_or("dimensioni");
                    let request = Request::Open {
                        window: comune::WINDOW,
                        size: size(size_of_window)?,
                        minimum: size(minimum)?,
                        title: Title::new(title),
                    };
                    let app: Box<dyn Application> = match &*name {
                        SETTINGS => {
                            let mut settings = Settings::new(Box::new(self.services.clone()));
                            // Va alla pagina chiesta dal launcher.
                            settings.work();
                            Box::new(settings)
                        }
                        FILES => {
                            let (documents, stick) = create_documents()?;
                            let disks: Box<dyn rusty_files::Disks> = if self.has_disks {
                                Box::new(self.opener.clone())
                            } else {
                                {
                                    let stick = self.has_stick.then_some(stick);
                                    let page = Rc::clone(&self.page);
                                    Box::new(Sticks::new(stick, self.opener.clone(), page))
                                }
                            };
                            let mut files = Files::new(documents, disks);
                            if let Some(page) = page {
                                files.show_page(&page);
                            }
                            Box::new(files)
                        }
                        DISKS => {
                            let folder = disks::copy(&self.output)?;
                            let documents = self.output.join("riparazioni").join(self.name);
                            fs::create_dir_all(&documents)?;
                            Box::new(Repair::new(Box::new(Images::new(
                                folder,
                                documents,
                                self.opener.clone(),
                            )?)))
                        }
                        PHOTOS => {
                            let place = self.output.join("file");
                            if picture.is_none() {
                                create_documents()?;
                            }
                            let name = picture.as_ref().and_then(|path| path.file_name());
                            let folder = picture.as_ref().and_then(|path| path.parent());
                            let own = place.join(self.name).join("Immagini");
                            let folder = folder.map_or(own, Path::to_path_buf);
                            Box::new(Photos::new(folder, name.and_then(|name| name.to_str())))
                        }
                        BROWSER => {
                            let allowed = self.services.evaluate(BROWSER).allowed;
                            let engine = browser::engine().ok_or("motore")?;
                            let is_allowed = allowed.contains(Resource::Network);
                            Box::new(browser::open(
                                engine,
                                is_allowed,
                                self.name,
                                self.services.clone(),
                            ))
                        }
                        ASSISTANT => Box::new(NovaAssistant::new(Box::new(Helper {
                            services: self.services.clone(),
                            wanted: Rc::clone(&self.wanted),
                        }))),
                        MONITOR => Box::new(Monitor::new(Box::new(self.measures.clone()))),
                        SECURITY => Box::new(Security::new(Box::new(Protections::new(
                            self.name,
                            self.computer.is_protected,
                        )))),
                        SHOT => {
                            let places = Box::new(self.services.clone());
                            Box::new(shot::open(&mut self.desk, &self.output, self.name, places)?)
                        }
                        STORE => Box::new(Store::new(Box::new(Shop {
                            services: self.services.clone(),
                            output: self.output.clone(),
                            arriving: None,
                            events: std::collections::VecDeque::new(),
                        }))),
                        VAULT => Box::new(Vault::new(
                            Box::new(Safe::new(self.services.clone(), Rc::clone(&self.vault))),
                            vault::random,
                        )),
                        TERMINAL => {
                            let allowed = self.services.evaluate(TERMINAL).allowed;
                            let can_change = allowed.contains(Resource::DocumentChanges);
                            let shell = Live::new(self.name, can_change, Rc::clone(&self.wanted));
                            Box::new(Terminal::new("RustyTerminal", Box::new(shell)))
                        }
                        TOOLS => {
                            let allowed = self.services.evaluate(TOOLS).allowed;
                            let shell = Tools::new(allowed.contains(Resource::Network));
                            Box::new(Terminal::new("Strumenti", Box::new(shell)))
                        }
                        CLAUDE_CODE => {
                            Box::new(Terminal::new("Claude Code", Box::new(Tools::new(false))))
                        }
                        _ => Box::new(Notes::default()),
                    };
                    self.desk.request(client, &request)?;
                    let mut view = view()?;
                    if let Some(font) = app.grid_font() {
                        view.set_grid_font(font);
                    }
                    let mut picture = Picture::new(comune::WINDOW, view);
                    picture.foreign = (name == WINDOWS).then(Foreign::default);
                    self.applications.push(Running {
                        number,
                        client,
                        picture,
                        app,
                        name: name.clone(),
                        title: if [
                            ASSISTANT, BROWSER, DISKS, MONITOR, PHOTOS, SECURITY, STORE, SHOT,
                            TERMINAL, VAULT,
                        ]
                        .contains(&&*name)
                        {
                            title.into()
                        } else {
                            shown
                        },
                        screen: None,
                    });
                    if asked.is_some() {
                        // La scrivania lo scopre dalla sua finestra.
                        continue;
                    }
                    self.state.launched(number);
                    if self.state.applications().recent().first() != Some(&name) {
                        return Err("applicazione avviata diversa da quella chiesta".into());
                    }
                }
                Command::FindDocuments(text) => {
                    let mut documents = folder.join(self.name);
                    if !documents.exists() {
                        (documents, _) = create_documents()?;
                    }
                    let found = Finder::new(documents).find(&text, &mut || true);
                    self.state.documents_found(found.unwrap_or_default());
                }
                Command::AskToClose(number) => {
                    self.desk.request(client, &Request::AskToClose(number))?;
                }
                Command::SaveApplications | Command::SaveFolders | Command::SaveNotifications => {}
                Command::TakeCargo(destination) => {
                    self.desk
                        .request(client, &Request::TakeCargo(destination))?;
                }
                Command::ShowDock(look) => {
                    shell.preview = look;
                    if let Some(style) = shell.current_style() {
                        for part in Part::ALL {
                            if let Some((picture, ..)) = &mut shell.parts[part as usize] {
                                picture.view.handle(&mut self.state.face(part), style);
                            }
                        }
                    }
                }
                Command::SaveDock(changes) => self.services.change(&changes)?,
                Command::ReadHold => {
                    self.state.hold_read(self.services.gestures().presses());
                }
                Command::ReadControls => {
                    let mut controls = self.computer.controls;
                    if let Some(is_connected) = self.services.is_wifi_connected() {
                        controls.network = Some(if is_connected {
                            Network::Connected
                        } else {
                            Network::Unplugged
                        });
                    }
                    self.state.controls_read(Some(controls));
                }
                Command::Wifi(change) => {
                    let result = match &change {
                        Some(WifiChange::Search) | None => Ok(()),
                        Some(WifiChange::Connect(ssid)) => {
                            let change = rusty_settings::WifiChange::ConnectSaved(ssid);
                            self.services.change_wifi(change)
                        }
                        Some(WifiChange::Disconnect) => {
                            let change = rusty_settings::WifiChange::Disconnect;
                            self.services.change_wifi(change)
                        }
                    };
                    result.map_err(|error| format!("{error:?}"))?;
                    self.state.wifi_read(self.services.quick_wifi(), true);
                }
                Command::ReadVpns => self.state.vpns_read(Some(self.services.quick_vpns())),
                Command::ChangeVpn(change) => {
                    let change = match change {
                        nova_desktop::VpnChange::Connect(id) => VpnChange::Connect(id),
                        nova_desktop::VpnChange::Disconnect => VpnChange::Disconnect,
                    };
                    let result = self.services.change_vpn(change);
                    result.map_err(|error| format!("{error:?}"))?;
                    self.state.vpns_read(Some(self.services.quick_vpns()));
                }
                Command::SearchDaily(is_daily) => {
                    let result = self
                        .services
                        .change_search(SearchChange::SetDaily(is_daily));
                    result.map_err(|error| format!("{error:?}"))?;
                }
                Command::SetVolume(volume) => {
                    self.computer.controls.volume = Some(volume);
                    self.computer.tell(&mut self.services);
                    self.state.volume_set(Some(self.computer.controls));
                }
                Command::Lock => self.desk.request(client, &Request::Lock)?,
                // Lo schermo si blocca prima che il computer si sospenda.
                Command::Suspend if self.has_stick => {
                    self.state.notice(nova_desktop::EXTERNAL_DISK);
                }
                Command::Suspend => self.desk.request(client, &Request::Lock)?,
                Command::End(end) => self.end = Some(end),
            }
        }
        self.arrange(&mut configurations)?;
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        for part in Part::ALL {
            if let Some((picture, ..)) = &mut shell.parts[part as usize]
                && (picture.memory.is_some() || configurations[part as usize].is_some())
            {
                let face = self.state.face(part);
                picture.draw(&mut self.desk, client, configurations[part as usize], &face)?;
                if let Some(previews) = self.state.previews(part, &mut picture.view) {
                    let request = Request::ShowPreviews(picture.window, previews);
                    self.desk.request(client, &request)?;
                }
                if self.state.takes_keyboard(part) {
                    let request = Request::TakeKeyboard(picture.window);
                    self.desk.request(client, &request)?;
                }
            }
        }
        Ok(())
    }

    fn arrange(&mut self, configurations: &mut [Option<Configuration>; Part::COUNT]) -> Outcome {
        let Some(shell) = &mut self.shell else {
            return Ok(());
        };
        let client = shell.client;
        let style = shell.current_style();
        for part in Part::ALL {
            let wanted = match &mut shell.parts[0] {
                Some((bar, ..)) => self.state.place(part, &mut bar.view),
                None => self.state.place(part, &mut View::clear(true)?),
            };
            let slot = &mut shell.parts[part as usize];
            if let Some((picture, panel, size)) = slot {
                match wanted {
                    Some((new, wanted)) if new == *panel => {
                        let is_same = wanted.height() == size.height()
                            && (part == Part::Bar || wanted.width() == size.width());
                        if !is_same {
                            *size = wanted;
                            self.desk
                                .request(client, &Request::Resize(picture.window, wanted))?;
                        }
                        continue;
                    }
                    _ => {
                        self.desk.request(client, &Request::Close(picture.window))?;
                        *slot = None;
                        if part == Part::Dock {
                            self.state.forget_zoom();
                        }
                        configurations[part as usize] = None;
                    }
                }
            }
            if let Some((panel, size)) = wanted {
                shell.last_window += 1;
                let window = WindowId(shell.last_window);
                self.desk.request(
                    client,
                    &Request::OpenPanel {
                        window,
                        panel,
                        size,
                    },
                )?;
                let mut view = View::clear(true)?;
                for font in extra_fonts()? {
                    view.add_font(font);
                }
                if let Some(style) = style {
                    view.handle(&mut self.state.face(part), style);
                }
                *slot = Some((Picture::new(window, view), panel, size));
            }
        }
        if let Some((bar, ..)) = &shell.parts[0] {
            let margins = self.state.margins(bar.view.theme());
            self.desk.request(client, &Request::Reserve(margins))?;
        }
        Ok(())
    }

    /// Posto sullo schermo di un componente della scrivania.
    fn find(&mut self, part: Part, label: &str) -> Outcome<Rect> {
        self.find_one(part, label, false)
    }

    /// Il primo o l'ultimo con questo nome.
    fn find_one(&mut self, part: Part, label: &str, is_last: bool) -> Outcome<Rect> {
        let shell = self.shell.as_mut().ok_or("scrivania assente")?;
        let (picture, ..) = shell.parts[part as usize].as_mut().ok_or("parte assente")?;
        let nodes = picture.view.semantics(&self.state.face(part));
        // Nel dock una finestra ridotta a icona può chiamarsi come la sua applicazione, che viene prima.
        let node = if is_last {
            nodes.iter().rfind(|node| node.name == label)
        } else {
            nodes.iter().find(|node| node.name == label)
        };
        let bounds = node.ok_or_else(|| format!("{label} assente"))?.bounds;
        let key = WindowKey {
            client: shell.client,
            window: picture.window,
        };
        let window = self.desk.windows.window(key).ok_or("finestra")?;
        let place = window.content_bounds();
        Ok(Rect {
            x: bounds.x + place.x as f32,
            y: bounds.y + place.y as f32,
            ..bounds
        })
    }

    /// Preme un componente dell'applicazione in uso.
    pub(crate) fn click_in(&mut self, role: Role, label: &str) -> Outcome {
        let (x, y) = self.find_in(role, label)?;
        self.click_at(x, y)
    }

    /// Doppio clic a un secondo di distanza: vale solo se l'utente ha scelto un tempo più lungo.
    pub(crate) fn click_slowly_in(&mut self, role: Role, label: &str) -> Outcome {
        self.click_in(role, label)?;
        self.line("riposa 1");
        self.click_in(role, label)
    }

    /// Legge una domanda sui permessi: una risposta troppo rapida non vale.
    pub(crate) fn read_question(&mut self) {
        self.line("pausa");
        self.time += Duration::from_secs(1);
        self.state.set_now(self.time);
    }

    /// Ascolta il suono di un evento, senza coprirlo con altri.
    pub(crate) fn listen(&mut self, event: &str) -> Outcome {
        self.line("pausa");
        self.click_in(Role::Button, &format!("Ascolta: {event}"))?;
        self.line("pausa");
        Ok(())
    }

    /// Seleziona una riga del terminale in uso, contata da zero, fino alla colonna indicata.
    pub(crate) fn select_line(&mut self, row: i32, columns: i32) -> Outcome {
        self.select_line_of("Strumenti", row, columns)
    }

    pub(crate) fn select_line_of(&mut self, terminal: &str, row: i32, columns: i32) -> Outcome {
        let area = self.bounds_in(Role::Terminal, terminal)?;
        let (x, y) = (area.x as i32 + 4, area.y as i32 + 18 * row + 9);
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.point_at(x + 8 * (columns - 1), y)?;
        self.hold_button(false)
    }

    /// Il computer che ospita NOVA OS copia un testo di una riga.
    pub(crate) fn copy_outside(&mut self, text: &str) -> Outcome {
        self.line(&format!("altro-computer copia {text}"));
        self.desk.windows.take_outgoing();
        let is_accepted = self.desk.windows.copy_from_outside(text.into());
        is_accepted.then_some(()).ok_or("testo rifiutato".into())
    }

    /// Porta il puntatore su un componente dell'applicazione in uso.
    pub(crate) fn point_in(&mut self, role: Role, label: &str) -> Outcome {
        let (x, y) = self.find_in(role, label)?;
        self.point_at(x, y)
    }

    /// Tocca un componente dell'applicazione in uso.
    pub(crate) fn touch_in(&mut self, role: Role, label: &str) -> Outcome {
        let (x, y) = self.find_in(role, label)?;
        self.touch_at(x, y)
    }

    /// Preme un cursore dell'applicazione in uso in un punto da 0 a 1, compreso il valore scritto accanto.
    pub(crate) fn slide_in(&mut self, label: &str, value: f32) -> Outcome {
        let bounds = self.bounds_in(Role::Slider, label)?;
        let x = bounds.x + bounds.width * value;
        self.click_at(x as i32, bounds.center().y as i32)
    }

    /// Fa scorrere verso il basso il componente sotto il puntatore, con la rotellina.
    pub(crate) fn wheel(&mut self, count: i32) -> Outcome {
        let is_natural = self.services.gestures().natural_scroll();
        let is_back = count < 0;
        let step = if is_back { -WHEEL } else { WHEEL };
        for _ in 0..count.unsigned_abs() {
            self.line(if is_natural == is_back {
                "rotella"
            } else {
                "rotella-su"
            });
            self.desk.windows.scrolled(point(0, step), NOW);
            self.settle()?;
        }
        Ok(())
    }

    fn find_in(&mut self, role: Role, label: &str) -> Outcome<(i32, i32)> {
        let center = self.bounds_in(role, label)?.center();
        Ok((center.x as i32, center.y as i32))
    }

    /// Posto sullo schermo di un componente dell'applicazione in uso.
    fn bounds_in(&mut self, role: Role, label: &str) -> Outcome<Rect> {
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        let mut applications = self.applications.iter_mut();
        let running = applications.find(|running| running.client == key.client);
        let running = running.ok_or("applicazione assente")?;
        let nodes = running.picture.view.semantics(&*running.app);
        let mut nodes = nodes
            .iter()
            .filter(|node| node.role == role && node.name == label);
        // I pulsanti di una domanda stanno sopra agli altri.
        let node = match role {
            Role::Button => nodes.next_back(),
            _ => nodes.next(),
        };
        let bounds = node.ok_or_else(|| format!("{label} assente"))?.bounds;
        let place = self.desk.windows.window(key).ok_or("finestra")?;
        let place = place.content_bounds();
        // Un clic su ciò che lo scorrimento nasconde non avrebbe effetto, e la prova non se ne accorgerebbe.
        if bounds.y < 0.0 || bounds.y + bounds.height > place.height as f32 {
            return Err(format!("{label} fuori dalla finestra").into());
        }
        Ok(Rect {
            x: bounds.x + place.x as f32,
            y: bounds.y + place.y as f32,
            ..bounds
        })
    }

    fn center(&mut self, part: Part, label: &str) -> Outcome<(i32, i32)> {
        let center = self.find(part, label)?.center();
        Ok((center.x as i32, center.y as i32))
    }

    pub(crate) fn point_at(&mut self, x: i32, y: i32) -> Outcome {
        self.pointer = (x, y);
        self.line(&format!("punta {x} {y}"));
        self.desk.windows.pointer_moved(point(x, y), NOW);
        // La prossima schermata si guarda dopo: sul bordo il puntatore si è fermato.
        if let Some(end) = self.desk.windows.next_edges() {
            self.desk.windows.show_edges(end);
        }
        self.settle()
    }

    /// Il puntatore passa da un punto senza fermarsi.
    pub(crate) fn pass_by(&mut self, x: i32, y: i32) -> Outcome {
        self.pointer = (x, y);
        self.line(&format!("punta {x} {y}"));
        self.desk.windows.pointer_moved(point(x, y), NOW);
        self.settle()
    }

    pub(crate) fn click_at(&mut self, x: i32, y: i32) -> Outcome {
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.hold_button(false)
    }

    /// Punto dello schermo, dato quello dentro la finestra in uso.
    fn inside(&mut self, (x, y): (i32, i32)) -> Outcome<(i32, i32)> {
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        let place = self.desk.windows.window(key).ok_or("finestra")?;
        let place = place.content_bounds();
        Ok((place.x + x, place.y + y))
    }

    pub(crate) fn click_inside(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.inside(place)?;
        self.click_at(x, y)
    }

    pub(crate) fn touch_inside(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.inside(place)?;
        self.touch_at(x, y)
    }

    pub(crate) fn click_secondary_inside(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.inside(place)?;
        self.click_secondary_at(x, y)
    }

    /// Trascina tra due punti della finestra in uso, e guarda prima di rilasciare.
    pub(crate) fn drag_inside(&mut self, from: (i32, i32), to: (i32, i32), name: &str) -> Outcome {
        let from = self.inside(from)?;
        let (x, y) = self.inside(to)?;
        self.lift_from(from, Target::Place(x, y), name)
    }

    /// Punto dello schermo di un componente dell'applicazione in uso, a sinistra dove comincia il testo di un campo.
    pub(crate) fn place_in(&mut self, role: Role, label: &str) -> Outcome<(i32, i32)> {
        let bounds = self.bounds_in(role, label)?;
        /// Dopo l'icona, dentro la prima parola.
        const TEXT: f32 = 50.0;
        let x = bounds.x + TEXT.min(bounds.width / 2.0);
        Ok((x as i32, bounds.center().y as i32))
    }

    /// Trascina tra due punti dello schermo, e guarda prima di rilasciare.
    pub(crate) fn drag_across(
        &mut self,
        from: (i32, i32),
        (x, y): (i32, i32),
        name: &str,
    ) -> Outcome {
        self.lift_from(from, Target::Place(x, y), name)
    }

    /// Punto dello schermo, dato quello dentro la finestra in uso.
    pub(crate) fn place_inside(&mut self, place: (i32, i32)) -> Outcome<(i32, i32)> {
        self.inside(place)
    }

    /// Lo stesso con un dito, che poi si alza.
    pub(crate) fn drag_inside_with_a_finger(
        &mut self,
        from: (i32, i32),
        to: (i32, i32),
        name: &str,
    ) -> Outcome {
        let from = self.inside(from)?;
        let (x, y) = self.inside(to)?;
        self.carry_finger(from, Target::Place(x, y), name)
    }

    /// Porta il puntatore su un componente, senza premere.
    pub(crate) fn point_to(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.point_at(x, y)
    }

    /// Ferma il puntatore su un'icona del dock finché compaiono le anteprime.
    pub(crate) fn rest_on(&mut self, label: &str) -> Outcome {
        self.point_to(Part::Dock, label)?;
        self.await_change()
    }

    /// Lascia passare il tempo che serve alla scrivania. Chi guarda la macchina virtuale attende già l'immagine giusta.
    pub(crate) fn await_change(&mut self) -> Outcome {
        let next = self.state.next_change().ok_or("niente da attendere")?;
        self.state.set_now(next);
        self.settle()
    }

    /// Centro di una finestra ridotta a icona, nel dock.
    fn minimized(&mut self, label: &str) -> Outcome<(i32, i32)> {
        let center = self.find_one(Part::Dock, label, true)?.center();
        Ok((center.x as i32, center.y as i32))
    }

    pub(crate) fn click_minimized(&mut self, label: &str) -> Outcome {
        let (x, y) = self.minimized(label)?;
        self.click_at(x, y)
    }

    pub(crate) fn point_to_minimized(&mut self, label: &str) -> Outcome {
        let (x, y) = self.minimized(label)?;
        self.point_at(x, y)
    }

    pub(crate) fn click(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.click_at(x, y)
    }

    /// Preme un componente con il pulsante secondario.
    pub(crate) fn click_secondary(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.click_secondary_at(x, y)
    }

    fn click_secondary_at(&mut self, x: i32, y: i32) -> Outcome {
        self.point_at(x, y)?;
        for (is_pressed, line) in [(true, "premi-destro"), (false, "rilascia-destro")] {
            self.line(line);
            self.desk
                .windows
                .pointer_button(Button::Secondary, is_pressed, NOW);
            self.settle()?;
        }
        Ok(())
    }

    /// Tiene un dito su un componente finché compare ogni grado della pressione, e guarda lo schermo a ognuno.
    pub(crate) fn hold(&mut self, part: Part, label: &str, stages: &[&str]) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.line(&format!("dito-giu {} {}", self.pixels(x), self.pixels(y)));
        self.desk.windows.touch(1, Phase::Down, point(x, y));
        self.desk.windows.touch_frame(NOW);
        self.settle()?;
        self.look_at_stages(stages)?;
        self.line("dito-su");
        self.desk.windows.touch(1, Phase::Up, point(x, y));
        self.desk.windows.touch_frame(NOW);
        self.settle()
    }

    /// Tiene premuto un componente con il mouse, e annulla con Esc prima di rilasciare.
    pub(crate) fn hold_and_cancel(&mut self, part: Part, label: &str, stage: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.look_at_stages(&[stage])?;
        self.key(crate::ESCAPE)?;
        self.hold_button(false)
    }

    fn look_at_stages(&mut self, stages: &[&str]) -> Outcome {
        for stage in stages {
            self.held += HOLD;
            self.state.set_now(self.held);
            self.look(stage)?;
        }
        Ok(())
    }

    /// Trascina un componente su un altro con il mouse, e guarda lo schermo prima di rilasciare.
    pub(crate) fn drag(&mut self, part: Part, label: &str, target: &str, name: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        let (to_x, to_y) = self.center(part, target)?;
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.point_at(to_x, to_y)?;
        self.look(name)?;
        self.hold_button(false)
    }

    /// Trascina un'applicazione su un'altra del dock, o in un punto dello schermo, e guarda prima di rilasciare.
    pub(crate) fn carry(&mut self, from: (Part, &str), to: Target<'_>, name: &str) -> Outcome {
        self.lift(from, to, name)?;
        self.hold_button(false)
    }

    /// Come [`Self::carry`], ma annulla con Esc.
    pub(crate) fn carry_and_cancel(
        &mut self,
        from: (Part, &str),
        to: Target<'_>,
        name: &str,
    ) -> Outcome {
        self.lift(from, to, name)?;
        self.key(crate::ESCAPE)?;
        self.look(&format!("{name}-annullata"))?;
        self.hold_button(false)
    }

    fn lift(&mut self, (part, label): (Part, &str), to: Target<'_>, name: &str) -> Outcome {
        let from = self.center(part, label)?;
        self.lift_from(from, to, name)
    }

    /// Trascina un elemento fuori dalla finestra dell'applicazione in uso, e guarda prima di rilasciare.
    pub(crate) fn carry_out(&mut self, label: &str, to: Target<'_>, name: &str) -> Outcome {
        let from = self.find_in(Role::ListItem, label)?;
        self.lift_from(from, to, name)?;
        self.hold_button(false)
    }

    /// Lo stesso con un dito, che prima resta fermo.
    pub(crate) fn carry_out_with_a_finger(
        &mut self,
        label: &str,
        to: Target<'_>,
        name: &str,
    ) -> Outcome {
        let from = self.find_in(Role::ListItem, label)?;
        self.carry_finger(from, to, name)
    }

    fn lift_from(&mut self, (x, y): (i32, i32), to: Target<'_>, name: &str) -> Outcome {
        let (to_x, to_y) = self.target(to)?;
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.point_at(to_x, to_y)?;
        self.look(name)
    }

    fn target(&mut self, target: Target<'_>) -> Outcome<(i32, i32)> {
        match target {
            Target::Dock(label) => self.center(Part::Dock, label),
            Target::Place(x, y) => Ok((x, y)),
        }
    }

    /// Come [`Self::carry`], con un dito che prima resta fermo.
    pub(crate) fn carry_with_a_finger(
        &mut self,
        (part, label): (Part, &str),
        to: Target<'_>,
        name: &str,
    ) -> Outcome {
        let from = self.center(part, label)?;
        self.carry_finger(from, to, name)
    }

    fn carry_finger(&mut self, (x, y): (i32, i32), to: Target<'_>, name: &str) -> Outcome {
        let (to_x, to_y) = self.target(to)?;
        let touch = |session: &mut Self, action: &str, phase, (x, y), time| {
            let place = format!("{} {}", session.pixels(x), session.pixels(y));
            session.line(format!("{action} {place}").trim());
            session.desk.windows.touch(1, phase, finger_at(x, y));
            session.desk.windows.touch_frame(NOW + time);
            session.settle()
        };
        touch(self, "dito-giu", Phase::Down, (x, y), Duration::ZERO)?;
        self.line("riposa 1");
        let later = Duration::from_secs(1);
        touch(self, "dito", Phase::Moved, (to_x, to_y), later)?;
        self.look(name)?;
        self.line("dito-su");
        let end = finger_at(to_x, to_y);
        self.desk.windows.touch(1, Phase::Up, end);
        self.desk.windows.touch_frame(NOW + later);
        self.settle()
    }

    /// Come [`Self::drag`], tra due componenti dell'applicazione in uso.
    pub(crate) fn drag_in(&mut self, label: &str, target: &str, name: &str) -> Outcome {
        let (x, y) = self.find_in(Role::ListItem, label)?;
        let (to_x, to_y) = self.find_in(Role::ListItem, target)?;
        self.point_at(x, y)?;
        self.hold_button(true)?;
        self.point_at(to_x, to_y)?;
        self.look(name)?;
        self.hold_button(false)
    }

    /// Trascina l'immagine mostrata dall'applicazione in uso.
    pub(crate) fn drag_picture(&mut self, by: (i32, i32), label: &str, name: &str) -> Outcome {
        let (x, y) = self.find_in(Role::Image, label)?;
        self.point_at(x, y)?;
        self.hold_button(true)?;
        // Il primo movimento serve a capire che è un trascinamento.
        self.point_at(x + by.0 / 2, y + by.1 / 2)?;
        self.look(&format!("{name}-a-meta"))?;
        self.point_at(x + by.0, y + by.1)?;
        self.look(name)?;
        self.hold_button(false)
    }

    /// Allontana due dita sull'immagine mostrata dall'applicazione in uso.
    pub(crate) fn enlarge_picture(&mut self, label: &str, name: &str) -> Outcome {
        const STEPS: [(&str, Phase, i32); 4] = [
            ("due-dita-giu", Phase::Down, 100),
            ("due-dita", Phase::Moved, 130),
            ("due-dita", Phase::Moved, 160),
            ("due-dita-su", Phase::Up, 160),
        ];
        let (x, y) = self.find_in(Role::Image, label)?;
        for (action, phase, gap) in STEPS {
            let first = x - gap / 2;
            self.line(&match phase {
                Phase::Up => action.to_owned(),
                _ => format!("{action} {first} {y} {gap}"),
            });
            for (finger, x) in [(0, first), (1, first + gap)] {
                self.desk.windows.touch(finger, phase, finger_at(x, y));
            }
            self.desk.windows.touch_frame(NOW);
            self.settle()?;
        }
        self.look(name)
    }

    pub(crate) fn touch(&mut self, part: Part, label: &str) -> Outcome {
        let (x, y) = self.center(part, label)?;
        self.touch_at(x, y)
    }

    pub(crate) fn touch_at(&mut self, x: i32, y: i32) -> Outcome {
        self.line(&format!("dito-giu {} {}", self.pixels(x), self.pixels(y)));
        for phase in [Phase::Down, Phase::Up] {
            self.desk.windows.touch(1, phase, point(x, y));
            self.desk.windows.touch_frame(NOW);
            self.settle()?;
        }
        self.line("dito-su");
        Ok(())
    }

    /// Tre dita verso l'alto, sullo sfondo a sinistra delle finestre.
    pub(crate) fn swipe(&mut self) -> Outcome {
        self.swipe_from(40)
    }

    /// Tre dita verso l'alto, sulla finestra al centro dello schermo.
    pub(crate) fn swipe_on_window(&mut self) -> Outcome {
        self.swipe_from(560)
    }

    fn swipe_from(&mut self, x: i32) -> Outcome {
        let y = 640;
        self.line(&format!("tre-dita-su {x} {y}"));
        let mut place = |phase, y| {
            for finger in 0..3 {
                let at = point(x + 50 * i32::from(finger), y);
                self.desk.windows.touch(finger, phase, at);
            }
            self.desk.windows.touch_frame(NOW);
        };
        place(Phase::Down, y);
        let application = self.desk.windows.touched_application();
        let application = application.to_owned();
        let mut place = |phase, y| {
            for finger in 0..3 {
                let at = point(x + 50 * i32::from(finger), y);
                self.desk.windows.touch(finger, phase, at);
            }
            self.desk.windows.touch_frame(NOW);
        };
        place(Phase::Moved, y - 250);
        let gesture = Interaction::swipe(3, Direction::Up);
        let gestures = self.services.gestures();
        let own = gestures.own_operation(&application, gesture);
        let operation = own.unwrap_or_else(|| gestures.operation(gesture));
        if operation != Operation::Nothing {
            self.desk.windows.cancel_touch(NOW);
        }
        for finger in 0..3 {
            let at = point(x + 50 * i32::from(finger), y - 250);
            self.desk.windows.touch(finger, Phase::Up, at);
        }
        self.desk.windows.touch_frame(NOW);
        let shortcut = match operation {
            Operation::Nothing => None,
            Operation::Launcher => Some(Shortcut::Launcher),
            Operation::Notifications => Some(Shortcut::Notifications),
            other => return Err(format!("operazione non prevista: {}", other.name()).into()),
        };
        if let Some(shortcut) = shortcut {
            self.desk.windows.call_desktop(shortcut);
        }
        self.settle()
    }

    /// Sistema+V: la cronologia degli appunti.
    pub(crate) fn copies(&mut self) -> Outcome {
        self.call(Shortcut::Copies, "v")
    }

    /// Ctrl+Alt+Esc: il profilo Standard, fino alla fine della sessione.
    pub(crate) fn restore_gestures(&mut self) -> Outcome {
        self.line("tasti ctrl alt esc");
        self.services.restore_gestures();
        self.settle()
    }

    /// Preme un tasto con questo codice e questo nome per QEMU.
    pub(crate) fn key(&mut self, (code, name): (u16, &str)) -> Outcome {
        self.line(&format!("tasti {name}"));
        for is_pressed in [true, false] {
            self.desk
                .windows
                .key(code, is_pressed, false, Modifiers::default(), NOW);
        }
        self.settle()
    }

    /// Preme Tab finché l'applicazione in uso non mette in evidenza questo componente.
    pub(crate) fn reach(&mut self, role: Role, label: &str) -> Outcome {
        for _ in 0..40 {
            let running = self.applications.last_mut().ok_or("nessuna applicazione")?;
            let nodes = running.picture.view.semantics(&*running.app);
            let mut nodes = nodes.iter();
            if nodes.any(|node| node.focused && node.role == role && node.name == label) {
                return Ok(());
            }
            self.key((0x2b, "tab"))?;
        }
        Err(format!("{label} non si raggiunge").into())
    }

    /// Come [`Self::key`], tenendo premuto Ctrl.
    pub(crate) fn control(&mut self, key: (u16, &str)) -> Outcome {
        let modifiers = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        self.key_with("ctrl", modifiers, key)
    }

    /// Come [`Self::key`], tenendo premuti Ctrl e Maiusc.
    pub(crate) fn control_shift(&mut self, key: (u16, &str)) -> Outcome {
        let modifiers = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        };
        self.key_with("ctrl shift", modifiers, key)
    }

    /// Come [`Self::key`], tenendo premuto Maiusc.
    pub(crate) fn shift(&mut self, key: (u16, &str)) -> Outcome {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        self.key_with("shift", modifiers, key)
    }

    fn key_with(&mut self, held: &str, modifiers: Modifiers, (code, name): (u16, &str)) -> Outcome {
        self.line(&format!("tasti {held} {name}"));
        for is_pressed in [true, false] {
            self.desk
                .windows
                .key(code, is_pressed, false, modifiers, NOW);
        }
        self.settle()
    }

    pub(crate) fn write(&mut self, text: &str) -> Outcome {
        for letter in text.chars() {
            match letter {
                ' ' => self.line("tasti spc"),
                '.' => self.line("tasti dot"),
                // Sulla tastiera italiana.
                ':' => self.line("tasti shift dot"),
                '-' => self.line("tasti slash"),
                '/' => self.line("tasti shift 7"),
                ';' => self.line("tasti shift comma"),
                '>' => self.line("tasti shift less"),
                _ => self.line(&format!("tasti {letter}")),
            }
            self.desk.windows.text(letter);
            self.settle()?;
        }
        Ok(())
    }

    /// Preme il tasto a destra dello zero, che dipende dalla disposizione.
    pub(crate) fn symbol(&mut self) -> Outcome {
        self.line("tasti minus");
        self.desk.windows.text(match self.desk.windows.keyboard() {
            KeyboardLayout::Italian => '\'',
            _ => '-',
        });
        self.settle()
    }

    /// Una e con l'accento acuto, dal tasto morto della tastiera spagnola.
    pub(crate) fn accented(&mut self) -> Outcome {
        self.line("tasti apostrophe");
        self.line("tasti e");
        self.desk.windows.text('é');
        self.settle()
    }

    /// Un testo in un altro alfabeto, con i tasti che lo scrivono nella disposizione scelta.
    pub(crate) fn type_with(&mut self, keys: &[&str], text: &str) -> Outcome {
        for key in keys {
            self.line(&format!("tasti {key}"));
        }
        for letter in text.chars() {
            self.desk.windows.text(letter);
            self.settle()?;
        }
        Ok(())
    }

    /// Ctrl+Sistema+Spazio: dalla disposizione scelta alle lettere latine, e viceversa.
    pub(crate) fn switch_keyboard(&mut self) -> Outcome {
        self.line("tasti ctrl meta_l spc");
        if !self.desk.windows.switch_keyboard() {
            return Err("la tastiera ha già le lettere latine".into());
        }
        self.settle()
    }

    pub(crate) fn call(&mut self, shortcut: Shortcut, name: &str) -> Outcome {
        self.line(&format!("tasti meta_l {name}"));
        self.desk.windows.call_desktop(shortcut);
        self.settle()
    }

    /// Una scorciatoia scelta dall'utente: secondo le sue preferenze, come il servizio grafico.
    pub(crate) fn press_shortcut(&mut self, shortcut: &str, keys: &str) -> Outcome {
        self.line(&format!("tasti {keys}"));
        let shortcut = shortcut
            .parse()
            .map_err(|_| format!("{shortcut} non è una scorciatoia"))?;
        match self.services.gestures().user_of(shortcut) {
            Some(Operation::Launcher) => {
                self.desk.windows.call_desktop(Shortcut::Launcher);
            }
            Some(Operation::Search) => {
                self.desk.windows.call_desktop(Shortcut::Search);
            }
            Some(Operation::ClipboardHistory) => {
                self.desk.windows.call_desktop(Shortcut::Copies);
            }
            Some(operation) => return Err(format!("{operation:?} non è prevista").into()),
            None => {}
        }
        self.settle()
    }

    /// Il tasto Stamp.
    pub(crate) fn print(&mut self) -> Outcome {
        self.line("tasti print");
        self.desk.windows.call_desktop(Shortcut::Screenshot);
        self.settle()
    }

    pub(crate) fn close_window(&mut self) -> Outcome {
        self.line("tasti alt f4");
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.close_requested(key, NOW);
        self.settle()
    }

    /// Ctrl+Sistema+Sinistra o Destra: il desktop accanto.
    pub(crate) fn next_desktop(&mut self, is_forward: bool) -> Outcome {
        let windows = &mut self.desk.windows;
        let name = if is_forward {
            windows.next_desktop();
            "right"
        } else {
            windows.previous_desktop();
            "left"
        };
        self.line(&format!("tasti ctrl meta_l {name}"));
        self.settle()
    }

    pub(crate) fn maximize(&mut self) -> Outcome {
        self.line("tasti meta_l up");
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.toggle_maximized(key);
        self.settle()
    }

    /// F11: la finestra in uso occupa tutto lo schermo, o torna com'era.
    pub(crate) fn full_screen(&mut self) -> Outcome {
        self.line("tasti f11");
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.toggle_full_screen(key);
        self.settle()
    }

    /// Alt+Tab.
    pub(crate) fn next_window(&mut self) -> Outcome {
        self.line("tasti alt tab");
        self.desk.windows.focus_next();
        self.settle()
    }

    /// Lascia lavorare il motore di NOVA Browser finché la finestra mostra `text`, nel titolo o altrove, e per un altro
    /// po'. In QEMU serve più tempo.
    pub(crate) fn browse(&mut self, text: &str) -> Outcome {
        self.browse_within(text, Duration::from_millis(600))
    }

    /// Come [`Self::browse`], per un sito lontano: attende anche che abbia finito, e ciò che mostra poco dopo.
    pub(crate) fn browse_far(&mut self, text: &str) -> Outcome {
        self.browse(text)?;
        self.browse_within("Ricarica", Duration::from_secs(3))
    }

    /// `quiet` indica da quanto il testo deve esserci.
    fn browse_within(&mut self, text: &str, quiet: Duration) -> Outcome {
        const LIMIT: Duration = Duration::from_secs(60);
        let begin = Instant::now();
        let mut found = None;
        while found.is_none_or(|found: Instant| found.elapsed() < quiet) {
            let mut applications = self.applications.iter_mut();
            let running = applications.find(|running| running.name == BROWSER);
            let running = running.ok_or("NOVA Browser è chiuso")?;
            running.app.work();
            running.picture.view.invalidate();
            let nodes = running.picture.view.semantics(&*running.app);
            let has_text = running
                .app
                .title()
                .is_some_and(|title| title.contains(text))
                || nodes.iter().any(|node| {
                    let value = node.value.as_deref().unwrap_or_default();
                    node.name.contains(text) || value.contains(text)
                });
            if !has_text {
                found = None;
            } else if found.is_none() {
                found = Some(Instant::now());
            }
            if begin.elapsed() > LIMIT {
                self.look("errore")?;
                return Err(format!("NOVA Browser non mostra «{text}»").into());
            }
            self.settle()?;
            thread::sleep(Duration::from_millis(5));
        }
        self.expect_work();
        Ok(())
    }

    /// In NOVA OS il browser scrive la cronologia prima di finire. Qui la finestra sparisce subito: si attende che la
    /// scriva da solo.
    pub(crate) fn let_browser_save(&mut self) -> Outcome {
        const WAIT: Duration = Duration::from_millis(3500);
        let begin = Instant::now();
        while begin.elapsed() < WAIT {
            let mut applications = self.applications.iter_mut();
            let running = applications.find(|running| running.name == BROWSER);
            running.ok_or("NOVA Browser è chiuso")?.app.work();
            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Stacca il cavo della rete, o lo ricollega, mentre si usa NOVA Browser.
    pub(crate) fn plug_browser(&mut self, is_connected: bool) {
        let state = if is_connected {
            "collegato"
        } else {
            "scollegato"
        };
        self.line(&format!("cavo {state}"));
        // Il sistema se ne accorge, e poi chiede di nuovo un indirizzo.
        self.line("riposa 10");
        browser::set_obstacle((!is_connected).then_some(nova_browser_network::Reason::Offline));
    }

    /// Un punto della pagina mostrata da NOVA Browser, sullo schermo.
    fn page_point(&mut self, (x, y): (i32, i32)) -> Outcome<(i32, i32)> {
        let mut applications = self.applications.iter_mut();
        let running = applications.find(|running| running.name == BROWSER);
        let running = running.ok_or("NOVA Browser è chiuso")?;
        let nodes = running.picture.view.semantics(&*running.app);
        let page = nodes.iter().find(|node| node.role == Role::Page);
        let page = page.ok_or("nessuna pagina")?.bounds;
        self.inside((page.x as i32 + x, page.y as i32 + y))
    }

    pub(crate) fn click_page(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.page_point(place)?;
        self.click_at(x, y)
    }

    pub(crate) fn point_page(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.page_point(place)?;
        self.point_at(x, y)
    }

    pub(crate) fn touch_page(&mut self, place: (i32, i32)) -> Outcome {
        let (x, y) = self.page_point(place)?;
        self.touch_at(x, y)
    }

    /// Fa scorrere la pagina con un dito, verso l'alto se `by` è negativo.
    pub(crate) fn slide_page(&mut self, place: (i32, i32), by: i32) -> Outcome {
        const STEPS: i32 = 4;
        let (x, y) = self.page_point(place)?;
        for step in 0..=STEPS {
            let y = y + by * step / STEPS;
            let (action, phase) = match step {
                0 => ("dito-giu", Phase::Down),
                _ => ("dito", Phase::Moved),
            };
            self.line(&format!("{action} {} {}", self.pixels(x), self.pixels(y)));
            self.desk.windows.touch(1, phase, finger_at(x, y));
            self.desk.windows.touch_frame(NOW);
            self.settle()?;
        }
        self.line("dito-su");
        let end = finger_at(x, y + by);
        self.desk.windows.touch(1, Phase::Up, end);
        self.desk.windows.touch_frame(NOW);
        self.settle()
    }

    pub(crate) fn alt(&mut self, key: (u16, &str)) -> Outcome {
        let modifiers = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        self.key_with("alt", modifiers, key)
    }

    /// Sistema+Sinistra o Destra: la finestra in uso prende metà dello schermo.
    pub(crate) fn tile(&mut self, side: Fill) -> Outcome {
        let is_left = side == Fill::LeftHalf;
        self.line(if is_left {
            "tasti meta_l left"
        } else {
            "tasti meta_l right"
        });
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.toggle_fill(key, side);
        self.settle()
    }

    /// Sistema+Giù: la finestra in uso si riduce a icona.
    pub(crate) fn minimize(&mut self) -> Outcome {
        self.line("tasti meta_l down");
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        self.desk.windows.minimize(key);
        self.settle()
    }

    /// Punta un pulsante della barra del titolo della finestra in uso: 0 chiude, 1 riduce a icona, 2 la porta a schermo intero.
    pub(crate) fn point_title_button(&mut self, index: i32) -> Outcome {
        let windows = &self.desk.windows;
        let window = windows.active().and_then(|key| windows.window(key));
        let window = window.ok_or("nessuna finestra")?;
        let style = windows.style();
        let bounds = window.title_bounds(style);
        let y = bounds.y + bounds.height / 2;
        let start = if style.has_buttons_on_right {
            bounds.right() - style.buttons_width()
        } else {
            bounds.x
        };
        let x = start + style.button_margin + style.button_width * (2 * index + 1) / 2;
        self.point_at(x, y)
    }

    /// Preme il pulsante che riduce a icona, nella barra del titolo della finestra in uso.
    pub(crate) fn minimize_button(&mut self) -> Outcome {
        self.point_title_button(1)?;
        self.hold_button(true)?;
        self.hold_button(false)
    }

    /// Preme il pulsante dello schermo intero.
    pub(crate) fn full_screen_button(&mut self) -> Outcome {
        self.point_title_button(2)?;
        self.hold_button(true)?;
        self.hold_button(false)
    }

    /// Doppio clic sulla barra del titolo della finestra in uso, con l'operazione scelta dall'utente.
    pub(crate) fn double_click_title(&mut self) -> Outcome {
        let gestures = self.services.gestures();
        let clicks = title_clicks(|click| gestures.title_operation(click));
        self.desk.windows.set_title_clicks(clicks);
        self.lift_window()?;
        self.drop_window()?;
        self.hold_button(true)?;
        self.hold_button(false)
    }

    /// Preme la barra del titolo della finestra in uso, per trascinarla.
    pub(crate) fn lift_window(&mut self) -> Outcome {
        let windows = &self.desk.windows;
        let window = windows.active().and_then(|key| windows.window(key));
        let bounds = window.ok_or("nessuna finestra")?.content_bounds();
        self.point_at(bounds.x + bounds.width / 2, bounds.y - 15)?;
        self.hold_button(true)
    }

    pub(crate) fn drop_window(&mut self) -> Outcome {
        self.hold_button(false)
    }

    pub(crate) fn hold_button(&mut self, is_pressed: bool) -> Outcome {
        self.line(if is_pressed { "premi" } else { "rilascia" });
        self.desk
            .windows
            .pointer_button(Button::Primary, is_pressed, NOW);
        self.settle()
    }

    /// Il prossimo sguardo può attendere due minuti: il computer sta facendo un lavoro lungo.
    pub(crate) fn expect_work(&mut self) {
        self.line("con-calma");
    }

    /// Salva lo schermo.
    pub(crate) fn look(&mut self, name: &str) -> Outcome {
        // La scrivania guarda nel Cestino ogni pochi secondi.
        if self.state.can_change_trash() {
            let documents = self.output.join("file").join(self.name);
            self.state
                .set_has_trash(nova_desktop::has_trash(&documents));
        }
        self.settle()?;
        let name = format!("{}-{name}", self.name);
        let path = self.output.join(format!("{name}.bgrx"));
        self.desk.save(&path)?;
        // Cambia con l'aspetto e con le notifiche.
        if self.has_bar() && self.strip(&path)? != self.clock {
            self.write_clock()?;
        }
        if self.guard.is_none() {
            self.hide_measures(&path)?;
        }
        let verb = if self.has_bar() {
            "guarda"
        } else {
            "guarda-senza-barra"
        };
        self.line(&format!("{verb} {name}"));
        Ok(())
    }

    /// Rende trasparente, cioè da non confrontare, ciò che dipende dal computer: i tempi misurati, la data di oggi e
    /// l'ora di una notifica.
    fn hide_measures(&mut self, path: &Path) -> Outcome {
        let mut hidden = Vec::new();
        let today = files::today();
        for running in &mut self.applications {
            let key = WindowKey {
                client: running.client,
                window: running.picture.window,
            };
            let window = self.desk.windows.window(key).ok_or("finestra")?;
            let place = window.content_bounds();
            for node in running.picture.view.semantics(&*running.app) {
                if running.name == SHOT {
                    hidden.extend(shot::measured(&node).map(|bounds| (place, bounds)));
                    continue;
                }
                if running.name == MONITOR {
                    hidden.extend(monitor::measured(&node).map(|bounds| (place, bounds)));
                    continue;
                }
                if running.name == VAULT {
                    hidden.extend(vault::random_text(&node).map(|bounds| (place, bounds)));
                    continue;
                }
                if running.name == SETTINGS
                    && let Some(bounds) = copies::measured(&node)
                {
                    hidden.push((place, bounds));
                    continue;
                }
                let detail = node.value.as_deref().unwrap_or_default();
                let mut bounds = node.bounds;
                if detail.contains(&today) {
                    // Il nome, sopra alla descrizione, si confronta.
                    let half = bounds.height / 2.0;
                    bounds = Rect::new(bounds.x, bounds.y + half, bounds.width, half);
                } else if !node.name.contains(MEASURED) && !node.name.contains(&today) {
                    continue;
                }
                hidden.push((place, bounds));
            }
        }
        if let Some(shell) = &mut self.shell
            && let Some((picture, ..)) = &mut shell.parts[Part::Menu as usize]
        {
            let key = WindowKey {
                client: shell.client,
                window: picture.window,
            };
            let window = self.desk.windows.window(key).ok_or("menu")?;
            let place = window.content_bounds();
            let nodes = picture.view.semantics(&self.state.face(Part::Menu));
            for node in nodes.iter().filter(|node| node.name == SHOWN) {
                // Un'altra ora può essere un po' più larga.
                let Rect {
                    x,
                    y,
                    width,
                    height,
                } = node.bounds;
                hidden.push((place, Rect::new(x, y, width * 1.3, height)));
            }
        }
        if hidden.is_empty() {
            return Ok(());
        }
        let mut data = fs::read(path)?;
        let pixels = data.as_chunks_mut::<4>().0;
        for (place, bounds) in hidden {
            let left = bounds.x as i32 + place.x;
            let top = bounds.y as i32 + place.y;
            for y in top..(top + bounds.height as i32 + 1).min(SCREEN.1 as i32) {
                let start = (y * SCREEN.0 as i32 + left) as usize;
                for pixel in &mut pixels[start..start + bounds.width as usize + 1] {
                    pixel[3] = 0;
                }
            }
        }
        Ok(fs::write(path, data)?)
    }

    /// La parte della barra con l'orologio, nell'immagine salvata in `path`.
    fn strip(&mut self, path: &Path) -> Outcome<Strip> {
        // Il contorno di un pulsante con la tastiera ne esce di poco.
        let left = self.find(Part::Bar, "Finestre")?.right() as i32 + 8;
        let right = self.find(Part::Bar, self.name)?.x as i32 - 8;
        let height = self.find(Part::Bar, "Finestre")?.bottom() as i32;
        let [left, right, height] = [left, right, height].map(|side| self.pixels(side) as u32);
        let data = fs::read(path)?;
        let row = |x: u32, y: u32| ((y * SCREEN.0 + x) * 4) as usize;
        let rows = (0..height).flat_map(|y| &data[row(left, y)..row(right, y)]);
        Ok(Strip {
            left,
            width: right - left,
            height,
            pixels: rows.copied().collect(),
        })
    }

    /// Disegna la parte con l'orologio per ogni minuto in cui la prova può trovarsi.
    fn write_clock(&mut self) -> Outcome {
        let mut favorites = self.state.applications().favorites().iter();
        let minutes = if self.is_natural_voice {
            NATURAL_VOICE_MINUTES
        } else if favorites
            .any(|name| [BROWSER, "rscode", "codium", "brave"].contains(&name.as_str()))
        {
            MANY_MINUTES
        } else {
            MINUTES
        };
        // Lo stesso utente può essere già entrato prima, nella stessa prova.
        let clock = loop {
            let clock = format!("{}-{}", self.name, self.clocks);
            self.clocks += 1;
            if !self
                .output
                .join(format!("orologio-{clock}-0.bgrx"))
                .exists()
            {
                break clock;
            }
        };
        let path = self.output.join("orologio.tmp");
        for minute in (0..minutes).rev() {
            self.state.set_time(self.computer.now + minute);
            self.settle()?;
            self.desk.save(&path)?;
            self.clock = self.strip(&path)?;
            let name = format!("orologio-{clock}-{minute}.bgrx");
            fs::write(self.output.join(name), &self.clock.pixels)?;
        }
        fs::remove_file(path)?;
        let Strip {
            left,
            width,
            height,
            ..
        } = self.clock;
        self.line(&format!(
            "orologio {clock} {minutes} {left} 0 {width} {height}"
        ));
        Ok(())
    }

    /// L'avviso nell'angolo è rimasto quanto doveva.
    pub(crate) fn wait_banner(&mut self) -> Outcome {
        let end = self.state.banner_end().ok_or("nessun avviso")?;
        self.state.set_now(end);
        self.settle()
    }

    /// Collega il disco delle copie, che può contenere quelle di un altro utente.
    pub(crate) fn plug_copies(&self, is_used: bool) {
        self.services.plug_copies(is_used);
    }

    /// Qualcuno collega una scheda a computer acceso.
    pub(crate) fn plug_card(&mut self, model: Model) -> Outcome {
        self.line(&format!("scheda {}", model.name()));
        self.services.plug_card(model);
        self.settle()
    }

    pub(crate) fn unplug_card(&mut self, model: Model) -> Outcome {
        self.line(&format!("togli-scheda {}", model.name()));
        // La porta deve essere di nuovo vuota prima che ne arrivi un'altra.
        self.line("attendi  libero");
        self.services.unplug_card(model);
        self.settle()
    }

    /// Il tempo con cui ogni finestra rilegge ciò che può cambiare da solo.
    pub(crate) fn installed(&mut self) -> Outcome {
        if let Some(system) = &mut self.computer.controls.system {
            system.ready = Some([1, 1, 0]);
        }
        self.refresh()
    }

    /// Le applicazioni sono quelle della sessione precedente.
    pub(crate) fn inherit_packages(&mut self) -> Outcome {
        self.services.inherit_packages()?;
        self.applications_changed();
        Ok(())
    }

    /// Chiave dell'archivio di prova.
    pub(crate) fn archive_key(&self) -> Outcome<String> {
        store::key(&self.output)
    }

    /// Il launcher rilegge le applicazioni quando si apre.
    pub(crate) fn applications_changed(&mut self) {
        let mut all: Vec<_> = self
            .services
            .installed()
            .into_iter()
            .map(|(name, title)| Installed {
                title,
                // Come nel manifesto scritto da `tools/nova-dev`, `volume.rs`.
                description: match &*name {
                    "diario" => "Una pagina per ogni giorno.".into(),
                    "disegno" => "Forme e colori".into(),
                    STORE => STORE_DESCRIPTION.into(),
                    _ => String::new(),
                },
                icon: (name == STORE).then_some("store"),
                name,
                permissions: Vec::new(),
            })
            .collect();
        all.push(Installed {
            name: SETTINGS.into(),
            title: rusty_settings::TITLE.into(),
            description: SETTINGS_DESCRIPTION.into(),
            icon: Some("settings"),
            permissions: Vec::new(),
        });
        all.sort_by(|one, other| one.title.cmp(&other.title));
        self.state.set_installed(all);
    }

    /// Il computer si riavvia con la versione appena installata.
    pub(crate) fn restarted(&mut self) {
        if let Some(system) = &mut self.computer.controls.system {
            system.version = system.ready.take().unwrap_or(system.version);
        }
        // L'esito di un'operazione non si conserva.
        if let Some(search) = &mut self.computer.search {
            search.outcome = None;
        }
        self.line("attendi Riavvio del computer");
        self.line("puntatore-al-centro");
    }

    pub(crate) fn refresh(&mut self) -> Outcome {
        std::thread::sleep(Duration::from_millis(2100));
        self.settle()
    }

    /// Un'applicazione lavora senza sosta per tutti questi secondi.
    pub(crate) fn stay_busy(&mut self, name: &'static str, seconds: u32) -> Outcome {
        self.measures.set_busy(name);
        self.line(&format!("riposa {seconds}"));
        // Ogni volta passano almeno otto secondi finti.
        for _ in 0..seconds.div_ceil(8) {
            self.settle()?;
        }
        Ok(())
    }

    /// La rete è già protetta come nella sessione precedente.
    pub(crate) fn protect(&self) -> Outcome {
        let result = self.services.protect();
        result.map_err(|refusal| format!("{refusal:?}").into())
    }

    /// Il server dei nomi è già stato scelto.
    pub(crate) fn use_names(&self, server: &str) {
        self.services.use_names(server);
    }

    /// Qualcuno collega o scollega il cavo di rete, mentre i controlli rapidi sono aperti.
    pub(crate) fn set_cable(&mut self, is_connected: bool) -> Outcome {
        let state = if is_connected {
            "collegato"
        } else {
            "scollegato"
        };
        self.line(&format!("cavo {state}"));
        self.computer.controls.network = Some(if is_connected {
            Network::Connected
        } else {
            Network::Unplugged
        });
        self.update_controls()
    }

    /// I controlli rapidi aperti rileggono lo stato.
    pub(crate) fn update_controls(&mut self) -> Outcome {
        let next = self.state.next_change().ok_or("controlli chiusi")?;
        self.state.set_now(next);
        self.settle()
    }

    /// Il computer ha la radio dello scenario `impostazioni-wifi`, e può essere già collegato.
    pub(crate) fn use_radio(&mut self, connected: Option<&str>) {
        self.services.use_radio(connected);
    }

    /// Preme il primo pulsante `label` dopo un testo.
    pub(crate) fn click_beside(&mut self, text: &str, label: &str) -> Outcome {
        let key = self.desk.windows.active().ok_or("nessuna finestra")?;
        let mut applications = self.applications.iter_mut();
        let running = applications.find(|running| running.client == key.client);
        let running = running.ok_or("applicazione assente")?;
        let nodes = running.picture.view.semantics(&*running.app);
        let mut nodes = nodes.iter().skip_while(|node| node.name != text);
        let node = nodes.find(|node| node.role == Role::Button && node.name == label);
        let center = node
            .ok_or_else(|| format!("{label} assente"))?
            .bounds
            .center();
        let place = self.desk.windows.window(key).ok_or("finestra")?;
        let place = place.content_bounds();
        self.click_at(place.x + center.x as i32, place.y + center.y as i32)
    }

    /// L'applicazione avviata per ultima si interrompe da sola, dopo aver scritto il testo che lo chiede.
    pub(crate) fn interrupt(&mut self) -> Outcome {
        self.write(CRASH)?;
        self.line("tasti ret");
        let running = self.applications.pop().ok_or("nessuna applicazione")?;
        self.desk.windows.disconnect(running.client);
        self.state.ended(running.number, true);
        self.settle()
    }

    /// La memoria è quasi piena, soprattutto per le ultime applicazioni aperte.
    pub(crate) fn fill_memory(&mut self) -> Outcome {
        let mut last = self.applications.iter().rev().map(|running| running.number);
        let heaviest = [last.next(), last.next()].map(Option::unwrap_or_default);
        self.state.memory_is_low(heaviest);
        self.settle()
    }

    /// Le applicazioni hanno avuto abbastanza tempo per chiudersi.
    pub(crate) fn wait_applications(&mut self) -> Outcome {
        self.state.waited();
        self.settle()
    }

    /// La scrivania si interrompe, e riparte solo con [`Self::restart_shell`].
    pub(crate) fn stop_shell(&mut self) -> Outcome {
        let shell = self.shell.take().ok_or("scrivania assente")?;
        self.desk.windows.disconnect(shell.client);
        Ok(())
    }

    pub(crate) fn restart_shell(&mut self) -> Outcome {
        let mut fresh = state(
            self.name,
            self.state.applications().clone(),
            &self.services,
            self.computer.now,
        );
        let names = self.state.applications().recent().iter().rev();
        for (running, name) in self.applications.iter().zip(names) {
            fresh.started(running.number, name);
        }
        self.state = fresh;
        self.connect()
    }

    /// Finisce con le azioni e con le applicazioni preferite e recenti, se l'utente è uscito così.
    pub(crate) fn end(mut self, end: End) -> Outcome<(String, Applications, Computer)> {
        if self.end != Some(end) {
            return Err(format!("{}: uscita {:?}, attesa {end:?}", self.name, self.end).into());
        }
        // Chi entra dopo trova l'ingrandimento iniziale.
        let (x, y) = self.pointer;
        let place = (self.pixels(x), self.pixels(y));
        if place != (x, y) {
            self.line(&format!("puntatore {} {}", place.0, place.1));
        }
        let applications = self.state.applications().clone();
        Ok((self.actions, applications, self.computer))
    }
}
