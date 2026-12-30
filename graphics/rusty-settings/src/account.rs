//! Pagina dell'account: chi usa il computer e la sua password.

use std::mem;
use std::time::{Duration, Instant};

use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::{ResolvedTheme, base};

use crate::Settings;
use crate::pages::{caption, group, heading};
use crate::users::Users;

pub const OLD: WidgetId = WidgetId::new("password-attuale");
pub const NEW: WidgetId = WidgetId::new("password-nuova");
pub const AGAIN: WidgetId = WidgetId::new("ripeti-password-nuova");
pub const CHANGE: WidgetId = WidgetId::new("cambia-password");
/// Byte di una password, lasciando posto all'ultimo carattere: il servizio delle identità ne accetta 128.
pub(crate) const MAX_LENGTH: usize = 124;
/// Larghezza dei campi con il testo al 100%.
const WIDTH: f32 = 340.0;
/// Ogni quanto si guarda se è arrivata la risposta.
const POLL: Duration = Duration::from_millis(30);

/// Chi usa il computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub role: Role,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Sessione temporanea, senza password.
    Guest,
    Standard,
    Administrator,
}

/// Che cosa chiedere al servizio delle identità. Il controllo di una password dura apposta a lungo.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Question<'a> {
    ChangePassword {
        old: &'a str,
        new: &'a str,
    },
    /// Chiede di gestire gli utenti: vale per le richieste seguenti, per pochi minuti.
    Administer {
        password: &'a str,
    },
    Create {
        name: &'a str,
        password: &'a str,
        role: Role,
    },
    SetRole {
        name: &'a str,
        role: Role,
    },
    /// Sostituisce la password di un altro utente.
    Replace {
        name: &'a str,
        password: &'a str,
    },
    Delete {
        name: &'a str,
    },
    /// Se chiedere la password a chi usa le Impostazioni prima di installare da RustyStore.
    SetAsksPassword(bool),
}

/// Perché una richiesta non è riuscita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// La password attuale è errata.
    Wrong,
    /// Troppi tentativi: riprovare dopo questi secondi.
    Blocked(u32),
    /// Quella nuova è troppo corta o uguale al nome.
    Weak,
    /// Il permesso di gestire gli utenti è scaduto.
    Expired,
    /// Nome non valido o riservato.
    Name,
    Exists,
    LastAdministrator,
    /// Troppi utenti.
    Limit,
    /// La data scelta non è tra quelle ammesse.
    Date,
    /// Il servizio non risponde.
    Unavailable,
}

/// Risposta attesa.
#[derive(Debug)]
pub(crate) enum Awaited {
    Password,
    Administration,
    /// Il permesso di cambiare se la password serve per installare.
    AsksPassword(bool),
    /// Il permesso di cambiare ciò che vale per tutto il computer.
    Unlock,
    /// Con il testo da mostrare se la modifica riesce.
    Change(String),
}

pub(crate) const WEAK: &str = "Servono almeno 8 caratteri, diversi dal nome utente";

#[derive(Debug)]
pub(crate) struct Account {
    /// Assente se il servizio non risponde, o finché la pagina non è stata aperta.
    pub(crate) user: Option<User>,
    /// Per installare da RustyStore.
    pub(crate) asks_password: bool,
    old: TextEdit,
    new: TextEdit,
    again: TextEdit,
    /// Password con cui si chiede di gestire gli altri utenti.
    pub(crate) mine: TextEdit,
    pub(crate) users: Users,
    /// Campo da correggere, e perché.
    error: Option<(WidgetId, String)>,
    /// Dove portare il cursore. Il numero, mai zero, distingue le richieste.
    focus: (u32, WidgetId),
    pub(crate) awaited: Option<Awaited>,
    blocked_until: Option<Instant>,
    is_changed: bool,
    /// Un amministratore ha riscritto la password. Il servizio la fa scadere dopo qualche minuto.
    pub(crate) is_unlocked: bool,
}

impl Account {
    pub(crate) fn new() -> Self {
        Self {
            user: None,
            asks_password: true,
            old: TextEdit::secret(),
            new: TextEdit::secret(),
            again: TextEdit::secret(),
            mine: TextEdit::secret(),
            users: Users::default(),
            error: None,
            focus: (0, OLD),
            awaited: None,
            blocked_until: None,
            is_changed: false,
            is_unlocked: false,
        }
    }

