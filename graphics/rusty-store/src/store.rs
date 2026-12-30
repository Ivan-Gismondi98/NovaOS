//! Stato della finestra.

use std::time::Duration;

use nova_app_manifest::Kind;
use nova_package_protocol::{Application as Installed, Refusal};
use nova_repository::{Entry, Index};
use nova_ui::core::{Action, EditCommand, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, Cargo, Load};

use crate::archive::{Archive, MAX_ARCHIVES, WrongField};
use crate::text;
use crate::view::{
    ADD, ADDRESS, ARCHIVES, BACK, CONFIRM, FORGET, KEY, LIST, OFFER, PASSWORD, RELOAD, SEARCH,
    STOP, UPDATE_ALL,
};

pub const TITLE: &str = "RustyStore";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (760, 620);
pub const MINIMUM: (u32, u32) = (480, 400);

/// Tra uno sguardo e l'altro mentre si scarica.
const FOLLOW: Duration = Duration::from_millis(200);
/// Installazioni in corso nello stesso momento. Le altre attendono. Il servizio dei pacchetti ha un posto in più, per le
/// Impostazioni.
const MAX_RUNNING: usize = 4;
/// Byte di un campo.
const MAX_FIELD: usize = 256;

/// Pacchetto da scaricare e installare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// Indirizzo dell'archivio.
    pub address: String,
    pub entry: Entry,
}

/// Perché un'installazione si è fermata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// La password non è quella dell'utente.
    Password,
    /// Troppi tentativi: riprovare dopo questi secondi.
    Blocked(u32),
    /// L'utente non è un amministratore.
    NotAdministrator,
    /// Il pacchetto non arriva, o non è quello descritto dall'archivio.
    Download(String),
    /// Il servizio dei pacchetti l'ha rifiutato.
    Refused(Refusal),
    Stopped,
    Unavailable,
}

/// Novità su un'installazione.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Risposta a [`Services::authorize`].
    Authorized(Result<(), Failure>),
    /// In caso di errore, quanti pacchetti sono già installati.
    Ended(Result<(), (usize, Failure)>),
}

/// Ciò che la finestra chiede al sistema. Nessuna richiesta attende la rete.
pub trait Services {
    fn archives(&mut self) -> Vec<Archive>;

    /// Falso se non si riesce a scrivere.
    fn save_archives(&mut self, archives: &[Archive]) -> bool;

    /// Applicazioni installate, o `None` se il servizio non risponde.
    fn installed(&mut self) -> Option<Vec<Installed>>;

    fn is_administrator(&mut self) -> bool;

    /// Comincia a scaricare l'elenco di un archivio. `id` torna con la risposta.
    fn fetch(&mut self, id: u32, archive: &Archive);

    /// Un elenco arrivato, o la spiegazione per l'utente.
    fn fetched(&mut self) -> Option<(u32, Result<Index, String>)>;

    /// Se per installare serve la password. Un amministratore può farne a meno, dalle Impostazioni.
    fn asks_password(&mut self) -> bool;

    /// Chiede il permesso di installare, con la password se serve. `id` torna con ogni [`Event`].
    fn authorize(&mut self, id: u32, password: Option<&str>);

    /// Comincia a installare i pacchetti, nell'ordine. Usa il permesso di questa installazione o quello di una appena
    /// finita. Falso se non ce n'è uno.
    fn install(&mut self, id: u32, jobs: Vec<Job>) -> bool;

    fn event(&mut self) -> Option<(u32, Event)>;

    /// Pacchetto a cui è arrivata un'installazione, dal primo, e i suoi byte già arrivati.
    fn progress(&self, id: u32) -> (usize, u64);

    /// Ferma un'installazione prima del prossimo pezzo.
    fn stop(&mut self, id: u32);
}

#[derive(Debug)]
pub(crate) enum Contents {
    Loading,
    Ready(Index),
    Failed(String),
}

