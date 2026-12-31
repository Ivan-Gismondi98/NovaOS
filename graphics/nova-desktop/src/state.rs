//! Ciò che la scrivania sa, e che cosa succede quando l'utente la usa.

use std::mem;
use std::time::Duration;

use nova_app_protocol::{FilesPage, Opening, Order, Volume};
use nova_display_protocol::{
    Copied, Desktops, Destination, KeyboardLayout, Margins, News, OpenWindow, Point, Pointing,
    Shortcut as Call,
};
use nova_interaction::Operation;
use nova_permissions::Resource;
use nova_preferences::{Applications, Folders, Gestures, MAX_FAVORITES, Notifications};
use nova_settings_index::Page;
use nova_supervision::session::{LOG_OUT_CODE, RESTART_CODE, SHUT_DOWN_CODE};
use nova_ui::core::{Action, Key, Layer, Rect, TextEdit, WidgetId};
use nova_ui::theme::{DockPlacement, ResolvedTheme};
use nova_ui::{Application, Drag, Shortcut, View};

use crate::cards::Warned;
use crate::carry::{self, Carried, What};
use crate::controls::{self, ALL_SETTINGS, CONTROLS, Quick, SILENCE, VOLUME};
use crate::dock::{self, ALL, TRASH};
use crate::documents::{Document, Documents, MAX_DOCUMENTS, folded, matches as has_text};
use crate::edit::{self, DockLook, EDIT, Editing, Hold, ORDER, Shown};
use crate::find::{self, Found, QUERY};
use crate::installed::{FILES, MONITOR, PHOTOS, SETTINGS, SHOT};
use crate::launcher::{self, FAVORITE, FORGET, FOUND, LIST, PIN, RECENT, SEARCH, SETTING};
use crate::layers::{
    self, APPLICATION, APPLICATIONS, CANCEL, CLOSE, CONFIRM, DESKTOP, FIND, FOLDER, FORCE,
    KEYBOARD, LOCK, LOG_OUT, Part, RESTART, SETTINGS_ITEM, SHUT_DOWN, SUSPEND, USER, WINDOW,
    WINDOWS,
};
use crate::notifications::{
    self, BANNER_CLOSE, BANNER_OPEN, CLEAR, DISMISS, MUTE, NOTIFICATION_LIST, NOTIFICATIONS, OPEN,
    QUIET, Received,
};
use crate::overview::{self, OPEN_OVERVIEW};
use crate::peek::{self, Icon, Peek};
use crate::permissions::{self, Asking};
use crate::updates::{self, Search};
use crate::vpn::{self, VpnChange};
use crate::wifi::{self, WifiChange};
use crate::zoom::Zoom;
use crate::{Installed, applications, copies, search};

/// Tasto Esc, nella pagina 7 delle tabelle USB HID.
const ESCAPE: u16 = 0x29;
/// Tasto Canc.
const DELETE: u16 = 0x4c;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    /// Launcher: applicazioni e impostazioni, con la ricerca.
    Launcher,
    /// Ricerca di applicazioni, impostazioni e comandi, sopra a qualsiasi finestra.
    Search,
    /// Testi copiati, da incollare di nuovo.
    Copies,
    /// Tutte le applicazioni, dal dock.
    Applications,
    Windows,
    /// Tutte le notifiche.
    Notifications,
    /// Controlli rapidi.
    Controls,
    /// Anteprime di tutte le finestre.
    Overview,
    /// Edit Mode: si modifica il dock.
    Editing,
    User,
    /// Un'uscita scelta dalla ricerca, dove si può arrivare per errore con Invio.
    Confirm(End),
    /// L'utente vuole uscire, e alcune applicazioni sono ancora aperte.
    Leaving,
    /// Un'applicazione chiede un permesso, prima di avviarsi.
    Permission,
    /// La domanda sulla ricerca delle nuove versioni.
    Updates,
    /// Ciò che non è riuscito.
    Notice(String),
}

/// Come finisce la sessione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    LogOut,
    Restart,
    ShutDown,
}

impl End {
    /// Codice con cui termina la scrivania.
    #[must_use]
    pub fn code(self) -> u32 {
        match self {
            Self::LogOut => LOG_OUT_CODE,
            Self::Restart => RESTART_CODE,
            Self::ShutDown => SHUT_DOWN_CODE,
        }
    }
}

/// Uscita che attende la chiusura delle applicazioni.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Leaving {
    pub(crate) end: End,
    /// È passato il tempo che si lascia loro.
    pub(crate) is_late: bool,
}

