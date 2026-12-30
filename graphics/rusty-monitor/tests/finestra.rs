//! La finestra usata come farebbe una persona, con misure finte.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Modifiers, Point, Scale, Size};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_monitor::{Computer, MemoryLevel, Monitor, Program, Reading, Usage};

const ENTER: u16 = 0x28;

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    reading: Reading,
    stopped: Vec<u32>,
    is_stuck: bool,
}

impl Computer for Fake {
    fn time(&self) -> Duration {
        self.0.borrow().reading.time
    }

    fn read(&mut self) -> Reading {
        self.0.borrow().reading.clone()
    }

    fn stop(&mut self, id: u32) -> Result<(), String> {
        let mut state = self.0.borrow_mut();
        if state.is_stuck {
            return Err("Non si è fermata.".into());
        }
        state.stopped.push(id);
        Ok(())
    }
}

fn usage(milliseconds: u64, pages: u64) -> Usage {
    Usage {
        processor: milliseconds * 1_000_000,
        pages,
        limit: 250_000,
        processors: 1,
    }
}

fn program(id: u32, name: &str, title: &str, usage: Usage) -> Program {
    Program {
        id,
        name: name.into(),
        title: title.into(),
        usage,
    }
}

struct Window {
    computer: Fake,
    monitor: Monitor,
    view: View,
}

impl Window {
    fn new() -> Self {
        let computer = Fake::default();
        computer.0.borrow_mut().reading = Reading {
            time: Duration::from_secs(1),
            machine: Some(usage(1000, 100_000)),
            desktop: Some(usage(100, 2000)),
            level: Some(MemoryLevel::Normal),
            programs: vec![
                program(1, "ricette", "Ricette", usage(10, 1000)),
                program(2, "rustymonitor", "RustyMonitor", usage(20, 3000)),
            ],
        };
        let mut window = Self {
            monitor: Monitor::new(Box::new(computer.clone())),
            computer,
            view: View::new(true).unwrap(),
        };
        window.resize(760, 600);
        window
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.monitor, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.monitor).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Passano due secondi, in cui cambia ciò che dice `change`.
    fn after(&mut self, change: impl FnOnce(&mut Reading)) {
        assert_eq!(self.monitor.pause(), Some(Duration::from_secs(2)));
        let mut state = self.computer.0.borrow_mut();
        state.reading.time += Duration::from_secs(2);
        change(&mut state.reading);
        drop(state);
        assert_eq!(self.monitor.pause(), Some(Duration::ZERO));
        assert!(self.monitor.work());
        self.check();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.monitor)
    }

    fn has_text(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.name == text)
    }

    /// Nome e misure di ogni riga.
    fn rows(&mut self) -> Vec<(String, String)> {
        let nodes = self.nodes().into_iter();
        let rows = nodes.filter(|node| node.role == Role::ListItem);
        rows.map(|node| (node.name, node.value.unwrap_or_default()))
            .collect()
    }

    fn click(&mut self, role: Role, name: &str) {
        // Una domanda sta sopra alla finestra, quindi i suoi componenti sono gli ultimi.
        let node = self
            .nodes()
            .into_iter()
            .rfind(|node| node.role == role && node.name == name)
            .unwrap_or_else(|| panic!("{name} assente"));
        assert!(!node.disabled, "{name} non disponibile");
        let center = node.bounds.center();
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (center.x * unit) as i32,
            y: (center.y * unit) as i32,
        };
        let time = Duration::ZERO;
        self.send(EventKind::PointerMoved { time, position });
        for is_pressed in [true, false] {
            self.send(EventKind::PointerButton {
                time,
                button: Button::Primary,
                is_pressed,
            });
        }
    }
}

#[test]
fn waking_up_early_measures_nothing() {
    let mut window = Window::new();
    window.after(|_| {});
    let before = window.rows();
    let mut state = window.computer.0.borrow_mut();
    state.reading.time += Duration::from_millis(1500);
    state.reading.programs.clear();
    drop(state);
    assert!(!window.monitor.work());
    assert_eq!(window.monitor.pause(), Some(Duration::from_millis(500)));
    assert_eq!(window.rows(), before);
}

#[test]
fn rows_say_who_works_and_how_much() {
    let mut window = Window::new();
    let names = |window: &mut Window| -> Vec<String> {
        window.rows().into_iter().map(|(name, _)| name).collect()
    };
    let by_name = ["Ricette", "RustyMonitor", "Scrivania", "Sistema"];
    assert_eq!(names(&mut window), by_name);
    assert_eq!(window.rows()[0].1, "Processore …, memoria 4,0 MB");
    window.after(|reading| {
        reading.machine = Some(usage(2000, 125_000));
        reading.programs[0].usage = usage(510, 5000);
    });
    let rows = window.rows();
    assert_eq!(rows[0].1, "Processore 25,0%, memoria 20,4 MB");
    assert_eq!(rows[3].1, "Processore 25,0%, memoria 471,0 MB");
    assert!(window.has_text("50%"));
    assert!(window.has_text("512,0 MB di 1,0 GB"));

    window.click(Role::Radio, "Memoria");
    let by_memory = ["Sistema", "Ricette", "RustyMonitor", "Scrivania"];
    assert_eq!(names(&mut window), by_memory);
    // La scelta segue l'applicazione, non la posizione.
    window.click(Role::ListItem, "Ricette");
    window.click(Role::Radio, "Nome");
    let chosen = window
        .nodes()
        .into_iter()
        .find(|node| node.role == Role::ListItem && node.selected == Some(true));
    assert_eq!(chosen.unwrap().name, "Ricette");
}