    pub(crate) fn is_waiting(&self) -> bool {
        self.awaited.is_some()
    }

    /// Non si può chiedere altro.
    pub(crate) fn is_busy(&self) -> bool {
        self.is_waiting() || self.blocked_until.is_some()
    }

    pub(crate) fn error(&self, id: WidgetId) -> Option<String> {
        let error = self.error.as_ref().filter(|(place, _)| *place == id);
        error.map(|(_, problem)| problem.clone())
    }

    /// Chi scrive sta già correggendo.
    pub(crate) fn edited(&mut self) {
        self.is_changed = false;
        if self.blocked_until.is_none() {
            self.error = None;
        }
    }

    pub(crate) fn refuse(&mut self, id: WidgetId, problem: impl Into<String>) {
        self.error = Some((id, problem.into()));
        self.focus = (self.focus.0.wrapping_add(1).max(1), id);
    }

    /// Campi vuoti. L'attesa e il numero delle richieste restano.
    fn clear(&mut self) {
        *self = Self {
            user: self.user.take(),
            asks_password: self.asks_password,
            focus: self.focus,
            blocked_until: self.blocked_until,
            ..Self::new()
        };
        self.count_down();
    }

    fn answered(&mut self, answer: Result<(), Refusal>) {
        match answer {
            Ok(()) => {
                let users = mem::take(&mut self.users);
                self.clear();
                self.users = users;
                self.is_changed = true;
            }
            Err(Refusal::Weak) => self.refuse(NEW, WEAK),
            Err(refusal) => {
                if matches!(refusal, Refusal::Wrong | Refusal::Blocked(_)) {
                    self.old = TextEdit::secret();
                }
                self.refuse_password(OLD, refusal);
            }
        }
    }

