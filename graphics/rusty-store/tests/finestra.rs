//! La finestra usata come farebbe una persona, con archivi e servizi finti.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::{RefCell, RefMut};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use nova_app_manifest::Manifest;
use nova_display_protocol::{Button, Configuration, EventKind, Modifiers, Point, Scale, Size};
use nova_package::PublicKey;
use nova_package_protocol::{Application as Installed, Refusal};
use nova_preferences::Preferences;
use nova_repository::{Entry, Index};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, Cargo, Load, View};
use rusty_store::{Archive, Failure, Installation, Job, Services, Store};

const ENTER: u16 = 0x28;
const TAB: u16 = 0x2b;
const AUTHOR: PublicKey = PublicKey([1; 32]);
const OTHER: PublicKey = PublicKey([2; 32]);
const KEEPER: PublicKey = PublicKey([0xab; 32]);
const PASSWORD: &str = "giusta";

#[derive(Clone)]
struct Fake(Rc<RefCell<World>>);

struct World {
    archives: Vec<Archive>,
    is_full: bool,
    installed: Option<Vec<Installed>>,
    is_administrator: bool,
    /// Elenco che ogni archivio offre, per indirizzo.
    online: Vec<(String, Result<Index, String>)>,
    arriving: VecDeque<(u32, Result<Index, String>)>,
    /// Pacchetti in arrivo, dopo la password.
    jobs: Option<Vec<Job>>,
    password: String,
    /// Pacchetti che si installano prima di questo errore.
    failure: Option<(usize, Failure)>,
    is_stuck: bool,
}

impl Services for Fake {
    fn archives(&mut self) -> Vec<Archive> {
        self.0.borrow().archives.clone()
    }

    fn save_archives(&mut self, archives: &[Archive]) -> bool {
        let mut world = self.0.borrow_mut();
        if !world.is_full {
            world.archives = archives.to_vec();
        }
        !world.is_full
    }

    fn installed(&mut self) -> Option<Vec<Installed>> {
        self.0.borrow().installed.clone()
    }

    fn is_administrator(&mut self) -> bool {
        self.0.borrow().is_administrator
    }

    fn fetch(&mut self, id: u32, archive: &Archive) {
        let world = &mut *self.0.borrow_mut();
        let mut online = world.online.iter();
        let found = online.find(|(address, _)| *address == archive.address);
        let result = found.map_or(Err("Il server non risponde.".into()), |(_, index)| {
            index.clone()
        });
        world.arriving.push_back((id, result));
    }

    fn fetched(&mut self) -> Option<(u32, Result<Index, String>)> {
        self.0.borrow_mut().arriving.pop_front()
    }

    fn install(&mut self, password: &str, jobs: Vec<Job>) {
        let world = &mut *self.0.borrow_mut();
        assert!(world.jobs.is_none(), "due installazioni insieme");
        world.password = password.into();
        world.jobs = Some(jobs);
    }

    fn installation(&mut self) -> Installation {
        let world = &mut *self.0.borrow_mut();
        if world.is_stuck {
            return Installation::Running(0, 500_000);
        }
        let jobs = world.jobs.take().unwrap();
        if world.password != PASSWORD {
            return Installation::Ended(Err((0, Failure::Password)));
        }
        let failure = world.failure.take();
        let count = failure.as_ref().map_or(jobs.len(), |(count, _)| *count);
        let installed = world.installed.as_mut().unwrap();
        for Job { entry, .. } in &jobs[..count] {
            installed.retain(|old| old.name != entry.manifest.name);
            installed.push(known(
                &entry.manifest.name,
                &entry.manifest.version.to_string(),
            ));
        }
        Installation::Ended(failure.map_or(Ok(()), Err))
    }

    fn stop(&mut self) {
        let mut world = self.0.borrow_mut();
        world.is_stuck = false;
        world.failure = Some((0, Failure::Stopped));
        world.password = PASSWORD.into();
    }
}

fn known(name: &str, version: &str) -> Installed {
    Installed {
        name: name.into(),
        version: nova_app_manifest::Version::parse(version).unwrap(),
        kind: nova_app_manifest::Kind::Application,
        platform: nova_app_manifest::Platform::Nova,
        key: Some(AUTHOR),
    }
}

