//! Pagina dell'account: chi usa il computer e la sua password.

use std::time::{Duration, Instant};

use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::Settings;
use crate::pages::{caption, group, heading};

pub const OLD: WidgetId = WidgetId::new("password-attuale");
pub const NEW: WidgetId = WidgetId::new("password-nuova");
pub const AGAIN: WidgetId = WidgetId::new("ripeti-password-nuova");
pub const CHANGE: WidgetId = WidgetId::new("cambia-password");
/// Byte di una password, lasciando posto all'ultimo carattere: il servizio delle identità ne accetta 128.
const MAX_LENGTH: usize = 124;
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

/// Perché la password non è cambiata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Quella attuale è errata.
    Wrong,
    /// Troppi tentativi: riprovare dopo questi secondi.
    Blocked(u32),
    /// Quella nuova è troppo corta o uguale al nome.
    Weak,
    /// Il servizio non risponde.
    Unavailable,
}

#[derive(Debug)]
pub(crate) struct Account {
    /// Assente se il servizio non risponde, o finché la pagina non è stata aperta.
    user: Option<User>,
    old: TextEdit,
    new: TextEdit,
    again: TextEdit,
    /// Campo da correggere, e perché.
    error: Option<(WidgetId, String)>,
    /// Dove portare il cursore. Il numero, mai zero, distingue le richieste.
    focus: (u32, WidgetId),
    is_waiting: bool,
    blocked_until: Option<Instant>,
    is_changed: bool,
}

impl Account {
    pub(crate) fn new() -> Self {
        Self {
            user: None,
            old: TextEdit::secret(),
            new: TextEdit::secret(),
            again: TextEdit::secret(),
            error: None,
            focus: (0, OLD),
            is_waiting: false,
            blocked_until: None,
            is_changed: false,
        }
    }

    fn refuse(&mut self, id: WidgetId, problem: impl Into<String>) {
        self.error = Some((id, problem.into()));
        self.focus = (self.focus.0.wrapping_add(1).max(1), id);
    }

    /// Campi vuoti. L'attesa e il numero delle richieste restano.
    fn clear(&mut self) {
        *self = Self {
            user: self.user.take(),
            focus: self.focus,
            blocked_until: self.blocked_until,
            ..Self::new()
        };
        self.count_down();
    }

    fn answered(&mut self, answer: Result<(), Refusal>) {
        self.is_waiting = false;
        match answer {
            Ok(()) => {
                self.clear();
                self.is_changed = true;
            }
            Err(Refusal::Wrong) => {
                self.old = TextEdit::secret();
                self.refuse(OLD, "Password errata");
            }
            Err(Refusal::Blocked(seconds)) => {
                self.old = TextEdit::secret();
                let end = Instant::now() + Duration::from_secs(seconds.max(1).into());
                self.blocked_until = Some(end);
                self.refuse(OLD, "");
                self.count_down();
            }
            Err(Refusal::Weak) => {
                self.refuse(NEW, "Servono almeno 8 caratteri, diversi dal nome utente")
            }
            Err(Refusal::Unavailable) => {
                self.refuse(OLD, "La password non è cambiata. Riprova");
            }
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
        self.error = Some((OLD, problem));
    }
}

impl Settings {
    /// Le password scritte non restano in memoria quando si cambia pagina.
    pub(crate) fn open_account(&mut self) {
        if self.account.is_waiting {
            return;
        }
        self.account.clear();
        self.account.user = None;
        match self.services.user() {
            Ok(user) => self.account.user = Some(user),
            Err(problem) => self.problem = Some(problem),
        }
    }

    pub(crate) fn show_account(&self, scale: f32) -> Vec<Node> {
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
        let field = |id, label: &str, edit| {
            let error = account.error.as_ref().filter(|(place, _)| *place == id);
            let field = Node::field(id, label, label, edit);
            Node::column([
                Node::text(label, TextRole::Label),
                field.error(error.map(|(_, problem)| problem.clone())),
            ])
            .gap(base::SPACE_1)
            .width(Length::Fixed(WIDTH * scale))
        };
        let label = if account.is_waiting {
            "Cambio in corso"
        } else {
            "Cambia password"
        };
        let is_disabled = account.is_waiting || account.blocked_until.is_some();
        nodes.push(group([
            heading("Password"),
            field(OLD, "Password attuale", &account.old),
            field(NEW, "Password nuova", &account.new),
            field(AGAIN, "Ripeti la password nuova", &account.again),
            Node::row([
                Node::button(CHANGE, label, ButtonStyle::Secondary).disabled(is_disabled),
                Node::spacer().height(Length::Content),
            ]),
            if account.is_changed {
                Node::row([
                    Node::icon("check", 20.0),
                    Node::paragraph(
                        "La password è cambiata. Serve anche per sbloccare lo schermo.",
                        TextRole::Body,
                    ),
                ])
                .gap(base::SPACE_2)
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
                    _ => return false,
                };
                let is_full = edit.text().len() >= MAX_LENGTH;
                if account.is_waiting || matches!(command, EditCommand::Insert(_)) && is_full {
                    return true;
                }
                edit.apply(*command);
                account.is_changed = false;
                if account.blocked_until.is_none() {
                    account.error = None;
                }
                true
            }
            Action::Submit(OLD | NEW | AGAIN) | Action::Activate(CHANGE) => {
                self.change_password();
                true
            }
            _ => false,
        }
    }

    fn change_password(&mut self) {
        let account = &mut self.account;
        if account.is_waiting || account.blocked_until.is_some() {
            return;
        }
        account.is_changed = false;
        let (old, new) = (account.old.text(), account.new.text());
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
        account.error = None;
        account.is_waiting = true;
        self.services.change_password(old, new);
    }

    pub(crate) fn account_focus(&self) -> Option<(u32, WidgetId)> {
        Some(self.account.focus).filter(|(number, _)| *number > 0)
    }

    pub(crate) fn account_pause(&self) -> Option<Duration> {
        if self.account.is_waiting {
            Some(POLL)
        } else {
            let end = self.account.blocked_until?;
            // Fino al prossimo secondo.
            let left = end.saturating_duration_since(Instant::now());
            Some(Duration::from_millis(u64::from(left.subsec_millis()) + 1))
        }
    }

    pub(crate) fn work_on_account(&mut self) -> bool {
        if self.account.is_waiting {
            let answer = self.services.password_changed();
            return answer.map(|answer| self.account.answered(answer)).is_some();
        }
        let is_blocked = self.account.blocked_until.is_some();
        self.account.count_down();
        is_blocked
    }
}
