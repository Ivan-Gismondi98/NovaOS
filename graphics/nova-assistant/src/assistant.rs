//! Stato della finestra.

use std::time::Duration;

use nova_intelligence_protocol::{
    Ending, Failure, MAX_GUIDE, MAX_QUESTION, Phase, Reply, Request, State,
};
use nova_settings_index::Page;
use nova_ui::Application;
use nova_ui::core::{Action, Layer, TextEdit, WidgetId};
use nova_ui::theme::ResolvedTheme;

use crate::command::{Command, Known, Meaning, guide, suggest, understand};
use crate::view::{ACTION, ASK, LIST, QUESTION, STOP};

pub const TITLE: &str = "NOVA Assistant";
/// Dimensioni iniziali e minime della finestra, in punti.
pub const SIZE: (u32, u32) = (680, 600);
pub const MINIMUM: (u32, u32) = (440, 380);

/// Ogni quanto si legge la risposta mentre arriva.
const WORKING: Duration = Duration::from_millis(200);
/// Richieste mostrate, al massimo. Restano solo finché la finestra è aperta.
const MAX_TURNS: usize = 30;
/// Pulsanti di ognuna, al massimo: distingue quelli di una dagli altri.
pub(crate) const MAX_ACTIONS: u32 = 8;

/// Ciò che la finestra può chiedere al computer.
pub trait Computer {
    fn applications(&mut self) -> Vec<Known>;

    /// L'errore è una frase per l'utente.
    fn perform(&mut self, command: &Command) -> Result<(), String>;

    /// `None` se il servizio non risponde.
    fn intelligence(&mut self, request: &Request) -> Option<Reply>;
}

/// Una richiesta e ciò che ne è venuto.
#[derive(Debug, Default)]
pub(crate) struct Turn {
    pub(crate) asked: String,
    /// Del modello, o dell'assistente.
    pub(crate) answer: String,
    /// Vero se l'ha scritta il modello, che può sbagliare.
    pub(crate) is_generated: bool,
    /// Che cosa ha letto il modello.
    pub(crate) read: Vec<String>,
    pub(crate) note: Option<&'static str>,
    pub(crate) actions: Vec<Command>,
}

pub struct NovaAssistant {
    computer: Box<dyn Computer>,
    pub(crate) question: TextEdit,
    pub(crate) problem: Option<String>,
    /// Dalla più recente.
    pub(crate) turns: Vec<Turn>,
    /// Il modello sta rispondendo alla prima.
    pub(crate) phase: Phase,
    pub(crate) scroll: f32,
}

fn explain(failure: Failure) -> &'static str {
    match failure {
        Failure::Request | Failure::Forbidden => "Questa domanda non si può fare.",
        Failure::Disabled | Failure::Missing => "Il modello non è più disponibile.",
        Failure::Busy => "Il modello sta rispondendo a un'altra finestra. Riprova tra poco.",
        Failure::Storage => "Lo spazio libero sul disco non basta.",
        Failure::Memory => {
            "La memoria libera non basta al modello. Chiudi qualche applicazione, o scegli un modello più piccolo."
        }
        Failure::Processor => {
            "Il processore di questo computer non ha le istruzioni che servono ai modelli."
        }
        Failure::Model => {
            "Il modello scelto non si può usare. Scegline un altro nelle Impostazioni."
        }
        Failure::Interrupted => "Il modello si è interrotto. Puoi riprovare.",
    }
}

impl NovaAssistant {
    #[must_use]
    pub fn new(computer: Box<dyn Computer>) -> Self {
        Self {
            computer,
            question: TextEdit::default(),
            problem: None,
            turns: Vec::new(),
            phase: Phase::Idle,
            scroll: 0.0,
        }
    }

    fn add(&mut self, turn: Turn) {
        self.turns.insert(0, turn);
        self.turns.truncate(MAX_TURNS);
        self.scroll = 0.0;
    }

    fn submit(&mut self) {
        let asked = self.question.text().trim().to_owned();
        if asked.is_empty() || self.phase != Phase::Idle {
            return;
        }
        if asked.len() > MAX_QUESTION {
            self.problem = Some("La domanda è troppo lunga. Prova ad accorciarla.".into());
            return;
        }
        self.problem = None;
        self.question = TextEdit::default();
        let applications = self.computer.applications();
        match understand(&asked, &applications) {
            Meaning::Do(command) => {
                let answer = self.perform(&command);
                self.add(Turn {
                    asked,
                    answer,
                    ..Turn::default()
                });
            }
            Meaning::Unknown(name) => self.add(Turn {
                asked,
                answer: format!("Tra le applicazioni e le impostazioni non c'è «{name}»."),
                actions: vec![Command::Find(name)],
                ..Turn::default()
            }),
            Meaning::Question => self.ask(asked, &applications),
        }
    }

    fn perform(&mut self, command: &Command) -> String {
        match self.computer.perform(command) {
            Ok(()) => command.done(),
            Err(problem) => problem,
        }
    }