/// Ciò che la scrivania chiede ai servizi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Chiede i testi copiati. Risponde [`State::apply`].
    ListCopies,
    /// Incolla uno di quei testi nell'ultima finestra usata, che riprende la tastiera.
    PasteCopy(u32),
    Launch(String),
    /// Apre le impostazioni su una pagina, o ce le porta se sono già aperte. Risposta come per [`Self::Launch`].
    OpenSettings(Page),
    /// Apre RustyFiles sul Cestino, o ce lo porta se è già aperto. Risposta come per [`Self::Launch`].
    OpenTrash,
    /// Cerca questo testo nei nomi dei documenti, e lascia perdere quello di prima. Risponde
    /// [`State::documents_found`].
    FindDocuments(String),
    /// Mostra una cartella o un documento in RustyFiles. Risposta come per [`Self::Launch`], anche per le due seguenti.
    ShowDocument(String),
    /// Mostra un'immagine in RustyPhotos.
    ShowPicture(String),
    /// Continua la ricerca di questo testo in RustyFiles.
    SearchDocuments(String),
    /// Mostra in RustyFiles come si riordinerebbe una cartella. Risposta come per [`Self::Launch`].
    TidyDocuments(Order, String),
    /// Chiede il nome dell'applicazione con questo numero, che un'altra ha aperto. Risponde [`State::started`].
    Identify(u32),
    /// Chiede quali permessi mancano a un'applicazione. Risponde [`State::evaluated`].
    Evaluate(String),
    /// Registra la risposta dell'utente su un permesso.
    Choose {
        name: String,
        resource: Resource,
        is_allowed: bool,
        /// Vale anche per le prossime sessioni.
        is_permanent: bool,
    },
    /// Porta davanti una finestra.
    Activate(u64),
    /// Mostra il desktop con questo indice. Quello dopo l'ultimo è nuovo.
    ShowDesktop(u8),
    /// Sposta la finestra con questo numero in un desktop.
    MoveToDesktop(u64, u8),
    /// La tastiera torna alla finestra in uso.
    ReturnKeyboard,
    TakeKeyboard(Part),
    /// Passa dalla disposizione dei tasti scelta alle lettere latine, o torna indietro.
    SwitchKeyboard,
    /// Chiede alla finestra con questo numero di chiudersi.
    AskToClose(u64),
    /// Conserva applicazioni preferite e recenti.
    SaveApplications,
    /// Conserva le cartelle del dock.
    SaveFolders,
    /// Accetta ciò che l'utente ha trascinato fuori da una finestra.
    TakeCargo(Destination),
    /// Conserva come l'utente vuole ricevere le notifiche.
    SaveNotifications,
    /// Chiede lo stato del computer. Risponde [`State::controls_read`].
    ReadControls,
    /// Cambia il volume del computer. Risponde [`State::volume_set`].
    SetVolume(Volume),
    /// Chiede le VPN e il loro stato. Risponde [`State::vpns_read`].
    ReadVpns,
    /// Si collega a una VPN o si scollega. Risponde [`State::vpns_read`], dopo [`State::vpn_refused`] se non riesce.
    ChangeVpn(VpnChange),
    /// Chiede lo stato del Wi-Fi, dopo l'eventuale modifica. Risponde [`State::wifi_read`].
    Wifi(Option<WifiChange>),
    /// Accende o spegne la ricerca giornaliera delle nuove versioni. Risponde [`State::search_read`], o
    /// [`State::search_refused`] se non riesce.
    SearchDaily(bool),
    /// Mostra il dock con questo aspetto, senza salvarlo. `None` torna a quello delle preferenze.
    ShowDock(Option<DockLook>),
    /// Conserva la modifica delle preferenze contenuta nel testo. Fino al nuovo aspetto resta l'ultimo dock mostrato.
    SaveDock(String),
    /// Chiede che cosa fanno i gradi di una pressione prolungata, e quanto devono durare. Risponde [`State::hold_read`].
    ReadHold,
    /// Blocca lo schermo fino alla password dell'utente.
    Lock,
    /// Blocca lo schermo e sospende il computer.
    Suspend,
    End(End),
}

#[derive(Debug, Default)]
pub struct State {
    pub(crate) user: String,
    /// L'utente ha una password con cui sbloccare lo schermo.
    pub(crate) can_lock: bool,
    pub(crate) can_suspend: bool,
    /// Ora mostrata all'utente.
    pub(crate) time: String,
    /// Giorno mostrato all'utente. Vuoto se il computer non lo conosce.
    pub(crate) date: String,
    /// Minuti dal 1970 in UTC.
    utc_minute: u64,
    /// Quarti d'ora da aggiungere a UTC.
    utc_quarters: i8,
    pub(crate) installed: Vec<Installed>,
    pub(crate) applications: Applications,
    /// Cartelle del dock.
    pub(crate) folders: Folders,
    pub(crate) notifications: Notifications,
    /// Gesti e scorciatoie dell'utente.
    gestures: Gestures,
    /// L'utente può averli cambiati nel frattempo.
    are_gestures_old: bool,
    pub(crate) received: Received,
    pub(crate) quick: Quick,
    pub(crate) vpn: vpn::Quick,
    pub(crate) wifi: wifi::Quick,
    pub(crate) updates: Search,
    /// Avvisi sulle schede.
    pub(crate) warned: Vec<Warned>,
    /// Tempo trascorso dall'avvio della scrivania.
    pub(crate) now: Duration,
    /// Applicazioni avviate: numero e nome, in ordine di avvio.
    pub(crate) running: Vec<(u32, String)>,
    /// Il gestore non ha ancora risposto, in ordine di richiesta.
    starting: Vec<String>,
    /// Applicazione che si avvierà dopo le risposte sui permessi.
    pub(crate) asking: Option<Asking>,
    /// Dall'ultima usata.
    pub(crate) windows: Vec<OpenWindow>,
    pub(crate) desktops: Desktops,
    /// Finestra in uso. Lo resta mentre la tastiera è della scrivania.
    pub(crate) current: Option<u64>,
    pub(crate) menu: Option<Menu>,
    /// Il menu è stato aperto con la tastiera.
    is_menu_called: bool,
    /// Testo cercato nel launcher o nella ricerca.
    pub(crate) search: TextEdit,
    /// Testi copiati, dal più recente, com'erano aprendo [`Menu::Copies`].
    pub(crate) copies: Vec<Copied>,
    /// Risultato scelto con le frecce. Assente finché vale il migliore.
    pub(crate) chosen: Option<Found>,
    pub(crate) documents: Documents,
    /// Si attendono i documenti per il testo cercato.
    pub(crate) is_finding: bool,
    /// Parte dell'elenco nascosta in alto.
    pub(crate) scroll: f32,
    pub(crate) leaving: Option<Leaving>,
    /// Assente finché non arriva il primo aspetto.
    pub(crate) shown: Option<Shown>,
    /// Presente finché è aperto [`Menu::Editing`].
    pub(crate) editing: Option<Editing>,
    pub(crate) hold: Option<Hold>,
    pub(crate) zoom: Zoom,
    pub(crate) peek: Peek,
    /// Ciò che l'utente trascina.
    pub(crate) carried: Option<Carried>,
    /// Posto dell'elenco delle applicazioni, finché resta aperto.
    pub(crate) menu_spot: Option<(u16, u16)>,
    /// Nel Cestino dell'utente c'è qualcosa.
    pub(crate) has_trash: bool,
    pub(crate) pointing: Pointing,
    /// Ultima posizione del puntatore nel dock.
    pub(crate) pointer: Point,
    /// Nome da mostrare accanto a un elemento del dock, e dove sta l'elemento nella sua superficie.
    pub(crate) pointed: Option<(String, Rect)>,
    /// Cartella del dock che l'utente indica.
    pointed_folder: Option<usize>,
    /// Parte della scrivania che ha la tastiera.
    keyboard: Option<Part>,
    /// Disposizione in uso, se si alterna con un'altra.
    pub(crate) layout: Option<KeyboardLayout>,
    /// Larghezza dello schermo, in punti. Zero finché non si conosce.
    pub(crate) width: f32,
    pub(crate) commands: Vec<Command>,
    /// Eventi da far sentire.
    sounds: Vec<&'static str>,
    /// Applicazioni già aperte quando la scrivania si è collegata: le loro finestre arrivano di nuovo.
    resumed: Vec<u32>,
}