fn entry(name: &str, title: &str, version: &str, key: PublicKey, rest: &str) -> Entry {
    let manifest_text = format!(
        "identificativo = {name}\nnome = {title}\nversione = {version}\neditore = Prova\n{rest}"
    );
    Entry {
        manifest: Manifest::parse(&manifest_text).unwrap(),
        manifest_text,
        key,
        length: 1_000_000,
        path: format!("{name}.nova"),
    }
}

fn index() -> Index {
    Index {
        name: "Archivio di prova".into(),
        number: 5,
        expires: u64::MAX,
        entries: vec![
            entry("altrui", "Altrui", "2.0.0", OTHER, ""),
            entry(
                "disegno",
                "Disegno",
                "1.0.0",
                AUTHOR,
                "descrizione = Forme e colori\nrichiede = motore 1.0.0\npermesso = rete: Salvare online\n",
            ),
            entry("editor", "Editor", "2.0.0", AUTHOR, ""),
            entry("motore", "Motore", "1.0.0", AUTHOR, ""),
            entry(
                "orfana",
                "Orfana",
                "1.0.0",
                AUTHOR,
                "richiede = assente 1.0.0\n",
            ),
        ],
    }
}

struct Window {
    fake: Fake,
    store: Store,
    view: View,
}

impl Window {
    /// Con un archivio e due applicazioni installate.
    fn new(change: impl FnOnce(&mut World)) -> Self {
        let mut world = World {
            archives: vec![Archive {
                address: "http://nova.test".into(),
                key: KEEPER,
                number: 4,
                name: "Archivio di prova".into(),
            }],
            is_full: false,
            installed: Some(vec![known("altrui", "1.0.0"), known("editor", "1.0.0")]),
            is_administrator: true,
            online: vec![("http://nova.test".into(), Ok(index()))],
            arriving: VecDeque::new(),
            jobs: None,
            password: String::new(),
            failure: None,
            is_stuck: false,
        };
        change(&mut world);
        let fake = Fake(Rc::new(RefCell::new(world)));
        let mut window = Self {
            store: Store::new(Box::new(fake.clone())),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(760, 620);
        window.wait();
        window
    }

    fn world(&self) -> RefMut<'_, World> {
        self.fake.0.borrow_mut()
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.store, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.store).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Finisce ciò che si sta scaricando.
    fn wait(&mut self) {
        while self.store.pause().is_some() {
            assert!(self.store.work());
            self.check();
        }
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.store)
    }

    #[track_caller]
    fn see(&mut self, text: &str) {
        let nodes = self.nodes();
        assert!(
            nodes.iter().any(|node| {
                let problem = node.description.as_deref().unwrap_or_default();
                node.name.contains(text) || problem.contains(text)
            }),
            "{text} assente: {:?}",
            nodes.iter().map(|node| &node.name).collect::<Vec<_>>()
        );
    }

    fn names(&mut self, role: Role) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        let nodes = nodes.filter(|node| node.role == role);
        nodes.map(|node| node.name).collect()
    }

    fn key(&mut self, code: u16) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
            });
        }
    }

    /// Con la tastiera, che porta in vista ciò che non lo è.
    #[track_caller]
    fn reach(&mut self, name: &str) {
        for _ in 0..24 {
            let mut nodes = self.nodes().into_iter();
            if nodes.any(|node| node.focused && node.name.starts_with(name)) {
                return;
            }
            self.key(TAB);
        }
        panic!("{name} non si raggiunge");
    }

    #[track_caller]
    fn press(&mut self, name: &str) {
        self.reach(name);
        self.key(ENTER);
    }

    #[track_caller]
    fn write(&mut self, field: &str, text: &str) {
        self.reach(field);
        for character in text.chars() {
            self.send(EventKind::Text(character));
        }
    }

    #[track_caller]
    fn click(&mut self, name: &str) {
        let nodes = self.nodes();
        let node = nodes.iter().find(|node| node.name.starts_with(name));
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

    fn installed(&self) -> Vec<(String, String)> {
        let world = self.world();
        let installed = world.installed.iter().flatten();
        installed
            .map(|known| (known.name.clone(), known.version.to_string()))
            .collect()
    }
}

