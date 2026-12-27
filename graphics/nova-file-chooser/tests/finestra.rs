//! La finestra usata come farebbe una persona, su cartelle vere e provvisorie.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Point, Scale, Size};
use nova_file_choice::Wanted;
use nova_file_chooser::{Chooser, Owner, SIZE};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_files::{Content, Disk, Disks};

const STICK: &str = "LE MIE FOTO";

/// L'applicazione, e i dischi collegati.
#[derive(Default)]
struct World {
    received: Vec<(String, Vec<u8>)>,
    is_full: bool,
    is_gone: bool,
    disks: Vec<Disk>,
    open: Vec<PathBuf>,
}

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<World>>);

impl Owner for Shared {
    fn send(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if world.is_full {
            return Err("Manca memoria.".into());
        }
        world.received.push((name.into(), content.into()));
        Ok(())
    }

    fn is_gone(&self) -> bool {
        self.0.borrow().is_gone
    }
}

impl Disks for Shared {
    fn look(&mut self) -> Vec<Disk> {
        self.0.borrow().disks.clone()
    }

    fn open(&mut self, disk: &Disk) -> Result<(), String> {
        self.0.borrow_mut().open.push(disk.path.clone());
        Ok(())
    }

    fn close(&mut self, disk: &Disk) {
        self.0
            .borrow_mut()
            .open
            .retain(|path| !path.starts_with(&disk.path));
    }

    fn change(&mut self, _: &Disk) -> Result<(), String> {
        panic!("la finestra legge soltanto")
    }

    fn save(&mut self, _: &Disk) -> Result<(), String> {
        panic!("la finestra legge soltanto")
    }

    fn prepare(&mut self, _: &Disk) -> Result<(), String> {
        panic!("la finestra legge soltanto")
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }
}

struct Window {
    chooser: Chooser,
    view: View,
    world: Shared,
    folder: PathBuf,
}

impl Window {
    /// Con `disk` è collegata una chiavetta.
    fn new(name: &str, wanted: &[&str], limit: u32, disk: bool) -> Self {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("nova-file-chooser-{name}-{id}"));
        let _ = fs::remove_dir_all(&folder);
        let world = Shared::default();
        for (path, content) in [
            ("documenti/lettera.txt", "ciao"),
            ("documenti/Suoni/campanello.WAV", "din don"),
            ("documenti/Suoni/note.txt", "la"),
            ("documenti/Suoni/lungo.wav", "tanti byte di suono"),
            ("documenti/Suoni/.nascosto.wav", ""),
            ("documenti/Suoni/Vuota/di più/gong.wav", "gong"),
            ("chiavetta/mare.wav", "onde"),
        ] {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        if disk {
            world.0.borrow_mut().disks = vec![Disk {
                name: STICK.into(),
                path: folder.join("chiavetta"),
                is_writable: true,
                content: Content::Files,
            }];
        }
        let wanted = Wanted::new(wanted, limit).unwrap();
        let (disks, asker) = (Box::new(world.clone()), Box::new(world.clone()));
        let documents = folder.join("documenti");
        let mut window = Self {
            chooser: Chooser::new(documents, disks, "Impostazioni", wanted, asker),
            view: View::new(true).unwrap(),
            world,
            folder,
        };
        window.resize(SIZE);
        window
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
        self.view.invalidate();
        let problems = self.view.state(&self.chooser).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Fino alla fine della ricerca.
    fn work(&mut self) {
        while self.chooser.pause() == Some(Duration::ZERO) && !self.chooser.is_finished() {
            self.chooser.work();
        }
        self.check();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.chooser)
    }

    fn items(&mut self) -> Vec<String> {
        let nodes = self.nodes().into_iter();
        let items = nodes.filter(|node| node.role == Role::ListItem);
        items.map(|node| node.name).collect()
    }

    fn node(&mut self, role: Role, name: &str) -> SemanticNode {
        let nodes = self.nodes();
        let names: Vec<_> = nodes.iter().map(|node| node.name.clone()).collect();
        let mut nodes = nodes.into_iter();
        let node = nodes.find(|node| node.role == role && node.name == name);
        node.unwrap_or_else(|| panic!("{name} assente: {names:?}"))
    }