impl State {
    #[must_use]
    pub fn new(user: impl Into<String>) -> Self {
        Self {
            user: user.into(),
            ..Self::default()
        }
    }

    pub fn set_can_lock(&mut self, can_lock: bool) {
        self.can_lock = can_lock;
    }

    /// Offre di sospendere il computer. Al risveglio lo schermo è bloccato.
    pub fn set_can_suspend(&mut self, can_suspend: bool) {
        self.can_suspend = can_suspend;
    }

    /// Data e ora UTC del computer, in minuti dal 1970. Si mostrano quelle del luogo scelto dall'utente.
    pub fn set_time(&mut self, minutes: u64) {
        const DAY: u64 = 24 * 60;
        self.utc_minute = minutes;
        let shift = 15 * i64::from(self.utc_quarters);
        let local = (minutes + DAY).saturating_add_signed(shift);
        self.time = format!("{:02}:{:02}", local / 60 % 24, local % 60);
        // Un computer senza orologio conta dal 1970.
        self.date = if minutes < 366 * DAY {
            String::new()
        } else {
            nova_ui::short_date((local - DAY) * 60)
        };
    }

    pub fn set_installed(&mut self, installed: Vec<Installed>) {
        let names =
            |list: &[Installed]| -> Vec<String> { list.iter().map(|it| it.name.clone()).collect() };
        if names(&self.installed) != names(&installed) {
            self.carried
                .take_if(|carried| matches!(carried.what, What::Application(_)));
        }
        self.installed = installed;
    }

    /// Preferite e recenti lette dal servizio.
    pub fn set_applications(&mut self, applications: Applications) {
        self.applications = applications;
    }

    pub fn set_folders(&mut self, folders: Folders) {
        self.folders = folders;
    }

    #[must_use]
    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// Vero una volta per ogni menu aperto: i menu mostrano le scorciatoie, che l'utente può aver cambiato, e le
    /// applicazioni. Rispondono [`Self::set_gestures`] e [`Self::set_installed`].
    pub fn needs_gestures(&mut self) -> bool {
        mem::take(&mut self.are_gestures_old)
    }

    pub fn set_gestures(&mut self, gestures: Gestures) {
        self.gestures = gestures;
    }

    /// Scorciatoia di un'operazione, per mostrarla.
    pub(crate) fn shortcut(&self, operation: Operation) -> Option<String> {
        let shortcut = self.gestures.shortcut(operation)?;
        Some(shortcut.label())
    }

    /// Come l'utente vuole ricevere le notifiche, letto dal servizio.
    pub fn set_notifications(&mut self, notifications: Notifications) {
        self.notifications = notifications;
    }

    #[must_use]
    pub fn notifications(&self) -> &Notifications {
        &self.notifications
    }

    #[must_use]
    pub fn applications(&self) -> &Applications {
        &self.applications
    }

