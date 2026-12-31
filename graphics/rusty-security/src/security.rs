//! Stato della finestra.

use std::time::{Duration, Instant};

use nova_advisor::{Advice, Operation};
use nova_audit_log::Result as Outcome;
use nova_ui::Application;
use nova_ui::core::{Action, EditCommand, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;

use crate::protections::Facts;
use crate::text::{self, Subject};
use crate::view::{CONTENT, FILTER, MORE, PASSWORD, REFRESH, ROW, SEARCH, SECTION, SHOW, UNLOCK};

pub const TITLE: &str = "RustySecurity";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (720, 600);
pub const MINIMUM: (u32, u32) = (480, 400);

/// Operazioni aggiunte all'elenco ogni volta.
pub(crate) const STEP: usize = 40;
/// Letture fatte ogni volta per trovarle: un filtro può escluderne molte.
const READS: usize = 64;
/// Quanto si guarda indietro per i consigli, in secondi: sette giorni.
const RECENT: u64 = 7 * 24 * 60 * 60;
/// Byte di una password prima dell'ultimo carattere, come nelle Impostazioni.
const MAX_PASSWORD: usize = 124;
/// Byte del testo da cercare prima dell'ultimo carattere.
const MAX_SEARCH: usize = 64;
/// Tra una domanda e l'altra al servizio che controlla la password.
const WAIT: Duration = Duration::from_millis(100);
/// Tra un aggiornamento e l'altro dell'attesa dopo troppi tentativi.
const SECOND: Duration = Duration::from_secs(1);

/// Operazione letta dal registro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub number: u64,
    /// Secondi dal 1970. Assente se il computer non conosceva la data.
    pub date: Option<u64>,
    /// Servizio che l'ha segnalata.
    pub origin: String,
    pub action: String,
    pub subject: String,
    pub result: Outcome,
}

/// Chi usa la finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewer {
    Administrator,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Wrong,
    /// Troppi tentativi: secondi da attendere.
    Blocked(u32),
    Unavailable,
}

/// I servizi del computer.
pub trait Computer {
    fn facts(&mut self) -> Facts;

    /// `None` se il servizio delle identità non risponde.
    fn viewer(&mut self) -> Option<Viewer>;

    /// Chiede il registro con la password di chi usa la finestra. La risposta arriva con [`Self::answer`].
    fn unlock(&mut self, password: &str);

    /// `None` se il controllo non è finito.
    fn answer(&mut self) -> Option<Result<(), Refusal>>;

    /// Altre operazioni, dalla più recente; nessuna se sono finite. `None` se il registro non risponde.
    fn read(&mut self, is_restart: bool) -> Option<Vec<Entry>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Protections,
    Advice,
    Log,
}

