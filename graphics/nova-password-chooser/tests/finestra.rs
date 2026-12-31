//! La finestra usata come farebbe una persona, con un orologio finto. La cifratura è quella vera.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::{RefCell, RefMut};
use std::io;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Point, Scale, Size};
use nova_password_archive::{Archive, Entry, RecoveryKey};
use nova_password_chooser::{Chooser, MINIMUM, Owner, SIZE, Services};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};

const PASSWORD: &str = "cavallo batteria graffetta";
const SITE: &str = "https://posta.example";

#[derive(Default)]
struct World {
    file: Option<Vec<u8>>,
    is_broken: bool,
    now: Duration,
    given: Vec<(String, String)>,
    refusal: Option<String>,
    is_gone: bool,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

impl Services for Fake {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        let world = self.0.borrow();
        if world.is_broken {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(world.file.clone())
    }

    fn now(&self) -> Duration {
        self.0.borrow().now
    }
}

impl Owner for Fake {
    fn give(&mut self, user: &str, password: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.given.push((user.into(), password.into()));
        world.refusal.take().map_or(Ok(()), Err)
    }

    fn is_gone(&self) -> bool {
        self.0.borrow().is_gone
    }
}

/// Un archivio con queste voci: nome, sito, nome utente e password.
fn archive(entries: &[[&str; 4]]) -> Vec<u8> {
    let mut last = 0_u8;
    let mut random = |target: &mut [u8]| {
        for byte in target {
            last = last.wrapping_mul(31).wrapping_add(7);
            *byte = last;
        }
        Ok(())
    };
    let recovery = RecoveryKey::generate(&mut random).unwrap();
    let mut archive = Archive::create(PASSWORD, &recovery, &mut random).unwrap();
    let entries = entries.iter().map(|[title, site, user, password]| Entry {
        title: String::from(*title).into(),
        site: String::from(*site).into(),
        user: String::from(*user).into(),
        password: String::from(*password).into(),
        ..Entry::default()
    });
    archive.entries = entries.collect();
    archive.write(&mut random).unwrap()
}

struct Window {
    chooser: Chooser,
    fake: Fake,
    view: View,
}

impl Window {
    fn new(world: World, origin: &str) -> Self {
        let fake = Fake(Rc::new(RefCell::new(world)));
        let (services, asker) = (Box::new(fake.clone()), Box::new(fake.clone()));
        let mut window = Self {
            chooser: Chooser::new(services, "NOVA Browser", origin, asker).unwrap(),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(MINIMUM);
        window.resize(SIZE);
        window.send(EventKind::Focused(true));
        window
    }

    fn with(entries: &[[&str; 4]], origin: &str) -> Self {
        let world = World {
            file: Some(archive(entries)),
            ..World::default()
        };
        Self::new(world, origin)
    }

    fn world(&self) -> RefMut<'_, World> {
        self.fake.0.borrow_mut()
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.chooser, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.settle(&mut self.chooser);
        self.view.invalidate();
        let problems = self.view.state(&self.chooser).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.chooser)
    }

    #[track_caller]
    fn see(&mut self, text: &str) {
        let nodes = self.nodes();
        let is_shown = nodes.iter().any(|node| {
            let problem = node.description.as_deref().unwrap_or_default();
            node.name.contains(text) || problem.contains(text)
        });
        let names: Vec<_> = nodes.into_iter().map(|node| node.name).collect();
        assert!(is_shown, "{text} assente: {names:?}");
    }

    fn uses(&mut self) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        let nodes = nodes.filter(|node| node.role == Role::Button && node.name.starts_with("Usa"));
        nodes.map(|node| node.name).collect()
    }

    #[track_caller]
    fn click(&mut self, name: &str) {
        let mut nodes = self.nodes().into_iter();
        let node = nodes.find(|node| node.role == Role::Button && node.name == name);
        let center = node.unwrap().bounds.center();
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

    /// Il campo ha già il focus.
    fn unlock(&mut self, password: &str) {
        for letter in password.chars() {
            self.send(EventKind::Text(letter));
        }
        self.click("Apri");
        while self.nodes().iter().any(|node| node.name == "Un momento…") {
            thread::sleep(Duration::from_millis(5));
            self.chooser.work();
            self.check();
        }
    }
}

