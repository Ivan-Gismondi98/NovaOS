//! Stato della finestra, e ciò che passa tra l'utente e il motore.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::mem;
use std::time::{Duration, Instant};

use nova_browser_network::{Reason, Report, Server};
use nova_engine_client::{
    Answer, Broken, Button, Command, Cursor as PageCursor, Event, Key, MAX_CLIPBOARD, MAX_PART,
    MAX_SIDE, Point, Question, SCALES, Size,
};
use nova_ui::core::{Action, Bitmap, EditCommand, Layer, Point as Place, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{
    Application, Button as Pushed, ClipboardRequest, Cursor, PageEvent, ScreenInfo, Shortcut,
    TransparencyCost,
};

use crate::address::{Target, is_possible, parse, server, shown};
use crate::keys;
use crate::pages;
use crate::view::{
    ADDRESS, ANSWER, BACK, CANCEL, CHOICE, CLEAR, CONFIRM, DIALOG, FORWARD, LISTED, MENU, MUTE,
    PAGE, RELOAD, REOPEN, RETRY, RETURN,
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
/// Messaggi del motore letti prima di tornare agli eventi della finestra.
const MAX_EVENTS: usize = 64;
/// Domande di una pagina prima di offrire di non riceverne altre.
const PATIENCE: u32 = 2;
/// Finché la finestra non comunica le proprie.
const GUESSED: Size = Size {
    width: 1000,
    height: 628,
};

/// Che cosa si vede sotto alla barra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    Start,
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
    /// Il motore non c'è più, o non è partito.
    Broken(&'static str),
    /// Il motore c'è, ma la pagina si è interrotta.
    Crashed,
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
    has_back: bool,
    has_forward: bool,
}

pub struct Browser {
    start: Start,
    motor: Option<Box<dyn Motor>>,
    /// Il motore ha detto di essere pronto.
    pub(crate) is_ready: bool,
    /// Restano messaggi da leggere, e nessuno avviserà di nuovo.
    has_more: bool,
    /// Perché il motore non c'è. Non se ne avvia un altro finché l'utente non vuole una pagina.
    failure: Option<&'static str>,
    /// Pagina da aprire appena il motore è pronto.
    waiting: Option<String>,
    pub(crate) shown: Shown,
    /// Che cosa si vedeva prima di un avviso.
    before: Shown,
    pub(crate) address: TextEdit,
    /// L'utente sta scrivendo un indirizzo, che la pagina non deve cambiare.
    is_editing: bool,
    pub(crate) page: Page,
    pub(crate) is_loading: bool,
    /// Quando il motore ha ricevuto l'ultima richiesta di una pagina, se non ne ha ancora mostrata una.
    opened: Option<Instant>,
    longest_load: Duration,
    /// Pagina di un sito in arrivo, e da quando.
    visit: Option<(String, Instant)>,
    longest_visit: Duration,
    /// L'utente ha interrotto la pagina in arrivo.
    is_stopped: bool,
    /// Server con cui questo motore ha avuto una connessione verificata, e quelli irraggiungibili.
    verified: HashSet<Server>,
    failures: HashMap<Server, Reason>,
    /// Momenti da scrivere nel registro: l'avvio del motore, finché non mostra una pagina.
    started: Option<Instant>,
    opened_first: Option<Instant>,
    /// Risorse a cui non si è ancora risposto.
    requests: HashSet<u32>,
    /// Lo schermo più grande: nessuna pagina lo supera. Assente finché non è noto.
    largest: Option<Size>,
    /// Spazio della pagina, e pixel per punto in percentuale.
    pub(crate) space: (Size, u16),
    cursor: PageCursor,
    held: Vec<Key>,
    questions: VecDeque<Asked>,
    /// Domande di questa pagina finora.
    asked: u32,
    is_muted: bool,
    /// Avviso del browser, da chiudere.
    pub(crate) remark: Option<&'static str>,
    copying: Option<Instant>,
    copied: Option<String>,
    clipboard: Option<ClipboardRequest>,
    focus: (u32, WidgetId),
    title: String,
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
            start,
            motor: None,
            is_ready: false,
            has_more: false,
            failure: None,
            waiting: None,
            shown: Shown::Start,
            before: Shown::Start,
            address: TextEdit::default(),
            is_editing: false,
            page: Page::default(),
            is_loading: false,
            opened: None,
            longest_load: LONGEST_LOAD,
            visit: None,
            longest_visit: LONGEST_VISIT,
            is_stopped: false,
            verified: HashSet::new(),
            failures: HashMap::new(),
            started: None,
            opened_first: None,
            requests: HashSet::new(),
            largest: None,
            space: (GUESSED, 100),
            cursor: PageCursor::Arrow,
            held: Vec::new(),
            questions: VecDeque::new(),
            asked: 0,
            is_muted: false,
            remark: None,
            copying: None,
            copied: None,
            clipboard: None,
            focus: (1, ADDRESS),
            title: crate::TITLE.into(),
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
        let address = &self.page.address;
        if self.shown != Shown::Page || self.waiting.is_some() || address.starts_with(pages::SITE) {
            return Safety::Unknown;
        }
        match server(address) {
            Some((server, true)) if self.verified.contains(&server) => Safety::Encrypted,
            Some((_, false)) => Safety::Plain,
            _ => Safety::Unknown,
        }
    }

    /// La domanda da mostrare, solo sopra alla sua pagina.
    pub(crate) fn question(&self) -> Option<&Asked> {
        self.questions.front().filter(|_| self.shown == Shown::Page)
    }

    pub(crate) fn can_mute(&self) -> bool {
        self.asked > PATIENCE
    }

    /// Le cartelle della cronologia sono del motore. Prima della sua prima pagina c'è quella iniziale.
    pub(crate) fn can_go_back(&self) -> bool {
        self.shown != Shown::Start
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        match self.shown {
            Shown::Start => !self.page.address.is_empty() && self.failure.is_none(),
            Shown::Page => self.page.has_forward,
            Shown::Notice(_) => false,
        }
    }

    fn focus(&mut self, id: WidgetId) {
        self.focus = (self.focus.0.wrapping_add(1), id);
    }

    /// Porta la barra e il titolo a ciò che si vede.
    fn describe(&mut self) {
        let text = match &self.shown {
            Shown::Start => String::new(),
            Shown::Notice(Notice::Missing(address) | Notice::Lost(address, _)) => shown(address),
            _ => shown(self.waiting.as_deref().unwrap_or(&self.page.address)),
        };
        if !self.is_editing && self.address.text() != text {
            // Chi l'ha scelto tutto sta per scriverne un altro: il nuovo testo non deve restargli davanti.
            let is_chosen =
                self.focus.1 == ADDRESS && self.address.selected() == self.address.text();
            self.address = TextEdit::with_text(text);
            if is_chosen {
                self.address.apply(EditCommand::SelectAll);
            }
        }
        self.title = match &self.shown {
            Shown::Page if !self.page.title.is_empty() => {
                format!("{} - {}", self.page.title, crate::TITLE)
            }
            _ => crate::TITLE.into(),
        };
    }

    fn show(&mut self, shown: Shown) {
        self.is_editing = false;
        if matches!(shown, Shown::Notice(_)) {
            if !matches!(self.shown, Shown::Notice(_)) {
                self.before = mem::replace(&mut self.shown, shown);
            } else {
                self.shown = shown;
            }
            self.focus(match self.shown {
                Shown::Notice(Notice::Broken(_) | Notice::Crashed) => REOPEN,
                Shown::Notice(Notice::Lost(..)) => RETRY,
                _ => RETURN,
            });
        } else {
            self.focus(if shown == Shown::Page { PAGE } else { ADDRESS });
            self.shown = shown;
        }
        self.describe();
    }

    fn open(&mut self, target: Target) {
        match target {
            Target::Start => self.show(Shown::Start),
            Target::Page(address) => self.open_page(address),
        }
    }

    fn open_page(&mut self, address: String) {
        self.forget_questions();
        self.is_loading = true;
        self.visit = None;
        self.is_stopped = false;
        if self.is_ready {
            self.load(Command::Open(address.clone()));
        }
        // L'utente vuole una pagina: vale la pena di riprovare con un altro motore.
        self.failure = None;
        self.waiting = Some(address);
        self.show(Shown::Page);
    }

    /// Risponde a tutte le domande come chi chiude senza scegliere.
    fn forget_questions(&mut self) {
        for asked in mem::take(&mut self.questions) {
            self.send(Command::Answer(asked.number, Answer::Dismiss));
        }
        (self.asked, self.is_muted) = (0, false);
    }

    fn go_back(&mut self) {
        match &self.shown {
            Shown::Start => {}
            Shown::Notice(_) => self.leave_notice(),
            Shown::Page if self.page.has_back => {
                self.forget_questions();
                self.load(Command::Back);
            }
            Shown::Page => self.show(Shown::Start),
        }
    }

    fn go_forward(&mut self) {
        match self.shown {
            _ if !self.can_go_forward() => {}
            Shown::Start => self.show(Shown::Page),
            _ => {
                self.forget_questions();
                self.load(Command::Forward);
            }
        }
    }

    fn leave_notice(&mut self) {
        // Per il motore quella non arrivata è comunque una pagina, e prima ce n'è un'altra.
        if let Shown::Notice(Notice::Lost(address, _)) = &self.shown
            && *address == self.page.address
            && self.page.has_back
        {
            self.before = Shown::Start;
            self.load(Command::Back);
            return self.show(Shown::Page);
        }
        if let Shown::Notice(Notice::Lost(address, _)) = &self.shown
            && *address == self.page.address
        {
            self.before = Shown::Start;
        }
        let before = mem::replace(&mut self.before, Shown::Start);
        // Senza motore la pagina di prima non c'è più.
        self.show(if before == Shown::Page && self.page.picture.is_none() {
            Shown::Start
        } else {
            before
        });
    }

    fn reload(&mut self) {
        if self.shown != Shown::Page {
            return;
        }
        if self.is_loading {
            self.is_loading = false;
            // Il motore può non aver ancora cominciato: la fermerà appena la chiede.
            self.is_stopped =
                self.opened.take().is_some() || self.visit.is_some() || self.waiting.is_some();
            if let Some(motor) = &mut self.motor {
                motor.stop();
            }
            for request in mem::take(&mut self.requests) {
                self.send(Command::Refuse(request));
            }
        } else {
            self.forget_questions();
            self.is_loading = true;
            self.load(Command::Reload);
        }
    }

    /// Elimina cookie e dati dei siti, che vivono solo nel motore: ne parte un altro.
    fn clear(&mut self) {
        self.show(Shown::Start);
        self.fail("");
        self.failure = None;
        self.waiting = None;
        self.page = Page::default();
        self.before = Shown::Start;
        self.describe();
        self.remark = Some(
            "I cookie e gli altri dati dei siti sono stati cancellati, e ogni pagina è stata chiusa.",
        );
    }

    /// Dopo un'interruzione, con un altro motore se serve.
    fn reopen(&mut self) {
        let address = self
            .waiting
            .take()
            .unwrap_or_else(|| self.page.address.clone());
        if address.is_empty() {
            self.failure = None;
            self.show(Shown::Start);
        } else {
            self.open_page(address);
        }
    }

    /// Chiede una pagina, che deve arrivare entro [`PATIENCE_FOR_PAGE`].
    fn load(&mut self, command: Command) {
        self.opened = Some(Instant::now());
        self.is_stopped = false;
        self.failures.clear();
        if self.started.is_some() {
            self.opened_first = self.opened;
        }
        self.send(command);
    }

    /// Un motore che non accetta un comando è finito.
    fn send(&mut self, command: Command) {
        if let Some(Err(broken)) = self.motor.as_mut().map(|motor| motor.send(command)) {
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
        self.motor = None;
        self.is_ready = false;
        self.is_loading = false;
        self.failure = Some(reason);
        self.opened = None;
        self.visit = None;
        self.is_stopped = false;
        self.verified.clear();
        self.failures.clear();
        self.requests.clear();
        self.questions.clear();
        self.held.clear();
        self.page.picture = None;
        (self.page.has_back, self.page.has_forward) = (false, false);
        self.cursor = PageCursor::Arrow;
        // La pagina iniziale non ha bisogno del motore.
        if self.shown == Shown::Page {
            self.show(Shown::Notice(Notice::Broken(reason)));
        }
    }

    fn start_motor(&mut self, largest: Size) {
        let (size, scale) = self.space;
        match (self.start)(limited(size, largest), largest) {
            Ok(motor) => {
                self.motor = Some(motor);
                self.started = Some(Instant::now());
                self.send(Command::Scale(scale));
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
        while let Some(report) = self.motor.as_mut().and_then(|motor| motor.report()) {
            match report {
                Report::Verified(server) => {
                    self.verified.insert(server);
                    self.stop_again();
                }
                Report::Failed(server, reason) => {
                    eprintln!("nessuna connessione: {reason:?}");
                    self.failures.insert(server, reason);
                }
            }
        }
    }

    /// Una pagina già interrotta può aprire connessioni che allora non c'erano.
    fn stop_again(&mut self) {
        if self.is_stopped
            && self.visit.is_some()
            && let Some(motor) = &mut self.motor
        {
            motor.stop();
        }
    }

    /// Mostra perché una pagina non è arrivata.
    fn miss(&mut self, address: String) {
        // Prima ne può essere stata chiesta un'altra.
        if self
            .visit
            .take_if(|(visited, _)| *visited == address)
            .is_none()
        {
            return;
        }
        self.is_loading = false;
        self.waiting = None;
        self.opened = None;
        let failure = server(&address).and_then(|(server, _)| self.failures.remove(&server));
        let cause = match failure {
            _ if mem::take(&mut self.is_stopped) => Cause::Stopped,
            Some(reason) => Cause::Network(reason),
            None => Cause::Broken,
        };
        if self.shown == Shown::Page {
            self.show(Shown::Notice(Notice::Lost(address, cause)));
        }
    }

    fn receive(&mut self, event: Event) -> Result<(), Broken> {
        match event {
            Event::Visit(address) => {
                if server(&address).is_none() {
                    return Err(Broken::Format);
                }
                // Interrotta prima ancora di cominciare.
                self.is_stopped &= self.visit.is_none();
                self.is_loading = !self.is_stopped;
                // Il motore ha fatto la sua parte: ora si attende il sito.
                self.opened = None;
                self.visit = Some((address, Instant::now()));
                self.stop_again();
            }
            Event::Failed(address) => {
                self.hear();
                self.miss(address);
            }
            // Resta a chi ha la rete.
            Event::Link(..) => {}
            Event::Ready => {
                self.is_ready = true;
                if let Some(start) = self.started {
                    println!("Motore pronto in {:?}", start.elapsed());
                }
                if let Some(address) = self.waiting.clone() {
                    self.load(Command::Open(address));
                }
            }
            Event::Image(size) => {
                let mut pixels = Vec::new();
                if let Some(motor) = &mut self.motor {
                    motor.take_image(size, &mut pixels)?;
                }
                // Una pagina non è trasparente, e i componenti contano su valori coerenti.
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
                // Prima della pagina voluta può arrivare quella vuota da cui parte il motore.
                if !self.page.address.is_empty() {
                    // Le prime immagini possono essere ancora vuote: il titolo arriva quando la pagina ha un contenuto.
                    if !self.page.title.is_empty()
                        && self.started.take().is_some()
                        && let Some(start) = self.opened_first
                    {
                        println!("Prima pagina in {:?}", start.elapsed());
                    }
                    self.page.picture = Bitmap::new(size.width, size.height, pixels);
                }
            }
            Event::Title(title) => {
                self.page.title = plain(&title);
                self.describe();
            }
            Event::Address {
                address,
                has_back,
                has_forward,
            } => {
                // La pagina vuota da cui parte ogni motore.
                if address == "about:blank" && self.waiting.is_some() {
                    return Ok(());
                }
                if !is_possible(&address) {
                    return Err(Broken::Format);
                }
                if address != self.page.address {
                    // Il motore manda subito dopo quello della nuova pagina.
                    self.page.title.clear();
                    (self.asked, self.is_muted) = (0, false);
                }
                self.waiting = None;
                self.opened = None;
                self.hear();
                // Se arriva un'altra parte della cronologia, la pagina attesa è ancora in arrivo.
                self.visit.take_if(|(visited, _)| *visited == address);
                self.is_stopped &= self.visit.is_some();
                self.failures.clear();
                self.page.address = address;
                self.page.has_back = has_back;
                self.page.has_forward = has_forward;
                self.describe();
            }
            Event::Loading => self.is_loading = !self.is_stopped,
            Event::Loaded if self.waiting.is_none() => {
                self.is_loading = false;
                self.is_stopped &= self.visit.is_some();
                self.opened = None;
            }
            Event::Loaded => {}
            Event::Cursor(cursor) => self.cursor = cursor,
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
            Event::Withdraw(number) => self.questions.retain(|asked| asked.number != number),
            Event::Request {
                request,
                is_page,
                method,
                address,
                ..
            } => self.answer(request, is_page, &method, address),
            Event::Cancel(request) => {
                self.requests.remove(&request);
            }
            Event::Crashed(reason) => {
                eprintln!("pagina interrotta: {reason}");
                self.is_loading = false;
                self.opened = None;
                if self.shown == Shown::Page {
                    self.show(Shown::Notice(Notice::Crashed));
                }
            }
            // Resta al collegamento con il motore.
            Event::Alive(_) => {}
        }
        Ok(())
    }

    fn ask(&mut self, number: u32, question: Question) {
        if self.is_muted {
            return self.send(Command::Answer(number, Answer::Dismiss));
        }
        // I menu li apre l'utente.
        if !matches!(question, Question::Choice { .. }) {
            self.asked += 1;
        }
        let value = match &question {
            Question::Text { value, .. } => TextEdit::with_text(plain(value)),
            _ => TextEdit::default(),
        };
        self.questions.push_back(Asked {
            number,
            question,
            value,
            scroll: 0.0,
        });
    }

    fn reply(&mut self, answer: Answer) {
        if let Some(asked) = self.questions.pop_front() {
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
                self.is_loading = false;
                self.waiting = None;
                self.opened = None;
                if self.shown == Shown::Page {
                    self.show(Shown::Notice(Notice::Missing(address)));
                }
            }
            return;
        };
        if is_page {
            self.is_loading = true;
        }
        self.requests.insert(request);
        self.send(Command::Respond {
            request,
            status: 200,
            headers: vec![("content-type".into(), kind.into())],
        });
        for part in content.chunks(MAX_PART) {
            self.send(Command::Part(request, part.to_vec()));
        }
        self.send(Command::Complete(request));
        self.requests.remove(&request);
    }

    /// Combinazioni del browser, dalla pagina e dalla barra. Falso se non lo è.
    fn command(&mut self, Shortcut { code, modifiers }: Shortcut) -> bool {
        let is_plain = !modifiers.control && !modifiers.alt && !modifiers.shift;
        let is_control = modifiers.control && !modifiers.alt && !modifiers.shift;
        let is_alt = modifiers.alt && !modifiers.control && !modifiers.shift;
        match code {
            keys::L if is_control => self.edit_address(),
            keys::F6 if is_plain => self.edit_address(),
            keys::R if is_control && !self.is_loading => self.reload(),
            keys::F5 if is_plain && !self.is_loading => self.reload(),
            keys::ESCAPE if is_plain && self.is_loading => self.reload(),
            keys::LEFT if is_alt => self.go_back(),
            keys::RIGHT if is_alt => self.go_forward(),
            _ => return false,
        }
        true
    }

    fn edit_address(&mut self) {
        self.address.apply(EditCommand::SelectAll);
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
            self.send(Command::Scale(percent));
        }
        if size != old_size {
            self.send(Command::Resize(limited(size, largest)));
        }
    }

    /// Sceglie una voce del menu della pagina. Se se ne possono scegliere più di una, il menu resta aperto.
    fn choose(&mut self, index: usize) {
        let Some(asked) = self.questions.front_mut() else {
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

    fn confirm(&mut self) {
        if self.remark.take().is_some() {
            return;
        }
        let Some(asked) = self.questions.front() else {
            return;
        };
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

/// La dimensione più vicina che sta nella memoria delle immagini.
fn limited(size: Size, largest: Size) -> Size {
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

    fn screens_changed(&mut self, screens: &[ScreenInfo], _: TransparencyCost) {
        // La memoria delle immagini non cambia più, finché vive il motore.
        if self.largest.is_none() {
            let side = |length: fn(&ScreenInfo) -> u32, least: u16| {
                let longest = screens.iter().map(length).max().unwrap_or(0);
                longest.clamp(least.into(), MAX_SIDE.into()) as u16
            };
            self.largest = Some(Size {
                width: side(|screen| screen.size.width(), GUESSED.width),
                height: side(|screen| screen.size.height(), GUESSED.height),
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
                if let Shown::Notice(Notice::Lost(address, _)) = &self.shown {
                    self.open_page(address.clone());
                }
            }
            Action::Activate(CLEAR) => self.clear(),
            Action::Activate(CONFIRM) | Action::Submit(ANSWER) => self.confirm(),
            Action::Activate(CANCEL) | Action::Dismiss(DIALOG | MENU) => {
                if self.remark.take().is_none() {
                    self.reply(Answer::Dismiss);
                }
            }
            Action::Activate(MUTE) => {
                self.reply(Answer::Dismiss);
                self.is_muted = true;
            }
            Action::Activate(id) => {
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
                self.is_editing |= !matches!(
                    command,
                    EditCommand::Move(_)
                        | EditCommand::Select(_)
                        | EditCommand::SelectWord(_)
                        | EditCommand::SelectAll
                );
                self.address.apply(command);
            }
            Action::Submit(ADDRESS) => {
                let target = parse(self.address.text());
                self.open(target);
            }
            Action::Edit(ANSWER, command) => {
                if let Some(asked) = self.questions.front_mut() {
                    asked.value.apply(command);
                }
            }
            Action::Scroll(MENU, offset) => {
                if let Some(asked) = self.questions.front_mut() {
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
                    for key in mem::take(&mut self.held) {
                        self.send(Command::KeyUp(key, Default::default()));
                    }
                }
            }
            PageEvent::Moved(at) => self.send(Command::Move(point(at))),
            PageEvent::Left => self.send(Command::Leave),
            PageEvent::Pressed(pressed, at) => {
                if let Some(button) = button(pressed) {
                    self.is_editing = false;
                    self.describe();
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
        match self.cursor {
            _ if self.page.picture.is_none() => Cursor::Wait,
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
        if shortcut.code == keys::ESCAPE && self.is_editing {
            self.is_editing = false;
            self.describe();
            return true;
        }
        self.command(shortcut)
    }

    fn pause(&self) -> Option<Duration> {
        match (&self.motor, self.largest) {
            (Some(_), _) if self.has_more => Some(Duration::ZERO),
            (Some(_), _) => Some(CHECK),
            (None, Some(_)) if self.failure.is_none() => Some(Duration::ZERO),
            _ => None,
        }
    }

    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        self.motor.iter().map(|motor| motor.arrived()).collect()
    }

    fn work(&mut self) -> bool {
        if self.motor.is_none()
            && self.failure.is_none()
            && let Some(largest) = self.largest
        {
            self.start_motor(largest);
            return true;
        }
        let mut has_changed = false;
        self.has_more = false;
        self.hear();
        if let Some((address, _)) = self
            .visit
            .take_if(|(_, start)| start.elapsed() > self.longest_visit)
        {
            if let Some((server, _)) = server(&address) {
                self.failures.insert(server, Reason::Silent);
            }
            if let Some(motor) = &mut self.motor {
                motor.stop();
            }
            self.visit = Some((address.clone(), Instant::now()));
            self.miss(address);
            has_changed = true;
        }
        for _ in 0..MAX_EVENTS {
            let Some(motor) = &mut self.motor else {
                break;
            };
            let result = match motor.next() {
                Ok(None)
                    if self
                        .opened
                        .is_some_and(|start| start.elapsed() > self.longest_load) =>
                {
                    Err(Broken::Silent)
                }
                Ok(None) => return has_changed,
                Ok(Some(event)) => self.receive(event),
                Err(broken) => Err(broken),
            };
            has_changed = true;
            if let Err(broken) = result {
                self.lose(&broken);
            }
        }
        self.has_more = self.motor.is_some();
        has_changed
    }
}
