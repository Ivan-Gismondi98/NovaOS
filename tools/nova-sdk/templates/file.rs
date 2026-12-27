//! Conta righe e parole di un file scelto dall'utente. Non serve alcun permesso: l'applicazione riceve solo quel file.

use std::process::ExitCode;
use std::time::Duration;

use nova_app::files::{self, Answer, File, Opening, Saving};
use nova_app::ui::core::{Action, ButtonStyle, Layer, Node, Rect, Surface, TextRole, WidgetId};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Window};

const WINDOW: WidgetId = WidgetId::new("finestra");
const OPEN: WidgetId = WidgetId::new("apri");
const SAVE: WidgetId = WidgetId::new("salva");

const MAX_LENGTH: u32 = 1 << 20;

#[derive(Default)]
struct Words {
    report: Option<String>,
    message: String,
    /// Finestre di scelta ancora aperte.
    opening: Option<Opening>,
    saving: Option<Saving>,
}

/// Che cosa contiene un file.
fn report(file: &File) -> Result<String, &'static str> {
    let text = str::from_utf8(&file.content).map_err(|_| "Il file non contiene testo.")?;
    let (lines, words) = (text.lines().count(), text.split_whitespace().count());
    Ok(format!("{}: {lines} righe, {words} parole", file.name))
}

impl Application for Words {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let is_waiting = self.opening.is_some() || self.saving.is_some();
        let open = Node::button(OPEN, "Apri un file…", ButtonStyle::Primary);
        let save = Node::button(SAVE, "Salva il risultato…", ButtonStyle::Secondary);
        let content = Node::column([
            Node::text("Conta parole", TextRole::Heading),
            Node::row([
                open.disabled(is_waiting),
                save.disabled(is_waiting || self.report.is_none()),
            ])
            .gap(base::SPACE_2),
            Node::paragraph(self.report.as_deref().unwrap_or_default(), TextRole::Body),
            Node::paragraph(&self.message, TextRole::Caption),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Conta parole", area, content)]
    }

    fn act(&mut self, action: Action) {
        self.message.clear();
        match action {
            Action::Activate(OPEN) => match files::open(&["txt", "md"], MAX_LENGTH) {
                Ok(opening) => self.opening = Some(opening),
                Err(error) => self.message = error.to_string(),
            },
            Action::Activate(SAVE) => {
                let report = self.report.as_deref().unwrap_or_default();
                match files::save("risultato.txt", report.as_bytes()) {
                    Ok(saving) => self.saving = Some(saving),
                    Err(error) => self.message = error.to_string(),
                }
            }
            _ => {}
        }
    }

    /// Finché una scelta è aperta il sistema chiama `work` ogni decimo di secondo.
    fn pause(&self) -> Option<Duration> {
        let is_waiting = self.opening.is_some() || self.saving.is_some();
        is_waiting.then_some(Duration::from_millis(100))
    }

    fn work(&mut self) -> bool {
        if let Some(opening) = &self.opening {
            match opening.take() {
                Answer::Waiting => return false,
                Answer::Cancelled => {}
                Answer::Done(file) => match report(&file) {
                    Ok(report) => self.report = Some(report),
                    Err(problem) => self.message = problem.into(),
                },
            }
            self.opening = None;
        }
        if let Some(saving) = &self.saving {
            match saving.take() {
                Answer::Waiting => return false,
                Answer::Cancelled => {}
                Answer::Done(name) => self.message = format!("Salvato in {name}"),
            }
            self.saving = None;
        }
        true
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Conta parole",
        size: (480, 280),
        minimum: (400, 240),
    };
    match nova_app::run(&window, &mut Words::default()) {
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
    fn words_are_counted() {
        let mut file = File {
            name: "lista.txt".into(),
            content: b"pane e latte\nuova\n".into(),
        };
        assert_eq!(report(&file).unwrap(), "lista.txt: 2 righe, 4 parole");
        file.content = vec![0xff];
        assert!(report(&file).is_err());
    }
}