#[derive(Debug)]
pub(crate) struct Source {
    pub(crate) id: u32,
    pub(crate) archive: Archive,
    pub(crate) contents: Contents,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    Home,
    /// Un'applicazione di un archivio.
    Details {
        source: u32,
        name: String,
    },
    /// Tutti gli aggiornamenti.
    Updates,
    Archives,
}

/// Qualcosa che l'utente ha chiesto di installare, con ciò che gli serve.
#[derive(Debug)]
pub(crate) struct Task {
    pub(crate) id: u32,
    pub(crate) title: String,
    pub(crate) jobs: Vec<Job>,
    pub(crate) is_running: bool,
    /// Pacchetto a cui si è arrivati, e i suoi byte.
    pub(crate) progress: (usize, u64),
}

impl Task {
    fn includes(&self, name: &str) -> bool {
        let mut jobs = self.jobs.iter();
        jobs.any(|job| job.entry.manifest.name == name)
    }

    /// Serve lo stesso pacchetto a entrambe.
    fn overlaps(&self, other: &Self) -> bool {
        let mut jobs = self.jobs.iter();
        jobs.any(|job| other.includes(&job.entry.manifest.name))
    }

    /// Byte arrivati e da scaricare in tutto.
    pub(crate) fn bytes(&self) -> (u64, u64) {
        let length = |jobs: &[Job]| jobs.iter().map(|job| job.entry.length).sum::<u64>();
        let (current, received) = self.progress;
        let total = length(&self.jobs);
        let before = length(&self.jobs[..current.min(self.jobs.len())]);
        ((before + received).min(total), total)
    }
}

/// Rapporto tra un'applicazione offerta e ciò che è installato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    New,
    Installed,
    /// Sostituisce questa versione.
    Update(nova_app_manifest::Version),
    /// C'è già un'applicazione con questo nome, di un altro autore.
    Foreign,
}

/// Un'applicazione di un archivio.
#[derive(Clone, Copy)]
pub(crate) struct Offer<'a> {
    pub(crate) source: &'a Source,
    pub(crate) entry: &'a Entry,
    pub(crate) status: Status,
}

/// La finestra.
pub struct Store {
    pub(crate) services: Box<dyn Services>,
    pub(crate) sources: Vec<Source>,
    /// Assenti se il servizio dei pacchetti non risponde.
    pub(crate) installed: Option<Vec<Installed>>,
    pub(crate) is_administrator: bool,
    pub(crate) screen: Screen,
    /// Archivio da aggiungere, se il suo elenco è valido.
    pub(crate) adding: Option<(u32, Archive)>,
    last_id: u32,
    pub(crate) asks_password: bool,
    /// Attende il permesso, chiesto da questa schermata.
    pub(crate) asking: Option<(Task, Screen)>,
    /// Installazioni in corso e in attesa, nell'ordine in cui sono state chieste.
    pub(crate) tasks: Vec<Task>,
    /// Com'è finita ognuna, finché l'utente non l'ha letto nella schermata iniziale.
    pub(crate) results: Vec<String>,
    pub(crate) search: TextEdit,
    pub(crate) address: TextEdit,
    pub(crate) key: TextEdit,
    pub(crate) password: TextEdit,
    /// Campo errato, con il motivo.
    pub(crate) error: Option<(WidgetId, String)>,
    /// Che cosa è appena successo.
    pub(crate) message: Option<String>,
    pub(crate) scroll: f32,
}

impl Store {
    #[must_use]
    pub fn new(mut services: Box<dyn Services>) -> Self {
        let archives = services.archives();
        let mut store = Self {
            installed: services.installed(),
            is_administrator: services.is_administrator(),
            services,
            sources: Vec::new(),
            screen: Screen::Home,
            adding: None,
            last_id: 0,
            asks_password: true,
            asking: None,
            tasks: Vec::new(),
            results: Vec::new(),
            search: TextEdit::default(),
            address: TextEdit::default(),
            key: TextEdit::default(),
            password: TextEdit::secret(),
            error: None,
            message: None,
            scroll: 0.0,
        };
        for archive in archives {
            let id = store.next_id();
            store.services.fetch(id, &archive);
            store.sources.push(Source {
                id,
                archive,
                contents: Contents::Loading,
            });
        }
        store
    }

