//! Stato della finestra, e ciò che passa tra l'utente e il motore.

use std::collections::{BTreeSet, VecDeque};
use std::io;
use std::mem;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use nova_browser_network::{Reason, Report};
use nova_engine_client::{
    Answer, Broken, Button, Command, Cursor as PageCursor, Event, FIRST_TAB, Key, MAX_CLIPBOARD,
    MAX_PART, MAX_SIDE, MAX_TABS, OWN_TABS, Point, Question, SCALES, Site, Size, Step, Traces,
};
use nova_passwords::Origin;
use nova_ui::core::{
    Action, Bitmap, EditCommand, Layer, Motion, Point as Place, TextEdit, WidgetId,
};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{
    Application, Button as Pushed, ClipboardRequest, Cursor, Message, PageEvent, ScreenInfo,
    Shortcut, TransparencyCost,
};
use nova_web_shield::Suspicion;

use crate::address::{
    HISTORY as HISTORY_ADDRESS, SETTINGS as SETTINGS_ADDRESS, Target, is_possible, lasting, origin,
    parse, server, shown, site,
};
use crate::choices::{Choices, MAX_FAVORITES, SEARCHES, next_zoom};
use crate::cookies::Cookies;
use crate::downloads::{self, Downloads, Keeper, Reception};
use crate::engines::{Duty, Running, View};
use crate::find::{FIND, FIND_CLOSE, FIND_NEXT, FIND_PREVIOUS, Find};
use crate::history::{
    FORGET_PERIOD, FORGET_VISIT, FORGET_VISITS, HISTORY_LIST, HISTORY_SEARCH, History,
    KEEP_HISTORY, PERIOD, PERIODS, VISIT, now,
};
use crate::keys;
use crate::pages;
use crate::passwords::{
    ASK_PASSWORD, FORGET_PASSWORD, Offer, PUT_PASSWORD, PUT_USER, Passwords, Vault,
};
use crate::permits::{self, PERMIT, PERMIT_NOTIFICATIONS, PERMITS, Permit, Refused};
use crate::safe::Safe;
use crate::settings::{
    ASK_AGAIN, FORGET, FORGET_SITE, ISOLATE, KEEP_COOKIES, LARGER, NOTIFICATIONS, SEARCH,
    SETTINGS_LIST, SMALLER, TRACE,
};
use crate::shield::{
    Blocked, KIND, KIND_COUNT, MODE, MODE_COUNT, OPEN_ANYWAY, PLAIN_PASSWORD, PROTECT, SHIELD,
    Shield,
};
use crate::view::{
    ADDRESS, ANSWER, BACK, CANCEL, CHOICE, CLEAR, CLOSE_TAB, CONFIRM, DIALOG, FAVORITE, FORWARD,
    HISTORY, LISTED, MENU, MUTE, NEW_TAB, PAGE, REFUSE, RELOAD, REOPEN, RETRY, RETURN, SETTINGS,
    STAR, START_LIST, TAB, UNFAVORITE, ZOOM,
};

/// Il motore, dopo l'avvio. Un errore dice che non si può più usare.
pub trait Motor {
    fn send(&mut self, command: Command) -> Result<(), Broken>;
    /// Messaggio già arrivato, senza attendere.
    fn next(&mut self) -> Result<Option<Event>, Broken>;
    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken>;
    /// Notizie dalla rete. Una connessione non riuscita arriva qui prima che il motore dica che gli manca una pagina.
    fn report(&mut self) -> Option<Report>;
    /// Interrompe le connessioni in corso.
    fn stop(&mut self);
    /// Le sue pagine si sentono o no. I video proseguono lo stesso.
    fn set_silent(&mut self, _is_silent: bool) {}
    /// Pronto quando arriva un messaggio.
    #[cfg(target_os = "nova")]
    fn arrived(&self) -> &nova_rt::ipc::Handle;
}

/// Avvia un motore con una pagina di queste dimensioni, che non supererà mai le seconde.
pub type Start = Box<dyn FnMut(Size, Size) -> io::Result<Box<dyn Motor>>>;

/// Dopo una copia chiesta dall'utente, la pagina può consegnare il testo entro questo tempo. In altri momenti non tocca
/// gli appunti.
const COPYING: Duration = Duration::from_secs(5);
/// Con un motore avviato, ogni quanto controllare che risponda.
const CHECK: Duration = Duration::from_secs(5);
/// Attesa più lunga di una pagina chiesta dall'utente. Un motore può rispondere anche se una pagina lo tiene occupato
/// senza fine, e allora se ne avvia un altro.
const LONGEST_LOAD: Duration = Duration::from_secs(60);
/// Attesa più lunga di una pagina da un sito. Poi si può riprovare.
const LONGEST_VISIT: Duration = Duration::from_secs(60);
/// Tra due notizie del motore sulla stessa pagina, arrivate nell'ordine sbagliato.
const UNCLAIMED: Duration = Duration::from_secs(2);
/// Messaggi del motore letti prima di tornare agli eventi della finestra.
const MAX_EVENTS: usize = 64;
/// Domande di una pagina prima di offrire di non riceverne altre.
const PATIENCE: u32 = 2;
/// Di un indirizzo lungo si vede l'inizio, con il nome del sito.
const SHOW_SITE: EditCommand = EditCommand::Move(Motion::Start);
/// Notifiche dei siti che attendono di essere mostrate. Le altre si perdono.
const MAX_NOTIFICATIONS: usize = 8;
/// Finché la finestra non comunica le proprie.
const GUESSED: Size = Size {
    width: 1000,
    height: 628,
};
/// Spazio minimo per le immagini della pagina, in 4K. Lo schermo può cambiare dopo l'avvio del motore, quello di una
/// macchina virtuale insieme alla sua finestra, e la memoria non può più crescere senza perdere la pagina.
const ROOM: Size = Size {
    width: 3840,
    height: 2160,
};

/// Che cosa si vede sotto alla barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    Start,
    Settings,
    History,
    Page,
    Notice(Notice),
}

/// Perché una pagina non si vede.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// Una pagina del browser che non esiste.
    Missing(String),
    /// Una pagina di un sito non è arrivata.
    Lost(String, Cause),
    /// Il nome di un sito può ingannare, e la sua pagina è stata fermata.
    Suspect(String, Suspicion),
    /// Il motore non c'è più, o non è partito.
    Broken(&'static str),
    /// Il motore c'è, ma la pagina si è interrotta.
    Crashed,
}

impl Notice {
    /// Il pulsante che quasi sempre serve.
    fn button(&self) -> WidgetId {
        match self {
            Self::Broken(_) | Self::Crashed => REOPEN,
            Self::Lost(..) => RETRY,
            Self::Missing(_) | Self::Suspect(..) => RETURN,
        }
    }
}

/// Perché un sito non si vede.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// Nessuna connessione.
    Network(Reason),
    /// La connessione c'era, e la risposta è rimasta a metà o non ha senso.
    Broken,
    /// L'ha interrotta l'utente.
    Stopped,
}

/// Che cosa si sa della connessione con il sito mostrato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Safety {
    /// Non viene da un sito, o non si sa.
    Unknown,
    /// Il browser ha verificato il server, e ciò che passa è cifrato.
    Encrypted,
    /// Chiunque lungo la strada può leggere e cambiare tutto.
    Plain,
}

/// Una domanda della pagina, e la risposta che si sta preparando.
pub(crate) struct Asked {
    number: u32,
    pub(crate) question: Question,
    pub(crate) value: TextEdit,
    pub(crate) scroll: f32,
}

#[derive(Default)]
pub(crate) struct Page {
    /// Indirizzo per il motore. Vuoto se nessuna pagina è mai arrivata.
    pub(crate) address: String,
    pub(crate) title: String,
    pub(crate) picture: Option<Bitmap>,
    pub(crate) has_back: bool,
    pub(crate) has_forward: bool,
}

/// Una scheda, e ciò che si vede sotto alla barra quando la si sceglie.
pub(crate) struct Tab {
    pub(crate) number: u32,
    /// Il motore con la sua pagina, e come la chiama. Assente se non ne ha ancora uno, o se si è chiuso.
    pub(crate) engine: Option<u32>,
    pub(crate) inner: u32,
    /// Pagine lasciate in altri motori, prima e dopo questa. L'ultima di ogni elenco è la più vicina.
    pub(crate) behind: Vec<View>,
    pub(crate) ahead: Vec<View>,
    /// Il motore si è chiuso per fare posto a un altro: la pagina si ricarica quando si sceglie la scheda.
    pub(crate) is_asleep: bool,
    /// Pagina da aprire appena il motore è pronto.
    pub(crate) waiting: Option<String>,
    /// A quella pagina porta un collegamento di un altro sito.
    is_linked: bool,
    pub(crate) shown: Shown,
    /// Che cosa si vedeva prima di un avviso.
    before: Shown,
    pub(crate) address: TextEdit,
    /// L'utente sta scrivendo un indirizzo, che la pagina non deve cambiare.
    is_editing: bool,
    pub(crate) page: Page,
    pub(crate) is_loading: bool,
    /// Quando il motore ha ricevuto l'ultima richiesta di una pagina, se non ne ha ancora mostrata una.
    pub(crate) opened: Option<Instant>,
    /// Pagina di un sito in arrivo, e da quando.
    pub(crate) visit: Option<(String, Instant)>,
    /// Pagina di cui è appena arrivato l'indirizzo. Il motore può dire dopo che non è riuscito a caricarla.
    pub(crate) arrived: Option<(String, Instant)>,
    /// Pagina aggiunta per ultima alla cronologia, finché l'indirizzo non cambia.
    pub(crate) remembered: Option<String>,
    /// L'utente ha interrotto la pagina in arrivo.
    is_stopped: bool,
    cursor: PageCursor,
    pub(crate) questions: VecDeque<Asked>,
    /// Domande di questa pagina finora.
    pub(crate) asked: u32,
    pub(crate) is_muted: bool,
    /// Ingrandimento scelto per questa scheda, e quello che il motore usa. Assente finché il motore non parla della scheda.
    zoom: Option<u16>,
    pub(crate) told_zoom: Option<u16>,
    /// Il motore ha una sua pagina, a cui si può tornare.
    pub(crate) is_drawn: bool,
    /// Scheda con la pagina che ha aperto questa.
    opener: Option<u32>,
    find: Option<Find>,
    pub(crate) blocked: Blocked,
    pub(crate) refused: Refused,
    /// L'utente sa già che in questa pagina una password si può leggere.
    is_warned: bool,
}

/// Un riquadro della barra.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    Shield,
    Permits,
}

impl Tab {
    /// Ciò che è successo in una pagina non vale per la successiva.
    fn forget_page(&mut self) {
        self.blocked = Blocked::default();
        self.refused = Refused::default();
        self.is_warned = false;
    }

    pub(crate) fn new(number: u32) -> Self {
        Self {
            number,
            engine: Some(0),
            inner: number,
            behind: Vec::new(),
            ahead: Vec::new(),
            is_asleep: false,
            waiting: None,
            is_linked: false,
            shown: Shown::Start,
            before: Shown::Start,
            address: TextEdit::default(),
            is_editing: false,
            page: Page::default(),
            is_loading: false,
            opened: None,
            visit: None,
            arrived: None,
            remembered: None,
            is_stopped: false,
            cursor: PageCursor::Arrow,
            questions: VecDeque::new(),
            asked: 0,
            is_muted: false,
            zoom: None,
            told_zoom: None,
            is_drawn: false,
            opener: None,
            find: None,
            blocked: Blocked::default(),
            refused: Refused::default(),
            is_warned: false,
        }
    }

