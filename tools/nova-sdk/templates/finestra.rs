//! Una finestra con un pulsante che conta, e che ricorda il conto.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use nova_app::ui::core::{Action, ButtonStyle, Layer, Node, Rect, Surface, TextRole, WidgetId};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Window, folders};

// Un nome per ogni componente che l'utente può usare.
const WINDOW: WidgetId = WidgetId::new("finestra");
const ADD: WidgetId = WidgetId::new("aggiungi");
const RESET: WidgetId = WidgetId::new("azzera");

/// Lo stato dell'applicazione. La schermata si ricava sempre da qui.
struct Counter {
    count: u64,
    file: PathBuf,
    problem: Option<String>,
}

impl Counter {
    fn open(folder: &Path) -> Self {
        let file = folder.join("conto.txt");
        let (count, problem) = match fs::read_to_string(&file) {
            Ok(text) => (text.trim().parse().unwrap_or(0), None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (0, None),
            Err(error) => (0, Some(format!("Conto non letto: {error}"))),
        };
        Self {
            count,
            file,
            problem,
        }
    }

    fn set(&mut self, count: u64) {
        self.count = count;
        let result = fs::write(&self.file, count.to_string());
        self.problem = result
            .err()
            .map(|error| format!("Conto non salvato: {error}"));
    }
}

impl Application for Counter {
    /// La schermata, descritta da capo ogni volta che lo stato cambia.
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let mut children = vec![
            Node::text("Contatore", TextRole::Heading),
            Node::text(format!("Conto: {}", self.count), TextRole::Title),
            Node::row([
                Node::button(ADD, "Aggiungi", ButtonStyle::Primary),
                Node::button(RESET, "Azzera", ButtonStyle::Secondary),
            ])
            .gap(base::SPACE_2),
        ];
        if let Some(problem) = &self.problem {
            children.push(Node::paragraph(problem, TextRole::Body));
        }
        let content = Node::column(children)
            .gap(base::SPACE_3)
            .padding(base::SPACE_4)
            .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Contatore", area, content)]
    }

    /// L'utente ha usato un componente, con mouse, dita o tastiera.
    fn act(&mut self, action: Action) {
        match action {
            Action::Activate(ADD) => self.set(self.count + 1),
            Action::Activate(RESET) => self.set(0),
            _ => {}
        }
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Contatore",
        size: (420, 260),
        minimum: (320, 200),
    };
    let mut counter = Counter::open(Path::new(folders::DATA));
    match nova_app::run(&window, &mut counter) {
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
    fn the_count_is_kept() {
        let folder = std::env::temp_dir().join(format!("contatore-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut counter = Counter::open(&folder);
        counter.act(Action::Activate(ADD));
        counter.act(Action::Activate(ADD));
        assert_eq!(Counter::open(&folder).count, 2);
        counter.act(Action::Activate(RESET));
        assert_eq!(Counter::open(&folder).count, 0);
        fs::remove_dir_all(&folder).unwrap();
    }
}
