//! La finestra usata come farebbe una persona, con servizi finti.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Modifiers, Point, Scale, Size};
use nova_preferences::Preferences;
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_security::{Computer, Entry, Facts, Outcome, Refusal, Security, Viewer};

const ENTER: u16 = 0x28;
/// Operazioni di ogni lettura.
const LINES: u64 = 12;

#[derive(Default)]
struct World {
    viewer: Option<Viewer>,
    /// Numero dell'ultima operazione.
    last: u64,
    next: u64,
    passwords: Vec<String>,
    answer: Option<Result<(), Refusal>>,
    is_gone: bool,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

fn entry(number: u64) -> Entry {
    let (action, result) = match number % 4 {
        0 => ("accesso", Outcome::Failure),
        1 => ("accesso", Outcome::Success),
        2 => ("sistema-avviato", Outcome::Success),
        _ => ("amministrazione", Outcome::Denied),
    };
    Entry {
        number,
        date: Some(1_798_243_200 + number * 60),
        origin: "identita".into(),
        action: action.into(),
        subject: "mario".into(),
        result,
    }
}

impl Computer for Fake {
    fn facts(&mut self) -> Facts {
        Facts::default()
    }

    fn viewer(&mut self) -> Option<Viewer> {
        self.0.borrow().viewer
    }

    fn unlock(&mut self, password: &str) {
        let world = &mut *self.0.borrow_mut();
        world.passwords.push(password.into());
        world.answer = Some(match password {
            "giusta" => Ok(()),
            "ancora" => Err(Refusal::Blocked(30)),
            _ => Err(Refusal::Wrong),
        });
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.0.borrow_mut().answer.take()
    }

    fn read(&mut self, is_restart: bool) -> Option<Vec<Entry>> {
        let world = &mut *self.0.borrow_mut();
        if world.is_gone {
            return None;
        }
        if is_restart {
            world.next = world.last;
        }
        let first = world.next.saturating_sub(LINES);
        let entries = (first + 1..=world.next).rev().map(entry).collect();
        world.next = first;
        Some(entries)
    }
}

struct Window {
    fake: Fake,
    security: Security,
    view: View,
}

impl Window {
    fn new(viewer: Option<Viewer>, last: u64) -> Self {
        let fake = Fake(Rc::new(RefCell::new(World {
            viewer,
            last,
            ..World::default()
        })));
        let mut window = Self {
            security: Security::new(Box::new(fake.clone())),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(720, 600);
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
        self.view.handle(&mut self.security, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.security).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.security)
    }

    fn has_text(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| {
            let description = node.description.as_deref().unwrap_or_default();
            node.name.contains(text) || description.contains(text)
        })
    }

    fn rows(&mut self) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        let rows = nodes.filter(|node| node.role == Role::ListItem);
        rows.map(|node| node.name).collect()
    }

    /// Con Invio, perché il componente può essere fuori dalla parte che si vede.
    fn press(&mut self, name: &str) {
        let node = self
            .nodes()
            .into_iter()
            .rfind(|node| {
                let is_usable = matches!(node.role, Role::Button | Role::Radio | Role::ListItem);
                is_usable && node.name.starts_with(name)
            })
            .unwrap_or_else(|| panic!("{name} assente"));
        assert!(!node.disabled, "{name} non disponibile");
        let id = node.id.unwrap();
        self.security.act(nova_ui::core::Action::Activate(id));
        self.check();
    }

    fn click_field(&mut self) {
        let mut nodes = self.nodes().into_iter();
        let field = nodes.find(|node| node.role == Role::TextField).unwrap();
        let center = field.bounds.center();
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

    fn write(&mut self, text: &str) {
        for character in text.chars() {
            self.send(EventKind::Text(character));
        }
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code: ENTER,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
            });
        }
        while self.security.pause() == Some(Duration::from_millis(100)) {
            self.security.work();
        }
        self.check();
    }

    fn open_log(&mut self) {
        self.press("Registro");
        self.click_field();
        self.write("giusta");
    }
}

#[test]
fn what_is_missing_is_said() {
    // Il computer finto non sa se Secure Boot è attivo: non deve sembrare una protezione né un difetto accertato.
    let mut window = Window::new(Some(Viewer::Other), 0);
    for text in [
        "Cifrato solo se l'hai scelto",
        "Sconosciuto",
        "Separate",
        "Non risponde",
    ] {
        assert!(window.has_text(text), "{text}");
    }
    window.resize(480, 400);
}

#[test]
fn only_an_administrator_is_asked_for_the_password() {
    let mut window = Window::new(Some(Viewer::Other), 5);
    window.press("Registro");
    assert!(window.has_text("solo un amministratore può leggerlo"));
    let is_field = |node: &SemanticNode| node.role == Role::TextField;
    assert!(!window.nodes().iter().any(is_field));
}

