//! Schermata di accesso, e di sblocco quando l'utente ha bloccato lo schermo.
//!
//! Non decide nulla: [`Accounts`] porta nome e password al servizio delle identità, e chi avvia il sistema controlla
//! l'esito prima di mostrare le finestre. Se questo programma si interrompe, lo schermo resta bloccato.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod system;

use std::mem;
use std::time::{Duration, Instant};

use nova_encrypted_volume::check_phrase;
use nova_ui::core::{
    Action, ButtonStyle, EditCommand, Layer, Length, Modality, Node, Rect, Surface, TextEdit,
    TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};
use nova_ui::{Application, KeyboardLayout};

#[cfg(target_os = "nova")]
pub use system::{Options, run};

/// Spazio attorno al pannello, per l'ombra.
pub const BORDER: u16 = 24;
const WIDTH: f32 = 380.0;
const LOGO_SIZE: f32 = 56.0;
/// Quanto spesso si guarda se è arrivata una risposta.
const CHECK: Duration = Duration::from_millis(20);
/// Byte di un nome o di una password, lasciando posto all'ultimo carattere.
const MAX_LENGTH: usize = 124;
const SECOND: Duration = Duration::from_secs(1);

pub const PANEL: WidgetId = WidgetId::new("accesso");
pub const NAME: WidgetId = WidgetId::new("nome");
pub const PASSWORD: WidgetId = WidgetId::new("password");
pub const AGAIN: WidgetId = WidgetId::new("ripeti-password");
pub const NEW: WidgetId = WidgetId::new("frase-nuova");
pub const CHANGE: WidgetId = WidgetId::new("cambia-frase");
pub const BACK: WidgetId = WidgetId::new("indietro");
pub const ENTER: WidgetId = WidgetId::new("entra");
pub const GUEST: WidgetId = WidgetId::new("ospite");
pub const KEYBOARD: WidgetId = WidgetId::new("tastiera");
pub const RESTART: WidgetId = WidgetId::new("riavvia");
pub const SHUT_DOWN: WidgetId = WidgetId::new("spegni");

/// Che cosa si chiede all'utente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Il computer non ha ancora utenti.
    SetUp,
    LogIn,
    /// I dati del computer sono cifrati: serve la frase, prima ancora di sapere chi sono gli utenti.
    OpenData,
    /// Lo schermo è bloccato da questo utente, l'unico che può sbloccarlo.
    Unlock(String),
}

/// Richiesta al servizio delle identità. Dura apposta a lungo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    SetUp {
        name: &'a str,
        password: &'a str,
    },
    LogIn {
        name: &'a str,
        password: &'a str,
    },
    Guest,
    /// Una frase, o la chiave di recupero.
    OpenData {
        phrase: &'a str,
    },
    /// Una frase nuova per i dati cifrati, che poi si aprono. `current` può essere la chiave di recupero.
    ChangePhrase {
        current: &'a str,
        new: &'a str,
    },
}

/// Motivo per cui non si entra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Nome o password errati, senza dire quale.
    Wrong,
    /// Troppi tentativi: riprovare dopo questi secondi.
    Blocked(u32),
    /// Nome non valido o riservato.
    Name,
    /// Password nuova troppo corta, troppo lunga o uguale al nome.
    Password,
    /// La frase non apre i dati.
    Phrase,
    /// I dati ci sono, ma le chiavi sul disco sono rovinate.
    Damaged,
    /// Le chiavi sono di un tipo sconosciuto, o le ha scritte un altro sistema e qui non si possono cambiare.
    Unsupported,
    /// Il calcolo richiede più memoria di quella libera.
    Memory,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Restart,
    ShutDown,
}

