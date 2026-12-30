//! Gestione degli altri utenti, dalla pagina dell'account di un amministratore.

use nova_ui::core::{
    Action, ButtonStyle, EditCommand, Layer, Length, Node, Surface, TextEdit, TextRole, WidgetId,
};
use nova_ui::theme::{ResolvedTheme, base};

use crate::Settings;
use crate::account::{Awaited, MAX_LENGTH, Question, Refusal, Role, User, WEAK, done, field};
use crate::pages::{arrange, caption, group, heading};

const MINE: WidgetId = WidgetId::new("tua-password");
const MANAGE: WidgetId = WidgetId::new("gestisci-utenti");
const USER: WidgetId = WidgetId::new("utente");
const CREATE: WidgetId = WidgetId::new("crea-utente");
const REPLACE: WidgetId = WidgetId::new("sostituisci-password");
const PROMOTE: WidgetId = WidgetId::new("cambia-ruolo");
const DELETE: WidgetId = WidgetId::new("elimina-utente");

const ASKS: WidgetId = WidgetId::new("password-per-installare");

const DIALOG: WidgetId = WidgetId::new("domanda-utente");
const NAME: WidgetId = WidgetId::new("nome-utente");
const PASSWORD: WidgetId = WidgetId::new("password-utente");
const AGAIN: WidgetId = WidgetId::new("ripeti-password-utente");
const ADMINISTRATOR: WidgetId = WidgetId::new("amministratore");
const CONFIRM: WidgetId = WidgetId::new("conferma-utente");
const CANCEL: WidgetId = WidgetId::new("annulla-utente");
/// Larghezza di una domanda con il testo al 100%.
const DIALOG_WIDTH: f32 = 400.0;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Purpose {
    Create,
    Replace(String),
    Delete(String),
    /// Se chiedere la password per installare. Serve la propria.
    AsksPassword(bool),
}

/// Domanda aperta. Chiudendola si perde ciò che è stato scritto.
#[derive(Debug)]
struct Dialog {
    purpose: Purpose,
    name: TextEdit,
    password: TextEdit,
    again: TextEdit,
    is_administrator: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Users {
    /// Presente finché vale il permesso di gestirli. Senza chi usa le impostazioni.
    others: Option<Vec<User>>,
    chosen: Option<String>,
    dialog: Option<Dialog>,
    /// Esito dell'ultima modifica.
    pub(crate) done: Option<String>,
}

impl Users {
    pub(crate) fn chosen(&self) -> Option<&User> {
        let chosen = self.chosen.as_ref()?;
        self.others
            .iter()
            .flatten()
            .find(|user| user.name == *chosen)
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Administrator => "Amministratore",
        Role::Standard | Role::Guest => "Utente standard",
    }
}

impl Settings {
    pub(crate) fn show_installation_password(&self) -> Node {
        let account = &self.account;
        let asks = account.asks_password;
        group([
            heading("Installazioni"),
            Node::switch(
                ASKS,
                "Chiedi la password per installare da RustyStore",
                asks,
            )
            .disabled(account.is_busy()),
            caption(if asks {
                "Ogni volta che installi o aggiorni un'applicazione riscrivi la tua password."
            } else {
                "Dalla tua sessione si installa senza password. Per rimuovere un'applicazione serve ancora."
            }),
        ])
    }