    fn next_id(&mut self) -> u32 {
        self.last_id += 1;
        self.last_id
    }

    pub(crate) fn installed(&self) -> &[Installed] {
        self.installed.as_deref().unwrap_or_default()
    }

    fn status(&self, entry: &Entry) -> Status {
        let mut installed = self.installed().iter();
        let Some(old) = installed.find(|old| old.name == entry.manifest.name) else {
            return Status::New;
        };
        let is_successor = |key| nova_package::is_successor(&entry.manifest, &entry.key, &key);
        if old
            .key
            .is_none_or(|key| key != entry.key && !is_successor(key))
        {
            Status::Foreign
        } else if old.version < entry.manifest.version {
            Status::Update(old.version)
        } else {
            Status::Installed
        }
    }

    /// Tutte le applicazioni degli archivi letti, sempre nello stesso ordine.
    pub(crate) fn offers(&self) -> Vec<Offer<'_>> {
        let sources = self.sources.iter();
        let indexes = sources.filter_map(|source| match &source.contents {
            Contents::Ready(index) => Some((source, index)),
            _ => None,
        });
        indexes
            .flat_map(|(source, index)| index.entries.iter().map(move |entry| (source, entry)))
            .map(|(source, entry)| Offer {
                source,
                entry,
                status: self.status(entry),
            })
            .collect()
    }

    pub(crate) fn offer(&self, source: u32, name: &str) -> Option<Offer<'_>> {
        let mut offers = self.offers().into_iter();
        offers.find(|offer| offer.source.id == source && offer.entry.manifest.name == name)
    }

    /// Che cosa scaricare per avere un'applicazione, comprese quelle che le servono.
    pub(crate) fn plan(&self, offer: &Offer<'_>) -> Result<Vec<Job>, String> {
        let Contents::Ready(index) = &offer.source.contents else {
            return Ok(Vec::new());
        };
        let known: Vec<_> = self
            .installed()
            .iter()
            .map(|installed| nova_repository::Installed {
                name: installed.name.clone(),
                version: installed.version,
                key: installed.key,
            })
            .collect();
        let plan = index.plan(&known, &offer.entry.manifest.name);
        let jobs = plan.map_err(|error| text::explain_plan(&error))?;
        let address = &offer.source.archive.address;
        let job = |entry: &Entry| Job {
            address: address.clone(),
            entry: entry.clone(),
        };
        Ok(jobs.into_iter().map(job).collect())
    }

    /// Aggiornamenti che si possono installare. Se più archivi hanno la stessa applicazione conta la versione più recente.
    pub(crate) fn updates(&self) -> Vec<Offer<'_>> {
        let mut updates: Vec<Offer<'_>> = Vec::new();
        for offer in self.offers() {
            let manifest = &offer.entry.manifest;
            if !matches!(offer.status, Status::Update(_))
                || self.task(&manifest.name).is_some()
                || self.plan(&offer).is_err()
            {
                continue;
            }
            let mut same = updates.iter_mut();
            match same.find(|known| known.entry.manifest.name == manifest.name) {
                Some(known) if known.entry.manifest.version < manifest.version => *known = offer,
                Some(_) => {}
                None => updates.push(offer),
            }
        }
        updates
    }

    /// Pacchetti della schermata da confermare.
    pub(crate) fn wanted(&self) -> Result<Vec<Job>, String> {
        let offers = match &self.screen {
            Screen::Details { source, name } => self.offer(*source, name).into_iter().collect(),
            Screen::Updates => self.updates(),
            _ => Vec::new(),
        };
        let mut wanted: Vec<Job> = Vec::new();
        for offer in offers {
            for job in self.plan(&offer)? {
                let name = &job.entry.manifest.name;
                if wanted
                    .iter()
                    .all(|known| known.entry.manifest.name != *name)
                {
                    wanted.push(job);
                }
            }
        }
        Ok(wanted)
    }

    /// L'installazione che comprende questa applicazione.
    pub(crate) fn task(&self, name: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.includes(name))
    }

    fn show(&mut self, screen: Screen) {
        if self.screen == Screen::Home && screen != Screen::Home {
            self.results.clear();
        }
        if self.is_administrator && matches!(screen, Screen::Details { .. } | Screen::Updates) {
            // Può essere cambiato nelle Impostazioni.
            self.asks_password = self.services.asks_password();
        }
        self.screen = screen;
        self.password = TextEdit::secret();
        self.error = None;
        self.message = None;
        self.scroll = 0.0;
    }

    fn install(&mut self) {
        let Ok(jobs) = self.wanted() else {
            return;
        };
        if jobs.is_empty() || !self.is_administrator || self.asking.is_some() {
            return;
        }
        let password = self.password.text().to_owned();
        if self.asks_password && password.is_empty() {
            self.error = Some((PASSWORD, "Scrivi la tua password".into()));
            return;
        }
        let title = match (&self.screen, jobs.as_slice()) {
            (Screen::Details { source, name }, _) => {
                let offer = self.offer(*source, name);
                offer.map_or(String::new(), |offer| offer.entry.manifest.title.clone())
            }
            (_, [job]) => job.entry.manifest.title.clone(),
            _ => "Aggiornamenti".into(),
        };
        let task = Task {
            id: self.next_id(),
            title,
            jobs,
            is_running: false,
            progress: (0, 0),
        };
        self.error = None;
        self.message = None;
        let password = self.asks_password.then_some(password.as_str());
        self.services.authorize(task.id, password);
        self.asking = Some((task, self.screen.clone()));
    }

    fn authorized(&mut self, id: u32, result: Result<(), Failure>) {
        let Some((task, screen)) = self.asking.take_if(|(task, _)| task.id == id) else {
            return;
        };
        let is_here = self.screen == screen;
        let Err(failure) = result else {
            self.tasks.push(task);
            if is_here {
                self.show(Screen::Home);
            }
            self.start();
            return;
        };
        let problem = text::explain(&failure, &task.title);
        if !is_here {
            self.results.push(problem);
        } else if matches!(failure, Failure::Password | Failure::Blocked(_)) {
            self.password = TextEdit::secret();
            self.error = Some((
                PASSWORD,
                if self.asks_password {
                    problem
                } else {
                    // Nel frattempo è cambiata la scelta nelle Impostazioni.
                    "Serve la tua password".into()
                },
            ));
            self.asks_password = true;
        } else {
            self.message = Some(problem);
        }
    }

    /// Comincia ciò che può cominciare. Chi ha bisogno di un pacchetto già in arrivo attende che sia installato.
    fn start(&mut self) {
        for index in 0..self.tasks.len() {
            let running = self.tasks.iter().filter(|task| task.is_running).count();
            if running >= MAX_RUNNING {
                break;
            }
            let (before, rest) = self.tasks.split_at(index);
            let task = &rest[0];
            if task.is_running || before.iter().any(|other| other.overlaps(task)) {
                continue;
            }
            // Può averne installati un'altra.
            let installed = self.installed();
            let is_missing = |job: &Job| {
                let manifest = &job.entry.manifest;
                !installed.iter().any(|known| {
                    known.name == manifest.name
                        && known.version >= manifest.version
                        && known.key == Some(job.entry.key)
                })
            };
            let jobs: Vec<_> = task
                .jobs
                .iter()
                .filter(|job| is_missing(job))
                .cloned()
                .collect();
            let id = task.id;
            if self.services.install(id, jobs.clone()) {
                let task = &mut self.tasks[index];
                task.jobs = jobs;
                task.is_running = true;
            }
        }
        if self.tasks.iter().all(|task| !task.is_running) {
            // Nessuna finirà lasciando il suo permesso alle altre.
            for task in std::mem::take(&mut self.tasks) {
                let failure = Failure::Refused(Refusal::Denied);
                self.results.push(text::explain(&failure, &task.title));
            }
        }
    }

    fn end(&mut self, id: u32, result: Result<(), (usize, Failure)>) {
        let mut tasks = self.tasks.iter();
        let Some(index) = tasks.position(|task| task.id == id) else {
            return;
        };
        let task = self.tasks.remove(index);
        self.installed = self.services.installed();
        let (count, problem) = match &result {
            Ok(()) => (task.jobs.len(), None),
            Err((count, failure)) => {
                let job = task.jobs.get(*count);
                let title = job.map_or(&task.title, |job| &job.entry.manifest.title);
                (*count, Some(text::explain(failure, title)))
            }
        };
        let done = text::done(&task.jobs[..count.min(task.jobs.len())]);
        let texts: Vec<_> = done.into_iter().chain(problem).collect();
        self.results.push(texts.join(" "));
        self.start();
    }

    fn add(&mut self) {
        if self.adding.is_some() {
            return;
        }
        self.message = None;
        let archive = match Archive::parse(self.address.text(), self.key.text()) {
            Ok(archive) => archive,
            Err(WrongField::Address) => {
                let problem = "Serve un indirizzo che comincia con https:// o http://, come https://esempio.it/app";
                self.error = Some((ADDRESS, problem.into()));
                return;
            }
            Err(WrongField::Key) => {
                let problem = "Una chiave ha 64 cifre, da 0 a 9 e da a ad f";
                self.error = Some((KEY, problem.into()));
                return;
            }
        };
        let is_same = |source: &Source| source.archive.key == archive.key;
        if self.sources.iter().any(is_same) {
            self.error = Some((KEY, "Questo archivio c'è già".into()));
            return;
        }
        if self.sources.len() >= MAX_ARCHIVES {
            self.error = Some((KEY, format!("Puoi avere fino a {MAX_ARCHIVES} archivi")));
            return;
        }
        self.error = None;
        let id = self.next_id();
        self.services.fetch(id, &archive);
        self.adding = Some((id, archive));
    }

    fn save(&mut self) {
        let archives: Vec<_> = self
            .sources
            .iter()
            .map(|source| source.archive.clone())
            .collect();
        if !self.services.save_archives(&archives) {
            self.message = Some(
                "L'elenco degli archivi non si riesce a salvare: alla prossima apertura sarà quello di prima.".into(),
            );
        }
    }

    fn receive(&mut self, id: u32, result: Result<Index, String>) {
        if let Some((_, archive)) = self.adding.take_if(|(adding, _)| *adding == id) {
            match result {
                Ok(index) => {
                    self.message = Some(format!(
                        "«{}» aggiunto, con {}.",
                        index.name,
                        text::applications(index.entries.len())
                    ));
                    self.address = TextEdit::default();
                    self.key = TextEdit::default();
                    self.sources.push(Source {
                        id,
                        archive,
                        contents: Contents::Loading,
                    });
                    self.keep(id, index);
                }
                Err(problem) => {
                    self.message = Some(format!("Archivio non aggiunto. {problem}"));
                }
            }
            return;
        }
        match result {
            Ok(index) => self.keep(id, index),
            Err(problem) => {
                if let Some(source) = self.sources.iter_mut().find(|source| source.id == id) {
                    source.contents = Contents::Failed(problem);
                }
            }
        }
    }

    fn keep(&mut self, id: u32, index: Index) {
        // Nel frattempo l'utente può averlo tolto.
        let Some(source) = self.sources.iter_mut().find(|source| source.id == id) else {
            return;
        };
        let is_changed =
            (source.archive.number, &source.archive.name) != (index.number, &index.name);
        source.archive.number = index.number;
        source.archive.name.clone_from(&index.name);
        source.contents = Contents::Ready(index);
        if is_changed {
            self.save();
        }
    }

    fn reload(&mut self) {
        self.message = None;
        self.installed = self.services.installed();
        for source in &mut self.sources {
            if !matches!(source.contents, Contents::Loading) {
                source.contents = Contents::Loading;
                self.services.fetch(source.id, &source.archive);
            }
        }
    }

    fn activate(&mut self, id: WidgetId) {
        match id {
            BACK => self.show(Screen::Home),
            ARCHIVES => self.show(Screen::Archives),
            UPDATE_ALL => self.show(Screen::Updates),
            RELOAD => self.reload(),
            CONFIRM => self.install(),
            ADD => self.add(),
            _ => self.choose(id),
        }
    }

    /// L'applicazione mostrata da un elemento dell'elenco.
    fn offer_at(&self, id: WidgetId) -> Option<Offer<'_>> {
        let mut offers = (0..).zip(self.offers());
        let offer = offers.find(|(number, _)| id == OFFER.item(*number));
        offer.map(|(_, offer)| offer)
    }

    /// Un elemento di un elenco.
    fn choose(&mut self, id: WidgetId) {
        if let Some(offer) = self.offer_at(id) {
            let (source, name) = (offer.source.id, offer.entry.manifest.name.clone());
            return self.show(Screen::Details { source, name });
        }
        let mut tasks = self.tasks.iter();
        if let Some(index) = tasks.position(|task| id == STOP.item(task.id)) {
            if self.tasks[index].is_running {
                self.services.stop(self.tasks[index].id);
            } else {
                self.tasks.remove(index);
            }
            return;
        }
        let mut sources = self.sources.iter();
        if let Some(index) = sources.position(|source| id == FORGET.item(source.id)) {
            let source = self.sources.remove(index);
            self.message = Some(format!(
                "«{}» tolto. Le applicazioni installate restano, ma non si aggiornano più da qui.",
                text::name(&source.archive)
            ));
            self.save();
        }
    }

    fn edit(&mut self, id: WidgetId, command: EditCommand) {
        let field = match id {
            SEARCH => &mut self.search,
            ADDRESS => &mut self.address,
            KEY => &mut self.key,
            PASSWORD => &mut self.password,
            _ => return,
        };
        let is_full = field.text().len() >= MAX_FIELD;
        if !(is_full && matches!(command, EditCommand::Insert(_))) {
            field.apply(command);
        }
        if self.error.as_ref().is_some_and(|(wrong, _)| *wrong == id) {
            self.error = None;
        }
    }
}