    /// Disposizione dei tasti in uso, e quella con cui si alterna.
    pub fn set_layout(&mut self, layout: KeyboardLayout, other: Option<KeyboardLayout>) {
        self.layout = other.map(|_| layout);
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    pub fn started(&mut self, id: u32, name: impl Into<String>) {
        // La sua finestra può arrivare prima della risposta del gestore.
        if self.running.iter().all(|(running, _)| *running != id) {
            self.running.push((id, name.into()));
            // Le icone del dock cambiano posto.
            self.close_peek();
        }
    }

    /// Applicazione trovata aperta all'avvio della scrivania.
    pub fn resumed(&mut self, id: u32, name: impl Into<String>) {
        self.resumed.push(id);
        self.started(id, name);
    }

    /// Il gestore ha avviato l'applicazione chiesta per prima, con questo numero.
    pub fn launched(&mut self, id: u32) {
        if self.starting.is_empty() {
            return;
        }
        let name = self.starting.remove(0);
        self.applications.launched(&name);
        if name == SHOT {
            self.play("interfaccia.schermata");
        }
        self.commands.push(Command::SaveApplications);
        self.started(id, name);
    }

    /// L'applicazione chiesta per prima non si è avviata.
    pub fn refused(&mut self, reason: &str) {
        if !self.starting.is_empty() {
            self.starting.remove(0);
        }
        self.notice(reason);
    }

    /// `is_interrupted` se non ha deciso lei di finire.
    pub fn ended(&mut self, id: u32, is_interrupted: bool) {
        let running = self.running.iter().find(|(running, _)| *running == id);
        if is_interrupted && let Some((_, name)) = running {
            let name = name.clone();
            let title = format!("{} si è interrotta", self.owner(id));
            let text = "Ciò che non era salvato può essere andato perso.";
            self.warn(title, text, Some(name));
        }
        self.running.retain(|(running, _)| *running != id);
        self.leave_peek();
    }

    /// La memoria è quasi piena. Le applicazioni sono quelle che ne usano di più, zero se mancano. La notifica apre
    /// RustyMonitor.
    pub fn memory_is_low(&mut self, heaviest: [u32; 2]) {
        let known = |id: &u32| self.running.iter().any(|(running, _)| running == id);
        let mut names: Vec<_> = heaviest
            .iter()
            .filter(|id| known(id))
            .map(|id| self.owner(*id))
            .collect();
        names.dedup();
        let who = match &names[..] {
            [] => String::new(),
            [one] => format!("{one} ne usa di più. "),
            [one, other, ..] => format!("{one} e {other} ne usano di più. "),
        };
        let text = format!("{who}Salva il tuo lavoro e chiudi ciò che non ti serve.");
        self.warn(
            "La memoria è quasi piena".into(),
            &text,
            Some(MONITOR.into()),
        );
    }

    pub fn apply(&mut self, news: News) {
        match news {
            News::Closed(number) => {
                if self.is_minimized(number) {
                    // Le icone del dock cambiano posto.
                    self.leave_peek();
                }
                let count = self.windows.len();
                self.windows.retain(|window| window.number != number);
                self.closed(number);
                if self.windows.len() < count && self.leaving.is_none() {
                    self.play("interfaccia.finestra-chiusa");
                }
                if self.windows.is_empty()
                    && let Some(leaving) = self.leaving.take()
                {
                    self.menu = None;
                    self.commands.push(Command::End(leaving.end));
                }
            }
            News::Desktops(desktops) => {
                self.desktops = desktops;
                let is_here = |window: &&OpenWindow| window.desktop == desktops.current;
                let current = self
                    .windows
                    .iter()
                    .find(|window| self.current == Some(window.number));
                self.current = current.filter(is_here).map(|window| window.number);
            }
            News::Copied(copied) => self.copied(copied),
            News::Cargo(cargo) => self.cargo_received(&cargo),
            News::Notified(notification) => self.notified(&notification),
            News::Open(window) => {
                if window.is_minimized != self.is_minimized(window.number) {
                    self.close_peek();
                }
                if window.is_focused {
                    self.current = Some(window.number);
                } else if self.current == Some(window.number)
                    && (self.keyboard.is_none() || window.is_minimized)
                {
                    self.current = None;
                }
                let known = self
                    .windows
                    .iter()
                    .position(|known| known.number == window.number);
                if window.is_maximized
                    && known.is_some_and(|index| !self.windows[index].is_maximized)
                {
                    self.play("interfaccia.finestra-massimizzata");
                }
                if window.is_minimized
                    && known.is_some_and(|index| !self.windows[index].is_minimized)
                {
                    self.play("interfaccia.finestra-minimizzata");
                }
                match known {
                    Some(index) if window.is_focused => {
                        self.windows.remove(index);
                        self.windows.insert(0, window);
                    }
                    Some(index) => self.windows[index] = window,
                    None => {
                        let id = window.application;
                        if self.starting.is_empty()
                            && self.running.iter().all(|(running, _)| *running != id)
                        {
                            self.commands.push(Command::Identify(id));
                        }
                        if !self.resumed.contains(&window.application) {
                            self.play("interfaccia.finestra-aperta");
                        }
                        self.windows.insert(0, window);
                    }
                }
            }
        }
    }

    fn is_minimized(&self, number: u64) -> bool {
        let mut windows = self.windows.iter();
        windows.any(|window| window.number == number && window.is_minimized)
    }

    /// Il servizio grafico è ripartito: le finestre arrivano di nuovo, con altri numeri.
    pub fn forget_windows(&mut self) {
        self.windows.clear();
        self.leave_question();
        self.stop_editing();
        self.hold = None;
        self.resumed = self.running.iter().map(|(id, _)| *id).collect();
        self.current = None;
        self.menu = None;
        self.leaving = None;
        self.pointed = None;
        self.forget_peek();
        self.keyboard = None;
    }

    pub(crate) fn play(&mut self, event: &'static str) {
        self.sounds.push(event);
    }

    /// Eventi da segnalare al servizio dei suoni, dal primo.
    pub fn take_sounds(&mut self) -> Vec<&'static str> {
        mem::take(&mut self.sounds)
    }

    #[must_use]
    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// Finestre aperte, dall'ultima usata.
    #[must_use]
    pub fn windows(&self) -> &[OpenWindow] {
        &self.windows
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.open_menu(Menu::Notice(text.into()));
    }

    pub(crate) fn is_running(&self, name: &str) -> bool {
        self.running.iter().any(|(_, running)| running == name)
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.installed
            .iter()
            .position(|installed| installed.name == name)
    }

    /// Nome dell'applicazione avviata con questo numero.
    pub(crate) fn owner(&self, id: u32) -> &str {
        let running = self.running.iter().find(|(running, _)| *running == id);
        let index = running.and_then(|(_, name)| self.find(name));
        index.map_or("un'applicazione", |index| &self.installed[index].title)
    }

    fn is_starting(&self, name: &str) -> bool {
        self.is_asking(name) || self.starting.iter().any(|starting| starting == name)
    }

