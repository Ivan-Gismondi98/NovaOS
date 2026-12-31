//! Apertura dei documenti cifrati, per copiarli o ripararli da qui.

use nova_ui::core::{ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::base;
use zeroize::Zeroizing;

use crate::repair::{Trouble, explain};
use crate::secrets::insert;
use crate::setup::{Drive, Screen, Setup};
use crate::view::{BACK, CONTINUE, body, button, buttons};

/// Porta qui dalla situazione del disco.
pub(crate) const UNLOCK: WidgetId = WidgetId::new("apri-i-documenti");
pub(crate) const SECRET: WidgetId = WidgetId::new("frase-dei-documenti");

#[derive(Default)]
pub(crate) struct Unlock {
    secret: TextEdit,
    problem: Option<&'static str>,
}

impl Setup {
    pub(crate) fn begin_unlock(&mut self) {
        self.unlock = Unlock {
            secret: TextEdit::secret(),
            problem: None,
        };
        self.show(Screen::Unlock, SECRET);
    }

    pub(crate) fn activate_unlock(&mut self, id: WidgetId) {
        match id {
            BACK => {
                self.unlock = Unlock::default();
                self.show(Screen::Health, BACK);
            }
            CONTINUE => {
                let secret = std::mem::replace(&mut self.unlock.secret, TextEdit::secret());
                if secret.text().is_empty() {
                    return self.refuse_secret("Scrivi la frase");
                }
                let Some(number) = self.drive().map(|drive| drive.number) else {
                    return;
                };
                let secret = Zeroizing::new(secret.text().into());
                self.computer.unlock_documents(number, secret);
                self.show(Screen::Unlocking, CONTINUE);
            }
            _ => {}
        }
    }

    fn refuse_secret(&mut self, problem: &'static str) {
        self.unlock.problem = Some(problem);
        self.focus_on(SECRET);
    }

    pub(crate) fn edit_secret(&mut self, command: EditCommand) {
        insert(&mut self.unlock.secret, command);
        self.unlock.problem = None;
    }

    pub(crate) fn end_unlock(&mut self, result: Result<(), Trouble>, drive: Drive) {
        self.replace_drive(drive);
        match result {
            Ok(()) => {
                self.unlock = Unlock::default();
                self.show(Screen::Health, BACK);
            }
            Err(trouble) => {
                self.show(Screen::Unlock, SECRET);
                self.refuse_secret(explain(trouble));
            }
        }
    }

    pub(crate) fn unlock_view(&self) -> Vec<Node> {
        let label = "Frase o chiave di recupero";
        let field = Node::field(SECRET, label, label, &self.unlock.secret)
            .error(self.unlock.problem.map(String::from));
        let mut rows = vec![
            Node::paragraph("Apri i documenti cifrati", TextRole::Title),
            body("È la frase che scrivi all'accensione. Il disco non cambia, e i documenti si potranno copiare e controllare finché non riavvii.")
                .secondary(),
            Node::column([Node::text(label, TextRole::Label), field])
                .gap(base::SPACE_1)
                .width(Length::Fill),
        ];
        rows.extend(self.keyboard_button());
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [button(CONTINUE, "Apri", ButtonStyle::Primary)],
        ));
        rows
    }
}

pub(crate) fn unlocking() -> Vec<Node> {
    vec![
        Node::paragraph("Controllo della frase", TextRole::Title),
        body("Richiede qualche secondo, apposta: così è difficile provarne molte.").secondary(),
    ]
}
