//! Pagina "Intelligenza": accendere e spegnere quella locale, scegliere il modello e fargli una domanda.

use std::time::{Duration, Instant};

use nova_intelligence_protocol::{
    Ending, Failure, MAX_QUESTION, Model, Phase, Reply, Request, State,
};
use nova_ui::core::{Action, ButtonStyle, Length, Node, TextEdit, TextRole, WidgetId};
use nova_ui::size;
use nova_ui::theme::base;

use crate::pages::{caption, group, heading};
use crate::{Page, Settings};

const ENABLED: WidgetId = WidgetId::new("usa-intelligenza");
const MODEL: WidgetId = WidgetId::new("modello");
const MANAGE: WidgetId = WidgetId::new("gestisci-modelli");
/// Campo della domanda.
pub const QUESTION: WidgetId = WidgetId::new("domanda");
const ASK: WidgetId = WidgetId::new("chiedi");
const STOP: WidgetId = WidgetId::new("ferma-risposta");
/// Ogni quanto si legge la risposta mentre arriva.
const WORKING: Duration = Duration::from_millis(200);
/// Ogni quanto si controlla se il modello ha lasciato la memoria.
const LOADED: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub(crate) struct View {
    /// Assente se il servizio non risponde.
    state: Option<State>,
    models: Vec<Model>,
    question: TextEdit,
    /// L'ultima domanda inviata, e la parte di risposta già letta.
    asked: String,
    answer: String,
    read_at: Option<Instant>,
}

fn explain(failure: Failure) -> &'static str {
    match failure {
        Failure::Request => "Questa domanda non si può inviare: è vuota o troppo lunga.",
        Failure::Disabled => "L'intelligenza artificiale è spenta.",
        Failure::Missing => "Questo modello non è più installato. Scegline un altro.",
        Failure::Busy => "Sta già rispondendo. Attendi, o ferma la risposta.",
        Failure::Storage => {
            "La scelta non si può conservare. Controlla lo spazio libero sul disco."
        }
        Failure::Memory => {
            "La memoria libera non basta a questo modello. Chiudi qualche applicazione, o scegli un modello più piccolo."
        }
        Failure::Processor => {
            "Il processore di questo computer non ha le istruzioni che servono ai modelli."
        }
        Failure::Model => {
            "Questo modello non si può usare: è rovinato, o questa versione di NOVA OS non lo conosce."
        }
        Failure::Interrupted => {
            "Il modello si è interrotto. Il computer continua a funzionare: puoi riprovare."
        }
    }
}

impl Settings {
    fn ask_intelligence(&mut self, request: &Request) -> Result<(), Failure> {
        match self.services.intelligence(request) {
            Some(Reply::Failed(failure)) => Err(failure),
            Some(_) => Ok(()),
            None => {
                self.intelligence.state = None;
                Ok(())
            }
        }
    }

    pub(crate) fn open_intelligence(&mut self) {
        let view = &mut self.intelligence;
        view.models.clear();
        if let Some(Reply::Count(count)) = self.services.intelligence(&Request::Models) {
            for index in 0..count {
                let model = self.services.intelligence(&Request::Model(index));
                let Some(Reply::Model(model)) = model else {
                    break;
                };
                view.models.push(model);
            }
        }
        self.read_intelligence();
    }

    /// Vero se qualcosa è cambiato.
    fn read_intelligence(&mut self) -> bool {
        let state = match self.services.intelligence(&Request::State) {
            Some(Reply::State(state)) => Some(state),
            _ => None,
        };
        let view = &mut self.intelligence;
        view.read_at = Some(Instant::now());
        let is_changed = view.state != state;
        view.state = state;
        let length = state.map_or(0, |state| state.length as usize);
        if length < view.answer.len() {
            view.answer.clear();
        }
        while view.answer.len() < length {
            let rest = Request::Answer(view.answer.len() as u32);
            match self.services.intelligence(&rest) {
                Some(Reply::Text(text)) if !text.is_empty() => view.answer.push_str(&text),
                _ => break,
            }
        }
        is_changed
    }

    pub(crate) fn intelligence_pause(&self) -> Option<Duration> {
        let view = &self.intelligence;
        let read_at = view.read_at.filter(|_| self.page == Page::Intelligence)?;
        let state = view.state?;
        let refresh = if state.phase != Phase::Idle {
            WORKING
        } else if state.is_loaded {
            LOADED
        } else {
            return None;
        };
        Some(refresh.saturating_sub(read_at.elapsed()))
    }

    pub(crate) fn work_on_intelligence(&mut self) -> bool {
        self.intelligence_pause()
            .is_some_and(|pause| pause.is_zero())
            && self.read_intelligence()
    }

    pub(crate) fn show_intelligence(&self) -> Vec<Node> {
        let Some(state) = self.intelligence.state else {
            return vec![Node::paragraph(
                "L'intelligenza artificiale non è disponibile. Chiudi e riapri le Impostazioni per riprovare.",
                TextRole::Body,
            )];
        };
        let mut nodes = vec![
            group([
                Node::switch(
                    ENABLED,
                    "Intelligenza artificiale su questo computer",
                    state.is_enabled,
                ),
                caption(
                    "Resta spenta finché non la accendi tu, e NOVA OS funziona allo stesso modo anche senza. Le domande \
                     non lasciano il computer: il modello non può usare la rete, aprire i tuoi file o avviare programmi.",
                ),
            ]),
            self.show_models(&state),
        ];
        if state.is_enabled && state.chosen.is_some() {
            nodes.push(self.show_question(&state));
        }
        nodes
    }