fn pair(name: &str, version: &str) -> (String, String) {
    (name.into(), version.into())
}

#[test]
fn an_archive_is_added_only_if_its_list_is_right() {
    let mut window = Window::new(|world| world.archives.clear());
    window.see("Non hai ancora un archivio");
    window.click("Archivi");
    window.press("Aggiungi");
    window.see("Serve un indirizzo");
    window.write("Indirizzo", "http://altro.test");
    window.press("Aggiungi");
    window.see("Una chiave ha 64 cifre");
    window.write("Chiave", &KEEPER.to_string().to_uppercase());
    window.key(ENTER);
    window.wait();
    window.see("Archivio non aggiunto. Il server non risponde.");
    assert_eq!(window.world().archives, []);

    // Ciò che era scritto resta.
    window.world().online[0].0 = "http://altro.test".into();
    window.press("Aggiungi");
    window.wait();
    window.see("«Archivio di prova» aggiunto, con 5 applicazioni.");
    let saved = window.world().archives.clone();
    assert_eq!((saved.len(), saved[0].number, saved[0].key), (1, 5, KEEPER));

    window.write("Indirizzo", "http://altro.test");
    window.write("Chiave", &KEEPER.to_string());
    window.press("Aggiungi");
    window.see("Questo archivio c'è già");
    window.press("Togli Archivio di prova");
    window.see("Le applicazioni installate restano");
    assert_eq!(window.world().archives, []);
}

#[test]
fn an_application_arrives_with_what_it_needs() {
    let mut window = Window::new(|_| {});
    assert_eq!(window.world().archives[0].number, 5);
    window.write("Cerca", "FÒRME");
    assert_eq!(window.names(Role::ListItem).len(), 1);
    window.press("Disegno");
    window.see("Motore 1.0.0");
    window.see("Usare la rete");
    window.see("Salvare online");
    window.press("Installa");
    window.see("Scrivi la tua password");
    window.write("La tua password", "sbagliata");
    window.key(ENTER);
    window.wait();
    window.see("La password non è giusta");
    window.write("La tua password", PASSWORD);
    window.press("Installa");
    window.wait();
    window.see("Installate 2 applicazioni.");
    let expected = [
        pair("altrui", "1.0.0"),
        pair("editor", "1.0.0"),
        pair("motore", "1.0.0"),
        pair("disegno", "1.0.0"),
    ];
    assert_eq!(window.installed(), expected);
    window.press("Disegno");
    window.see("È già installata");
}

#[test]
fn updates_are_installed_together() {
    let mut window = Window::new(|world| {
        let installed = world.installed.as_mut().unwrap();
        installed.push(known("motore", "0.9.0"));
    });
    window.see("Ci sono 2 aggiornamenti");
    window.see("Editor, Motore");
    window.press("Vedi gli aggiornamenti");
    window.see("dalla 1.0.0 alla 2.0.0");
    window.world().failure = Some((1, Failure::Download("Il server non risponde.".into())));
    window.write("La tua password", PASSWORD);
    window.key(ENTER);
    window.wait();
    window.see("«Editor» 2.0.0 è installata. «Motore» non è arrivata. Il server non risponde.");
    window.write("La tua password", PASSWORD);
    window.press("Aggiorna tutto");
    window.wait();
    window.see("«Motore» 1.0.0 è installata.");
    window.press("Archivi");
    window.press("Indietro");
    let texts = window.nodes();
    assert!(texts.iter().all(|node| !node.name.contains("aggiornament")));
}

#[test]
fn what_cannot_be_installed_says_why() {
    let mut window = Window::new(|_| {});
    window.press("Altrui");
    window.see("di un altro autore");
    assert_eq!(window.names(Role::Button), ["Indietro"]);
    window.press("Indietro");
    window.press("Orfana");
    window.see("«assente», che questo archivio non ha");
    assert_eq!(window.names(Role::Button), ["Indietro"]);

    let mut window = Window::new(|world| world.is_administrator = false);
    window.press("Motore");
    window.see("Solo un amministratore");
    assert_eq!(window.names(Role::Button), ["Indietro"]);

    let mut window = Window::new(|world| world.installed = None);
    window.see("Il servizio delle applicazioni non risponde");
}