    /// La pagina che si vuole vedere deve ancora arrivare.
    pub(crate) fn is_coming(&self) -> bool {
        self.page.picture.is_none() && (self.is_loading || self.waiting.is_some())
    }

    /// Sito della pagina che si vede, se è arrivata.
    fn origin(&self) -> Option<Origin> {
        let is_page = self.shown == Shown::Page && self.waiting.is_none();
        origin(&self.page.address).filter(|_| is_page)
    }

    /// Come si chiama nell'elenco delle schede.
    pub(crate) fn name(&self) -> String {
        let address = self.waiting.as_deref().unwrap_or(&self.page.address);
        match &self.shown {
            Shown::Start => "Nuova scheda".into(),
            Shown::Settings => "Impostazioni".into(),
            Shown::History => "Cronologia".into(),
            Shown::Notice(
                Notice::Missing(address) | Notice::Lost(address, _) | Notice::Suspect(address, _),
            ) => shown(address),
            _ if self.waiting.is_none() && !self.page.title.is_empty() => self.page.title.clone(),
            _ if address.is_empty() => "Nuova pagina".into(),
            _ => shown(address),
        }
    }
}

pub struct Browser {
    /// La scheda che si vede. Mentre si legge un messaggio del motore, quella di cui parla: vedere [`Browser::inside`].
    pub(crate) tab: Tab,
    /// Le altre, in un ordine qualsiasi.
    rest: Vec<Tab>,
    /// Numeri delle schede, da sinistra a destra.
    order: Vec<u32>,
    pub(crate) visible: u32,
    /// Numero dell'ultima scheda aperta dal browser.
    last: u32,
    start: Start,
    /// Il motore della scheda corrente, oppure quello di cui si legge un messaggio. Vedere [`Browser::board`].
    pub(crate) engine: Running,
    /// Gli altri, in un ordine qualsiasi.
    pub(crate) engines: Vec<Running>,
    /// Quanti possono esserci. Con uno solo, tutte le pagine sono insieme.
    pub(crate) most_engines: usize,
    /// La memoria basta per separarli.
    pub(crate) can_isolate: bool,
    /// Quante volte un sito ha chiesto un motore.
    pub(crate) uses: u64,
    longest_load: Duration,
    longest_visit: Duration,
    /// Lo schermo più grande: nessuna pagina lo supera. Assente finché non è noto.
    largest: Option<Size>,
    /// Spazio della pagina, e pixel per punto in percentuale.
    pub(crate) space: (Size, u16),
    held: Vec<Key>,
    /// Avviso del browser, da chiudere.
    pub(crate) remark: Option<&'static str>,
    copying: Option<Instant>,
    copied: Option<String>,
    clipboard: Option<ClipboardRequest>,
    focus: (u32, WidgetId),
    title: String,
    pub(crate) choices: Choices,
    pub(crate) cookies: Cookies,
    pub(crate) history: History,
    /// Che cosa elimina il pulsante delle impostazioni.
    pub(crate) traces: Traces,
    /// Siti che hanno salvato qualcosa, l'ultima volta che il motore li ha elencati.
    pub(crate) sites: Vec<Site>,
    /// Esito dell'ultima eliminazione.
    pub(crate) outcome: &'static str,
    pub(crate) settings_scroll: f32,
    pub(crate) start_scroll: f32,
    notifications: VecDeque<Message>,
    pub(crate) downloads: Downloads,
    /// Riquadro aperto dalla barra, sul sito che si vede.
    pub(crate) panel: Option<Panel>,
    pub(crate) passwords: Passwords,
}

/// Un punto della pagina, che può essere fuori da essa.
fn point(at: Place) -> Point {
    Point {
        x: at.x as i16,
        y: at.y as i16,
    }
}

fn button(button: Pushed) -> Option<Button> {
    match button {
        Pushed::Primary => Some(Button::Primary),
        Pushed::Secondary => Some(Button::Secondary),
        Pushed::Middle => Some(Button::Middle),
        Pushed::Back | Pushed::Forward => None,
    }
}

impl Browser {
    #[must_use]
    pub fn new(start: Start) -> Self {
        Self {
            tab: Tab::new(FIRST_TAB),
            rest: Vec::new(),
            order: vec![FIRST_TAB],
            visible: FIRST_TAB,
            last: FIRST_TAB,
            start,
            engine: Running::new(0, Duty::Everything),
            engines: Vec::new(),
            most_engines: 1,
            can_isolate: false,
            uses: 0,
            longest_load: LONGEST_LOAD,
            longest_visit: LONGEST_VISIT,
            largest: None,
            space: (GUESSED, 100),
            held: Vec::new(),
            remark: None,
            copying: None,
            copied: None,
            clipboard: None,
            focus: (1, ADDRESS),
            title: crate::TITLE.into(),
            choices: Choices::default(),
            cookies: Cookies::default(),
            history: History::default(),
            traces: Traces {
                cookies: true,
                data: true,
                copies: true,
            },
            sites: Vec::new(),
            outcome: "",
            settings_scroll: 0.0,
            start_scroll: 0.0,
            notifications: VecDeque::new(),
            passwords: Passwords::default(),
            downloads: Downloads::default(),
            panel: None,
        }
    }

    pub(crate) fn shield(&self) -> &Shield {
        &self.choices.shield
    }

    /// Il server della pagina che si vede, se è di un sito.
    pub(crate) fn shown_host(&self) -> Option<String> {
        let address = &self.tab.page.address;
        if self.tab.shown != Shown::Page
            || self.tab.waiting.is_some()
            || address.starts_with(pages::SITE)
        {
            return None;
        }
        server(address).map(|(server, _)| server.host)
    }

    fn switch_permit(&mut self, permit: Permit) {
        let site = site(&self.tab.page.address);
        if site.is_empty() || self.shown_host().is_none() {
            return;
        }
        if !self.choices.permits.switch(&site, permit) {
            self.remark =
                Some("I siti con dei limiti sono troppi: togline qualcuno nelle impostazioni.");
            return;
        }
        self.keep_permits();
    }

    /// Dopo un cambiamento dei permessi.
    fn keep_permits(&mut self) {
        let result = self.choices.save();
        self.keep(result);
        self.silence_engines();
        let is_new = self.cookies.set_forgetful(self.choices.permits.forgetful());
        if is_new && self.choices.keeps_cookies() {
            let result = self.cookies.save();
            self.check_cookies(result);
        }
    }

    fn switch_notifications(&mut self) {
        if let Some(host) = self.secure_site() {
            let can_notify = self.choices.can_notify(&host) == Some(true);
            self.set_notifications(&host, Some(!can_notify));
        }
    }

    /// Dopo un cambiamento di Web Shield, che vale per le richieste successive.
    fn keep_shield(&mut self) {
        let result = self.choices.save();
        self.keep(result);
        self.tell_all(&self.choices.shield.command());
    }

    fn switch_protection(&mut self) {
        if let Some(host) = self.shown_host() {
            self.choices.shield.switch(&host);
            self.keep_shield();
            self.panel = None;
            if self.tab.is_loading {
                self.reload();
            }
            self.reload();
        }
    }

    /// Che cosa c'è di strano nel nome di un sito, sapendo quali l'utente ha già visitato o messo tra i preferiti.
    fn suspicion(&self, address: &str) -> Option<Suspicion> {
        if address.starts_with(pages::SITE) {
            return None;
        }
        let (host, _) = server(address)?;
        let mut known = BTreeSet::new();
        self.history.collect_hosts(&mut known);
        for favorite in self.choices.favorites() {
            known.extend(server(&favorite.address).map(|(server, _)| server.host));
        }
        self.choices.shield.suspect(&host.host, &known)
    }

    /// Una pagina di un sito vuole partire, da un collegamento o perché il sito ha detto di andare lì.
    fn visit(&mut self, request: u32, address: String, can_move: bool) -> Result<(), Broken> {
        if server(&address).is_none() {
            return Err(Broken::Format);
        }
        self.engine.requests.insert(request);
        if let Some(suspicion) = self.suspicion(&address) {
            self.refuse(request);
            self.tab.is_loading = false;
            (self.tab.waiting, self.tab.opened, self.tab.visit) = (None, None, None);
            self.show(Shown::Notice(Notice::Suspect(address, suspicion)));
            return Ok(());
        }
        if self.is_isolated() {
            let site = site(&address);
            if can_move && self.engine.duty != Duty::Site(site.clone()) {
                self.refuse(request);
                self.follow(address);
                return Ok(());
            }
            // Un modulo inviato a un altro sito, o una pagina che parla con chi l'ha aperta: servono anche i suoi cookie.
            self.grant(site);
        }
        // Interrotta prima ancora di cominciare.
        self.tab.is_stopped &= self.tab.visit.is_none();
        self.tab.is_loading = !self.tab.is_stopped;
        // Il motore ha fatto la sua parte: ora si attende il sito.
        self.tab.opened = None;
        self.tab.visit = Some((address.clone(), Instant::now()));
        self.tab.forget_page();
        self.engine.requests.remove(&request);
        self.send(Command::Go(request));
        self.stop_again();
        let unclaimed = self.engine.unclaimed.take();
        if unclaimed.is_some_and(|(missed, start)| missed == address && start.elapsed() < UNCLAIMED)
        {
            self.miss(address);
        }
        Ok(())
    }

    fn refuse(&mut self, request: u32) {
        self.engine.requests.remove(&request);
        self.send(Command::Refuse(request));
    }

    /// Legge le scelte dell'utente da un file, e lì le conserva.
    #[must_use]
    pub fn with_choices(mut self, file: PathBuf) -> Self {
        self.choices = Choices::load(file);
        self
    }

    /// Conserva cookie e cronologia dopo la chiusura, se l'utente non ha scelto altro, e i programmi del motore. Va dopo [`Self::with_choices`].
    #[must_use]
    pub fn with_cookies(mut self, safe: Safe) -> Self {
        self.history
            .open(&safe, self.choices.keeps_history(), now());
        self.cookies = Cookies::open(safe, self.choices.keeps_cookies());
        self.cookies.set_forgetful(self.choices.permits.forgetful());
        self
    }

    /// Senza, i file che i siti danno da salvare si rifiutano.
    #[must_use]
    pub fn with_keeper(mut self, keeper: Box<dyn Keeper>) -> Self {
        self.downloads.keeper = Some(keeper);
        self
    }

    /// Con chi chiede all'utente le password del suo archivio.
    #[must_use]
    pub fn with_vault(mut self, vault: Box<dyn Vault>) -> Self {
        self.passwords.vault = Some(vault);
        self
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.engine.is_ready
    }

    /// Dopo la chiusura della finestra: i cookie arrivati per ultimi possono essere ancora nel motore.
    pub fn finish(&mut self) {
        /// Nessuno vede questa attesa, ma un motore bloccato non deve allungarla.
        const LIMIT: Duration = Duration::from_secs(2);
        self.save_history();
        if !self.cookies.can_last() || !self.choices.keeps_cookies() {
            return;
        }
        self.tell_all(&Command::Finish);
        let start = Instant::now();
        self.with_each_engine(|browser| browser.hear_last(start, LIMIT));
    }