impl Application for Store {
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.draw(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Edit(id, command) => self.edit(id, command),
            Action::Submit(PASSWORD) => self.activate(CONFIRM),
            Action::Submit(ADDRESS | KEY) => self.activate(ADD),
            Action::Scroll(LIST, offset) => self.scroll = offset,
            _ => {}
        }
    }

    /// Solo ciò che è installato può entrare nel dock.
    fn can_drag(&self, id: WidgetId) -> bool {
        let is_known = |offer: &Offer<'_>| {
            let kind = offer.entry.manifest.kind;
            // I caratteri non si aprono.
            kind == Kind::Application
                && matches!(offer.status, Status::Installed | Status::Update(_))
        };
        self.offer_at(id).as_ref().is_some_and(is_known)
    }

    fn hold_drags(&self, id: WidgetId) -> bool {
        self.can_drag(id)
    }

    fn cargo(&self, source: WidgetId) -> Option<Cargo> {
        let offer = self.offer_at(source)?;
        Cargo::named(Load::Application, &offer.entry.manifest.name)
    }

    fn pause(&self) -> Option<Duration> {
        let is_loading = |source: &Source| matches!(source.contents, Contents::Loading);
        let is_waiting = self.asking.is_some()
            || !self.tasks.is_empty()
            || self.adding.is_some()
            || self.sources.iter().any(is_loading);
        is_waiting.then_some(FOLLOW)
    }

    fn work(&mut self) -> bool {
        let mut is_changed = false;
        while let Some((id, result)) = self.services.fetched() {
            self.receive(id, result);
            is_changed = true;
        }
        while let Some((id, event)) = self.services.event() {
            match event {
                Event::Authorized(result) => self.authorized(id, result),
                Event::Ended(result) => self.end(id, result),
            }
            is_changed = true;
        }
        for task in self.tasks.iter_mut().filter(|task| task.is_running) {
            let progress = self.services.progress(task.id);
            is_changed |= task.progress != progress;
            task.progress = progress;
        }
        is_changed
    }
}