impl Section {
    pub(crate) const ALL: [(Self, &'static str); 3] = [
        (Self::Protections, "Protezioni"),
        (Self::Advice, "Consigli"),
        (Self::Log, "Registro"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filter {
    All,
    People,
    /// Ciò che non è riuscito o che qualcuno ha provato senza poterlo fare.
    Problems,
}

impl Filter {
    pub(crate) const ALL: [(Self, &'static str); 3] = [
        (Self::All, "Tutto"),
        (Self::People, "Accessi e utenti"),
        (Self::Problems, "Da controllare"),
    ];

    fn accepts(self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::People => text::subject(&entry.action) == Subject::People,
            Self::Problems => entry.result != Outcome::Success,
        }
    }
}

/// Le parole da cercare, senza accenti e maiuscole.
fn words(text: &str) -> Vec<String> {
    let text = nova_ui::fold(text);
    text.split_whitespace().map(String::from).collect()
}

/// Registro aperto.
pub(crate) struct Log {
    pub(crate) entries: Vec<Entry>,
    pub(crate) filter: Filter,
    /// Non ce ne sono di più vecchie.
    pub(crate) is_complete: bool,
    pub(crate) selected: Option<u64>,
    /// Testo da cercare, come è scritto nel campo.
    pub(crate) search: TextEdit,
    /// Parole che ogni operazione mostrata contiene.
    words: Vec<String>,
}

pub struct Security {
    computer: Box<dyn Computer>,
    pub(crate) facts: Facts,
    pub(crate) viewer: Option<Viewer>,
    pub(crate) section: Section,
    pub(crate) scroll: f32,
    pub(crate) password: TextEdit,
    pub(crate) error: Option<String>,
    blocked_until: Option<Instant>,
    pub(crate) is_waiting: bool,
    pub(crate) log: Option<Log>,
    /// Le operazioni degli ultimi giorni, senza filtri. Vuote finché il registro è chiuso.
    recent: Vec<Entry>,
    pub(crate) advice: Vec<Advice>,
    pub(crate) utc_quarters: i8,
    /// Numero della richiesta e componente che deve ricevere la tastiera.
    focus: Option<(u32, WidgetId)>,
}

impl Security {
    #[must_use]
    pub fn new(mut computer: Box<dyn Computer>) -> Self {
        let mut security = Self {
            facts: computer.facts(),
            viewer: computer.viewer(),
            computer,
            section: Section::Protections,
            scroll: 0.0,
            password: TextEdit::secret(),
            error: None,
            blocked_until: None,
            is_waiting: false,
            log: None,
            recent: Vec::new(),
            advice: Vec::new(),
            utc_quarters: 0,
            focus: None,
        };
        security.advise();
        security
    }

    /// Rilegge le ultime operazioni, tutte: un filtro nasconderebbe ciò di cui parlano i consigli.
    fn remember(&mut self) {
        self.recent.clear();
        for step in 0..READS {
            let Some(entries) = self.computer.read(step == 0) else {
                break;
            };
            let Some(last) = entries.last().map(|entry| entry.date) else {
                break;
            };
            self.recent.extend(entries);
            let newest = self.recent.iter().find_map(|entry| entry.date);
            if let (Some(last), Some(newest)) = (last, newest)
                && last.saturating_add(RECENT) < newest
            {
                break;
            }
        }
        self.advise();
    }

    fn advise(&mut self) {
        let operations: Vec<_> = self
            .recent
            .iter()
            .map(|entry| Operation {
                date: entry.date,
                action: &entry.action,
                subject: &entry.subject,
                outcome: match entry.result {
                    Outcome::Success => nova_advisor::Outcome::Success,
                    Outcome::Failure => nova_advisor::Outcome::Failure,
                    Outcome::Denied => nova_advisor::Outcome::Denied,
                },
            })
            .collect();
        self.advice = nova_advisor::security(&self.facts.protections(), &operations);
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.is_waiting || self.blocked_until.is_some()
    }

    fn open(&mut self, section: Section) {
        if section == self.section {
            return;
        }
        self.section = section;
        self.scroll = 0.0;
        // Una password scritta a metà non resta in memoria.
        self.password = TextEdit::secret();
        if self.blocked_until.is_none() {
            self.error = None;
        }
        if section != Section::Log {
            self.facts = self.computer.facts();
            self.advise();
        }
    }

    fn unlock(&mut self) {
        if self.is_busy() {
            return;
        }
        if self.password.text().is_empty() {
            self.refuse("Scrivi la tua password");
            return;
        }
        self.computer.unlock(self.password.text());
        self.password = TextEdit::secret();
        self.error = None;
        self.is_waiting = true;
    }

    fn refuse(&mut self, problem: impl Into<String>) {
        self.error = Some(problem.into());
        self.ask_focus(PASSWORD);
    }

    fn ask_focus(&mut self, id: WidgetId) {
        let number = self.focus.map_or(0, |(number, _)| number);
        self.focus = Some((number.wrapping_add(1), id));
    }

    fn receive(&mut self, answer: Result<(), Refusal>) {
        self.is_waiting = false;
        match answer {
            Ok(()) => {
                self.remember();
                self.load(Filter::All);
                if self.log.is_some() {
                    self.ask_focus(REFRESH);
                }
            }
            Err(Refusal::Wrong) => self.refuse("Password errata"),
            Err(Refusal::Blocked(seconds)) => {
                let wait = Duration::from_secs(seconds.max(1).into());
                self.blocked_until = Some(Instant::now() + wait);
                self.refuse("");
                self.count_down();
            }
            Err(Refusal::Unavailable) => self.refuse("Il registro non risponde. Riprova"),
        }
    }

    /// Aggiorna l'attesa dopo troppi tentativi.
    fn count_down(&mut self) {
        let Some(end) = self.blocked_until else {
            return;
        };
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.blocked_until = None;
            self.error = None;
            return;
        }
        let seconds = left.as_secs() + 1;
        let unit = if seconds == 1 { "secondo" } else { "secondi" };
        self.error = Some(format!("Troppi tentativi. Riprova tra {seconds} {unit}"));
    }

    /// Mostra le operazioni più recenti.
    fn load(&mut self, filter: Filter) {
        self.scroll = 0.0;
        let search = self.log.take().map(|log| log.search);
        let search = search.unwrap_or_default();
        self.log = Some(Log {
            entries: Vec::new(),
            filter,
            is_complete: false,
            selected: None,
            words: words(search.text()),
            search,
        });
        self.extend(true);
    }

    /// Aggiunge operazioni più vecchie.
    fn extend(&mut self, mut is_restart: bool) {
        let Some(log) = &mut self.log else {
            return;
        };
        let enough = log.entries.len() + STEP;
        for _ in 0..READS {
            let Some(entries) = self.computer.read(is_restart) else {
                // Il servizio è ripartito: il canale non vale più.
                self.log = None;
                self.recent.clear();
                self.advise();
                self.refuse("Il registro si è chiuso. Riscrivi la password");
                return;
            };
            is_restart = false;
            if entries.is_empty() {
                log.is_complete = true;
                return;
            }
            let entries = entries.into_iter().filter(|entry| {
                log.filter.accepts(entry) && text::contains(entry, &log.words, self.utc_quarters)
            });
            log.entries.extend(entries);
            if log.entries.len() >= enough {
                return;
            }
        }
    }

    fn activate(&mut self, id: WidgetId) {
        match id {
            UNLOCK => self.unlock(),
            MORE => {
                self.extend(false);
                // Il pulsante può essere sparito.
                if self.log.as_ref().is_some_and(|log| log.is_complete) {
                    self.ask_focus(REFRESH);
                }
            }
            REFRESH => {
                if let Some(filter) = self.log.as_ref().map(|log| log.filter) {
                    self.remember();
                    self.load(filter);
                }
            }
            _ => self.choose(id),
        }
    }

    fn choose(&mut self, id: WidgetId) {
        let mut sections = (0..).zip(Section::ALL);
        if let Some((_, (section, _))) = sections.find(|(index, _)| id == SECTION.item(*index)) {
            return self.open(section);
        }
        // Un consiglio sul registro porta a ciò che non è riuscito.
        if (0..self.advice.len()).any(|index| id == SHOW.item(index as u32)) {
            self.open(Section::Log);
            return self.load(Filter::Problems);
        }
        let mut filters = (0..).zip(Filter::ALL);
        if let Some((_, (filter, _))) = filters.find(|(index, _)| id == FILTER.item(*index)) {
            return self.load(filter);
        }
        if let Some(log) = &mut self.log {
            let mut entries = (0..).zip(&log.entries);
            let entry = entries.find(|(index, _)| id == ROW.item(*index));
            log.selected = entry.map(|(_, entry)| entry.number);
        }
    }

    /// Il testo vale da Invio: cercare rilegge il registro.
    fn edit_search(&mut self, command: EditCommand) {
        if let Some(log) = &mut self.log {
            let is_full = log.search.text().len() >= MAX_SEARCH;
            if !(is_full && matches!(command, EditCommand::Insert(_))) {
                log.search.apply(command);
            }
        }
    }

    fn edit(&mut self, command: EditCommand) {
        let is_full = self.password.text().len() >= MAX_PASSWORD;
        if self.is_waiting || is_full && matches!(command, EditCommand::Insert(_)) {
            return;
        }
        self.password.apply(command);
        if self.blocked_until.is_none() {
            self.error = None;
        }
    }
}

impl Application for Security {
    fn zoned(&mut self, utc_quarters: i8) {
        self.utc_quarters = utc_quarters;
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Submit(PASSWORD) => self.unlock(),
            Action::Edit(PASSWORD, command) => self.edit(command),
            Action::Submit(SEARCH) => self.activate(REFRESH),
            Action::Edit(SEARCH, command) => self.edit_search(command),
            Action::Scroll(CONTENT, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        self.focus
    }

    fn pause(&self) -> Option<Duration> {
        if self.is_waiting {
            Some(WAIT)
        } else {
            self.blocked_until.map(|_| SECOND)
        }
    }

    fn work(&mut self) -> bool {
        if self.is_waiting {
            let Some(answer) = self.computer.answer() else {
                return false;
            };
            self.receive(answer);
        } else {
            self.count_down();
        }
        true
    }
}