    fn says(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.name.contains(text))
    }

    fn click(&mut self, role: Role, name: &str) {
        let center = self.node(role, name).bounds.center();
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

    fn received(&self) -> Vec<(String, Vec<u8>)> {
        self.world.0.borrow().received.clone()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn a_chosen_file_reaches_the_application() {
    let mut window = Window::new("scelto", &["wav"], 10, false);
    assert!(window.says("Il file serve a «Impostazioni»"));
    // Il testo non è un suono: si vede solo la cartella.
    assert_eq!(window.items(), ["Suoni"]);
    assert!(window.says("1 elemento. Si vedono solo i file .wav."));
    window.click(Role::ListItem, "Suoni");
    assert!(window.says("Documenti / Suoni"));
    assert_eq!(window.items(), ["Vuota", "campanello.WAV", "lungo.wav"]);
    window.click(Role::Button, "Scegli");
    assert!(window.received().is_empty(), "nessun file è scelto");
    window.click(Role::ListItem, "campanello.WAV");
    assert!(!window.chooser.is_finished() && window.received().is_empty());
    window.click(Role::Button, "Scegli");
    assert!(window.chooser.is_finished());
    assert_eq!(
        window.received(),
        [("campanello.WAV".into(), b"din don".to_vec())]
    );
}

#[test]
fn a_second_click_chooses() {
    let mut window = Window::new("due-clic", &[], 10, false);
    assert_eq!(window.items(), ["Suoni", "lettera.txt"]);
    window.click(Role::ListItem, "lettera.txt");
    window.click(Role::ListItem, "lettera.txt");
    assert_eq!(
        window.received(),
        [("lettera.txt".into(), b"ciao".to_vec())]
    );
}

#[test]
fn giving_up_sends_nothing() {
    let mut window = Window::new("rinuncia", &[], 10, false);
    window.click(Role::ListItem, "lettera.txt");
    window.click(Role::Button, "Annulla");
    assert!(window.chooser.is_finished());
    assert!(window.received().is_empty());
}

#[test]
fn the_window_ends_with_the_application() {
    let mut window = Window::new("finita", &[], 10, false);
    window.chooser.work();
    assert!(!window.chooser.is_finished());
    window.world.0.borrow_mut().is_gone = true;
    window.chooser.work();
    assert!(window.chooser.is_finished());
}

#[test]
fn problems_are_told_and_leave_the_choice() {
    let mut window = Window::new("problemi", &["wav"], 10, false);
    window.click(Role::ListItem, "Suoni");
    window.click(Role::ListItem, "lungo.wav");
    window.click(Role::Button, "Scegli");
    assert!(window.says("«lungo.wav» è troppo grande: Impostazioni accetta al massimo 10 byte."));

    window.click(Role::ListItem, "campanello.WAV");
    window.world.0.borrow_mut().is_full = true;
    window.click(Role::Button, "Scegli");
    assert!(window.says("Manca memoria."));

    fs::remove_file(window.folder.join("documenti/Suoni/campanello.WAV")).unwrap();
    window.click(Role::Button, "Scegli");
    assert!(window.says("«campanello.WAV»: non c'è più."));
    assert!(!window.chooser.is_finished() && window.received().is_empty());

    fs::remove_dir_all(window.folder.join("documenti/Suoni/Vuota/di più")).unwrap();
    window.click(Role::ListItem, "Vuota");
    assert!(window.says("Questa cartella è vuota."));
}

#[test]
fn folders_do_not_lead_out_of_the_documents() {
    let mut window = Window::new("uscita", &["wav"], 10, false);
    window.click(Role::Button, "Cartella superiore");
    assert!(window.says("Documenti"));
    assert_eq!(window.items(), ["Suoni"]);
    window.click(Role::ListItem, "Suoni");
    window.click(Role::Button, "Cartella superiore");
    assert_eq!(window.items(), ["Suoni"]);
}

#[test]
fn a_search_finds_only_what_is_accepted() {
    let mut window = Window::new("cerca", &["wav"], 100, false);
    window.click(Role::TextField, "Cerca qui");
    window.send(EventKind::Text('n'));
    window.work();
    let found = ["Suoni", "campanello.WAV", "gong.wav", "lungo.wav"];
    assert_eq!(window.items(), found);
    window.send(EventKind::Text('g'));
    window.work();
    assert_eq!(window.items(), ["gong.wav", "lungo.wav"]);
    window.click(Role::ListItem, "gong.wav");
    window.click(Role::Button, "Scegli");
    assert_eq!(window.received(), [("gong.wav".into(), b"gong".to_vec())]);
}

#[test]
fn an_external_disk_is_read_and_then_left() {
    let mut window = Window::new("disco", &["wav"], 100, true);
    window.click(Role::NavigationItem, STICK);
    assert_eq!(window.items(), ["mare.wav"]);
    assert_eq!(window.world.0.borrow().open.len(), 1);
    // Tolto e poi ricollegato.
    let disks = std::mem::take(&mut window.world.0.borrow_mut().disks);
    std::thread::sleep(window.chooser.pause().unwrap());
    window.chooser.work();
    window.check();
    assert!(window.says("Il disco è stato tolto."));
    assert_eq!(window.items(), ["Suoni"]);
    window.world.0.borrow_mut().disks = disks;
    std::thread::sleep(window.chooser.pause().unwrap());
    window.chooser.work();
    window.check();
    window.click(Role::NavigationItem, STICK);
    window.click(Role::ListItem, "mare.wav");
    window.click(Role::Button, "Scegli");
    assert_eq!(window.received(), [("mare.wav".into(), b"onde".to_vec())]);
    let world = window.world.clone();
    drop(window);
    assert!(world.0.borrow().open.is_empty(), "il disco resta occupato");
}

#[test]
fn a_small_window_shows_everything() {
    let mut window = Window::new("piccola", &["wav"], 100, true);
    window.resize(nova_file_chooser::MINIMUM);
    window.click(Role::ListItem, "Suoni");
    window.click(Role::ListItem, "campanello.WAV");
    window.click(Role::Button, "Scegli");
    assert_eq!(window.received().len(), 1);
}