/// Ciò che serve alla schermata.
pub trait Accounts {
    fn ask(&mut self, request: Request<'_>);

    /// Esito dell'ultima richiesta, se è arrivato. Dopo un esito positivo la schermata non serve più.
    fn answer(&mut self) -> Option<Result<(), Refusal>>;

    fn end(&mut self, end: End);
}

pub struct Login {
    accounts: Box<dyn Accounts>,
    purpose: Purpose,
    name: TextEdit,
    password: TextEdit,
    again: TextEdit,
    /// Frase nuova dei dati cifrati, mentre la si cambia.
    new: Option<TextEdit>,
    is_waiting: bool,
    /// L'accesso è riuscito: tra poco lo schermo mostra altro.
    is_done: bool,
    problem: Option<(WidgetId, String)>,
    blocked_until: Option<Instant>,
    /// Campo che deve ricevere la tastiera, e quante volte è stato chiesto.
    focus: (u32, WidgetId),
    /// Assente finché il servizio grafico non la dice.
    keyboard: Option<KeyboardLayout>,
    has_asked_keyboard: bool,
}

impl Login {
    pub fn new(accounts: Box<dyn Accounts>, purpose: Purpose) -> Self {
        let focus = if purpose == Purpose::OpenData {
            PASSWORD
        } else {
            NAME
        };
        Self {
            accounts,
            purpose,
            name: TextEdit::default(),
            password: TextEdit::secret(),
            again: TextEdit::secret(),
            new: None,
            is_waiting: false,
            is_done: false,
            problem: None,
            blocked_until: None,
            focus: (0, focus),
            keyboard: None,
            has_asked_keyboard: false,
        }
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.is_done
    }

    fn focus_on(&mut self, id: WidgetId) {
        self.focus = (self.focus.0.wrapping_add(1), id);
    }

    fn refuse(&mut self, id: WidgetId, problem: impl Into<String>) {
        self.problem = Some((id, problem.into()));
        self.focus_on(id);
    }

    fn error(&self, id: WidgetId) -> Option<String> {
        let (at, problem) = self.problem.as_ref()?;
        (*at == id).then(|| problem.clone())
    }

    /// Vero se il campo c'è, ed è vuoto.
    fn is_empty(&self, id: WidgetId) -> bool {
        match id {
            NEW => self.new.as_ref().is_some_and(|new| new.text().is_empty()),
            _ => self.again.text().is_empty(),
        }
    }

    fn enter(&mut self) {
        if self.blocked_until.is_some() {
            return;
        }
        self.problem = None;
        if self.purpose == Purpose::OpenData {
            let phrase = self.password.text();
            if phrase.is_empty() {
                return self.refuse(PASSWORD, "Scrivi la frase");
            }
            if let Some(new) = &self.new {
                let new = new.text();
                if let Err(weak) = check_phrase(new) {
                    return self.refuse(NEW, weak.text());
                }
                if self.again.text() != new {
                    return self.refuse(AGAIN, "Le due frasi sono diverse");
                }
                let current = phrase;
                self.accounts.ask(Request::ChangePhrase { current, new });
                self.is_waiting = true;
                return;
            }
            self.accounts.ask(Request::OpenData { phrase });
            self.is_waiting = true;
            return;
        }
        let name = match &self.purpose {
            Purpose::Unlock(name) => name.as_str(),
            _ => self.name.text().trim(),
        };
        let password = self.password.text();
        if name.is_empty() {
            return self.refuse(NAME, "Scrivi il nome");
        }
        if password.is_empty() {
            return self.refuse(PASSWORD, "Scrivi la password");
        }
        let request = if self.purpose == Purpose::SetUp {
            if self.again.text() != password {
                return self.refuse(AGAIN, "Le due password sono diverse");
            }
            Request::SetUp { name, password }
        } else {
            Request::LogIn { name, password }
        };
        self.accounts.ask(request);
        self.is_waiting = true;
    }

    fn answered(&mut self, answer: Result<(), Refusal>) {
        self.is_waiting = false;
        let Err(refusal) = answer else {
            self.is_done = true;
            return;
        };
        match refusal {
            Refusal::Wrong => {
                self.password = TextEdit::secret();
                let problem = if let Purpose::Unlock(_) = self.purpose {
                    "Password errata"
                } else {
                    "Nome o password errati"
                };
                self.refuse(PASSWORD, problem);
            }
            Refusal::Blocked(seconds) => {
                self.password = TextEdit::secret();
                let end = Instant::now() + Duration::from_secs(seconds.max(1).into());
                self.blocked_until = Some(end);
                self.refuse(PASSWORD, "");
                self.count_down();
            }
            Refusal::Name => self.refuse(
                NAME,
                "Usa solo lettere minuscole senza accenti, cifre e trattini",
            ),
            Refusal::Password => {
                self.again = TextEdit::secret();
                self.refuse(
                    PASSWORD,
                    "Servono almeno 8 caratteri, diversi dal nome utente",
                );
            }
            Refusal::Phrase => {
                self.password = TextEdit::secret();
                self.refuse(PASSWORD, "Frase errata");
            }
            Refusal::Damaged => self.refuse(PASSWORD, "Le chiavi sul disco sono danneggiate"),
            Refusal::Unsupported => {
                self.refuse(PASSWORD, "Queste chiavi sono di un tipo sconosciuto")
            }
            Refusal::Memory => self.refuse(PASSWORD, "La memoria del computer non basta"),
            Refusal::Unavailable => self.refuse(PASSWORD, "Il controllo non è riuscito. Riprova"),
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
            self.problem = None;
            return;
        }
        let seconds = left.as_secs() + 1;
        let unit = if seconds == 1 { "secondo" } else { "secondi" };
        let text = format!("Troppi tentativi. Riprova tra {seconds} {unit}");
        self.problem = Some((PASSWORD, text));
    }

