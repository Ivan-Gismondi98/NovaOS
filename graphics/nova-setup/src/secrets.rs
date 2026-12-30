//! Cifratura dei dati: la frase da scrivere a ogni accensione, e la chiave di recupero da copiare su carta.
//!
//! Si sceglie dopo la conferma del riepilogo. **Il disco non cambia finché la chiave non è stata riscritta:** chi perde
//! tutte e due perde i dati, e nessuno può aiutarlo.

use nova_encrypted_volume::read_recovery_key;
use nova_ui::core::{ButtonStyle, EditCommand, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::theme::base;
use zeroize::Zeroizing;

use crate::setup::{Screen, Setup};
use crate::view::{BACK, CONTINUE, INSTALL, body, button, buttons, centered};

pub(crate) const PHRASE: WidgetId = WidgetId::new("frase");
pub(crate) const AGAIN: WidgetId = WidgetId::new("ripeti-frase");
pub(crate) const COPY: WidgetId = WidgetId::new("chiave-copiata");

const MIN_LETTERS: usize = 12;
/// Una frase di una sola lettera ripetuta è lunga, ma si indovina subito.
const MIN_DIFFERENT: usize = 5;
/// Byte, lasciando posto all'ultimo carattere: gli stessi della schermata che la chiede all'accensione.
const MAX_LENGTH: usize = 124;
/// Gruppi della chiave su una riga.
const GROUPS: usize = 4;

/// Con che cosa si apriranno i dati.
pub struct Secrets {
    pub phrase: Zeroizing<String>,
    pub recovery: Zeroizing<String>,
}

#[derive(Default)]
pub(crate) struct Choice {
    pub(crate) is_wanted: bool,
    phrase: TextEdit,
    again: TextEdit,
    recovery: Option<Zeroizing<String>>,
    copy: TextEdit,
    problem: Option<(WidgetId, &'static str)>,
}

impl Choice {
    fn field(&mut self, id: WidgetId) -> Option<&mut TextEdit> {
        match id {
            PHRASE => Some(&mut self.phrase),
            AGAIN => Some(&mut self.again),
            COPY => Some(&mut self.copy),
            _ => None,
        }
    }

    fn view(&self, id: WidgetId, label: &str, edit: &TextEdit) -> Node {
        let error = self.problem.filter(|(at, _)| *at == id);
        let error = error.map(|(_, problem)| String::from(problem));
        Node::column([
            Node::text(label, TextRole::Label),
            Node::field(id, label, label, edit).error(error),
        ])
        .gap(base::SPACE_1)
        .width(Length::Fill)
    }

    fn check_phrase(&self) -> Result<(), (WidgetId, &'static str)> {
        let phrase = self.phrase.text();
        let mut letters: Vec<_> = phrase.chars().collect();
        if letters.len() < MIN_LETTERS {
            return Err((PHRASE, "Servono almeno 12 caratteri"));
        }
        letters.sort_unstable();
        letters.dedup();
        if letters.len() < MIN_DIFFERENT {
            return Err((PHRASE, "Usa caratteri più vari"));
        }
        if self.again.text() != phrase {
            return Err((AGAIN, "Le due frasi sono diverse"));
        }
        Ok(())
    }
}

impl Setup {
    /// Dopo la conferma del riepilogo.
    pub(crate) fn begin_encryption(&mut self) {
        self.choice = Choice {
            is_wanted: true,
            phrase: TextEdit::secret(),
            again: TextEdit::secret(),
            ..Choice::default()
        };
        self.show(Screen::Phrase, PHRASE);
    }

    fn refuse(&mut self, (id, problem): (WidgetId, &'static str)) {
        self.choice.problem = Some((id, problem));
        self.focus_on(id);
    }

    pub(crate) fn activate_choice(&mut self, id: WidgetId) {
        match (self.screen, id) {
            (Screen::Phrase, CONTINUE) => {
                if let Err(problem) = self.choice.check_phrase() {
                    return self.refuse(problem);
                }
                if self.choice.recovery.is_none() {
                    self.choice.recovery = self.computer.recovery_key();
                }
                if self.choice.recovery.is_none() {
                    return self.refuse((PHRASE, "Il computer non fornisce numeri casuali"));
                }
                self.show(Screen::Recovery, CONTINUE);
            }
            (Screen::Phrase, BACK) => {
                self.choice = Choice {
                    is_wanted: true,
                    ..Choice::default()
                };
                self.show(Screen::Summary, BACK);
            }
            (Screen::Recovery, CONTINUE) => self.show(Screen::Copy, COPY),
            (Screen::Recovery, BACK) => self.show(Screen::Phrase, PHRASE),
            (Screen::Copy, BACK) => self.show(Screen::Recovery, CONTINUE),
            (Screen::Copy, INSTALL) => {
                let copy = read_recovery_key(self.choice.copy.text());
                if copy.is_none() || copy != self.choice.recovery {
                    return self.refuse((COPY, "Non è la chiave che hai copiato"));
                }
                let choice = std::mem::take(&mut self.choice);
                if let Some(recovery) = choice.recovery {
                    let phrase = Zeroizing::new(choice.phrase.text().into());
                    self.start(Some(Secrets { phrase, recovery }));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn edit(&mut self, id: WidgetId, command: EditCommand) {
        let Some(edit) = self.choice.field(id) else {
            return;
        };
        if matches!(command, EditCommand::Insert(_)) && edit.text().len() >= MAX_LENGTH {
            return;
        }
        edit.apply(command);
        self.choice.problem = None;
    }

    /// Invio in un campo.
    pub(crate) fn submit(&mut self, id: WidgetId) {
        match id {
            PHRASE if self.choice.again.text().is_empty() => self.focus_on(AGAIN),
            PHRASE | AGAIN => self.activate_choice(CONTINUE),
            COPY => self.activate_choice(INSTALL),
            _ => {}
        }
    }

    pub(crate) fn phrase_view(&self) -> Vec<Node> {
        let mut rows = vec![
            Node::paragraph("Scegli la frase del disco", TextRole::Title),
            body("Servirà a ogni accensione. Usa alcune parole che ricordi, diverse dalla password con cui entrerai.")
                .secondary(),
            self.choice.view(PHRASE, "Frase", &self.choice.phrase),
            self.choice.view(AGAIN, "Ripeti la frase", &self.choice.again),
        ];
        rows.extend(self.keyboard_button());
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [button(CONTINUE, "Continua", ButtonStyle::Primary)],
        ));
        rows
    }

    pub(crate) fn recovery_view(&self) -> Vec<Node> {
        let mut rows = vec![
            Node::paragraph("Copia la chiave di recupero su carta", TextRole::Title),
            body("Se dimentichi la frase è l'unico modo di aprire i dati. Tienila lontano dal computer: chi la trova può leggerli.")
                .secondary(),
        ];
        let key = self.choice.recovery.as_ref().map_or("", |key| key.as_str());
        let groups: Vec<_> = key.split('-').collect();
        for line in groups.chunks(GROUPS) {
            rows.push(centered(Node::text(line.join(" "), TextRole::Heading)));
        }
        rows.push(buttons(
            Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
            [button(CONTINUE, "L'ho copiata", ButtonStyle::Primary)],
        ));
        rows
    }

    pub(crate) fn copy_view(&self) -> Vec<Node> {
        let label = if self.is_destructive() {
            "Cancella e installa"
        } else {
            "Installa"
        };
        vec![
            Node::paragraph("Riscrivi la chiave di recupero", TextRole::Title),
            body("Leggila dal foglio: così sai che la copia è giusta. I trattini non servono.")
                .secondary(),
            self.choice
                .view(COPY, "Chiave di recupero", &self.choice.copy),
            buttons(
                Some(button(BACK, "Indietro", ButtonStyle::Secondary)),
                [button(INSTALL, label, ButtonStyle::Primary)],
            ),
        ]
    }
}