    /// Gli ultimi cookie del motore corrente, che sta finendo.
    fn hear_last(&mut self, start: Instant, limit: Duration) {
        if !self.engine.is_ready {
            return;
        }
        while let Some(motor) = &mut self.engine.motor
            && start.elapsed() < limit
        {
            match motor.next() {
                // Possono essere quelli di un cambiamento precedente: gli ultimi arrivano prima della fine del motore.
                Ok(Some(Event::Cookies {
                    known,
                    lasting,
                    passing,
                })) => self.hear_cookies(known, &lasting, &passing),
                Ok(Some(_)) => {}
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(_) => return,
            }
        }
    }

    /// Attesa più lunga di una pagina, al posto di quella normale.
    pub fn set_longest_load(&mut self, limit: Duration) {
        self.longest_load = limit;
    }

    /// Lo stesso per la pagina di un sito.
    pub fn set_longest_visit(&mut self, limit: Duration) {
        self.longest_visit = limit;
    }

    /// Ciò che la barra dice della pagina mostrata.
    pub(crate) fn safety(&self) -> Safety {
        let address = &self.tab.page.address;
        if self.tab.shown != Shown::Page
            || self.tab.waiting.is_some()
            || address.starts_with(pages::SITE)
        {
            return Safety::Unknown;
        }
        match server(address) {
            Some((server, true)) if self.engine.verified.contains(&server) => Safety::Encrypted,
            Some((_, false)) => Safety::Plain,
            _ => Safety::Unknown,
        }
    }

    /// La pagina che si vede può ricevere una password dell'archivio.
    pub(crate) fn can_ask_password(&self) -> bool {
        self.passwords.vault.is_some() && self.tab.origin().is_some() && !self.passwords.is_asking()
    }

    /// La voce scelta per la pagina che si vede.
    pub(crate) fn offer(&self) -> Option<&Offer> {
        let offer = self.passwords.offer.as_ref()?;
        let is_here =
            offer.tab == self.tab.number && self.tab.origin().as_ref() == Some(&offer.origin);
        is_here.then_some(offer)
    }

    fn ask_password(&mut self) {
        if !self.can_ask_password() {
            return;
        }
        if let Some(origin) = self.tab.origin()
            && let Err(problem) = self.passwords.ask(self.tab.number, origin)
        {
            self.remark = Some(problem);
        }
    }