#[test]
fn an_installation_can_be_stopped() {
    let mut window = Window::new(|world| world.is_stuck = true);
    window.press("Motore");
    window.write("La tua password", PASSWORD);
    window.key(ENTER);
    assert!(window.store.work());
    window.check();
    window.see("«Motore»: 50%");
    window.press("Annulla");
    window.wait();
    window.see("Installazione annullata.");
    assert_eq!(window.installed().len(), 2);

    window.world().failure = Some((0, Failure::Refused(Refusal::Full)));
    window.write("La tua password", PASSWORD);
    window.key(ENTER);
    window.wait();
    window.see("«Motore» non si è installata. Lo spazio sul disco non basta.");
}

#[test]
fn an_unreachable_archive_does_not_hide_the_others() {
    let mut window = Window::new(|world| {
        let mut other = world.archives[0].clone();
        other.address = "http://spento.test".into();
        other.key = OTHER;
        other.name = "Spento".into();
        world.archives.insert(0, other);
    });
    window.see("«Spento» non si riesce a leggere. Il server non risponde.");
    window.see("Disegno");
    let online = window.world().online[0].1.clone();
    window
        .world()
        .online
        .push(("http://spento.test".into(), online));
    window.press("Riprova");
    window.wait();
    assert_eq!(window.names(Role::ListItem).len(), 10);
    // Lo stesso aggiornamento in due archivi conta una volta.
    window.see("C'è un aggiornamento");
}

#[test]
fn an_empty_archive_says_so() {
    let mut window = Window::new(|world| world.online[0].1.as_mut().unwrap().entries.clear());
    let name = window.world().archives[0].name.clone();
    window.see(&format!("«{name}» non ha ancora applicazioni."));
}

#[test]
fn a_full_disk_is_reported() {
    let mut window = Window::new(|world| world.is_full = true);
    window.see("L'elenco degli archivi non si riesce a salvare");
}

#[test]
fn everything_fits_in_a_small_window_with_large_text() {
    for (width, height) in [(480, 400), (760, 620), (1280, 800)] {
        let mut window = Window::new(|_| {});
        let preferences = Preferences::default().changed("testo = 200%").unwrap();
        let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
        window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
        window.resize(width, height);
        window.press("Vedi gli aggiornamenti");
        window.press("Indietro");
        window.press("Disegno");
        window.press("Indietro");
        window.press("Archivi");
        window.press("Aggiungi");
        window.press("Indietro");
    }
}

#[test]
fn an_isolated_engine_is_declared_before_installing() {
    let mut window = Window::new(|world| {
        let engine = entry("pagine", "Pagine", "1.0.0", AUTHOR, "motore = sì\n");
        world.online[0].1.as_mut().unwrap().entries.push(engine);
    });
    window.press("Pagine");
    window.see("Pagine web");
    window.see("Contiene un motore isolato, senza rete né documenti");
}

#[test]
fn only_what_is_installed_leaves_the_window() {
    let mut window = Window::new(|_| {});
    let mut dragged = |name: &str| {
        window.reach(name);
        let nodes = window.nodes();
        let mut nodes = nodes.iter().filter(|node| node.role == Role::ListItem);
        let node = nodes.find(|node| node.name.starts_with(name));
        let center = node.unwrap().bounds.center();
        let unit = Point::UNIT as f32;
        let time = Duration::ZERO;
        let position = Point {
            x: (center.x * unit) as i32,
            y: (center.y * unit) as i32,
        };
        window.send(EventKind::PointerMoved { time, position });
        window.send(EventKind::PointerButton {
            time,
            button: Button::Primary,
            is_pressed: true,
        });
        let position = Point { x: 5, y: 5 };
        window.send(EventKind::PointerMoved { time, position });
        let cargo = window.view.cargo(&window.store);
        window.send(EventKind::PointerButton {
            time,
            button: Button::Primary,
            is_pressed: false,
        });
        assert_eq!(window.view.cargo(&window.store), None);
        cargo
    };
    assert_eq!(dragged("Editor"), Cargo::named(Load::Application, "editor"));
    assert_eq!(dragged("Disegno"), None);
    window.see("Editor");
}