    pub(crate) fn show_users(&self, theme: &ResolvedTheme, width: f32) -> Vec<Node> {
        let account = &self.account;
        let scale = theme.text_scale.factor();
        let is_busy = account.is_busy();
        let button = |id, label: &str| {
            let button = Node::button(id, label, ButtonStyle::Secondary);
            button.disabled(is_busy)
        };
        let left = |node| Node::row([node, Node::spacer().height(Length::Content)]);
        let mut nodes = vec![heading("Altri utenti")];
        let Some(others) = &account.users.others else {
            nodes.extend([
                caption("Per gestirli riscrivi la tua password. Dopo 5 minuti andrà riscritta."),
                field(
                    MINE,
                    "La tua password",
                    &account.mine,
                    account.error(MINE),
                    scale,
                ),
                left(button(MANAGE, "Gestisci gli utenti")),
            ]);
            return vec![group(nodes)];
        };
        if others.is_empty() {
            nodes.push(caption("Non ce ne sono ancora."));
        }
        let chosen = account.users.chosen();
        nodes.extend((0..).zip(others).map(|(index, user)| {
            Node::list_item(
                USER.item(index),
                "application",
                user.name.as_str(),
                role_name(user.role),
            )
            .with_initial()
            .selected(Some(user) == chosen)
        }));
        if let Some(user) = chosen {
            let role = match user.role {
                Role::Administrator => "Rendi standard",
                _ => "Rendi amministratore",
            };
            let buttons = vec![
                button(PROMOTE, role).width(Length::Fill),
                button(REPLACE, "Nuova password…").width(Length::Fill),
                button(DELETE, "Elimina…").width(Length::Fill),
            ];
            nodes.push(arrange(buttons, theme, width));
        }
        nodes.push(left(button(CREATE, "Crea un utente…")));
        nodes.extend(account.users.done.as_deref().map(done));
        if let Some(problem) = account.error(USER) {
            nodes.push(Node::row([
                Node::icon("info", 20.0),
                Node::paragraph(problem, TextRole::Body),
            ]));
        }
        vec![group(nodes)]
    }

    pub(crate) fn show_user_dialog(&self, theme: &ResolvedTheme, width: f32) -> Option<Layer> {
        let account = &self.account;
        let dialog = account.users.dialog.as_ref()?;
        let scale = theme.text_scale.factor();
        let width = (DIALOG_WIDTH * (0.4 + 0.6 * scale)).min(width - 2.0 * base::SPACE_4);
        let field = |id, label: &str, edit| {
            field(id, label, edit, account.error(id), scale).width(Length::Fill)
        };
        let passwords = |first: &str| {
            [
                field(PASSWORD, first, &dialog.password),
                field(AGAIN, "Ripeti la password", &dialog.again),
            ]
        };
        let paragraph = |text: String| Node::paragraph(text, TextRole::Body);
        let (title, body, confirm) = match &dialog.purpose {
            Purpose::Create => {
                let mut body = vec![field(NAME, "Nome", &dialog.name)];
                body.extend(passwords("Password"));
                body.push(Node::switch(
                    ADMINISTRATOR,
                    "Amministratore",
                    dialog.is_administrator,
                ));
                ("Nuovo utente".to_owned(), body, "Crea")
            }
            Purpose::Replace(name) => {
                let text = format!(
                    "Le password e gli altri segreti che {name} ha salvato si perdono: solo la password attuale può \
                     aprirli."
                );
                let mut body = vec![paragraph(text)];
                body.extend(passwords("Password nuova"));
                (format!("Nuova password per «{name}»"), body, "Cambia")
            }
            Purpose::Delete(name) => {
                let text = "Non potrà più entrare, e perde preferenze e password salvate. I suoi documenti restano \
                            sul disco, ma da NOVA OS nessuno può aprirli.";
                let title = format!("Eliminare «{name}»?");
                let mut body = vec![paragraph(text.into())];
                body.extend(account.error(CONFIRM).map(paragraph));
                (title, body, "Elimina")
            }
            Purpose::AsksPassword(asks) => {
                let (title, text, confirm) = if *asks {
                    (
                        "Chiedere la password?",
                        "Servirà a ogni installazione.",
                        "Chiedi",
                    )
                } else {
                    (
                        "Installare senza password?",
                        "Chi trova aperta la tua sessione potrà installare applicazioni per tutti gli utenti. Blocca lo \
                         schermo quando ti allontani.",
                        "Non chiedere",
                    )
                };
                let password = field(PASSWORD, "La tua password", &dialog.password);
                (
                    title.to_owned(),
                    vec![paragraph(text.into()), password],
                    confirm,
                )
            }
        };
        let is_question = matches!(dialog.purpose, Purpose::Delete(_));
        let (confirm_style, cancel_style) = if is_question {
            (ButtonStyle::Secondary, ButtonStyle::Primary)
        } else {
            (ButtonStyle::Primary, ButtonStyle::Secondary)
        };
        let label = if account.is_waiting() {
            "Un momento"
        } else {
            confirm
        };
        let confirm = Node::button(CONFIRM, label, confirm_style).disabled(account.is_busy());
        let cancel = Node::button(CANCEL, "Annulla", cancel_style).disabled(account.is_waiting());
        // La prima riceve il focus: Invio non deve eliminare.
        let buttons = if is_question {
            [cancel, confirm]
        } else {
            [confirm, cancel]
        };
        let mut row = vec![Node::spacer().height(Length::Content)];
        row.extend(buttons);
        let mut nodes = vec![Node::paragraph(title.as_str(), TextRole::Heading)];
        nodes.extend(body);
        nodes.push(Node::row(row).gap(base::SPACE_2).width(Length::Fill));
        let root = Node::column(nodes)
            .padding(base::SPACE_4)
            .gap(base::SPACE_3)
            .surface(Surface::Panel);
        Some(Layer::dialog(DIALOG, title, width, root))
    }