    fn titles(&self) -> (&str, &'static str) {
        match &self.purpose {
            Purpose::SetUp => (
                "Ti diamo il benvenuto in NOVA OS",
                "Crea il primo utente. Potrà installare applicazioni e creare altri utenti.",
            ),
            Purpose::LogIn => ("NOVA OS", "Scrivi nome e password per entrare."),
            Purpose::OpenData if self.new.is_some() => (
                "Cambia la frase",
                "Se l'hai dimenticata, al posto di quella attuale scrivi la chiave di recupero, che resta valida.",
            ),
            Purpose::OpenData => (
                "Dati cifrati",
                "Scrivi la frase del disco. Se l'hai dimenticata, usa la chiave di recupero.",
            ),
            Purpose::Unlock(name) => (name, "Lo schermo è bloccato."),
        }
    }
}

impl Application for Login {
    fn layers(&self, theme: &ResolvedTheme, _width: f32, _height: f32) -> Vec<Layer> {
        let centered = |node| Node::row([Node::spacer(), node, Node::spacer()]);
        let (title, text) = self.titles();
        let mut rows = vec![
            centered(Node::picture("simbolo", LOGO_SIZE)),
            centered(Node::text(title, TextRole::Title)),
            match self.purpose {
                Purpose::SetUp | Purpose::OpenData => {
                    Node::paragraph(text, TextRole::Body).secondary()
                }
                _ => centered(Node::text(text, TextRole::Body).secondary()),
            },
        ];
        let field = |id, label: &str, edit| {
            let field = Node::field(id, label, label, edit).error(self.error(id));
            Node::column([Node::text(label, TextRole::Label), field])
                .gap(base::SPACE_1)
                .width(Length::Fill)
        };
        let is_unlock = matches!(self.purpose, Purpose::Unlock(_));
        let is_data = self.purpose == Purpose::OpenData;
        if !is_unlock && !is_data {
            rows.push(field(NAME, "Nome", &self.name));
        }
        let label = match &self.new {
            Some(_) => "Frase attuale",
            None if is_data => "Frase",
            None => "Password",
        };
        rows.push(field(PASSWORD, label, &self.password));
        if let Some(new) = &self.new {
            rows.push(field(NEW, "Frase nuova", new));
            rows.push(field(AGAIN, "Ripeti la frase nuova", &self.again));
        }
        if self.purpose == Purpose::SetUp {
            rows.push(field(AGAIN, "Ripeti la password", &self.again));
        }
        let is_busy = self.is_waiting || self.is_done;
        let label = match self.purpose {
            _ if is_busy => "Controllo in corso",
            Purpose::SetUp => "Crea ed entra",
            Purpose::LogIn => "Entra",
            Purpose::OpenData if self.new.is_some() => "Cambia e apri",
            Purpose::OpenData => "Apri",
            Purpose::Unlock(_) => "Sblocca",
        };
        let is_disabled = is_busy || self.blocked_until.is_some();
        let button = Node::button(ENTER, label, ButtonStyle::Primary);
        rows.push(centered(button.disabled(is_disabled)));
        // Una password non si vede: qui si capisce perché un carattere non è quello stampato sul tasto.
        rows.extend(self.keyboard.map(|keyboard| {
            let label = format!("Tastiera: {}", keyboard.label());
            let button = Node::button(KEYBOARD, label, ButtonStyle::Plain);
            centered(button.disabled(is_busy))
        }));
        // Chi trova uno schermo bloccato non deve poter chiudere il lavoro di un altro.
        if !is_unlock {
            let mut others = Vec::new();
            if self.purpose == Purpose::LogIn {
                others.push(Node::button(GUEST, "Ospite", ButtonStyle::Plain).disabled(is_busy));
            }
            if is_data {
                let (id, label) = if self.new.is_some() {
                    (BACK, "Indietro")
                } else {
                    (CHANGE, "Cambia la frase")
                };
                others.push(Node::button(id, label, ButtonStyle::Plain).disabled(is_busy));
            }
            others.extend([
                Node::spacer(),
                Node::button(RESTART, "Riavvia", ButtonStyle::Plain),
                Node::button(SHUT_DOWN, "Spegni", ButtonStyle::Plain),
            ]);
            rows.push(Node::row(others).gap(base::SPACE_1));
        }
        let root = Node::column(rows)
            .gap(base::SPACE_3)
            .padding(base::SPACE_6)
            .surface(Surface::Panel);
        let border = f32::from(BORDER);
        let width = WIDTH * theme.text_scale.factor();
        let area = Rect::new(border, border, width, 0.0);
        let name = if is_unlock {
            "Schermo bloccato"
        } else {
            "Accesso"
        };
        vec![Layer::new(PANEL, name, area, root).modality(Modality::Dialog)]
    }

