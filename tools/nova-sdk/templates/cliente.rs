//! Una finestra che chiede a un servizio di contare le parole di un testo. Il servizio è un altro pacchetto, creato con il
//! modello `servizio` e nominato in `applicazione.txt`: va installato per primo.

use std::process::ExitCode;
use std::time::Duration;

use nova_app::service::{self, Service};
use nova_app::ui::core::{
    Action, ButtonStyle, Layer, Node, Rect, Surface, TextEdit, TextRole, WidgetId,
};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Error, Window};

const WINDOW: WidgetId = WidgetId::new("finestra");
const TEXT: WidgetId = WidgetId::new("testo");
const COUNT: WidgetId = WidgetId::new("conta");

/// Il pacchetto che offre il servizio, come in `applicazione.txt`.
const PACKAGE: &str = "conta-parole";
/// Quanto attendere una risposta: intanto la finestra non risponde.
const LIMIT: Duration = Duration::from_secs(2);

struct Text {
    service: Result<Service, Error>,
    edit: TextEdit,
    message: String,
}

impl Text {
    fn count(&self) -> Result<String, String> {
        let service = self.service.as_ref().map_err(ToString::to_string)?;
        let answer = service.ask(self.edit.text().as_bytes(), LIMIT);
        report(&answer.map_err(|error| error.to_string())?)
    }
}

/// Che cosa mostrare di una risposta. Anche un servizio può sbagliare.
fn report(answer: &[u8]) -> Result<String, String> {
    let answer = str::from_utf8(answer).unwrap_or_default();
    let (words, texts) = answer.split_once(' ').ok_or("Risposta non valida")?;
    Ok(format!("Parole: {words}. Testi contati finora: {texts}."))
}

impl Application for Text {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let content = Node::column([
            Node::text("Parole", TextRole::Heading),
            Node::field(TEXT, "Testo", "Scrivi qualcosa", &self.edit),
            Node::button(COUNT, "Conta", ButtonStyle::Primary),
            Node::paragraph(&self.message, TextRole::Body),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Parole", area, content)]
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Edit(TEXT, command) => self.edit.apply(command),
            Action::Activate(COUNT) | Action::Submit(TEXT) => {
                self.message = self.count().unwrap_or_else(|problem| {
                    eprintln!("{problem}");
                    problem
                });
            }
            _ => {}
        }
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Parole",
        size: (460, 300),
        minimum: (360, 260),
    };
    let mut text = Text {
        service: service::connect(PACKAGE),
        edit: TextEdit::default(),
        message: String::new(),
    };
    match nova_app::run(&window, &mut text) {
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
    fn an_answer_is_shown() {
        assert_eq!(
            report(b"4 2").unwrap(),
            "Parole: 4. Testi contati finora: 2."
        );
        assert!(report(b"").is_err());
        assert!(report(&[0xff]).is_err());
    }
}