    /// L'utente vuole uscire e la scrivania attende che le applicazioni si chiudano.
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        self.leaving.is_some_and(|leaving| !leaving.is_late)
    }

    /// Le applicazioni hanno avuto abbastanza tempo per chiudersi: decide l'utente.
    pub fn waited(&mut self) {
        if let Some(leaving) = &mut self.leaving {
            leaving.is_late = true;
            self.play("notifiche.conferma");
        }
    }

    /// Dopo ogni evento di una parte: il nome di ciò che si indica nel dock compare lì accanto.
    pub fn observe(&mut self, part: Part, view: &mut View) {
        if part != Part::Dock {
            return;
        }
        let focused = view
            .state(&self.face(part))
            .and_then(|(frame, interaction)| {
                let id = interaction.focus()?;
                Some((id, frame.rect(id)?.center()))
            });
        self.focus_at(focused.and_then(|(id, center)| {
            let index = position(id, APPLICATION, self.installed.len())?;
            Some(Icon {
                name: self.installed[index].name.clone(),
                spot: (center.x, center.y),
            })
        }));
        let pointed = view.pointed(&self.face(part));
        let pointed = pointed.filter(|_| self.carried.is_none());
        let folder = |id| position(id, FOLDER, self.folders.paths().len());
        let pointed_folder = pointed.and_then(|(id, _)| folder(id));
        let pointed = pointed.and_then(|(id, rect)| {
            let (name, title) = if id == ALL {
                ("", "Applicazioni")
            } else if id == TRASH {
                ("", "Cestino")
            } else if let Some(index) = folder(id) {
                ("", self.folder_name(index))
            } else if let Some(index) = position(id, WINDOW, self.windows.len()) {
                ("", self.window_name(index))
            } else {
                let index = position(id, APPLICATION, self.installed.len())?;
                let installed = &self.installed[index];
                (installed.name.as_str(), installed.title.as_str())
            };
            let center = rect.center();
            let icon = Icon {
                name: name.into(),
                spot: (center.x, center.y),
            };
            Some((icon, (title.into(), rect)))
        });
        let (icon, pointed) = pointed.unzip();
        self.pointed = pointed;
        self.pointed_folder = pointed_folder;
        self.peek_at(icon);
    }

    /// Una parte ha ricevuto o perso la tastiera. Vero se deve mostrare quale componente la usa.
    pub fn focused(&mut self, part: Part, is_focused: bool) -> bool {
        if is_focused {
            self.keyboard = Some(part);
            // Con un clic il pannello delle anteprime la riceve senza mostrarlo.
            return self.hold.is_none()
                && self.carried.is_none()
                && (part != Part::Peek || self.is_peek_called())
                && (part != Part::Menu || self.is_menu_called);
        }
        if self.keyboard == Some(part) {
            self.keyboard = None;
            if part == Part::Peek && self.is_peek_called() {
                self.close_peek();
            }
            // Edit Mode resta aperta: una pressione altrove non deve far perdere le modifiche.
            if part == Part::Menu && !self.is_editing() {
                // L'utente ha premuto altrove: è tornato al lavoro.
                self.leave_question();
                self.menu = None;
                self.leaving = None;
            }
        }
        false
    }

    /// L'utente chiama una parte con la tastiera. Restituisce quella a cui darla; un menu la prende da sé.
    pub fn called(&mut self, call: Call) -> Option<Part> {
        match call {
            Call::Bar | Call::Dock => {
                let part = if call == Call::Dock {
                    Part::Dock
                } else {
                    Part::Bar
                };
                // La finestra in uso può perdere la tastiera prima che la parte la riceva: resta quella in uso.
                self.keyboard = Some(part);
                Some(part)
            }
            Call::Launcher => {
                self.toggle(Menu::Launcher);
                self.is_menu_called = true;
                None
            }
            Call::Search => {
                self.toggle(Menu::Search);
                self.is_menu_called = true;
                None
            }
            Call::Copies => {
                self.toggle_copies();
                None
            }
            Call::Settings => {
                self.open_settings();
                None
            }
            Call::Screenshot => {
                self.take_screenshot();
                None
            }
            Call::Notifications => {
                self.toggle(Menu::Notifications);
                self.is_menu_called = true;
                None
            }
            Call::Controls => {
                self.toggle(Menu::Controls);
                self.is_menu_called = true;
                None
            }
            Call::Overview => {
                self.toggle(Menu::Overview);
                self.is_menu_called = true;
                None
            }
            Call::Edit => {
                self.toggle(Menu::Editing);
                self.is_menu_called = true;
                None
            }
        }
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        mem::take(&mut self.commands)
    }

    /// Spazio che le finestre lasciano libero.
    #[must_use]
    pub fn margins(&self, theme: &ResolvedTheme) -> Margins {
        layers::margins(self, theme)
    }

    /// Componenti e comandi di una parte.
    pub fn face(&mut self, part: Part) -> Face<'_> {
        Face { state: self, part }
    }

    pub(crate) fn open_menu(&mut self, menu: Menu) {
        // Dal dock, come dalla barra, si arriva a un menu anche senza mouse.
        self.is_menu_called =
            matches!(self.keyboard, Some(Part::Bar | Part::Dock)) || self.is_menu_called();
        self.scroll = 0.0;
        self.stop_editing();
        if menu != Menu::Permission {
            self.leave_question();
        }
        self.stop_finding();
        match menu {
            Menu::Editing => self.start_editing(),
            Menu::Launcher | Menu::Applications | Menu::Search => {
                self.search = TextEdit::default();
                self.menu_spot = None;
                self.chosen = None;
                self.documents = Documents::default();
                self.is_finding = false;
            }
            Menu::Notifications => self.see_all(),
            _ => {}
        }
        if self.menu.is_none() {
            self.play("interfaccia.menu-aperto");
        }
        self.leaving = self.leaving.filter(|_| menu == Menu::Leaving);
        self.menu = Some(menu);
        self.are_gestures_old = true;
        if self.menu == Some(Menu::Controls) {
            self.show_controls();
        }
    }

    pub(crate) fn call_menu(&mut self, menu: Menu) {
        self.open_menu(menu);
        self.is_menu_called = true;
    }

    fn is_menu_called(&self) -> bool {
        self.menu.is_some() && self.is_menu_called
    }

    pub(crate) fn close_menu(&mut self) {
        self.leave_question();
        self.leaving = None;
        self.stop_editing();
        self.stop_finding();
        if self.menu.take().is_some() {
            self.commands.push(Command::ReturnKeyboard);
        }
    }

    /// Senza il pannello la ricerca si ferma e dimentica i nomi letti: la prossima volta possono essere cambiati.
    fn stop_finding(&mut self) {
        let is_shown = self.menu == Some(Menu::Search);
        if is_shown && self.has_files() && !self.search.text().is_empty() {
            self.is_finding = false;
            self.commands.push(Command::FindDocuments(String::new()));
        }
    }

    pub(crate) fn toggle(&mut self, menu: Menu) {
        if self.menu.as_ref() == Some(&menu) {
            self.close_menu();
        } else {
            self.open_menu(menu);
        }
    }

    /// Avvia un'applicazione, o ne porta davanti le finestre una dopo l'altra.
    pub(crate) fn use_application(&mut self, index: usize) {
        let Some(installed) = self.installed.get(index) else {
            return;
        };
        let name = installed.name.clone();
        if self.is_starting(&name) {
            return;
        }
        if !self.is_running(&name) {
            self.start(index);
            return;
        }
        let ids: Vec<u32> = self
            .running
            .iter()
            .filter(|(_, running)| *running == name)
            .map(|(id, _)| *id)
            .collect();
        let mut windows = self
            .windows
            .iter()
            .filter(|window| ids.contains(&window.application));
        // Se è già in uso tocca a quella usata meno di recente. Senza finestre sta ancora partendo.
        let next = match windows.next() {
            Some(first) if self.current == Some(first.number) => {
                windows.next_back().or(Some(first))
            }
            first => first,
        };
        if let Some(window) = next {
            self.commands.push(Command::Activate(window.number));
        }
    }

    /// Come scegliere l'applicazione nel dock, per chi l'ha chiesta altrove. Non cambia una domanda a cui l'utente sta per
    /// rispondere.
    pub fn open(&mut self, opening: Opening<'_>) {
        let Some(index) = self.find(opening.name).filter(|_| self.asking.is_none()) else {
            return;
        };
        match (opening.name, opening.page) {
            (SETTINGS, Some(page)) => {
                if let Some(page) = Page::from_name(page) {
                    self.open_setting(page);
                }
            }
            (FILES, Some(page)) => {
                // Le altre pagine non servono a nessuno. Il riordino lo conferma l'utente, in RustyFiles.
                let command = match FilesPage::parse(page) {
                    Some(FilesPage::Search(text)) => Command::SearchDocuments(text.into()),
                    Some(FilesPage::Tidy(order, folder)) => {
                        Command::TidyDocuments(order, folder.into())
                    }
                    _ => return,
                };
                self.close_menu();
                self.open_at(FILES, command);
            }
            _ => self.use_application(index),
        }
    }

    pub(crate) fn launch(&mut self, name: String) {
        self.starting.push(name.clone());
        self.commands.push(Command::Launch(name));
    }

    fn act(&mut self, action: Action) {
        let id = match action {
            Action::Activate(id) => id,
            Action::Dismiss(_) => {
                self.close_menu();
                return;
            }
            Action::Edit(id @ (SEARCH | QUERY), command) => {
                self.search.apply(command);
                self.chosen = None;
                self.scroll = 0.0;
                if id == QUERY {
                    self.find_documents();
                }
                return;
            }
            Action::Submit(SEARCH) if self.menu == Some(Menu::Applications) => {
                if let Some(first) = applications::listed(self).first() {
                    self.open_from_launcher(*first);
                }
                return;
            }
            Action::Submit(SEARCH) => {
                if let Some(first) = search(&self.installed, self.search.text()).first() {
                    self.open_from_launcher(*first);
                } else if let Some((_, page)) = self.found_settings().first() {
                    self.open_setting(*page);
                }
                return;
            }
            Action::Submit(QUERY) => {
                if let Some(found) = self.chosen_result() {
                    self.open_found(found);
                }
                return;
            }
            Action::SetValue(VOLUME, value) => {
                self.slide_volume(value);
                return;
            }
            Action::SetValue(edit::SIZE, value) => {
                self.resize_dock(value);
                return;
            }
            Action::Scroll(LIST | NOTIFICATION_LIST | ORDER, offset) => {
                self.scroll = offset;
                return;
            }
            _ => return,
        };
        if self.edit(id)
            || self.answer(id)
            || self.answer_about_search(id)
            || self.switch_vpn(id)
            || self.switch_wifi(id)
            || self.paste_copy(id)
        {
            return;
        }
        if self.menu == Some(Menu::Search)
            && let Some(found) = self.found_at(id)
        {
            self.open_found(found);
        } else if let Some(Menu::Confirm(end)) = self.menu
            && id == CONFIRM
        {
            self.leave(end);
        } else if id == FIND {
            self.toggle(Menu::Search);
        } else if id == OPEN_OVERVIEW {
            self.open_menu(Menu::Overview);
        } else if id == WINDOWS {
            self.toggle(Menu::Windows);
        } else if id == USER {
            self.toggle(Menu::User);
        } else if id == KEYBOARD {
            self.commands.push(Command::SwitchKeyboard);
        } else if id == NOTIFICATIONS {
            self.toggle(Menu::Notifications);
        } else if id == CONTROLS {
            self.toggle(Menu::Controls);
        } else if id == SILENCE {
            self.toggle_silence();
        } else if id == QUIET {
            self.toggle_quiet();
        } else if id == CLEAR {
            self.received.entries.clear();
        } else if id == BANNER_CLOSE {
            self.hide_banner();
        } else if id == BANNER_OPEN {
            if let Some(entry) = self.hide_banner() {
                self.open_application(&entry);
            }
        } else if id == APPLICATIONS {
            self.toggle(Menu::Launcher);
        } else if id == ALL {
            self.toggle(Menu::Applications);
        } else if id == TRASH {
            self.open_trash();
        } else if let Some(index) = position(id, FOLDER, self.folders.paths().len()) {
            let path = self.folders.paths()[index].clone();
            self.open_at(FILES, Command::ShowDocument(path));
        } else if id == CLOSE || id == CANCEL {
            self.close_menu();
        } else if id == SETTINGS_ITEM || id == ALL_SETTINGS {
            self.close_menu();
            self.open_settings();
        } else if id == EDIT {
            self.open_editing(edit::Section::Dock);
        } else if id == LOCK {
            self.close_menu();
            self.commands.push(Command::Lock);
        } else if id == SUSPEND {
            self.close_menu();
            self.commands.push(Command::Suspend);
        } else if id == LOG_OUT {
            self.leave(End::LogOut);
        } else if id == RESTART {
            self.leave(End::Restart);
        } else if id == SHUT_DOWN {
            self.leave(End::ShutDown);
        } else if id == FORCE {
            if let Some(leaving) = self.leaving.take() {
                self.menu = None;
                self.commands.push(Command::End(leaving.end));
            }
        } else if id == FORGET {
            self.applications.forget_recent();
            self.commands.push(Command::SaveApplications);
        } else if let Some(number) = self.entry(id, OPEN) {
            self.open_entry(number);
        } else if let Some(number) = self.entry(id, DISMISS) {
            self.received.remove(number);
        } else if let Some(number) = self.entry(id, MUTE) {
            self.mute_entry(number);
            self.commands.push(Command::SaveNotifications);
        } else if let Some(index) = position(id, DESKTOP, Desktops::MAX.into()) {
            // Dalla panoramica si guarda in più desktop prima di scegliere.
            if self.menu != Some(Menu::Overview) {
                self.menu = None;
            }
            self.commands.push(Command::ShowDesktop(index as u8));
        } else if let Some((number, index)) = self.moved(id) {
            self.menu = None;
            self.commands.push(Command::MoveToDesktop(number, index));
        } else if self.shut(id) {
            // Il pannello resta aperto per le altre.
        } else if let Some(index) = position(id, WINDOW, self.windows.len()) {
            self.menu = None;
            self.close_peek();
            let number = self.windows[index].number;
            self.commands.push(Command::Activate(number));
        } else if let Some(index) = position(id, APPLICATION, self.installed.len()) {
            self.use_application(index);
        } else if let Some(index) = position(id, PIN, self.installed.len()) {
            if self
                .applications
                .toggle_favorite(&self.installed[index].name)
            {
                self.commands.push(Command::SaveApplications);
            } else {
                self.notice(format!(
                    "Nel dock ci sono già {MAX_FAVORITES} applicazioni preferite: togline una e riprova."
                ));
            }
        } else if let Some(index) = [FAVORITE, RECENT, FOUND]
            .into_iter()
            .find_map(|list| position(id, list, self.installed.len()))
        {
            self.open_from_launcher(index);
        } else {
            let found = self.found_settings();
            if let Some(index) = position(id, SETTING, found.len()) {
                self.open_setting(found[index].1);
            }
        }
    }

    pub(crate) fn toggle_quiet(&mut self) {
        self.notifications.is_quiet = !self.notifications.is_quiet;
        self.commands.push(Command::SaveNotifications);
    }

    /// Numero della notifica a cui appartiene un pulsante.
    fn entry(&self, id: WidgetId, button: WidgetId) -> Option<u32> {
        let mut numbers = self.entries().iter().map(|entry| entry.number);
        numbers.find(|number| id == button.item(*number))
    }

    pub(crate) fn has_settings(&self) -> bool {
        self.settings().is_some()
    }

    fn settings(&self) -> Option<usize> {
        let mut installed = self.installed.iter();
        installed.position(|installed| installed.name == SETTINGS)
    }

    pub(crate) fn open_settings(&mut self) {
        if let Some(index) = self.settings() {
            self.use_application(index);
        }
    }

    /// Impostazioni che corrispondono al testo cercato nel launcher.
    pub(crate) fn found_settings(&self) -> Vec<(&'static str, Page)> {
        if self.has_settings() {
            nova_settings_index::find(self.search.text())
        } else {
            Vec::new()
        }
    }

    pub(crate) fn open_setting(&mut self, page: Page) {
        // La tastiera torna alla finestra di prima finché non compare quella nuova.
        self.close_menu();
        self.open_at(SETTINGS, Command::OpenSettings(page));
    }

    /// Mostra un documento trovato nell'applicazione che lo apre. NOVA OS non ne ha ancora per ogni tipo: gli altri si
    /// vedono nella loro cartella.
    pub(crate) fn open_document(&mut self, document: Document) {
        self.close_menu();
        if document.is_picture() && self.find(PHOTOS).is_some() {
            self.starting.push(PHOTOS.into());
            self.commands.push(Command::ShowPicture(document.path));
        } else {
            self.open_at(FILES, Command::ShowDocument(document.path));
        }
    }

    pub(crate) fn search_all_documents(&mut self) {
        let text = self.search.text().trim().to_string();
        self.close_menu();
        self.open_at(FILES, Command::SearchDocuments(text));
    }

    fn find_documents(&mut self) {
        if !self.has_files() {
            return;
        }
        let text = self.search.text().to_string();
        let wanted = folded(&text);
        // Quelli che valgono ancora restano finché non arrivano gli altri: il pannello non si accorcia a ogni lettera.
        let documents = &mut self.documents;
        documents.first.retain(|it| has_text(it.name(), &wanted));
        documents.count = documents.first.len();
        self.is_finding = !wanted.is_empty();
        self.commands.push(Command::FindDocuments(text));
    }

    /// Documenti trovati. Non conta ciò che riguarda un testo precedente.
    pub fn documents_found(&mut self, mut found: Documents) {
        let is_shown = self.menu == Some(Menu::Search) && self.is_finding;
        if !is_shown || found.text != self.search.text() {
            return;
        }
        self.is_finding = false;
        // Quello scelto con le frecce non si sposta: i nuovi si aggiungono dopo.
        if matches!(self.chosen, Some(Found::Document(_))) {
            let mut first = mem::take(&mut self.documents.first);
            found.first.retain(|new| !first.contains(new));
            first.append(&mut found.first);
            first.truncate(MAX_DOCUMENTS);
            found.first = first;
        }
        self.documents = found;
    }

    /// Avvia un'applicazione su una sua pagina con `command`, o ce la porta se è già aperta.
    pub(crate) fn open_at(&mut self, name: &str, command: Command) {
        if self.is_starting(name) {
            return;
        }
        let ids = self.running.iter().filter(|(_, running)| running == name);
        let ids: Vec<u32> = ids.map(|(id, _)| *id).collect();
        let mut windows = self.windows.iter();
        if let Some(window) = windows.find(|window| ids.contains(&window.application)) {
            self.commands.push(Command::Activate(window.number));
        }
        self.starting.push(name.into());
        self.commands.push(command);
    }

    /// Avvia chi legge lo schermo. Lo fa prima di mostrare la propria finestra, quindi un menu aperto resta visibile.
    pub(crate) fn take_screenshot(&mut self) {
        if self.installed.iter().any(|it| it.name == SHOT) {
            self.launch(SHOT.into());
        }
    }

    pub(crate) fn open_from_launcher(&mut self, index: usize) {
        // La tastiera torna alla finestra di prima finché non compare quella nuova.
        self.close_menu();
        self.use_application(index);
    }

    /// Chiede a tutte le applicazioni di chiudersi, e la sessione finisce quando non ci sono più finestre.
    fn leave(&mut self, end: End) {
        if self.windows.is_empty() {
            self.menu = None;
            self.commands.push(Command::End(end));
            return;
        }
        let requests = self.windows.iter();
        self.commands
            .extend(requests.map(|window| Command::AskToClose(window.number)));
        self.open_menu(Menu::Leaving);
        self.leaving = Some(Leaving {
            end,
            is_late: false,
        });
    }
}