    /// Falso se l'azione non riguarda gli altri utenti.
    pub(crate) fn act_on_users(&mut self, action: &Action) -> bool {
        let account = &mut self.account;
        if let Action::Edit(id, command) = action {
            let edit = match (*id, &mut account.users.dialog) {
                (MINE, _) => &mut account.mine,
                (NAME, Some(dialog)) => &mut dialog.name,
                (PASSWORD, Some(dialog)) => &mut dialog.password,
                (AGAIN, Some(dialog)) => &mut dialog.again,
                _ => return false,
            };
            let is_full = edit.text().len() >= MAX_LENGTH;
            let is_refused = matches!(command, EditCommand::Insert(_)) && is_full;
            if account.awaited.is_none() && !is_refused {
                edit.apply(*command);
                account.edited();
            }
            return true;
        }
        match *action {
            Action::Submit(MINE) | Action::Activate(MANAGE) => self.manage(),
            Action::Submit(NAME | PASSWORD | AGAIN) | Action::Activate(CONFIRM) => self.confirm(),
            Action::Dismiss(DIALOG) | Action::Activate(CANCEL) => {
                if !account.is_waiting() {
                    account.users.dialog = None;
                    account.edited();
                }
            }
            Action::Activate(ADMINISTRATOR) => {
                if let Some(dialog) = &mut account.users.dialog {
                    dialog.is_administrator = !dialog.is_administrator;
                }
            }
            Action::Activate(id @ (CREATE | REPLACE | DELETE | ASKS)) => {
                let chosen = account.users.chosen().map(|user| user.name.clone());
                let purpose = match (id, chosen) {
                    (CREATE, _) => Purpose::Create,
                    (ASKS, _) => Purpose::AsksPassword(!account.asks_password),
                    (REPLACE, Some(name)) => Purpose::Replace(name),
                    (DELETE, Some(name)) => Purpose::Delete(name),
                    _ => return true,
                };
                account.edited();
                account.users.done = None;
                account.users.dialog = Some(Dialog {
                    purpose,
                    name: TextEdit::default(),
                    password: TextEdit::secret(),
                    again: TextEdit::secret(),
                    is_administrator: false,
                });
            }
            Action::Activate(PROMOTE) => {
                let Some(user) = account.users.chosen() else {
                    return true;
                };
                let name = user.name.clone();
                let role = match user.role {
                    Role::Administrator => Role::Standard,
                    _ => Role::Administrator,
                };
                let done = match role {
                    Role::Administrator => format!("Ora «{name}» è amministratore."),
                    _ => format!("Ora «{name}» è un utente standard."),
                };
                self.ask(
                    &Question::SetRole { name: &name, role },
                    Awaited::Change(done),
                );
            }
            Action::Activate(id) => {
                let others = account.users.others.iter().flatten();
                let mut others = (0..).zip(others);
                let Some((_, user)) = others.find(|(index, _)| USER.item(*index) == id) else {
                    return false;
                };
                account.users.chosen = Some(user.name.clone());
                account.users.done = None;
                account.edited();
            }
            _ => return false,
        }
        true
    }

    fn manage(&mut self) {
        let password = self.account.mine.text().to_owned();
        if password.is_empty() {
            self.account.refuse(MINE, "Scrivi la tua password");
            return;
        }
        let question = Question::Administer {
            password: &password,
        };
        self.ask(&question, Awaited::Administration);
    }