    fn act(&mut self, action: Action) {
        if self.is_waiting || self.is_done {
            return;
        }
        match action {
            Action::Edit(id, command) => {
                let edit = match id {
                    NAME => &mut self.name,
                    PASSWORD => &mut self.password,
                    AGAIN => &mut self.again,
                    NEW => match &mut self.new {
                        Some(new) => new,
                        None => return,
                    },
                    _ => return,
                };
                // Oltre questa lunghezza il servizio rifiuta la richiesta.
                if matches!(command, EditCommand::Insert(_)) && edit.text().len() >= MAX_LENGTH {
                    return;
                }
                edit.apply(command);
                if self.blocked_until.is_none() {
                    self.problem = None;
                }
            }
            // Invio passa al campo seguente, finché ne resta uno vuoto.
            Action::Submit(NAME) if self.password.text().is_empty() => self.focus_on(PASSWORD),
            Action::Submit(PASSWORD)
                if self.purpose == Purpose::SetUp && self.again.text().is_empty() =>
            {
                self.focus_on(AGAIN);
            }
            Action::Submit(PASSWORD) if self.is_empty(NEW) => self.focus_on(NEW),
            Action::Submit(PASSWORD | NEW) if self.new.is_some() && self.is_empty(AGAIN) => {
                self.focus_on(AGAIN);
            }
            Action::Submit(_) | Action::Activate(ENTER) => self.enter(),
            Action::Activate(GUEST) => {
                self.problem = None;
                self.accounts.ask(Request::Guest);
                self.is_waiting = true;
            }
            Action::Activate(id @ (CHANGE | BACK)) if self.purpose == Purpose::OpenData => {
                self.problem = None;
                self.new = (id == CHANGE).then(TextEdit::secret);
                self.password = TextEdit::secret();
                self.again = TextEdit::secret();
                self.focus_on(PASSWORD);
            }
            Action::Activate(KEYBOARD) => {
                self.has_asked_keyboard = true;
                // Dopo si torna a scrivere.
                self.focus_on(PASSWORD);
            }
            Action::Activate(RESTART) => self.accounts.end(End::Restart),
            Action::Activate(SHUT_DOWN) => self.accounts.end(End::ShutDown),
            _ => {}
        }
    }

    fn keyboard_changed(&mut self, layout: KeyboardLayout) {
        self.keyboard = Some(layout);
    }

    fn take_keyboard_request(&mut self) -> bool {
        mem::take(&mut self.has_asked_keyboard)
    }

    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        Some(self.focus)
    }

    fn pause(&self) -> Option<Duration> {
        if self.is_waiting {
            Some(CHECK)
        } else {
            self.blocked_until.map(|_| SECOND)
        }
    }

    fn work(&mut self) -> bool {
        if self.blocked_until.is_some() {
            self.count_down();
            return true;
        }
        if !self.is_waiting {
            return false;
        }
        let Some(answer) = self.accounts.answer() else {
            return false;
        };
        self.answered(answer);
        true
    }
}