    /// Scrive nel campo che l'utente ha scelto nella pagina, come se incollasse. Non invia nulla.
    fn put_password(&mut self, id: WidgetId) {
        let text = self.offer().map(|offer| {
            let text = if id == PUT_USER {
                &offer.user
            } else {
                &offer.password
            };
            text.to_string()
        });
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            self.send(Command::Paste(text));
            self.focus(PAGE);
        }
    }

    /// La pagina che si vede si può aggiungere ai preferiti.
    pub(crate) fn can_be_favorite(&self) -> bool {
        self.tab.shown == Shown::Page
            && self.tab.waiting.is_none()
            && lasting(&self.tab.page.address).is_some()
    }

    pub(crate) fn is_favorite(&self) -> bool {
        self.can_be_favorite() && self.choices.is_favorite(&self.tab.page.address)
    }

    fn switch_favorite(&mut self) {
        if !self.can_be_favorite() {
            return;
        }
        if !self.is_favorite() && self.choices.favorites().len() >= MAX_FAVORITES {
            self.remark =
                Some("I preferiti sono già 100. Togline uno dalla pagina iniziale e riprova.");
            return;
        }
        let page = &self.tab.page;
        let result = self.choices.switch_favorite(&page.address, &page.title);
        self.keep(result);
    }

    /// La domanda da mostrare, solo sopra alla sua pagina.
    pub(crate) fn question(&self) -> Option<&Asked> {
        self.tab
            .questions
            .front()
            .filter(|_| self.tab.shown == Shown::Page)
    }

    pub(crate) fn can_mute(&self) -> bool {
        self.tab.asked > PATIENCE
    }

    /// Le cartelle della cronologia sono del motore. Prima della sua prima pagina c'è quella iniziale.
    pub(crate) fn can_go_back(&self) -> bool {
        self.tab.shown != Shown::Start
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        match self.tab.shown {
            Shown::Start => {
                !self.tab.page.address.is_empty() && (self.tab.is_drawn || self.tab.is_loading)
            }
            Shown::Page => self.tab.page.has_forward || !self.tab.ahead.is_empty(),
            Shown::Notice(_) | Shown::Settings | Shown::History => false,
        }
    }

    /// Le schede da sinistra a destra.
    pub(crate) fn tabs(&self) -> impl Iterator<Item = &Tab> {
        let all = || std::iter::once(&self.tab).chain(&self.rest);
        self.order
            .iter()
            .filter_map(move |number| all().find(|tab| tab.number == *number))
    }

    /// Mette da parte la scheda corrente e prende l'altra. Falso se non c'è.
    fn swap(&mut self, number: u32) -> bool {
        if self.tab.number == number {
            return true;
        }
        let other = self.rest.iter_mut().find(|tab| tab.number == number);
        let is_found = other.map(|other| mem::swap(other, &mut self.tab)).is_some();
        self.board_own();
        is_found
    }

    /// Esegue qualcosa che riguarda una scheda, anche se non è quella che si vede.
    fn inside<T>(&mut self, number: u32, work: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let (current, engine) = (self.tab.number, self.engine.number);
        let is_found = self.swap(number);
        self.board_own();
        let result = is_found.then(|| work(self));
        self.swap(current);
        self.board(engine);
        result
    }

    /// Lo stesso, in ogni scheda.
    pub(crate) fn everywhere(&mut self, mut work: impl FnMut(&mut Self)) {
        for number in self.order.clone() {
            self.inside(number, &mut work);
        }
    }

    fn select(&mut self, number: u32) {
        if number == self.visible || !self.order.contains(&number) {
            return;
        }
        self.board_own();
        self.release_keys();
        self.panel = None;
        self.send(Command::Leave);
        self.conceal();
        // Tornando qui il motore manda un'immagine nuova.
        self.tab.page.picture = None;
        self.swap(number);
        self.visible = number;
        self.reveal();
        if mem::take(&mut self.tab.is_asleep) && self.tab.shown == Shown::Page {
            return self.open_page(self.tab.page.address.clone());
        }
        self.focus(match self.tab.shown {
            Shown::Start | Shown::Settings | Shown::History => ADDRESS,
            _ => PAGE,
        });
        if let Shown::Notice(notice) = &self.tab.shown {
            let id = notice.button();
            self.focus(id);
        }
        self.describe();
    }

    /// Sceglie la scheda che sta `distance` posti dopo, ricominciando dall'inizio.
    fn select_beside(&mut self, distance: isize) {
        let count = self.order.len() as isize;
        let index = self.place(self.visible) as isize;
        self.select(self.order[(index + distance).rem_euclid(count) as usize]);
    }

    /// Posto di una scheda.
    fn place(&self, number: u32) -> usize {
        let place = self.order.iter().position(|other| *other == number);
        place.unwrap_or(0)
    }

    fn has_room(&mut self) -> bool {
        let has_room = self.order.len() < MAX_TABS;
        if !has_room {
            self.remark = Some("Ci sono già troppe schede aperte. Chiudine una e riprova.");
        }
        has_room
    }

    pub(crate) fn next_number(&mut self) -> u32 {
        self.last = (self.last + 1) % OWN_TABS;
        self.last
    }

    fn open_tab(&mut self) {
        if self.has_room() {
            let number = self.next_number();
            self.rest.push(self.new_tab(number));
            self.order.push(number);
            self.select(number);
        }
    }

    fn close_tab(&mut self, number: u32) {
        if !self.order.contains(&number) {
            return;
        }
        self.inside(number, Self::forget_questions);
        // Una scheda c'è sempre.
        if self.order.len() == 1 {
            let number = self.next_number();
            self.rest.push(self.new_tab(number));
            self.order.push(number);
        }
        let place = self.place(number);
        if number == self.visible {
            let beside = if place + 1 < self.order.len() {
                place + 1
            } else {
                place - 1
            };
            // Si torna da dove si è venuti.
            let opener = self.tab.opener.filter(|opener| self.order.contains(opener));
            self.select(opener.unwrap_or(self.order[beside]));
        }
        self.inside(number, Self::close_views);
        self.order.remove(place);
        self.rest.retain(|tab| tab.number != number);
    }

    /// Una pagina ne ha aperta un'altra, in una scheda accanto.
    fn add_tab(&mut self, number: u32) -> Result<(), Broken> {
        if self.owner(number).is_some() {
            return Err(Broken::Format);
        }
        let is_allowed = self
            .choices
            .permits
            .allows(&site(&self.tab.page.address), Permit::Tabs);
        if !is_allowed {
            self.tab.refused.tabs = self.tab.refused.tabs.saturating_add(1);
        }
        if !is_allowed || self.order.len() >= MAX_TABS {
            self.send(Command::Close(number));
            return Ok(());
        }
        let inner = number;
        // Due motori possono scegliere lo stesso.
        let number = if self.is_isolated() {
            self.next_number()
        } else {
            number
        };
        let mut tab = self.new_tab(number);
        tab.engine = Some(self.engine.number);
        tab.inner = inner;
        tab.shown = Shown::Page;
        tab.is_loading = true;
        tab.opener = Some(self.tab.number);
        self.rest.push(tab);
        self.order.insert(self.place(self.tab.number) + 1, number);
        Ok(())
    }

    /// Dà un numero del browser alle schede aperte dalle pagine: un altro motore ricomincia a contare le sue.
    fn rename_tabs(&mut self) {
        for index in 0..self.order.len() {
            let old = self.order[index];
            if old >= OWN_TABS {
                let new = self.next_number();
                for tab in std::iter::once(&mut self.tab).chain(&mut self.rest) {
                    if tab.number == old {
                        (tab.number, tab.inner) = (new, new);
                    }
                }
                self.order[index] = new;
                if self.visible == old {
                    self.visible = new;
                }
            }
        }
    }

    fn release_keys(&mut self) {
        for key in mem::take(&mut self.held) {
            self.send(Command::KeyUp(key, Default::default()));
        }
    }

    fn is_visible(&self) -> bool {
        self.tab.number == self.visible
    }

    fn focus(&mut self, id: WidgetId) {
        if !self.is_visible() {
            return;
        }
        self.focus = (self.focus.0.wrapping_add(1), id);
    }

    /// Porta la barra e il titolo a ciò che si vede.
    fn describe(&mut self) {
        let text = match &self.tab.shown {
            Shown::Start => String::new(),
            Shown::Settings => SETTINGS_ADDRESS.into(),
            Shown::History => HISTORY_ADDRESS.into(),
            Shown::Notice(
                Notice::Missing(address) | Notice::Lost(address, _) | Notice::Suspect(address, _),
            ) => shown(address),
            _ => shown(
                self.tab
                    .waiting
                    .as_deref()
                    .unwrap_or(&self.tab.page.address),
            ),
        };
        if !self.tab.is_editing && self.tab.address.text() != text {
            // Chi l'ha scelto tutto sta per scriverne un altro: il nuovo testo non deve restargli davanti.
            let is_chosen = self.is_visible()
                && self.focus.1 == ADDRESS
                && self.tab.address.selected() == self.tab.address.text();
            self.tab.address = TextEdit::with_text(text);
            self.tab.address.apply(if is_chosen {
                EditCommand::SelectAll
            } else {
                SHOW_SITE
            });
        }
        if !self.is_visible() {
            return;
        }
        self.title = match &self.tab.shown {
            Shown::Page if !self.tab.page.title.is_empty() => {
                format!("{} - {}", self.tab.page.title, crate::TITLE)
            }
            _ => crate::TITLE.into(),
        };
    }

    pub(crate) fn show(&mut self, shown: Shown) {
        self.tab.is_editing = false;
        self.panel = None;
        if matches!(shown, Shown::Notice(_)) {
            if !matches!(self.tab.shown, Shown::Notice(_)) {
                self.tab.before = mem::replace(&mut self.tab.shown, shown);
            } else {
                self.tab.shown = shown;
            }
            if let Shown::Notice(notice) = &self.tab.shown {
                let id = notice.button();
                self.focus(id);
            }
        } else {
            self.focus(if shown == Shown::Page { PAGE } else { ADDRESS });
            self.tab.shown = shown;
        }
        self.describe();
    }

    fn open(&mut self, target: Target) {
        match target {
            Target::Start => self.show(Shown::Start),
            Target::Settings => self.open_settings(),
            Target::History => self.open_history(),
            Target::Page(address) => self.open_page(address),
        }
    }

    pub(crate) fn open_page(&mut self, address: String) {
        if let Some(suspicion) = self.suspicion(&address) {
            return self.show(Shown::Notice(Notice::Suspect(address, suspicion)));
        }
        self.request_page(address, false);
        self.show(Shown::Page);
    }

    /// Apre nel suo motore la pagina a cui porta un collegamento di un altro sito.
    fn follow(&mut self, address: String) {
        self.request_page(address, true);
        // L'utente può essere nella barra: il focus resta dov'è.
        self.tab.shown = Shown::Page;
        self.describe();
    }

    fn request_page(&mut self, address: String, is_linked: bool) {
        self.forget_questions();
        self.forget_ahead();
        self.move_to(&address);
        self.tab.is_loading = true;
        self.tab.visit = None;
        self.tab.is_stopped = false;
        self.tab.is_asleep = false;
        self.tab.is_linked = is_linked;
        self.tab.waiting = Some(address);
        if self.engine.is_ready {
            self.load_waiting();
        }
        // L'utente vuole una pagina: vale la pena di riprovare con un altro motore.
        self.engine.failure = None;
    }

    /// Chiede al motore, che è pronto, la pagina da aprire.
    fn load_waiting(&mut self) {
        if let Some(address) = self.tab.waiting.clone() {
            self.load(if self.tab.is_linked {
                Command::Follow(address)
            } else {
                Command::Open(address)
            });
        }
    }

    /// Risponde a tutte le domande come chi chiude senza scegliere.
    pub(crate) fn forget_questions(&mut self) {
        for asked in mem::take(&mut self.tab.questions) {
            self.send(Command::Answer(asked.number, Answer::Dismiss));
        }
        (self.tab.asked, self.tab.is_muted) = (0, false);
    }

    fn go_back(&mut self) {
        match self.tab.shown {
            Shown::Start => {}
            Shown::Notice(_) => self.leave_notice(),
            Shown::Page if self.tab.page.has_back => {
                self.forget_questions();
                self.load(Command::Back);
            }
            Shown::Page if !self.tab.behind.is_empty() => {
                self.change_view(true);
            }
            Shown::Page | Shown::Settings | Shown::History => self.show(Shown::Start),
        }
    }

    fn go_forward(&mut self) {
        match self.tab.shown {
            _ if !self.can_go_forward() => {}
            Shown::Start => self.show(Shown::Page),
            _ if !self.tab.page.has_forward => {
                self.change_view(false);
            }
            _ => {
                self.forget_questions();
                self.load(Command::Forward);
            }
        }
    }

    fn leave_notice(&mut self) {
        // Per il motore quella non arrivata è comunque una pagina, e prima ce n'è un'altra.
        if let Shown::Notice(Notice::Lost(address, _) | Notice::Suspect(address, _)) =
            &self.tab.shown
            && *address == self.tab.page.address
            && self.tab.page.has_back
        {
            self.tab.before = Shown::Start;
            self.load(Command::Back);
            // Finché la pagina non arriva, il motore ha soltanto un avviso suo.
            self.tab.page.picture = None;
            self.tab.is_loading = true;
            return self.show(Shown::Page);
        }
        if let Shown::Notice(Notice::Lost(address, _) | Notice::Suspect(address, _)) =
            &self.tab.shown
            && *address == self.tab.page.address
        {
            self.tab.before = Shown::Start;
        }
        // Non è arrivato nulla dal motore di quel sito: la pagina di prima è in un altro.
        let is_empty = |lost: &str| ["", lost].contains(&self.tab.page.address.as_str());
        if matches!(&self.tab.shown, Shown::Notice(Notice::Lost(lost, _)) if is_empty(lost))
            && self.change_view(true)
        {
            self.forget_ahead();
            return;
        }
        let before = mem::replace(&mut self.tab.before, Shown::Start);
        // Senza motore la pagina di prima non c'è più.
        self.show(if before == Shown::Page && !self.tab.is_drawn {
            Shown::Start
        } else {
            before
        });
    }

    fn reload(&mut self) {
        if self.tab.shown != Shown::Page {
            return;
        }
        if self.tab.is_loading {
            self.tab.is_loading = false;
            // Il motore può non aver ancora cominciato: la fermerà appena la chiede.
            self.tab.is_stopped = self.tab.opened.take().is_some()
                || self.tab.visit.is_some()
                || self.tab.waiting.is_some();
            if let Some(motor) = &mut self.engine.motor {
                motor.stop();
            }
            for request in mem::take(&mut self.engine.requests) {
                self.send(Command::Refuse(request));
            }
        } else {
            self.forget_questions();
            self.tab.is_loading = true;
            self.load(Command::Reload);
        }
    }

    /// Elimina cookie e dati dei siti, che vivono solo nel motore: ne parte un altro.
    fn clear(&mut self) {
        self.rest.clear();
        self.order = vec![self.tab.number];
        self.show(Shown::Start);
        self.with_each_engine(|browser| browser.fail(""));
        self.engine.failure = None;
        self.tab = self.new_tab(self.tab.number);
        self.sites.clear();
        let result = self.cookies.clear();
        self.describe();
        self.remark = Some(
            "I cookie e gli altri dati dei siti sono stati cancellati, e ogni pagina è stata chiusa.",
        );
        self.check_cookies(result);
    }

    /// Dopo un'interruzione, con un altro motore se serve.
    fn reopen(&mut self) {
        let address = self
            .tab
            .waiting
            .take()
            .unwrap_or_else(|| self.tab.page.address.clone());
        if address.is_empty() {
            self.engine.failure = None;
            self.show(Shown::Start);
        } else {
            self.open_page(address);
        }
    }

    /// Chiede una pagina, che deve arrivare entro [`PATIENCE_FOR_PAGE`].
    fn load(&mut self, command: Command) {
        self.tab.opened = Some(Instant::now());
        self.tab.is_stopped = false;
        self.engine.failures.clear();
        if self.engine.started.is_some() {
            self.engine.opened_first = self.tab.opened;
        }
        self.send(command);
    }

    /// Manda un comando, se serve dopo aver detto di quale scheda parla. Un motore che non lo accetta è finito.
    pub(crate) fn send(&mut self, command: Command) {
        let is_common = matches!(
            command,
            Command::Tab(_)
                | Command::Go(_)
                | Command::Cookies(..)
                | Command::Show(_)
                | Command::Close(_)
                | Command::Scale(_)
                | Command::Resize(_)
                | Command::Answer(..)
                | Command::Respond { .. }
                | Command::Part(..)
                | Command::Complete(_)
                | Command::Refuse(_)
                | Command::Sites
                | Command::Forget(..)
                | Command::Trust(_)
                | Command::Shield { .. }
                | Command::Restore(_)
                | Command::Programs(_)
                | Command::Finish
                | Command::Download(..)
        );
        if !is_common && !self.has_engine() {
            return;
        }
        if self.engine.motor.is_some() && !is_common && self.engine.target != self.tab.inner {
            self.engine.target = self.tab.inner;
            self.send(Command::Tab(self.engine.target));
        }
        if matches!(command, Command::Open(_) | Command::Follow(_)) {
            self.engine.programs.open();
        }
        if let Some(Err(broken)) = self.engine.motor.as_mut().map(|motor| motor.send(command)) {
            self.lose(&broken);
        }
    }

    fn lose(&mut self, broken: &Broken) {
        eprintln!("motore perso: {broken:?}");
        self.fail(match broken {
            Broken::Silent => "Il motore che disegna le pagine non risponde più, ed è stato chiuso.",
            Broken::Format => {
                "Il motore che disegna le pagine si è comportato in modo inatteso, ed è stato chiuso."
            }
            _ => "Il motore che disegna le pagine si è interrotto.",
        });
    }

    fn fail(&mut self, reason: &'static str) {
        // Prima di tutto: ciò che segue non deve scrivere a un motore finito.
        self.engine.stop(reason);
        self.held.clear();
        self.leave_engine(|browser| {
            let tab = &mut browser.tab;
            tab.is_loading = false;
            tab.opened = None;
            tab.visit = None;
            tab.is_stopped = false;
            tab.questions.clear();
            tab.page.picture = None;
            tab.is_drawn = false;
            tab.told_zoom = None;
            (tab.page.has_back, tab.page.has_forward) = (false, false);
            tab.cursor = PageCursor::Arrow;
            // La pagina iniziale non ha bisogno del motore.
            if tab.shown == Shown::Page {
                browser.show(Shown::Notice(Notice::Broken(reason)));
            }
        });
    }

    fn start_motor(&mut self, largest: Size) {
        let (size, scale) = self.space;
        match (self.start)(limited(size, largest), largest) {
            Ok(motor) => {
                self.engine.motor = Some(motor);
                self.silence();
                self.engine.started = Some(Instant::now());
                // Il motore comincia dalla prima, che può essere già stata chiusa.
                if !self.is_isolated() {
                    self.rename_tabs();
                }
                self.everywhere_here(Self::reveal);
                self.send(Command::Scale(scale));
                for command in self.engine.programs.begin(self.cookies.safe()) {
                    self.send(command);
                }
            }
            Err(error) => {
                eprintln!("motore non avviato: {error}");
                self.fail(if error.kind() == io::ErrorKind::OutOfMemory {
                    "Non c'è abbastanza memoria per il motore che disegna le pagine. Chiudi un'altra applicazione e riprova."
                } else {
                    "Il motore che disegna le pagine non si è avviato."
                });
            }
        }
    }

    fn hear(&mut self) {
        while let Some(report) = self.engine.motor.as_mut().and_then(|motor| motor.report()) {
            match report {
                Report::Verified(server) => {
                    self.engine.verified.insert(server);
                    self.stop_again();
                }
                Report::Failed(server, reason) => {
                    eprintln!("nessuna connessione: {reason:?}");
                    self.engine.failures.insert(server, reason);
                }
            }
        }
    }

    /// Una pagina già interrotta può aprire connessioni che allora non c'erano.
    fn stop_again(&mut self) {
        if self.tab.is_stopped
            && self.tab.visit.is_some()
            && let Some(motor) = &mut self.engine.motor
        {
            motor.stop();
        }
    }

    /// Mostra perché una pagina non è arrivata. Falso se questa scheda non la attendeva.
    fn miss(&mut self, address: String) -> bool {
        // Prima ne può essere stata chiesta un'altra. Il suo indirizzo può essere già arrivato, da un altro thread.
        let is_it = |(visited, _): &mut (String, Instant)| *visited == address;
        let is_visited = self.tab.visit.take_if(is_it).is_some();
        let arrived = self.tab.arrived.take_if(is_it);
        if !is_visited && arrived.is_none_or(|(_, start)| start.elapsed() > UNCLAIMED) {
            return false;
        }
        // Di una pagina non arrivata il motore può aver già mostrato il proprio avviso.
        if self.tab.remembered.take_if(|one| *one == address).is_some() {
            self.history.withdraw(&address);
        }
        self.tab.is_loading = false;
        self.tab.waiting = None;
        self.tab.opened = None;
        let failure = server(&address).and_then(|(server, _)| self.engine.failures.remove(&server));
        let cause = match failure {
            _ if mem::take(&mut self.tab.is_stopped) => Cause::Stopped,
            Some(reason) => Cause::Network(reason),
            None => Cause::Broken,
        };
        if self.tab.shown == Shown::Page {
            self.show(Shown::Notice(Notice::Lost(address, cause)));
        }
        true
    }

    /// Se il sito mostrato in questa scheda può dare file.
    fn accepts_files(&mut self, tab: u32) -> bool {
        let is_accepted = self.inside(tab, |browser| {
            let site = site(&browser.tab.page.address);
            let is_accepted = browser.choices.permits.allows(&site, Permit::Files);
            if !is_accepted {
                browser.tab.refused.files = browser.tab.refused.files.saturating_add(1);
            }
            is_accepted
        });
        is_accepted.unwrap_or(true)
    }

    /// Al posto di una pagina è arrivato un file: si torna a quella di prima. Restituisce la scheda che lo ha chiesto.
    fn leave_visit(&mut self, tab: u32) -> u32 {
        let is_only_for_it = self.inside(tab, |browser| {
            let tab = &mut browser.tab;
            (tab.is_loading, tab.is_stopped) = (false, false);
            (tab.waiting, tab.visit, tab.opened) = (None, None, None);
            let is_empty = ["", "about:blank"].contains(&tab.page.address.as_str());
            // Il file era di un altro sito, e la pagina con il collegamento è nel motore di prima.
            if is_empty && browser.change_view(true) {
                browser.forget_ahead();
                return false;
            }
            let tab = &browser.tab;
            if is_empty && tab.shown == Shown::Page {
                browser.show(Shown::Start);
            }
            browser.describe();
            is_empty && browser.tab.opener.is_some()
        });
        // Una scheda aperta solo per il file.
        if is_only_for_it == Some(true) && self.order.len() > 1 {
            let opener = self.inside(tab, |browser| browser.tab.opener).flatten();
            self.close_tab(tab);
            return opener.unwrap_or(tab);
        }
        tab
    }

    fn stop_download(&mut self) {
        if let Some((engine, number)) = self.downloads.drop_current() {
            self.tell_engine(engine, Command::Download(number, false));
        }
    }

    fn tell_engine(&mut self, engine: u32, command: Command) {
        let current = self.engine.number;
        if self.board(engine) {
            self.send(command);
            self.board(current);
        }
    }

    /// Smette di aspettare un sito che non risponde. Vero se lo ha fatto.
    fn give_up(&mut self) -> bool {
        let longest = self.longest_visit;
        let late = |(_, start): &mut (String, Instant)| start.elapsed() > longest;
        let Some((address, _)) = self.tab.visit.take_if(late) else {
            return false;
        };
        if let Some((server, _)) = server(&address) {
            self.engine.failures.insert(server, Reason::Silent);
        }
        if let Some(motor) = &mut self.engine.motor {
            motor.stop();
        }
        self.tab.visit = Some((address.clone(), Instant::now()));
        self.miss(address);
        true
    }

    fn receive(&mut self, event: Event) -> Result<(), Broken> {
        match event {
            Event::Visit {
                request,
                address,
                can_move,
            } => self.visit(request, address, can_move)?,
            Event::Failed(address) => {
                self.hear();
                let mut is_awaited = false;
                self.everywhere_here(|browser| is_awaited |= browser.miss(address.clone()));
                if !is_awaited {
                    self.engine.unclaimed = Some((address, Instant::now()));
                }
            }
            Event::Opened(tab) => self.add_tab(tab)?,
            Event::Blocked(host) => self.tab.blocked.add(&host),
            Event::Password => {
                if self.is_visible()
                    && self.safety() == Safety::Plain
                    && !mem::replace(&mut self.tab.is_warned, true)
                {
                    self.remark = Some(PLAIN_PASSWORD);
                }
            }
            Event::Sites(sites) => {
                self.engine.sites = sites;
                self.join_sites();
            }
            Event::Programs(part) => self.engine.programs.receive(&part, self.cookies.safe()),
            Event::Cookies {
                known,
                lasting,
                passing,
            } => self.hear_cookies(known, &lasting, &passing),
            Event::Notify { title, text } => self.notify(&title, &text),
            Event::Download {
                number,
                tab,
                host,
                name,
                length,
            } => {
                let tab = self.owner(tab);
                let source = tab.map_or(self.tab.number, |tab| self.leave_visit(tab));
                if !self.accepts_files(source) {
                    self.send(Command::Download(number, false));
                    return Ok(());
                }
                let place = (self.engine.number, number);
                match self.downloads.receive(place, &host, &name, length) {
                    // Invio può essere già in arrivo, da chi scriveva altrove: non deve accettare.
                    Reception::Asked => self.focus = (self.focus.0.wrapping_add(1), CANCEL),
                    Reception::Ignored => self.send(Command::Download(number, false)),
                    Reception::Refused(reason) => {
                        self.remark = Some(reason);
                        self.send(Command::Download(number, false));
                    }
                }
            }
            Event::Piece(number, piece) => {
                if !self.downloads.add((self.engine.number, number), &piece) {
                    self.stop_download();
                    self.remark = Some(downloads::TOO_LONG);
                }
            }
            Event::Downloaded(number, is_complete) => {
                self.downloads
                    .finish((self.engine.number, number), is_complete);
            }
            // Restano a chi legge i messaggi.
            Event::Tab(_) | Event::Closed => {}
            // Restano a chi ha la rete e a chi riproduce i suoni.
            Event::Link(..) | Event::Sound(..) | Event::Hush(_) => {}
            Event::Ready => {
                self.engine.is_ready = true;
                if let Some(start) = self.engine.started {
                    println!("Motore pronto in {:?}", start.elapsed());
                }
                self.give_all_cookies();
                self.send(self.choices.shield.command());
                let trusted = self.choices.trusted();
                if !trusted.is_empty() {
                    self.send(Command::Trust(trusted));
                }
                self.everywhere_here(|browser| {
                    if !matches!(browser.tab.shown, Shown::Notice(_)) {
                        browser.load_waiting();
                    }
                });
            }
            Event::Image(size) => {
                let mut pixels = Vec::new();
                if let Some(motor) = &mut self.engine.motor {
                    motor.take_image(size, &mut pixels)?;
                }
                // Una pagina non è trasparente, e i componenti contano su valori coerenti.
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
                // Prima della pagina voluta può arrivare quella vuota da cui parte il motore.
                if self.is_visible() && !self.tab.page.address.is_empty() {
                    // Le prime immagini possono essere ancora vuote: il titolo arriva quando la pagina ha un contenuto.
                    if !self.tab.page.title.is_empty()
                        && self.engine.started.take().is_some()
                        && let Some(start) = self.engine.opened_first
                    {
                        println!("Prima pagina in {:?}", start.elapsed());
                    }
                    self.tab.is_drawn = true;
                    self.tab.page.picture = Bitmap::new(size.width, size.height, pixels);
                    self.remember();
                }
            }
            Event::Title(title) => {
                self.tab.page.title = plain(&title);
                self.remember();
                self.describe();
            }
            Event::Address {
                address,
                has_back,
                has_forward,
            } => {
                // La pagina vuota da cui parte ogni motore.
                if address == "about:blank" && self.tab.waiting.is_some() {
                    return Ok(());
                }
                if !is_possible(&address) {
                    return Err(Broken::Format);
                }
                // Il motore parla ancora della pagina di prima, e quella chiesta dall'utente deve ancora cominciare.
                let is_old = address == self.tab.page.address
                    && self.tab.visit.is_none()
                    && self.tab.waiting.as_ref().is_some_and(|one| *one != address);
                if is_old {
                    (self.tab.page.has_back, self.tab.page.has_forward) = (has_back, has_forward);
                    return Ok(());
                }
                if address != self.tab.page.address {
                    // Il motore manda subito dopo quello della nuova pagina.
                    self.tab.page.title.clear();
                    self.tab.remembered = None;
                    (self.tab.asked, self.tab.is_muted) = (0, false);
                    if let Some(find) = &mut self.tab.find {
                        find.found = None;
                    }
                }
                self.tab.waiting = None;
                self.tab.opened = None;
                self.hear();
                // Se arriva un'altra parte della cronologia, la pagina attesa è ancora in arrivo.
                let arrived = self.tab.visit.take_if(|(visited, _)| *visited == address);
                self.tab.arrived = arrived.map(|(address, _)| (address, Instant::now()));
                self.tab.is_stopped &= self.tab.visit.is_some();
                let current = server(&address).map(|(server, _)| server);
                self.engine
                    .failures
                    .retain(|server, _| Some(server) == current.as_ref());
                // Una pagina tornata dalla memoria del motore non fa altre richieste.
                if address != self.tab.page.address && self.tab.arrived.is_none() {
                    self.tab.forget_page();
                }
                self.tab.page.address = address;
                self.tab.page.has_back = has_back;
                self.tab.page.has_forward = has_forward;
                self.tab.told_zoom.get_or_insert(100);
                self.tell_zoom();
                self.describe();
            }
            Event::Found(place, count) => {
                if let Some(find) = &mut self.tab.find {
                    find.found = Some((place, count));
                }
            }
            Event::Loading => self.tab.is_loading = !self.tab.is_stopped,
            Event::Loaded if self.tab.waiting.is_none() => {
                self.tab.is_loading = false;
                self.tab.is_stopped &= self.tab.visit.is_some();
                self.tab.opened = None;
                self.remember();
            }
            Event::Loaded => {}
            Event::Cursor(cursor) => self.tab.cursor = cursor,
            Event::Copied(text) => {
                if self
                    .copying
                    .take()
                    .is_some_and(|start| start.elapsed() < COPYING)
                {
                    self.copied = Some(text);
                }
            }
            Event::Ask(number, question) => self.ask(number, question),
            Event::Withdraw(number) => self.everywhere_here(|browser| {
                browser.tab.questions.retain(|asked| asked.number != number);
            }),
            Event::Request {
                request,
                is_page,
                method,
                address,
                ..
            } => self.answer(request, is_page, &method, address),
            Event::Cancel(request) => {
                self.engine.requests.remove(&request);
            }
            Event::Crashed(reason) => {
                eprintln!("pagina interrotta: {reason}");
                self.tab.is_loading = false;
                self.tab.opened = None;
                if self.tab.shown == Shown::Page {
                    self.show(Shown::Notice(Notice::Crashed));
                }
            }
            // Resta al collegamento con il motore.
            Event::Alive(_) => {}
        }
        Ok(())
    }

    /// Un messaggio del motore corrente, nella scheda di cui parla.
    fn hear_event(&mut self, event: Event) -> Result<(), Broken> {
        if let Event::Tab(tab) = event {
            self.engine.heard = tab;
            return Ok(());
        }
        let common = matches!(
            event,
            Event::Ready
                | Event::Sites(_)
                | Event::Cookies { .. }
                | Event::Programs(_)
                | Event::Failed(_)
                | Event::Withdraw(_)
                | Event::Cancel(_)
                | Event::Download { .. }
                | Event::Piece(..)
                | Event::Downloaded(..)
        );
        if common {
            return self.receive(event);
        }
        let Some(heard) = self.owner(self.engine.heard) else {
            // La scheda è appena stata chiusa, o è passata a un altro motore. L'immagine va comunque tolta di mezzo, e le
            // risposte sono attese.
            match event {
                Event::Image(size) => {
                    if let Some(motor) = &mut self.engine.motor {
                        motor.take_image(size, &mut Vec::new())?;
                    }
                }
                Event::Ask(number, _) => self.send(Command::Answer(number, Answer::Dismiss)),
                Event::Request { request, .. } | Event::Visit { request, .. } => {
                    self.send(Command::Refuse(request));
                }
                Event::Opened(tab) => self.send(Command::Close(tab)),
                _ => {}
            }
            return Ok(());
        };
        if let Event::Closed = event {
            self.close_tab(heard);
            return Ok(());
        }
        let count = self.order.len();
        let is_opened = matches!(event, Event::Opened(_)) && heard == self.visible;
        let result = self.inside(heard, |browser| browser.receive(event));
        // Sta subito dopo quella che l'ha aperta.
        if is_opened && self.order.len() > count {
            self.select(self.order[self.place(heard) + 1]);
        }
        result.unwrap_or(Ok(()))
    }

    fn ask(&mut self, number: u32, question: Question) {
        if self.tab.is_muted {
            return self.send(Command::Answer(number, Answer::Dismiss));
        }
        if question == Question::Notifications {
            // Il motore la fa solo per una pagina cifrata: se il browser non è d'accordo, non è una domanda onesta.
            let known = self
                .secure_site()
                .map(|site| self.choices.can_notify(&site));
            match known {
                // Come per i file: Invio non deve dare un permesso per caso.
                Some(None) => self.focus(REFUSE),
                Some(Some(true)) => return self.send(Command::Answer(number, Answer::Confirm)),
                _ => return self.send(Command::Answer(number, Answer::Dismiss)),
            }
        }
        // I menu li apre l'utente.
        if !matches!(question, Question::Choice { .. }) {
            self.tab.asked += 1;
        }
        let value = match &question {
            Question::Text { value, .. } => TextEdit::with_text(plain(value)),
            _ => TextEdit::default(),
        };
        self.tab.questions.push_back(Asked {
            number,
            question,
            value,
            scroll: 0.0,
        });
    }

    /// Il nome del sito mostrato, se la pagina è cifrata.
    pub(crate) fn secure_site(&self) -> Option<String> {
        let (server, is_encrypted) = server(&self.tab.page.address)?;
        is_encrypted.then_some(server.host)
    }

    fn notify(&mut self, title: &str, text: &str) {
        let Some(site) = self.secure_site() else {
            return;
        };
        if self.choices.can_notify(&site) != Some(true)
            || self.notifications.len() >= MAX_NOTIFICATIONS
        {
            return;
        }
        // Il nome lo mette il browser, e viene prima: una pagina non può fingersi un'altra.
        let title = format!("{site}: {}", plain(title));
        self.notifications
            .push_back(Message::new(&title, &plain(text)));
    }

    /// Aggiunge alla cronologia la pagina arrivata in questa scheda, o ne aggiorna il titolo.
    fn remember(&mut self) {
        let Page { address, title, .. } = &self.tab.page;
        // Un sito dal nome sospetto non diventa conosciuto finché l'utente non lo apre.
        let is_suspect = matches!(self.tab.shown, Shown::Notice(Notice::Suspect(..)));
        if !self.choices.keeps_history()
            || self.tab.waiting.is_some()
            || address.is_empty()
            || is_suspect
        {
            return;
        }
        if self.tab.remembered.as_ref() == Some(address) {
            self.history.name(address, title);
        } else if self.history.add(address, title, now()) {
            self.tab.remembered = Some(address.clone());
        }
    }

    fn save_history(&mut self) {
        let is_wanted = self.choices.keeps_history();
        if let Err(error) = self.history.save(self.cookies.safe(), is_wanted) {
            eprintln!("cronologia non salvata: {error}");
            self.remark = Some("Non è stato possibile aggiornare la cronologia sul disco.");
        }
    }

    fn open_history(&mut self) {
        self.history.wanted = TextEdit::default();
        self.history.scroll = 0.0;
        if self.open_own(Shown::History) {
            self.focus(HISTORY_SEARCH);
        }
    }

    /// Un componente della cronologia. Falso se è di qualcun altro.
    fn act_history(&mut self, id: WidgetId) -> bool {
        let place =
            |list: WidgetId, count: usize| (0..count).find(|index| id == list.item(*index as u32));
        if id == KEEP_HISTORY {
            let is_wanted = !self.choices.keeps_history();
            let result = self.choices.set_keeps_history(is_wanted);
            self.keep(result);
            if !is_wanted {
                self.history.clear();
            }
        } else if id == FORGET_PERIOD {
            self.history.forget_period(now());
        } else if let Some(index) = place(PERIOD, PERIODS.len()) {
            self.history.period = index;
            return true;
        } else {
            let found = self.history.found();
            let index = [VISIT, FORGET_VISIT, FORGET_VISITS]
                .into_iter()
                .find_map(|list| Some((list, place(list, found.len())?)));
            let Some((list, index)) = index else {
                return false;
            };
            let visit = found[index].clone();
            if list == VISIT {
                self.open_page(visit.address);
                return true;
            }
            if list == FORGET_VISIT {
                self.history.forget_visit(&visit);
            } else {
                self.history.forget_site(&visit);
            }
        }
        // Chi elimina non deve attendere: subito dopo può spegnere il computer.
        self.save_history();
        true
    }

    fn open_settings(&mut self) {
        self.settings_scroll = 0.0;
        self.open_own(Shown::Settings);
        self.outcome = "";
        self.list_sites();
    }

    /// Chiede ai motori chi ha lasciato qualcosa. Quello di un sito chiuso ricorda solo i cookie, che sono qui.
    fn list_sites(&mut self) {
        self.tell_all(&Command::Sites);
        self.join_sites();
    }

    /// Mostra una pagina del browser, nella scheda che ce l'ha già o in una libera. Falso se non c'è posto.
    fn open_own(&mut self, shown: Shown) -> bool {
        let open = self.tabs().find(|tab| tab.shown == shown);
        if let Some(number) = open.map(|tab| tab.number) {
            self.select(number);
            return true;
        }
        if self.tab.shown != Shown::Start || !self.tab.page.address.is_empty() {
            let count = self.order.len();
            self.open_tab();
            if self.order.len() == count {
                return false;
            }
        }
        self.show(shown);
        true
    }

    fn forget(&mut self, site: Option<String>, traces: Traces) {
        // Quelli di un sito solo li può togliere anche il prossimo elenco del motore, se ne ha.
        if traces.cookies {
            let result = match &site {
                None => self.cookies.clear(),
                Some(site) if self.is_isolated() => {
                    self.cookies.forget(site);
                    // Se l'utente non li conserva, sul disco non ce ne sono.
                    if self.choices.keeps_cookies() {
                        self.cookies.save()
                    } else {
                        Ok(())
                    }
                }
                Some(_) => Ok(()),
            };
            self.check_cookies(result);
        }
        self.tell_all(&Command::Forget(site, traces));
        self.list_sites();
        self.outcome = "Eliminati. Le pagine aperte ne ricordano ancora una parte: ricaricale.";
    }

    /// Conserva una scelta. Se il disco non la riceve vale comunque finché la finestra è aperta.
    fn keep(&mut self, result: io::Result<()>) {
        if let Err(error) = result {
            eprintln!("scelte non salvate: {error}");
            self.remark = Some(
                "La scelta vale finché NOVA Browser è aperto: non è stato possibile conservarla.",
            );
        }
    }

    pub(crate) fn check_cookies(&mut self, result: io::Result<()>) {
        if let Err(error) = result {
            eprintln!("cookie non aggiornati sul disco: {error}");
            self.remark = Some("Non è stato possibile aggiornare i cookie conservati sul disco.");
        }
    }

    fn set_notifications(&mut self, site: &str, can_notify: Option<bool>) {
        let result = match can_notify {
            Some(can_notify) => self.choices.set_notifications(site, can_notify),
            None => self.choices.forget(site),
        };
        self.keep(result);
        self.tell_all(&Command::Trust(self.choices.trusted()));
    }

    /// Un componente delle impostazioni. Falso se è di qualcun altro.
    fn act_settings(&mut self, id: WidgetId) -> bool {
        let place =
            |list: WidgetId, count: usize| (0..count).find(|index| id == list.item(*index as u32));
        if id == LARGER || id == SMALLER {
            self.change_common_zoom(id == LARGER);
        } else if id == KEEP_COOKIES {
            let is_wanted = !self.choices.keeps_cookies();
            let result = self.choices.set_keeps_cookies(is_wanted);
            self.keep(result);
            let result = if is_wanted {
                self.cookies.save()
            } else {
                self.cookies.erase()
            };
            self.check_cookies(result);
        } else if id == ISOLATE {
            let result = self.choices.set_isolates(!self.choices.isolates());
            self.keep(result);
        } else if let Some(index) = place(SEARCH, SEARCHES.len()) {
            let result = self.choices.set_search(index);
            self.keep(result);
        } else if let Some(index) = place(TRACE, 3) {
            let trace = match index {
                0 => &mut self.traces.cookies,
                1 => &mut self.traces.data,
                _ => &mut self.traces.copies,
            };
            *trace = !*trace;
            self.outcome = "";
        } else if let Some(index) = place(FORGET_SITE, self.sites.len()) {
            let traces = Traces {
                cookies: true,
                data: true,
                copies: false,
            };
            self.forget(Some(self.sites[index].name.clone()), traces);
        } else if let Some(index) = place(MODE, MODE_COUNT) {
            self.choices.shield.set_mode(index);
            self.keep_shield();
        } else if let Some(index) = place(KIND, KIND_COUNT) {
            self.choices.shield.switch_kind(index);
            self.keep_shield();
        } else if self.choices.shield.forget(id) {
            self.keep_shield();
        } else if self.choices.permits.forget(id) {
            self.keep_permits();
        } else {
            let sites = self.choices.notifications();
            let count = sites.len();
            let index = place(NOTIFICATIONS, count).or_else(|| place(ASK_AGAIN, count));
            let Some((site, can_notify)) = index.and_then(|index| sites.iter().nth(index)) else {
                return false;
            };
            let (site, can_notify) = (site.clone(), *can_notify);
            let is_switch = place(NOTIFICATIONS, count).is_some();
            self.set_notifications(&site, is_switch.then_some(!can_notify));
        }
        true
    }

    fn reply(&mut self, answer: Answer) {
        if let Some(asked) = self.tab.questions.pop_front() {
            self.send(Command::Answer(asked.number, answer));
            self.focus(PAGE);
        }
    }

    /// Consegna al motore una parte delle pagine contenute nel browser. Per i siti il motore chiede una connessione.
    fn answer(&mut self, request: u32, is_page: bool, method: &str, address: String) {
        let found = pages::find(&address).filter(|_| method == "GET");
        let Some((kind, content)) = found else {
            self.send(Command::Refuse(request));
            if is_page {
                self.tab.is_loading = false;
                self.tab.waiting = None;
                self.tab.opened = None;
                if self.tab.shown == Shown::Page {
                    self.show(Shown::Notice(Notice::Missing(address)));
                }
            }
            return;
        };
        if is_page {
            self.tab.is_loading = true;
        }
        self.engine.requests.insert(request);
        self.send(Command::Respond {
            request,
            status: 200,
            headers: vec![("content-type".into(), kind.into())],
        });
        for part in content.chunks(MAX_PART) {
            self.send(Command::Part(request, part.to_vec()));
        }
        self.send(Command::Complete(request));
        self.engine.requests.remove(&request);
    }

    /// Combinazioni del browser, dalla pagina e dalla barra. Falso se non lo è.
    fn command(&mut self, Shortcut { code, modifiers }: Shortcut) -> bool {
        let is_plain = !modifiers.control && !modifiers.alt && !modifiers.shift;
        let is_control = modifiers.control && !modifiers.alt && !modifiers.shift;
        let is_alt = modifiers.alt && !modifiers.control && !modifiers.shift;
        match code {
            keys::L if is_control => self.edit_address(),
            keys::F6 if is_plain => self.edit_address(),
            keys::R if is_control && !self.tab.is_loading => self.reload(),
            keys::F5 if is_plain && !self.tab.is_loading => self.reload(),
            keys::ESCAPE if is_plain && self.tab.is_loading => self.reload(),
            keys::LEFT if is_alt => self.go_back(),
            keys::RIGHT if is_alt => self.go_forward(),
            keys::T if is_control => self.open_tab(),
            keys::D if is_control => self.switch_favorite(),
            keys::H if is_control => self.open_history(),
            // Il + può chiedere il tasto delle maiuscole.
            _ if keys::PLUS.contains(&code) && modifiers.control && !modifiers.alt => {
                self.set_zoom(Some(next_zoom(self.zoom(), true)));
            }
            _ if keys::MINUS.contains(&code) && is_control => {
                self.set_zoom(Some(next_zoom(self.zoom(), false)));
            }
            _ if keys::ZERO.contains(&code) && is_control => self.set_zoom(None),
            keys::F if is_control && self.can_find() => self.open_find(),
            keys::F3 if is_plain && self.can_find() => self.find_again(Step::Next),
            keys::G if is_control && self.can_find() => self.find_again(Step::Next),
            keys::F3 | keys::G
                if modifiers.shift
                    && !modifiers.alt
                    && modifiers.control == (code == keys::G)
                    && self.can_find() =>
            {
                self.find_again(Step::Previous);
            }
            keys::ESCAPE if is_plain && self.find().is_some() => self.close_find(),
            keys::ESCAPE if is_plain && self.offer().is_some() => self.passwords.offer = None,
            keys::W if is_control => self.close_tab(self.visible),
            keys::TAB | keys::PAGE_DOWN if is_control => self.select_beside(1),
            keys::PAGE_UP if is_control => self.select_beside(-1),
            keys::TAB if modifiers.control && modifiers.shift && !modifiers.alt => {
                self.select_beside(-1);
            }
            // L'ultima cifra vale per l'ultima scheda, come negli altri browser.
            keys::ONE..=keys::NINE if is_control => {
                let place = usize::from(code - keys::ONE);
                let place = if code == keys::NINE {
                    self.order.len() - 1
                } else {
                    place
                };
                if let Some(number) = self.order.get(place) {
                    self.select(*number);
                }
            }
            _ => return false,
        }
        true
    }

    fn follow_passwords(&mut self) -> bool {
        let mut passwords = mem::take(&mut self.passwords);
        let origin = |number| self.tabs().find(|tab| tab.number == number)?.origin();
        let has_changed = passwords.work(origin);
        self.passwords = passwords;
        has_changed
    }

    /// C'è una pagina in cui cercare.
    fn can_find(&self) -> bool {
        self.tab.shown == Shown::Page && self.tab.page.picture.is_some()
    }

    /// Ricerca aperta sulla pagina che si vede.
    pub(crate) fn find(&self) -> Option<&Find> {
        self.tab.find.as_ref().filter(|_| self.can_find())
    }

    fn open_find(&mut self) {
        let find = self.tab.find.get_or_insert_default();
        find.text.apply(EditCommand::SelectAll);
        self.focus(FIND);
    }

    fn close_find(&mut self) {
        self.tab.find = None;
        self.focus(PAGE);
    }

    fn look_for(&mut self, step: Step) {
        if let Some(find) = &self.tab.find {
            let wanted = find.wanted();
            self.send(Command::Find(wanted, step));
        }
    }

    fn find_again(&mut self, step: Step) {
        let has_text = self.find().is_some_and(|find| !find.text.text().is_empty());
        if has_text {
            self.look_for(step);
        } else {
            self.open_find();
        }
    }

    /// Ingrandimento della pagina che si vede.
    pub(crate) fn zoom(&self) -> u16 {
        self.tab.zoom.unwrap_or(self.choices.zoom())
    }

    pub(crate) fn tell_zoom(&mut self) {
        let zoom = self.zoom();
        if self.tab.told_zoom.is_some_and(|told| told != zoom) {
            self.tab.told_zoom = Some(zoom);
            self.send(Command::Zoom(zoom));
        }
    }

    /// Solo per la scheda che si vede. Senza un valore torna quello di tutte.
    fn set_zoom(&mut self, zoom: Option<u16>) {
        self.tab.zoom = zoom.filter(|zoom| *zoom != self.choices.zoom());
        self.tell_zoom();
    }

    /// Per tutte le schede, anche le prossime.
    fn change_common_zoom(&mut self, is_larger: bool) {
        let result = self
            .choices
            .set_zoom(next_zoom(self.choices.zoom(), is_larger));
        self.keep(result);
        self.everywhere(|browser| {
            browser.tab.zoom = None;
            browser.tell_zoom();
        });
    }

    fn edit_address(&mut self) {
        self.tab.address.apply(EditCommand::SelectAll);
        self.focus(ADDRESS);
    }

    fn press_key(&mut self, key: Shortcut, is_pressed: bool) {
        if is_pressed && self.command(key) {
            return;
        }
        let Shortcut { code, modifiers } = key;
        let is_control = modifiers.control && !modifiers.alt;
        if is_control && !modifiers.shift && matches!(code, keys::C | keys::V | keys::X) {
            if !is_pressed {
                return;
            }
            // Gli appunti si usano solo da qui: la pagina non può farlo da sola.
            if code == keys::V {
                self.clipboard = Some(ClipboardRequest::Paste);
            } else {
                self.copying = Some(Instant::now());
                self.send(if code == keys::C {
                    Command::Copy
                } else {
                    Command::Cut
                });
            }
            return;
        }
        let named = keys::named(code);
        let Some(key) = named.or_else(|| keys::letter(code).filter(|_| is_control)) else {
            return;
        };
        let held = keys::held(modifiers);
        if is_pressed {
            if !self.held.contains(&key) {
                self.held.push(key);
            }
            self.send(Command::KeyDown(key, held));
        } else if let Some(index) = self.held.iter().position(|other| *other == key) {
            self.held.swap_remove(index);
            self.send(Command::KeyUp(key, held));
        }
    }

    fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let side = |length: u32| length.clamp(1, MAX_SIDE.into()) as u16;
        let size = Size {
            width: side(width),
            height: side(height),
        };
        let percent = ((scale * 100.0) as u16).clamp(*SCALES.start(), *SCALES.end());
        let (old_size, old_percent) = mem::replace(&mut self.space, (size, percent));
        let Some(largest) = self.largest else {
            return;
        };
        if percent != old_percent {
            self.tell_all(&Command::Scale(percent));
        }
        if size != old_size {
            self.tell_all(&Command::Resize(limited(size, largest)));
        }
    }

    /// Sceglie una voce del menu della pagina. Se se ne possono scegliere più di una, il menu resta aperto.
    fn choose(&mut self, index: usize) {
        let Some(asked) = self.tab.questions.front_mut() else {
            return;
        };
        let Question::Choice {
            is_multiple,
            choices,
            ..
        } = &mut asked.question
        else {
            return;
        };
        if *is_multiple {
            if let Some(choice) = choices.get_mut(index) {
                choice.is_selected = !choice.is_selected;
            }
        } else if let Ok(index) = u16::try_from(index) {
            self.reply(Answer::Choices(vec![index]));
        }
    }

    /// La scelta vale anche per le altre volte.
    fn decide_notifications(&mut self, can_notify: bool) {
        if let Some(site) = self.secure_site() {
            self.set_notifications(&site, Some(can_notify));
        }
        self.reply(if can_notify {
            Answer::Confirm
        } else {
            Answer::Dismiss
        });
    }

    fn confirm(&mut self) {
        if self.remark.take().is_some() {
            return;
        }
        let Some(asked) = self.tab.questions.front() else {
            return;
        };
        if asked.question == Question::Notifications {
            return self.decide_notifications(true);
        }
        let answer = match &asked.question {
            Question::Text { .. } => {
                let text = asked.value.text();
                let end = text.floor_char_boundary(nova_engine_client::MAX_TEXT);
                Answer::Text(text[..end].into())
            }
            Question::Choice { choices, .. } => Answer::Choices(
                (0..)
                    .zip(choices)
                    .filter(|(_, choice)| choice.is_selected)
                    .map(|(index, _)| index)
                    .collect(),
            ),
            _ => Answer::Confirm,
        };
        self.reply(answer);
    }
}