#[test]
fn only_another_application_can_be_stopped() {
    let mut window = Window::new();
    let can_stop = |window: &mut Window| {
        let mut nodes = window.nodes().into_iter();
        !nodes.find(|node| node.name == "Ferma…").unwrap().disabled
    };
    assert!(!can_stop(&mut window));
    for name in ["Sistema", "Scrivania", "RustyMonitor"] {
        window.click(Role::ListItem, name);
        assert!(!can_stop(&mut window), "{name}");
    }
    window.click(Role::ListItem, "Ricette");
    window.click(Role::Button, "Ferma…");
    // Invio sceglie di non fermarla.
    window.send(EventKind::Key {
        time: Duration::ZERO,
        code: ENTER,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    });
    assert!(window.computer.0.borrow().stopped.is_empty());

    window.computer.0.borrow_mut().is_stuck = true;
    window.click(Role::Button, "Ferma…");
    window.click(Role::Button, "Ferma");
    assert!(window.has_text("Non si è fermata."));
    window.computer.0.borrow_mut().is_stuck = false;
    window.click(Role::Button, "Ferma…");
    window.click(Role::Button, "Ferma");
    assert_eq!(window.computer.0.borrow().stopped, [1]);
    window.after(|reading| drop(reading.programs.remove(0)));
    assert!(window.has_text("«Ricette» è stata fermata."));
    assert_eq!(window.rows().len(), 3);
    assert!(!can_stop(&mut window));
}

#[test]
fn the_memory_left_to_applications_is_told_in_words() {
    let mut window = Window::new();
    assert!(window.has_text("Memoria per le applicazioni: normale."));
    for (level, text) in [
        (
            MemoryLevel::Scarce,
            "scarsa. Quelle nascoste liberano ciò che possono.",
        ),
        (
            MemoryLevel::AlmostFull,
            "quasi piena. Salva e chiudi ciò che non ti serve.",
        ),
    ] {
        window.after(|reading| reading.level = Some(level));
        assert!(window.has_text(&format!("Memoria per le applicazioni: {text}")));
    }
}

#[test]
fn advice_leads_to_the_application() {
    let mut window = Window::new();
    window.click(Role::Button, "Consigli");
    assert!(window.has_text("Niente da segnalare."));
    assert!(window.rows().is_empty());
    let mut work = 10;
    for _ in 0..40 {
        window.after(|reading| {
            work += 1900;
            reading.programs[0].usage = usage(work, 1000);
        });
    }
    assert!(window.has_text("«Ricette» lavora senza sosta"));
    window.click(Role::Button, "Torna all'elenco");
    window.click(Role::Button, "Consigli: 1");
    window.click(Role::Button, "Mostra l'applicazione");
    window.click(Role::Button, "Ferma…");
    assert!(window.has_text("Fermare «Ricette»?"));
    window.click(Role::Button, "Ferma");
    assert_eq!(window.computer.0.borrow().stopped, [1]);
    window.after(|reading| drop(reading.programs.remove(0)));
    window.click(Role::Button, "Consigli");
    assert!(window.has_text("Niente da segnalare."));
}

#[test]
fn a_question_disappears_with_its_application() {
    let mut window = Window::new();
    window.click(Role::ListItem, "Ricette");
    window.click(Role::Button, "Ferma…");
    assert!(window.has_text("Fermare «Ricette»?"));
    window.after(|reading| drop(reading.programs.remove(0)));
    assert!(!window.has_text("Fermare «Ricette»?"));
}

#[test]
fn a_silent_system_and_a_small_window_are_handled() {
    let mut window = Window::new();
    window.after(|reading| {
        *reading = Reading {
            time: reading.time,
            ..Reading::default()
        };
    });
    assert!(window.has_text("Il sistema non risponde"));
    assert!(window.rows().is_empty());
    window.resize(480, 400);
}

#[test]
fn large_text_fits_in_the_smallest_window() {
    let mut window = Window::new();
    let preferences = nova_preferences::Preferences::default()
        .changed("testo = 200%")
        .unwrap();
    let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
    window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    window.resize(480, 400);
    window.after(|reading| reading.level = Some(MemoryLevel::AlmostFull));
    window.click(Role::Button, "Consigli: 1");
    window.resize(480, 900);
    window.click(Role::Button, "Torna all'elenco");
    window.after(|reading| reading.level = Some(MemoryLevel::Normal));
    window.resize(480, 400);
    window.click(Role::ListItem, "Ricette");
    window.resize(480, 900);
    window.click(Role::Button, "Ferma…");
    window.click(Role::Button, "Annulla");
}
