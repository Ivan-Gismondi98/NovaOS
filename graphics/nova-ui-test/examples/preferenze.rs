//! Disegna su Linux le immagini attese dallo scenario `preferenze`: due finestre con componenti, le loro cornici e
//! lo sfondo, con ogni aspetto che la prova sceglie. Vanno cambiati insieme a `src/preferences.rs`.

#[path = "../../nova-compositor/examples/comune/mod.rs"]
mod comune;

use std::path::Path;

use comune::{Desk, Outcome};
use nova_display_protocol::{Configuration, EventKind};
use nova_preferences::Preferences;
use nova_ui::View;
use nova_ui_test::Shopping;
use nova_ui_test::choices::theme;
use nova_ui_test::steps::{SIZE, STEPS, TITLES};
use nova_window_manager::{ClientId, MemoryId};

struct Program {
    app: Shopping,
    view: View,
    client: ClientId,
    memory: Option<MemoryId>,
}

impl Program {
    fn open(desk: &mut Desk, title: &str) -> Outcome<Self> {
        Ok(Self {
            app: Shopping::new(Box::new(|_| {}))?,
            view: View::new(true)?,
            client: desk.ask(SIZE, title)?,
            memory: None,
        })
    }

    /// Legge gli eventi e porta l'immagine all'ultimo stato.
    fn draw(&mut self, desk: &mut Desk) -> Outcome {
        let mut configuration: Option<Configuration> = None;
        for event in desk.events(self.client) {
            if let EventKind::Configured(new) = event {
                configuration = Some(new);
            }
            self.view.handle(&mut self.app, event);
        }
        self.view.draw(&self.app)?;
        let pixels = self.view.image().ok_or("immagine assente")?.frame();
        match (configuration, self.memory) {
            (Some(configuration), _) => {
                self.memory = Some(desk.show(self.client, configuration, pixels)?);
            }
            (None, Some(memory)) => desk.repaint(memory, pixels),
            (None, None) => return Err("finestra senza dimensioni".into()),
        }
        Ok(())
    }
}

fn main() -> Outcome {
    let output = std::env::args_os().nth(1).ok_or("manca la cartella")?;
    let output = Path::new(&output);
    for (name, text) in STEPS {
        let mut desk = Desk::new()?;
        let mut programs = Vec::new();
        for title in TITLES {
            let mut program = Program::open(&mut desk, title)?;
            program.draw(&mut desk)?;
            // La finestra compare, e con lei il focus.
            desk.save(&output.join("inizio.bgrx"))?;
            programs.push(program);
        }
        let (theme, appearance) = theme(
            &Preferences::default()
                .changed(text)
                .map_err(|error| format!("{error:?}"))?,
        )?;
        desk.restyle(theme, appearance)?;
        for program in &mut programs {
            program.draw(&mut desk)?;
        }
        desk.save(&output.join(format!("{name}.bgrx")))?;
    }
    Ok(())
}