    /// Il servizio ha rifiutato la password scritta in un campo.
    pub(crate) fn refuse_password(&mut self, id: WidgetId, refusal: Refusal) {
        match refusal {
            Refusal::Wrong => self.refuse(id, "Password errata"),
            Refusal::Blocked(seconds) => {
                let end = Instant::now() + Duration::from_secs(seconds.max(1).into());
                self.blocked_until = Some(end);
                self.refuse(id, "");
                self.count_down();
            }
            _ => self.refuse(id, "Il controllo non è riuscito. Riprova"),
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
        let problem = format!("Troppi tentativi. Riprova tra {seconds} {unit}");
        let id = self.error.as_ref().map_or(OLD, |(id, _)| *id);
        self.error = Some((id, problem));
    }
}

impl Settings {
    /// Le password scritte non restano in memoria quando si cambia pagina.
    pub(crate) fn open_account(&mut self) {
        if self.account.is_waiting() {
            return;
        }
        self.account.clear();
        self.account.user = None;
        match self.services.user() {
            Ok(user) => {
                self.account.asks_password =
                    user.role != Role::Administrator || self.services.asks_password();
                self.account.user = Some(user);
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    pub(crate) fn show_account(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let account = &self.account;
        let Some(user) = &account.user else {
            return vec![caption(
                "L'account non è disponibile. Riapri questa pagina.",
            )];
        };
        let role = match user.role {
            Role::Guest => {
                "Ospite: ciò che fai si cancella all'uscita. Non hai una password da cambiare."
            }
            Role::Standard => {
                "Utente standard: per installare applicazioni serve un amministratore."
            }
            Role::Administrator => {
                "Amministratore: può installare applicazioni e creare altri utenti."
            }
        };
        let mut nodes = vec![group([heading(user.name.as_str()), caption(role)])];
        if user.role == Role::Guest {
            return nodes;
        }
        let scale = theme.text_scale.factor();
        let field = |id, label: &str, edit| field(id, label, edit, account.error(id), scale);
        let label = if matches!(account.awaited, Some(Awaited::Password)) {
            "Cambio in corso"
        } else {
            "Cambia password"
        };
        nodes.push(group([
            heading("Password"),
            field(OLD, "Password attuale", &account.old),
            field(NEW, "Password nuova", &account.new),
            field(AGAIN, "Ripeti la password nuova", &account.again),
            Node::row([
                Node::button(CHANGE, label, ButtonStyle::Secondary).disabled(account.is_busy()),
                Node::spacer().height(Length::Content),
            ]),
            if account.is_changed {
                done("La password è cambiata. Serve anche per sbloccare lo schermo.")
            } else {
                let other = if user.role == Role::Administrator {
                    "un altro"
                } else {
                    "un"
                };
                caption(format!(
                    "Almeno 8 caratteri. Se la dimentichi, solo {other} amministratore può dartene una nuova."
                ))
            },
        ]));
        if user.role == Role::Administrator {
            nodes.push(self.show_installation_password());
            nodes.extend(self.show_users(theme, width));
        }
        nodes
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_account(&mut self, action: &Action) -> bool {
        let account = &mut self.account;
        match action {
            Action::Edit(id, command) => {
                let edit = match *id {
                    OLD => &mut account.old,
                    NEW => &mut account.new,
                    AGAIN => &mut account.again,
                    _ => return self.act_on_users(action),
                };
                let is_full = edit.text().len() >= MAX_LENGTH;
                if account.awaited.is_some() || matches!(command, EditCommand::Insert(_)) && is_full
                {
                    return true;
                }
                edit.apply(*command);
                account.edited();
                true
            }
            Action::Submit(OLD | NEW | AGAIN) | Action::Activate(CHANGE) => {
                self.change_password();
                true
            }
            _ => self.act_on_users(action),
        }
    }

    pub(crate) fn ask(&mut self, question: &Question<'_>, awaited: Awaited) {
        let account = &mut self.account;
        if account.is_busy() {
            return;
        }
        account.edited();
        account.users.done = None;
        account.awaited = Some(awaited);
        self.services.ask(question);
    }

    fn change_password(&mut self) {
        let account = &mut self.account;
        if account.is_busy() {
            return;
        }
        account.is_changed = false;
        let old = account.old.text().to_owned();
        let new = account.new.text().to_owned();
        let problem = if old.is_empty() {
            Some((OLD, "Scrivi la password attuale"))
        } else if new.is_empty() {
            Some((NEW, "Scrivi la password nuova"))
        } else if new == old {
            Some((NEW, "È uguale a quella attuale"))
        } else if account.again.text() != new {
            Some((AGAIN, "Le due password sono diverse"))
        } else {
            None
        };
        if let Some((id, problem)) = problem {
            account.refuse(id, problem);
            return;
        }
        let question = Question::ChangePassword {
            old: &old,
            new: &new,
        };
        self.ask(&question, Awaited::Password);
    }

    pub(crate) fn account_focus(&self) -> Option<(u32, WidgetId)> {
        Some(self.account.focus).filter(|(number, _)| *number > 0)
    }

    pub(crate) fn account_pause(&self) -> Option<Duration> {
        if self.account.is_waiting() {
            Some(POLL)
        } else {
            let end = self.account.blocked_until?;
            // Fino al prossimo secondo.
            let left = end.saturating_duration_since(Instant::now());
            Some(Duration::from_millis(u64::from(left.subsec_millis()) + 1))
        }
    }

    pub(crate) fn work_on_account(&mut self) -> bool {
        if self.account.is_waiting() {
            let Some(answer) = self.services.answer() else {
                return false;
            };
            match self.account.awaited.take() {
                Some(Awaited::Administration) => self.administered(answer),
                Some(Awaited::AsksPassword(asks)) => self.may_set_password(answer, asks),
                Some(Awaited::Unlock) => self.unlocked(answer),
                Some(Awaited::Change(done)) => self.users_changed(answer, done),
                Some(Awaited::Password) | None => self.account.answered(answer),
            }
            return true;
        }
        let is_blocked = self.account.blocked_until.is_some();
        self.account.count_down();
        is_blocked
    }
}

/// Campo con il nome sopra.
pub(crate) fn field(
    id: WidgetId,
    label: &str,
    edit: &TextEdit,
    error: Option<String>,
    scale: f32,
) -> Node {
    Node::column([
        Node::text(label, TextRole::Label),
        Node::field(id, label, label, edit).error(error),
    ])
    .gap(base::SPACE_1)
    .width(Length::Fixed(WIDTH * scale))
}

/// Una modifica riuscita.
pub(crate) fn done(text: &str) -> Node {
    Node::row([
        Node::icon("check", 20.0),
        Node::paragraph(text, TextRole::Body),
    ])
    .gap(base::SPACE_2)
}