#[test]
fn only_the_chosen_entry_of_the_same_site_is_given() {
    let mut window = Window::with(
        &[
            ["Posta", "posta.example", "mario", "zattera"],
            ["Lavoro", "https://posta.example/entra", "rossi", "fiume"],
            [
                "Finta",
                "https://posta.example.truffa.example",
                "mario",
                "no",
            ],
            ["Altra", "https://www.posta.example", "mario", "no"],
            ["In chiaro", "http://posta.example", "mario", "no"],
            ["Appunto", "", "mario", "no"],
            ["Vuota", SITE, "", ""],
        ],
        SITE,
    );
    window.see("Password per https://posta.example");
    window.see("NOVA Browser riceverà solo");
    assert!(window.uses().is_empty());
    window.unlock("sbagliata");
    window.see("Non è quella giusta");
    assert!(window.world().given.is_empty());
    // Il primo carattere scritto si aggiunge: si ricomincia con una finestra nuova.
    let file = window.world().file.clone();
    let world = World {
        file,
        ..World::default()
    };
    let mut window = Window::new(world, SITE);
    window.unlock(PASSWORD);
    assert_eq!(window.uses(), ["Usa «mario»", "Usa «rossi»"]);
    window.resize(MINIMUM);
    window.resize(SIZE);
    window.world().refusal = Some("Troppo lunghi.".into());
    window.click("Usa «rossi»");
    window.see("Troppo lunghi.");
    assert!(!window.chooser.is_finished());
    window.world().given.clear();
    window.click("Usa «rossi»");
    assert!(window.chooser.is_finished());
    assert_eq!(window.world().given, [("rossi".into(), "fiume".into())]);
}

#[test]
fn a_site_without_entries_is_explained_only_after_the_password() {
    let mut window = Window::with(
        &[["Posta", SITE, "mario", "zattera"]],
        "http://posta.example",
    );
    window.see("non è cifrata");
    window.unlock(PASSWORD);
    window.see("Nessuna voce per questo sito");
    window.see("http://posta.example come sito");
    window.click("Chiudi");
    assert!(window.chooser.is_finished() && window.world().given.is_empty());
}

#[test]
fn without_a_usable_archive_the_window_says_so() {
    let mut window = Window::new(World::default(), SITE);
    window.see("Non c'è ancora un archivio");
    window.click("Chiudi");
    assert!(window.chooser.is_finished());

    let world = World {
        is_broken: true,
        ..World::default()
    };
    Window::new(world, SITE).see("non si riesce a leggere");

    let world = World {
        file: Some(vec![1; 5000]),
        ..World::default()
    };
    let mut window = Window::new(world, SITE);
    window.unlock(PASSWORD);
    window.see("alterato o incompleto");
}

#[test]
fn the_window_ends_with_the_program_or_after_five_minutes() {
    let mut window = Window::new(World::default(), SITE);
    window.chooser.work();
    assert!(!window.chooser.is_finished());
    window.world().is_gone = true;
    window.chooser.work();
    assert!(window.chooser.is_finished());

    let mut window = Window::with(&[["Posta", SITE, "mario", "zattera"]], SITE);
    window.unlock(PASSWORD);
    window.world().now = Duration::from_secs(5 * 60 - 1);
    window.chooser.work();
    assert!(!window.chooser.is_finished());
    window.world().now = Duration::from_secs(5 * 60 + 1);
    window.click("Usa «mario»");
    assert!(window.chooser.is_finished() && window.world().given.is_empty());
}

#[test]
fn only_a_site_can_ask() {
    let fake = Fake(Rc::default());
    for origin in [
        "",
        "about:blank",
        "https://posta.example/entra",
        "file:///a",
    ] {
        let (services, asker) = (Box::new(fake.clone()), Box::new(fake.clone()));
        assert!(Chooser::new(services, "NOVA Browser", origin, asker).is_none());
    }
}
