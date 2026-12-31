//! Misure inventate per RustyMonitor: la prova confronta i nomi e l'aspetto, non i numeri.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_ui::core::{Rect, Role, SemanticNode};
use rusty_monitor::{Computer, MemoryLevel, Program, Reading, Usage};

/// Pagine da 4 KiB di quasi mille MB: il testo più largo.
const PAGES: u64 = 240_000;

/// Punti di due cifre in più.
const WIDER: f32 = 32.0;

#[derive(Default)]
struct World {
    time: Duration,
    /// Numero, identificativo e nome.
    running: Vec<(u32, String, String)>,
    stopped: Vec<u32>,
    /// Identificativo dell'applicazione che lavora senza sosta. Le altre sono ferme.
    busy: Option<&'static str>,
}

/// Le applicazioni aperte, come le dice il gestore delle applicazioni.
#[derive(Clone, Default)]
pub(crate) struct Measures(Rc<RefCell<World>>);

impl Measures {
    pub(crate) fn set_running(&self, running: Vec<(u32, String, String)>) {
        let mut world = self.0.borrow_mut();
        world.running = running;
        // Ogni volta è ora di misurare.
        world.time += Duration::from_secs(2);
    }

    pub(crate) fn set_busy(&self, name: &'static str) {
        self.0.borrow_mut().busy = Some(name);
    }

    /// Applicazioni che l'utente ha fermato.
    pub(crate) fn take_stopped(&self) -> Vec<u32> {
        std::mem::take(&mut self.0.borrow_mut().stopped)
    }
}

impl Computer for Measures {
    fn time(&self) -> Duration {
        self.0.borrow().time
    }

    fn read(&mut self) -> Reading {
        let world = self.0.borrow();
        let usage = Usage {
            // Uno dei due processori.
            processor: world.time.as_nanos() as u64,
            pages: PAGES,
            limit: PAGES,
            processors: 2,
        };
        let programs = world.running.iter().map(|(id, name, title)| Program {
            id: *id,
            name: name.clone(),
            title: title.clone(),
            usage: Usage {
                processor: if world.busy == Some(name.as_str()) {
                    usage.processor
                } else {
                    0
                },
                ..usage
            },
        });
        Reading {
            time: world.time,
            machine: Some(usage),
            desktop: Some(usage),
            level: Some(MemoryLevel::Normal),
            programs: programs.collect(),
        }
    }

    fn stop(&mut self, id: u32) -> Result<(), String> {
        self.0.borrow_mut().stopped.push(id);
        Ok(())
    }
}

/// Parte di un componente di RustyMonitor che dipende dal computer.
pub(crate) fn measured(node: &SemanticNode) -> Option<Rect> {
    let bounds = node.bounds;
    match node.role {
        Role::Image => Some(bounds),
        Role::Heading | Role::Text => {
            if node.name.ends_with('%') {
                // Finisce al bordo destro, e quella vera può essere più lunga.
                return Some(Rect::new(
                    bounds.x - WIDER,
                    bounds.y,
                    bounds.width + WIDER,
                    bounds.height,
                ));
            }
            let is_measure = node.name.contains("B di ") || node.name.contains("% del computer");
            is_measure.then_some(bounds)
        }
        Role::ListItem => {
            // Il nome, sopra alle misure, si confronta.
            let half = bounds.height / 2.0;
            Some(Rect::new(bounds.x, bounds.y + half, bounds.width, half))
        }
        _ => None,
    }
}