/// Posizione di `id` tra gli elementi di un elenco.
pub(crate) fn position(id: WidgetId, list: WidgetId, count: usize) -> Option<usize> {
    (0..count).find(|index| id == list.item(*index as u32))
}

/// Una parte della scrivania, vista dai componenti.
pub struct Face<'a> {
    state: &'a mut State,
    part: Part,
}

impl Application for Face<'_> {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        if self.part == Part::Dock {
            let dock = dock::dock(self.state, theme);
            return [dock]
                .into_iter()
                .chain(edit::handles(self.state))
                .collect();
        }
        let layer = match self.part {
            Part::Bar => Some(layers::bar(self.state, theme, width)),
            Part::Dock => None,
            Part::Menu if self.state.menu == Some(Menu::Launcher) => {
                Some(launcher::layer(self.state, theme))
            }
            Part::Menu if self.state.menu == Some(Menu::Search) => {
                Some(find::layer(self.state, theme, Some(height)))
            }
            Part::Menu if self.state.menu == Some(Menu::Copies) => {
                Some(copies::layer(self.state, theme, Some(height)))
            }
            Part::Menu if self.state.menu == Some(Menu::Applications) => {
                Some(applications::layer(self.state, theme))
            }
            Part::Menu if self.state.menu == Some(Menu::Notifications) => {
                Some(notifications::list(self.state, theme))
            }
            Part::Menu if self.state.menu == Some(Menu::Controls) => {
                Some(controls::layer(self.state, theme))
            }
            Part::Menu if self.state.menu == Some(Menu::Overview) => {
                Some(overview::layer(self.state, theme, width, height))
            }
            Part::Menu if self.state.menu == Some(Menu::Editing) => edit::layer(self.state, theme),
            Part::Menu if self.state.menu == Some(Menu::Permission) => {
                permissions::layer(self.state, theme)
            }
            Part::Menu if self.state.menu == Some(Menu::Updates) => {
                Some(updates::layer(self.state, theme))
            }
            Part::Menu => layers::menu(self.state, theme),
            Part::Note => layers::note(self.state, width),
            Part::Banner => notifications::banner(self.state, theme),
            Part::Peek => peek::layer(self.state, theme),
            Part::Carried => carry::layer(self.state, theme),
        };
        layer.into_iter().collect()
    }

    fn act(&mut self, action: Action) {
        self.state.act(action);
    }

    fn zoned(&mut self, utc_quarters: i8) {
        self.state.utc_quarters = utc_quarters;
        self.state.set_time(self.state.utc_minute);
    }

    fn restyled(&mut self, theme: &ResolvedTheme) {
        let shown = Shown::new(theme);
        if (self.state.shown).is_none_or(|before| before.look != shown.look) {
            self.state.carried = None;
            self.state.menu_spot = None;
        }
        self.state.shown = Some(shown);
    }

    fn can_drag(&self, id: WidgetId) -> bool {
        self.state.carriable(self.part, id).is_some()
    }

    fn touch_drags(&self, id: WidgetId) -> bool {
        self.part == Part::Dock && self.can_drag(id)
    }

    // Negli elenchi un dito che si sposta subito scorre.
    fn hold_drags(&self, id: WidgetId) -> bool {
        self.part == Part::Menu && self.can_drag(id)
    }

    fn outlives(&self, _id: WidgetId) -> bool {
        true
    }

    fn drag(&mut self, drag: Drag) {
        self.state.carry(self.part, drag);
    }

    fn choose(&mut self, field: WidgetId, is_down: bool) -> Option<WidgetId> {
        (field == QUERY).then(|| self.state.choose_result(is_down))?
    }

    /// Dal dock, la freccia verso il centro dello schermo porta alle finestre dell'applicazione.
    fn key(&mut self, _focused: WidgetId, key: Key) -> bool {
        let is_side = self
            .state
            .shown
            .is_some_and(|shown| shown.look.placement == DockPlacement::Side);
        let toward = if is_side { Key::Right } else { Key::Up };
        if self.part != Part::Dock || key != toward || self.state.is_editing() {
            return false;
        }
        // Senza finestre non succede nulla: le altre frecce scelgono un'altra icona.
        self.state.enter_peek();
        true
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        if shortcut.code == DELETE
            && self.part == Part::Dock
            && let Some(index) = self.state.pointed_folder.take()
        {
            self.state.pointed = None;
            self.state.unpin_folder(index);
            return true;
        }
        let leaves = shortcut.code == ESCAPE && self.part != Part::Menu;
        if leaves && self.state.leave_peek() {
            return true;
        }
        if leaves && self.state.end_hold().is_none() {
            self.state.commands.push(Command::ReturnKeyboard);
        }
        leaves
    }
}