    fn state(&mut self) -> Option<State> {
        match self.computer.intelligence(&Request::State) {
            Some(Reply::State(state)) => Some(state),
            _ => None,
        }
    }

    fn ask(&mut self, asked: String, applications: &[Known]) {
        let mut actions = suggest(&asked, "", applications);
        let state = self.state();
        if !state.is_some_and(|state| state.is_enabled && state.chosen.is_some()) {
            actions.push(Command::Settings(Page::Intelligence));
            let answer = match state {
                None => {
                    "L'intelligenza artificiale non risponde. Chiudi e riapri questa finestra per riprovare."
                }
                Some(state) if state.is_enabled => {
                    "Per rispondere serve un modello, e non ne hai ancora scelto uno. Posso comunque aprire applicazioni e impostazioni, e cercare tra i documenti."
                }
                Some(_) => {
                    "Per rispondere serve l'intelligenza artificiale di questo computer, che è spenta. Posso comunque aprire applicazioni e impostazioni, e cercare tra i documenti."
                }
            };
            self.add(Turn {
                asked,
                answer: answer.into(),
                actions,
                ..Turn::default()
            });
            return;
        }
        if let Some(mut guide) = guide(&asked, applications) {
            guide.truncate(guide.floor_char_boundary(MAX_GUIDE));
            self.computer.intelligence(&Request::Guide(guide));
        }
        let reply = self.computer.intelligence(&Request::Ask(asked.clone()));
        self.add(Turn {
            asked,
            is_generated: true,
            actions,
            ..Turn::default()
        });
        match reply {
            Some(Reply::Done) => {
                self.phase = Phase::Loading;
                self.read();
            }
            Some(Reply::Failed(failure)) => self.end(explain(failure)),
            _ => self.end(explain(Failure::Interrupted)),
        }
    }

    fn end(&mut self, note: &'static str) {
        self.phase = Phase::Idle;
        if let Some(turn) = self.turns.first_mut() {
            turn.note = Some(note);
        }
    }

    /// Legge ciò che è arrivato della risposta. Vero se è cambiato qualcosa.
    fn read(&mut self) -> bool {
        let Some(state) = self.state() else {
            self.end(explain(Failure::Interrupted));
            return true;
        };
        let Some(turn) = self.turns.first_mut() else {
            return false;
        };
        let before = (turn.answer.len(), self.phase);
        while turn.answer.len() < state.length as usize {
            let rest = Request::Answer(turn.answer.len() as u32);
            match self.computer.intelligence(&rest) {
                Some(Reply::Text(text)) if !text.is_empty() => turn.answer.push_str(&text),
                _ => break,
            }
        }
        if turn.read.is_empty()
            && state.read > 0
            && let Some(Reply::Text(text)) = self.computer.intelligence(&Request::Read)
        {
            turn.read.extend(text.lines().map(String::from));
        }
        let is_changed = before != (turn.answer.len(), state.phase);
        self.phase = state.phase;
        if state.phase != Phase::Idle {
            return is_changed;
        }
        let applications = self.computer.applications();
        if let Some(turn) = self.turns.first_mut() {
            turn.actions = suggest(&turn.asked, &turn.answer, &applications);
        }
        self.end(match state.ending {
            Some(Ending::Complete) => "Può contenere errori: controlla ciò che conta.",
            Some(Ending::Cut) => "La risposta era troppo lunga e si ferma qui.",
            Some(Ending::Failed(failure)) => explain(failure),
            // Senza una fine, l'ha interrotta la scelta di spegnere o di togliere un permesso.
            Some(Ending::Stopped) | None => "La risposta è stata fermata.",
        });
        true
    }

    fn activate(&mut self, id: WidgetId) {
        match id {
            ASK => self.submit(),
            STOP => {
                self.computer.intelligence(&Request::Stop);
                self.read();
            }
            _ => {
                let turns = (0..).zip(&self.turns);
                let mut actions = turns.flat_map(|(turn, one)| {
                    let actions = (turn * MAX_ACTIONS..).zip(&one.actions);
                    actions.map(|(index, command)| (ACTION.item(index), command.clone()))
                });
                let command = actions.find(|(other, _)| *other == id);
                drop(actions);
                if let Some((_, command)) = command {
                    self.problem = self.computer.perform(&command).err();
                }
            }
        }
    }
}

impl Application for NovaAssistant {
    fn layers(&self, _theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.show(width, height)
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(id) => self.activate(id),
            Action::Edit(QUESTION, command) => {
                self.question.apply(command);
            }
            Action::Submit(QUESTION) => self.submit(),
            Action::Scroll(LIST, offset) => self.scroll = offset,
            _ => {}
        }
    }

    fn pause(&self) -> Option<Duration> {
        (self.phase != Phase::Idle).then_some(WORKING)
    }

    fn work(&mut self) -> bool {
        self.phase != Phase::Idle && self.read()
    }
}