    fn confirm(&mut self) {
        let Some(dialog) = &self.account.users.dialog else {
            return;
        };
        let purpose = dialog.purpose.clone();
        let name = dialog.name.text().trim().to_owned();
        let password = dialog.password.text().to_owned();
        let role = if dialog.is_administrator {
            Role::Administrator
        } else {
            Role::Standard
        };
        if purpose == Purpose::Create && name.is_empty() {
            return self.account.refuse(NAME, "Scrivi il nome");
        }
        if !matches!(purpose, Purpose::Delete(_)) {
            if password.is_empty() {
                return self.account.refuse(PASSWORD, "Scrivi la password");
            }
            if !matches!(purpose, Purpose::AsksPassword(_)) && dialog.again.text() != password {
                let problem = "Le due password sono diverse";
                return self.account.refuse(AGAIN, problem);
            }
        }
        let password = password.as_str();
        let (question, done) = match &purpose {
            Purpose::AsksPassword(asks) => {
                let question = Question::Administer { password };
                return self.ask(&question, Awaited::AsksPassword(*asks));
            }
            Purpose::Create => (
                Question::Create {
                    name: &name,
                    password,
                    role,
                },
                format!("«{name}» può entrare dalla schermata di accesso."),
            ),
            Purpose::Replace(name) => (
                Question::Replace { name, password },
                format!("La password di «{name}» è cambiata."),
            ),
            Purpose::Delete(name) => (
                Question::Delete { name },
                format!("«{name}» non è più un utente."),
            ),
        };
        self.ask(&question, Awaited::Change(done));
    }

    /// Risposta alla richiesta di gestire gli utenti.
    pub(crate) fn administered(&mut self, answer: Result<(), Refusal>) {
        self.account.mine = TextEdit::secret();
        match answer {
            Ok(()) => self.list_users(),
            Err(refusal) => self.account.refuse_password(MINE, refusal),
        }
    }

    /// Risposta alla password scritta per cambiare se serve a ogni installazione.
    pub(crate) fn may_set_password(&mut self, answer: Result<(), Refusal>, asks: bool) {
        match answer {
            Ok(()) => {
                let done = if asks {
                    "Ora per installare serve la password."
                } else {
                    "Ora installi senza password."
                };
                self.ask(
                    &Question::SetAsksPassword(asks),
                    Awaited::Change(done.into()),
                );
            }
            Err(refusal) => {
                if let Some(dialog) = &mut self.account.users.dialog {
                    dialog.password = TextEdit::secret();
                }
                self.account.refuse_password(PASSWORD, refusal);
            }
        }
    }

    /// Risposta a una modifica, con il testo da mostrare se è riuscita.
    pub(crate) fn users_changed(&mut self, answer: Result<(), Refusal>, done: String) {
        let account = &mut self.account;
        let Err(refusal) = answer else {
            let dialog = account.users.dialog.take();
            account.users.done = Some(done);
            if let Some(Purpose::AsksPassword(asks)) = dialog.map(|dialog| dialog.purpose) {
                account.asks_password = asks;
            }
            self.list_users();
            return;
        };
        let is_question = account.users.dialog.as_ref().map(|dialog| &dialog.purpose);
        let place = match is_question {
            None => USER,
            Some(Purpose::Delete(_)) => CONFIRM,
            Some(_) => PASSWORD,
        };
        match refusal {
            Refusal::Expired => self.lock_users(),
            Refusal::Name => account.refuse(
                NAME,
                "Usa solo lettere minuscole senza accenti, cifre e trattini",
            ),
            Refusal::Exists => account.refuse(NAME, "Esiste già"),
            Refusal::Weak => account.refuse(PASSWORD, WEAK),
            Refusal::LastAdministrator => {
                account.refuse(place, "Deve restare almeno un amministratore");
            }
            Refusal::Limit => account.refuse(place, "Gli utenti sono già al massimo"),
            Refusal::Wrong | Refusal::Blocked(_) | Refusal::Date | Refusal::Unavailable => {
                account.refuse(place, "La modifica non è riuscita. Riprova");
            }
        }
    }

    fn list_users(&mut self) {
        let Ok(mut users) = self.services.users() else {
            return self.lock_users();
        };
        let account = &mut self.account;
        let own = account.user.as_ref().map(|user| user.name.as_str());
        users.retain(|user| Some(user.name.as_str()) != own);
        account.users.others = Some(users);
        if account.users.chosen().is_none() {
            account.users.chosen = None;
        }
    }

    /// Il permesso è scaduto, oppure il servizio non risponde.
    fn lock_users(&mut self) {
        self.account.users = Users::default();
        self.account.refuse(
            MINE,
            "Il permesso di gestire gli utenti è scaduto: riscrivi la password",
        );
    }
}
