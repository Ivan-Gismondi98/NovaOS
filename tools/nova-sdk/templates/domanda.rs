//! Fa una domanda al modello linguistico del computer e ne mostra la risposta mentre arriva. Il permesso `intelligenza` è in
//! `applicazione.txt`.

use std::process::ExitCode;
use std::time::Duration;

use nova_app::intelligence::{self, Answer, Progress};
use nova_app::ui::core::{
    Action, ButtonStyle, Layer, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Error, Window};

const WINDOW: WidgetId = WidgetId::new("finestra");
const QUESTION: WidgetId = WidgetId::new("domanda");
const ASK: WidgetId = WidgetId::new("chiedi");

/// Ogni quanto si guarda se è arrivato altro testo.
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Questions {
    question: TextEdit,
    answer: Answer,
    message: String,
}

impl Questions {
    fn ask(&mut self) {
        self.answer = Answer::default();
        self.message.clear();
        match intelligence::ask(self.question.text()) {
            Ok(()) => self.answer.progress = Progress::Loading,
            Err(Error::Denied) => {
                self.say("Consenti di usare l'intelligenza artificiale nelle Impostazioni");
            }
            Err(Error::Disabled) => {
                self.say("Accendi l'intelligenza artificiale nelle Impostazioni");
            }
            Err(Error::Invalid) => self.say("Scrivi una domanda, più breve di una pagina"),
            Err(error) => self.say(&format!("Domanda non riuscita: {error}")),
        }
    }

    /// Lo mostra nella finestra e lo scrive nel registro del sistema.
    fn say(&mut self, message: &str) {
        eprintln!("{message}");
        self.message = message.into();
    }

    /// Che cosa dire quando la risposta non cambia più.
    fn finish(&mut self) {
        match self.answer.progress {
            Progress::Complete => self.say("Risposta completa. Può contenere errori"),
            Progress::Cut => self.say("Risposta interrotta"),
            Progress::Failed => self.say("Il modello non è riuscito a rispondere"),
            _ => {}
        }
    }
}

impl Application for Questions {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let is_running = self.answer.progress.is_running();
        let wait = if self.answer.progress == Progress::Loading {
            "Il modello si sta preparando"
        } else {
            &self.message
        };
        let content = Node::column([
            Node::text("Domande", TextRole::Heading),
            Node::field(QUESTION, "Domanda", "Che cosa vuoi sapere?", &self.question),
            Node::row([Node::button(ASK, "Chiedi", ButtonStyle::Primary).disabled(is_running)]),
            Node::paragraph(&self.answer.text, TextRole::Body),
            Node::paragraph(wait, TextRole::Caption),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Domande", area, content)]
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(ASK) | Action::Submit(QUESTION)
                if !self.answer.progress.is_running() =>
            {
                self.ask();
            }
            Action::Edit(QUESTION, command) => {
                self.question.apply(command);
            }
            _ => {}
        }
    }

    fn pause(&self) -> Option<Duration> {
        self.answer.progress.is_running().then_some(PAUSE)
    }

    fn work(&mut self) -> bool {
        match intelligence::answer() {
            Ok(answer) if answer == self.answer => return false,
            Ok(answer) => self.answer = answer,
            Err(error) => {
                self.answer.progress = Progress::Failed;
                eprintln!("{error}");
            }
        }
        self.finish();
        true
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Domande",
        size: (520, 420),
        minimum: (400, 360),
    };
    match nova_app::run(&window, &mut Questions::default()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_that_does_not_start_is_explained() {
        let mut questions = Questions::default();
        questions.act(Action::Activate(ASK));
        assert!(questions.message.starts_with("Scrivi una domanda"));
        assert_eq!(questions.pause(), None);
        // Mentre arriva la risposta non se ne può fare un'altra.
        questions.answer.progress = Progress::Answering;
        questions.message.clear();
        questions.act(Action::Activate(ASK));
        assert!(questions.message.is_empty());
        assert_eq!(questions.pause(), Some(PAUSE));
    }
}
