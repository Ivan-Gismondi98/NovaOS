//! La password con cui un amministratore può cambiare ciò che vale per tutto il computer.

use nova_ui::core::{Action, ButtonStyle, EditCommand, Length, Node, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;

use crate::account::{Awaited, MAX_LENGTH, Question, Refusal, Role, field};
use crate::pages::{caption, group};
use crate::{Page, Settings};

const PASSWORD: WidgetId = WidgetId::new("password-amministratore");
const UNLOCK: WidgetId = WidgetId::new("sblocca");

impl Settings {
    /// Chiede la password per poter fare `action`, se non è già stata scritta. Agli altri dice a chi spetta.
    pub(crate) fn show_unlock(&self, theme: &ResolvedTheme, action: &str) -> Option<Node> {
        let account = &self.account;
        if account.is_unlocked {
            return None;
        }
        if account.user.as_ref().map(|user| user.role) != Some(Role::Administrator) {
            return Some(caption(format!("Solo un amministratore può {action}.")));
        }
        let label = if account.is_waiting() {
            "Un momento"
        } else {
            "Modifica"
        };
        Some(group([
            caption(format!(
                "Per {action} riscrivi la tua password. Dopo 5 minuti andrà riscritta."
            )),
            field(
                PASSWORD,
                "La tua password",
                &account.mine,
                account.error(PASSWORD),
                theme.text_scale.factor(),
            ),
            Node::row([
                Node::button(UNLOCK, label, ButtonStyle::Secondary).disabled(account.is_busy()),
                Node::spacer().height(Length::Content),
            ]),
        ]))
    }

    /// Falso se l'azione non riguarda questa password.
    pub(crate) fn act_on_unlock(&mut self, action: &Action) -> bool {
        if !matches!(
            self.page,
            Page::Applications
                | Page::Network
                | Page::Vpn
                | Page::Updates
                | Page::Cards
                | Page::Time
        ) {
            return false;
        }
        match *action {
            Action::Edit(PASSWORD, command) => {
                let account = &mut self.account;
                let is_full = account.mine.text().len() >= MAX_LENGTH;
                let is_refused = matches!(command, EditCommand::Insert(_)) && is_full;
                if !account.is_waiting() && !is_refused {
                    account.mine.apply(command);
                    account.edited();
                }
            }
            Action::Submit(PASSWORD) | Action::Activate(UNLOCK) => {
                let password = self.account.mine.text().to_owned();
                if password.is_empty() {
                    self.account.refuse(PASSWORD, "Scrivi la tua password");
                } else {
                    let question = Question::Administer {
                        password: &password,
                    };
                    self.ask(&question, Awaited::Unlock);
                }
            }
            _ => return false,
        }
        true
    }

    /// Risposta alla password.
    pub(crate) fn unlocked(&mut self, answer: Result<(), Refusal>) {
        self.account.mine = TextEdit::secret();
        match answer {
            Ok(()) => self.account.is_unlocked = true,
            Err(refusal) => self.account.refuse_password(PASSWORD, refusal),
        }
    }

    /// Il servizio ha fatto scadere il permesso.
    pub(crate) fn lock_again(&mut self) {
        self.account.is_unlocked = false;
        let problem = "Il permesso è scaduto: riscrivi la password";
        self.account.refuse(PASSWORD, problem);
    }
}
