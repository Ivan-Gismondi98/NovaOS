//! Misure inventate per RustyMonitor: la prova confronta i nomi e l'aspetto, non i numeri.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_ui::core::{Rect, Role, SemanticNode};
use rusty_monitor::{Computer, MemoryLevel, Program, Reading, Usage};

/// Pagine da 4 KiB di quasi mille MB: il testo più largo.
const PAGES: u64 = 240_000;

#[derive(Default)]
struct World {
    time: Duration,
    /// Numero, identificativo e nome.
    running: Vec<(u32, String, String)>,
    stopped: Vec<u32>,
}

/// Le applicazioni aperte, come le dice il gestore delle applicazioni.
#[derive(Clone, Default)]
pub(crate) struct Measures(Rc<RefCell<World>>);

impl Measures {
    pub(crate) fn set_running(&self, running: Vec<(u32, String, String)>) {
        self.0.borrow_mut().running = running;
    }

    /// Applicazioni che l'utente ha fermato.
    pub(crate) fn take_stopped(&self) -> Vec<u32> {
        std::mem::take(&mut self.0.borrow_mut().stopped)
    }
}

impl Computer for Measures {
    fn read(&mut self) -> Reading {
        let mut world = self.0.borrow_mut();
        world.time += Duration::from_secs(1);
        let usage = Usage {
            // Tutti e due i processori, sempre.
            processor: world.time.as_nanos() as u64 * 2,
            pages: PAGES,
            limit: PAGES,
            processors: 2,
        };
        let programs = world.running.iter().map(|(id, name, title)| Program {
            id: *id,
            name: name.clone(),
            title: title.clone(),
            usage,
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
            let is_measure = node.name.ends_with('%') || node.name.contains("B di ");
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