/// La dimensione più vicina che sta nella memoria delle immagini. Conta quanta ne occupa, non la forma: uno schermo si può
/// ruotare.
fn limited(size: Size, largest: Size) -> Size {
    if size.length() <= largest.length() {
        return size;
    }
    Size {
        width: size.width.min(largest.width),
        height: size.height.min(largest.height),
    }
}

/// Un testo della pagina, su una riga: non può imitare più righe del browser, né cambiare il verso di ciò che segue.
pub(crate) fn plain(text: &str) -> String {
    let is_hidden = |letter: &char| {
        letter.is_control()
            || matches!(letter, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let words = text.split_whitespace();
    let words = words.map(|word| {
        word.chars()
            .filter(|letter| !is_hidden(letter))
            .collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

impl Application for Browser {
    fn shows_screens(&self) -> bool {
        true
    }

    fn free_memory(&mut self) {
        self.close_idle_engines();
    }

    fn zoned(&mut self, utc_quarters: i8) {
        self.history.utc_quarters = utc_quarters;
    }

    fn screens_changed(&mut self, screens: &[ScreenInfo], _: TransparencyCost) {
        // La memoria delle immagini non cambia più, finché vive il motore.
        if self.all_engines().all(|one| one.motor.is_none()) {
            let side = |length: fn(&ScreenInfo) -> u32, least: u16| {
                let longest = screens.iter().map(length).max().unwrap_or(0);
                longest.clamp(least.into(), MAX_SIDE.into()) as u16
            };
            self.largest = Some(Size {
                width: side(|screen| screen.size.width(), ROOM.width),
                height: side(|screen| screen.size.height(), ROOM.height),
            });
        }
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        crate::view::layers(self, theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(BACK) => self.go_back(),
            Action::Activate(FORWARD) => self.go_forward(),
            Action::Activate(RELOAD) => self.reload(),
            Action::Activate(RETURN) => self.leave_notice(),
            Action::Activate(REOPEN) => self.reopen(),
            Action::Activate(RETRY) => {
                if let Shown::Notice(Notice::Lost(address, _)) = &self.tab.shown {
                    self.open_page(address.clone());
                }
            }
            Action::Activate(OPEN_ANYWAY) => {
                if let Shown::Notice(Notice::Suspect(address, _)) = &self.tab.shown {
                    let address = address.clone();
                    if let Some((server, _)) = server(&address) {
                        self.choices.shield.trust(&server.host);
                        let result = self.choices.save();
                        self.keep(result);
                    }
                    // Che la pagina fermata non sia arrivata non dice nulla di quella nuova.
                    self.engine.unclaimed = None;
                    self.open_page(address);
                }
            }
            Action::Activate(SHIELD) => self.panel = Some(Panel::Shield),
            Action::Activate(PERMITS) => self.panel = Some(Panel::Permits),
            Action::Activate(PERMIT_NOTIFICATIONS) => self.switch_notifications(),
            Action::Activate(PROTECT) => self.switch_protection(),
            Action::Activate(CLEAR) => self.clear(),
            Action::Activate(SETTINGS) => self.open_settings(),
            Action::Activate(HISTORY) => self.open_history(),
            Action::Scroll(HISTORY_LIST, offset) => self.history.scroll = offset,
            Action::Edit(HISTORY_SEARCH, command) => self.history.wanted.apply(command),
            Action::Activate(FORGET) => self.forget(None, self.traces),
            Action::Activate(STAR) => self.switch_favorite(),
            Action::Scroll(START_LIST, offset) => self.start_scroll = offset,
            Action::Scroll(SETTINGS_LIST, offset) => self.settings_scroll = offset,
            Action::Activate(NEW_TAB) => self.open_tab(),
            Action::Activate(CONFIRM) | Action::Submit(ANSWER) => self.confirm(),
            Action::Activate(CANCEL) | Action::Dismiss(DIALOG | MENU) => {
                if self.remark.take().is_some() {
                } else if self.downloads.asked().is_some() {
                    self.stop_download();
                    self.focus(PAGE);
                } else if self.question().is_none() && self.panel.is_some() {
                    self.panel = None;
                    self.focus(PAGE);
                } else {
                    self.reply(Answer::Dismiss);
                }
            }
            Action::Activate(downloads::SAVE) => {
                if let Some(download) = &mut self.downloads.current {
                    let (engine, number) = download.number;
                    download.stage = downloads::Stage::Arriving;
                    self.tell_engine(engine, Command::Download(number, true));
                    self.focus(PAGE);
                }
            }
            Action::Activate(downloads::STOP) => self.stop_download(),
            Action::Activate(downloads::PLACE) => self.downloads.place(),
            Action::Activate(ZOOM) => self.set_zoom(None),
            Action::Activate(ASK_PASSWORD) => self.ask_password(),
            Action::Activate(id @ (PUT_USER | PUT_PASSWORD)) => self.put_password(id),
            Action::Activate(FORGET_PASSWORD) => {
                self.passwords.offer = None;
                self.focus(PAGE);
            }
            Action::Activate(FIND_CLOSE) => self.close_find(),
            Action::Activate(FIND_NEXT) | Action::Submit(FIND) => self.find_again(Step::Next),
            Action::Activate(FIND_PREVIOUS) => self.find_again(Step::Previous),
            Action::Edit(FIND, command) => {
                if let Some(find) = &mut self.tab.find {
                    let before = find.wanted();
                    find.text.apply(command);
                    if find.wanted() != before {
                        self.look_for(Step::Here);
                    }
                }
            }
            Action::Activate(REFUSE) => self.decide_notifications(false),
            Action::Activate(MUTE) => {
                self.reply(Answer::Dismiss);
                self.tab.is_muted = true;
            }
            Action::Activate(id) => {
                let mut kinds = (0..).zip(permits::KINDS);
                if let Some((_, (permit, ..))) = kinds.find(|(index, _)| id == PERMIT.item(*index))
                {
                    return self.switch_permit(permit);
                }
                let is_done = match self.tab.shown {
                    Shown::Settings => self.act_settings(id),
                    Shown::History => self.act_history(id),
                    _ => false,
                };
                if is_done {
                    return;
                }
                let mut tabs = self.order.iter();
                if let Some(number) = tabs.clone().find(|number| id == TAB.item(**number)) {
                    return self.select(*number);
                }
                if let Some(number) = tabs.find(|number| id == CLOSE_TAB.item(**number)) {
                    return self.close_tab(*number);
                }
                let count = self.choices.favorites().len();
                for index in 0..count {
                    let address = self.choices.favorites()[index].address.clone();
                    if id == FAVORITE.item(index as u32) {
                        return self.open_page(address);
                    }
                    if id == UNFAVORITE.item(index as u32) {
                        let result = self.choices.switch_favorite(&address, "");
                        return self.keep(result);
                    }
                }
                for (index, (name, ..)) in pages::LISTED.iter().enumerate() {
                    if id == LISTED.item(index as u32) {
                        return self.open_page(format!("{}{name}", pages::SITE));
                    }
                }
                let count = self.question().map_or(0, |asked| match &asked.question {
                    Question::Choice { choices, .. } => choices.len(),
                    _ => 0,
                });
                if let Some(index) = (0..count).find(|index| id == CHOICE.item(*index as u32)) {
                    self.choose(index);
                }
            }
            Action::Edit(ADDRESS, command) => {
                self.tab.is_editing |= !matches!(
                    command,
                    EditCommand::Move(_)
                        | EditCommand::Select(_)
                        | EditCommand::SelectWord(_)
                        | EditCommand::SelectAll
                );
                self.tab.address.apply(command);
            }
            Action::Submit(ADDRESS) => {
                let target = parse(self.tab.address.text(), self.choices.search().address);
                self.open(target);
            }
            Action::Edit(ANSWER, command) => {
                if let Some(asked) = self.tab.questions.front_mut() {
                    asked.value.apply(command);
                }
            }
            Action::Scroll(MENU, offset) => {
                if let Some(asked) = self.tab.questions.front_mut() {
                    asked.scroll = offset;
                }
            }
            _ => {}
        }
    }

    fn page(&mut self, event: PageEvent) {
        match event {
            PageEvent::Resized {
                width,
                height,
                scale,
            } => self.resize(width, height, scale),
            PageEvent::Focused(has_focus) => {
                if !has_focus {
                    self.release_keys();
                }
            }
            PageEvent::Moved(at) => self.send(Command::Move(point(at))),
            PageEvent::Left => self.send(Command::Leave),
            PageEvent::Pressed(pressed, at) => {
                if let Some(button) = button(pressed) {
                    self.tab.is_editing = false;
                    self.describe();
                    self.tab.address.apply(SHOW_SITE);
                    self.send(Command::Press(button, point(at)));
                }
            }
            PageEvent::Released(released, at) => match released {
                Pushed::Back => self.go_back(),
                Pushed::Forward => self.go_forward(),
                _ => {
                    if let Some(button) = button(released) {
                        self.send(Command::Release(button, point(at)));
                    }
                }
            },
            PageEvent::Scrolled { at, amount } => {
                // Per il motore i valori positivi portano verso l'inizio.
                let amount = Place {
                    x: -amount.x,
                    y: -amount.y,
                };
                self.send(Command::Scroll(point(at), point(amount)));
            }
            PageEvent::Key { key, is_pressed } => self.press_key(key, is_pressed),
            PageEvent::Text(letter) => {
                let key = Key::Character(letter);
                self.send(Command::KeyDown(key, Default::default()));
                self.send(Command::KeyUp(key, Default::default()));
            }
            PageEvent::Pasted(text) if text.is_empty() => {}
            PageEvent::Pasted(text) if text.len() > MAX_CLIPBOARD => {
                self.remark =
                    Some("Il testo negli appunti è troppo lungo per incollarlo in una pagina.");
            }
            PageEvent::Pasted(text) => self.send(Command::Paste(text)),
        }
    }

    fn page_cursor(&self) -> Cursor {
        match self.tab.cursor {
            _ if self.tab.is_coming() => Cursor::Wait,
            PageCursor::Arrow => Cursor::Arrow,
            PageCursor::Text => Cursor::Text,
            PageCursor::Hand => Cursor::Hand,
            PageCursor::Wait => Cursor::Wait,
            PageCursor::Forbidden => Cursor::Forbidden,
            PageCursor::ResizeHorizontal => Cursor::ResizeHorizontal,
            PageCursor::ResizeVertical => Cursor::ResizeVertical,
            PageCursor::ResizeFalling => Cursor::ResizeFalling,
            PageCursor::ResizeRising => Cursor::ResizeRising,
            PageCursor::Hidden => Cursor::Hidden,
        }
    }

    fn take_notification(&mut self) -> Option<Message> {
        self.notifications.pop_front()
    }

    fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        self.clipboard.take()
    }

    fn take_copied_text(&mut self) -> Option<String> {
        self.copied.take()
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(self.focus)
    }

    fn title(&self) -> Option<&str> {
        Some(&self.title)
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> bool {
        if shortcut.code == keys::ESCAPE && self.tab.is_editing {
            self.tab.is_editing = false;
            self.describe();
            return true;
        }
        self.command(shortcut)
    }

    fn pause(&self) -> Option<Duration> {
        let has_work = |one: &Running| match one.motor {
            Some(_) => one.has_more,
            None => one.failure.is_none() && self.largest.is_some(),
        };
        if self.all_engines().any(has_work) {
            Some(Duration::ZERO)
        } else {
            let has_motor = self.all_engines().any(|one| one.motor.is_some());
            (has_motor || self.history.has_changed()).then_some(CHECK)
        }
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        let keeper = self.downloads.keeper.iter();
        let motors = self.all_engines().filter_map(|one| one.motor.as_ref());
        let arrived = motors.map(|motor| motor.arrived());
        let vault = self.passwords.vault.iter();
        arrived
            .chain(keeper.filter_map(|keeper| keeper.handle()))
            .chain(vault.filter_map(|vault| vault.handle()))
            .collect()
    }

    fn work(&mut self) -> bool {
        if self.history.is_due() {
            self.save_history();
        }
        let mut has_changed = self.downloads.work();
        self.with_each_engine(|browser| has_changed |= browser.work_engine());
        self.board_own();
        self.prepare_engine();
        has_changed | self.follow_passwords()
    }
}

impl Browser {
    /// Legge i messaggi del motore corrente, o lo avvia. Vero se è cambiato qualcosa.
    fn work_engine(&mut self) -> bool {
        if self.engine.motor.is_none() {
            let Some(largest) = self.largest.filter(|_| self.engine.failure.is_none()) else {
                return false;
            };
            self.start_motor(largest);
            return true;
        }
        let number = self.engine.number;
        let mut has_changed = false;
        self.engine.has_more = false;
        self.hear();
        self.everywhere_here(|browser| has_changed |= browser.give_up());
        for _ in 0..MAX_EVENTS {
            // Un messaggio può aver portato altrove.
            self.board(number);
            let Some(motor) = &mut self.engine.motor else {
                break;
            };
            let result = match motor.next() {
                Ok(None)
                    if self.tabs().any(|tab| {
                        tab.engine == Some(number)
                            && tab
                                .opened
                                .is_some_and(|start| start.elapsed() > self.longest_load)
                    }) =>
                {
                    Err(Broken::Silent)
                }
                Ok(None) => return has_changed,
                Ok(Some(event)) => self.hear_event(event),
                Err(broken) => Err(broken),
            };
            has_changed = true;
            if let Err(broken) = result {
                self.board(number);
                self.lose(&broken);
            }
        }
        self.board(number);
        self.engine.has_more = self.engine.motor.is_some();
        has_changed
    }
}