    fn show_models(&self, state: &State) -> Node {
        let mut nodes = vec![heading("Modello")];
        for (index, model) in (0..).zip(&self.intelligence.models) {
            let is_chosen = state.chosen.map(u32::from) == Some(index);
            nodes.push(Node::radio(
                MODEL.item(index),
                format!("{}, {}", model.title, size(model.size)),
                is_chosen,
            ));
        }
        if self.intelligence.models.is_empty() {
            nodes.push(caption(
                "Non ci sono modelli installati. Un amministratore ne può installare uno da RustyStore o da un file.",
            ));
        }
        nodes.push(Node::row([Node::button(
            MANAGE,
            "Installa o rimuovi",
            ButtonStyle::Secondary,
        )]));
        group(nodes)
    }

    fn show_question(&self, state: &State) -> Node {
        let view = &self.intelligence;
        let is_idle = state.phase == Phase::Idle;
        let button = if is_idle {
            Node::button(ASK, "Chiedi", ButtonStyle::Primary)
                .disabled(view.question.text().trim().is_empty())
        } else {
            Node::button(STOP, "Ferma", ButtonStyle::Secondary)
        };
        let mut nodes = vec![
            heading("Prova con una domanda"),
            Node::field(QUESTION, "Domanda", "Scrivi una domanda", &view.question),
            Node::row([button, Node::spacer().height(Length::Content)]).gap(base::SPACE_2),
        ];
        if !view.asked.is_empty() && (!is_idle || state.ending.is_some()) {
            nodes.push(caption(format!("Hai chiesto: {}", view.asked)));
        }
        if !view.answer.is_empty() {
            let lines = view.answer.lines().filter(|line| !line.trim().is_empty());
            nodes.extend(lines.map(|line| Node::paragraph(line.trim_end(), TextRole::Body)));
        }
        let note = match (state.phase, state.ending) {
            (Phase::Loading, _) => "Preparo il modello. La prima volta serve qualche secondo.",
            (Phase::Answering, _) => "Sta rispondendo.",
            (Phase::Idle, None) => {
                "Le risposte possono essere sbagliate, e non si conservano. Il modello lascia la memoria da solo due \
                 minuti dopo l'ultima, o appena chiudi le Impostazioni."
            }
            (Phase::Idle, Some(Ending::Complete)) => {
                "Può contenere errori: controlla ciò che conta."
            }
            (Phase::Idle, Some(Ending::Cut)) => "La risposta era troppo lunga e si ferma qui.",
            (Phase::Idle, Some(Ending::Stopped)) => "Hai fermato la risposta.",
            (Phase::Idle, Some(Ending::Failed(failure))) => explain(failure),
        };
        nodes.push(caption(note));
        group(nodes)
    }

    /// Falso se l'azione non riguarda questa pagina.
    pub(crate) fn act_on_intelligence(&mut self, action: &Action) -> bool {
        if self.page != Page::Intelligence {
            return false;
        }
        let request = match action {
            Action::Edit(QUESTION, command) => {
                self.intelligence.question.apply(*command);
                return true;
            }
            Action::Submit(QUESTION) | Action::Activate(ASK) => return self.send_question(),
            Action::Activate(MANAGE) => {
                self.open(Page::Applications);
                return true;
            }
            Action::Activate(ENABLED) => {
                let state = self.intelligence.state;
                Request::Enable(!state.is_some_and(|state| state.is_enabled))
            }
            Action::Activate(STOP) => Request::Stop,
            Action::Activate(id) => {
                let mut models = (0..).zip(&self.intelligence.models);
                let Some((_, model)) = models.find(|(index, _)| *id == MODEL.item(*index)) else {
                    return false;
                };
                Request::Choose(model.name.clone())
            }
            _ => return false,
        };
        self.perform_intelligence(&request);
        true
    }

    /// Falso se il servizio ha rifiutato.
    fn perform_intelligence(&mut self, request: &Request) -> bool {
        let result = self.ask_intelligence(request);
        self.problem = result.err().map(|failure| explain(failure).into());
        if result == Err(Failure::Missing) {
            self.open_intelligence();
        } else {
            self.read_intelligence();
        }
        result.is_ok()
    }

    fn send_question(&mut self) -> bool {
        let question = self.intelligence.question.text().trim().to_owned();
        let is_idle = (self.intelligence.state).is_some_and(|state| state.phase == Phase::Idle);
        if question.is_empty() || !is_idle {
            return true;
        }
        if question.len() > MAX_QUESTION {
            self.problem = Some(explain(Failure::Request).into());
            return true;
        }
        self.intelligence.answer.clear();
        if self.perform_intelligence(&Request::Ask(question.clone())) {
            self.intelligence.asked = question;
            self.intelligence.question = TextEdit::default();
        }
        true
    }
}
