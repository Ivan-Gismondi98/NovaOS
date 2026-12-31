//! Aspetto della finestra.

use nova_intelligence_protocol::Phase;
use nova_ui::core::{Align, ButtonStyle, Layer, Length, Node, Rect, Surface, TextRole, WidgetId};
use nova_ui::theme::base;

use crate::assistant::{MAX_ACTIONS, NovaAssistant, TITLE, Turn};

const WINDOW: WidgetId = WidgetId::new("finestra");
/// Campo della domanda.
pub const QUESTION: WidgetId = WidgetId::new("domanda");
pub(crate) const ASK: WidgetId = WidgetId::new("chiedi");
pub(crate) const STOP: WidgetId = WidgetId::new("ferma");
pub(crate) const LIST: WidgetId = WidgetId::new("richieste");
pub(crate) const ACTION: WidgetId = WidgetId::new("proposta");

/// Che cosa si può scrivere.
const EXAMPLES: [&str; 4] = [
    "«Apri RustyFiles»",
    "«Vai alle impostazioni del Wi-Fi»",
    "«Cerca bolletta»",
    "«Come cambio la password?»",
];

fn caption(text: impl Into<String>) -> Node {
    Node::paragraph(text, TextRole::Caption)
}

impl NovaAssistant {
    pub(crate) fn show(&self, width: f32, height: f32) -> Vec<Layer> {
        let button = if self.phase == Phase::Idle {
            Node::button(ASK, "Chiedi", ButtonStyle::Primary)
                .disabled(self.question.text().trim().is_empty())
        } else {
            Node::button(STOP, "Ferma", ButtonStyle::Secondary)
        };
        let field = Node::field(
            QUESTION,
            "Domanda o comando",
            "Scrivi una domanda o un comando",
            &self.question,
        )
        .error(self.problem.clone());
        let ask = Node::row([field, button])
            .gap(base::SPACE_2)
            .width(Length::Fill);
        let turns = if self.turns.is_empty() {
            vec![show_examples()]
        } else {
            let turns = (0..).zip(&self.turns);
            let turns = turns.map(|(index, turn)| {
                let is_waiting = index == 0 && self.phase != Phase::Idle;
                show_turn(index, turn, is_waiting.then_some(self.phase))
            });
            turns.collect()
        };
        let turns = Node::column(turns).gap(base::SPACE_3).width(Length::Fill);
        let list = Node::column([Node::scroll(LIST, "Richieste", self.scroll, turns)])
            .width(Length::Fill)
            .height(Length::Fill);
        let note = caption(
            "Ciò che scrivi resta su questo computer. L'assistente apre, cerca e propone: nulla cambia senza una tua conferma.",
        );
        let root = Node::column([ask, list, note])
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .align(Align::Stretch);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, TITLE, area, root)]
    }
}

fn show_examples() -> Node {
    let mut nodes = vec![Node::text("Puoi scrivere, per esempio", TextRole::Heading)];
    nodes.extend(EXAMPLES.map(|example| Node::paragraph(example, TextRole::Body)));
    Node::column(nodes).gap(base::SPACE_2).width(Length::Fill)
}

/// `phase` è presente se il modello sta ancora rispondendo.
fn show_turn(index: u32, turn: &Turn, phase: Option<Phase>) -> Node {
    let mut nodes = vec![Node::paragraph(&turn.asked, TextRole::Label)];
    let lines = turn.answer.lines().filter(|line| !line.trim().is_empty());
    nodes.extend(lines.map(|line| Node::paragraph(line.trim_end(), TextRole::Body)));
    if turn.is_generated && !turn.answer.is_empty() {
        nodes.push(caption(if turn.read.is_empty() {
            "Oltre alla domanda non ha letto nulla di tuo.".into()
        } else {
            format!("Per rispondere ha letto: {}.", turn.read.join(", "))
        }));
    }
    let note = match phase {
        Some(Phase::Loading) => Some("Preparo il modello. La prima volta serve qualche secondo."),
        Some(_) => Some("Sta rispondendo."),
        None => turn.note,
    };
    nodes.extend(note.map(caption));
    let actions = (index * MAX_ACTIONS..).zip(&turn.actions);
    let actions = actions.map(|(index, command)| {
        Node::row([
            Node::button(ACTION.item(index), command.label(), ButtonStyle::Secondary),
            Node::spacer().height(Length::Content),
        ])
    });
    nodes.extend(actions);
    Node::column(nodes)
        .gap(base::SPACE_2)
        .padding(base::SPACE_3)
        .width(Length::Fill)
        .surface(Surface::Card)
}