#[test]
fn the_log_opens_with_the_right_password() {
    let mut window = Window::new(Some(Viewer::Administrator), 100);
    window.press("Registro");
    window.click_field();
    window.write("sbagliata");
    assert!(window.has_text("Password errata"));
    assert!(window.rows().is_empty());
    window.write("giusta");
    assert_eq!(window.fake.0.borrow().passwords, ["sbagliata", "giusta"]);
    let rows = window.rows();
    assert_eq!(rows.len(), 48);
    assert!(rows[0].starts_with("Accesso: non riuscita"), "{}", rows[0]);
    window.press("Mostra altre");
    window.press("Mostra altre");
    assert_eq!(window.rows().len(), 100);
    assert!(window.has_text("Non ce ne sono di più vecchie."));
}

#[test]
fn too_many_attempts_must_wait() {
    let mut window = Window::new(Some(Viewer::Administrator), 5);
    window.press("Registro");
    window.click_field();
    window.write("ancora");
    assert!(window.has_text("Troppi tentativi. Riprova tra 30 secondi"));
    window.write("giusta");
    assert_eq!(window.fake.0.borrow().passwords, ["ancora"]);
}

#[test]
fn filters_and_updates_start_from_the_last_operation() {
    let mut window = Window::new(Some(Viewer::Administrator), 20);
    window.open_log();
    window.press("Da controllare");
    assert_eq!(window.rows().len(), 10);
    window.press("Accessi e utenti");
    assert_eq!(window.rows().len(), 15);
    window.fake.0.borrow_mut().last = 21;
    window.press("Aggiorna");
    assert_eq!(window.rows().len(), 16);
    window.press("Accesso");
    assert!(window.has_text("Numero 1, segnalata da identita: accesso mario riuscita."));
}

#[test]
fn advice_comes_from_the_protections_and_the_whole_log() {
    // Il firewall del computer finto non risponde.
    let mut window = Window::new(Some(Viewer::Administrator), 60);
    window.press("Consigli");
    assert!(window.has_text("Il firewall non risponde"));
    assert!(window.has_text("Apri il registro per controllare"));
    assert!(!window.has_text("password sbagliate"));
    window.open_log();
    // Un filtro non toglie i consigli.
    window.press("Accessi e utenti");
    window.press("Consigli");
    assert!(window.has_text("Molte password sbagliate per «mario»"));
    // Una su quattro, in sessanta minuti.
    assert!(
        window.has_text(
            "15 password sbagliate in meno di un'ora. L'ultima volta: 26/12/2026, 01:00."
        )
    );
    window.press("Mostra nel registro");
    let rows = window.rows();
    assert_eq!(rows.len(), 30);
    assert!(rows[0].starts_with("Accesso: non riuscita"));
    // Il registro si è chiuso: di ciò che conteneva non si parla più.
    window.fake.0.borrow_mut().is_gone = true;
    window.press("Aggiorna");
    window.press("Consigli");
    assert!(!window.has_text("password sbagliate"));
}

#[test]
fn others_know_who_can_check_the_log() {
    let mut window = Window::new(Some(Viewer::Other), 60);
    window.press("Consigli");
    assert!(window.has_text("li può controllare solo un amministratore"));
}

#[test]
fn words_are_searched_in_the_whole_log() {
    let mut window = Window::new(Some(Viewer::Administrator), 2000);
    window.open_log();
    window.click_field();
    // La data dell'operazione numero 2, la più vecchia con questo nome.
    window.write("acceso 00:02 26/12/2026");
    assert!(window.rows().is_empty() && window.has_text("più indietro"));
    window.press("Mostra altre");
    window.press("Mostra altre");
    let rows = window.rows();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].starts_with("Computer acceso"));
    assert!(window.has_text("Non ce ne sono di più vecchie."));
    // Il filtro si aggiunge alle parole.
    window.press("Accessi e utenti");
    window.press("Mostra altre");
    window.press("Mostra altre");
    assert!(window.rows().is_empty() && window.has_text("Niente da mostrare."));
}

#[test]
fn a_log_that_closes_asks_for_the_password_again() {
    let mut window = Window::new(Some(Viewer::Administrator), 20);
    window.open_log();
    window.fake.0.borrow_mut().is_gone = true;
    window.press("Aggiorna");
    assert!(window.rows().is_empty());
    assert!(window.has_text("Riscrivi la password"));
}

#[test]
fn everything_fits_with_large_text() {
    let mut window = Window::new(Some(Viewer::Administrator), 20);
    let preferences = Preferences::default().changed("testo = 200%").unwrap();
    let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
    window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    window.resize(480, 400);
    window.open_log();
    window.press("Da controllare");
    window.press("Password di amministratore");
    assert_eq!(window.rows().len(), 10);
    window.press("Consigli");
}
