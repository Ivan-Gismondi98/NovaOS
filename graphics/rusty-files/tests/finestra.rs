//! La finestra usata come farebbe una persona, su cartelle vere e provvisorie.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use nova_display_protocol::{Button, Configuration, EventKind, Modifiers, Point, Scale, Size};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_files::{Disk, Disks, Files, Place};

const DELETE: u16 = 0x4c;
const ENTER: u16 = 0x28;
const F2: u16 = 0x3b;

/// Dischi finti, e quelli aperti in questo momento.
#[derive(Clone, Default)]
struct Fake(Rc<RefCell<(Vec<Disk>, Vec<PathBuf>)>>);

impl Disks for Fake {
    fn look(&mut self) -> Vec<Disk> {
        self.0.borrow().0.clone()
    }

    fn open(&mut self, disk: &Disk) -> Result<(), String> {
        let open = &mut self.0.borrow_mut().1;
        if !open.contains(&disk.path) {
            open.push(disk.path.clone());
        }
        Ok(())
    }

    fn close(&mut self, disk: &Disk) {
        self.0.borrow_mut().1.retain(|path| *path != disk.path);
    }
}

struct Window {
    root: PathBuf,
    disks: Fake,
    files: Files,
    view: View,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.root.parent().unwrap());
    }
}

impl Window {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-finestra-{}-{number}", std::process::id());
        let place = std::env::temp_dir().join(name);
        let (root, stick) = (place.join("documenti"), place.join("chiavetta"));
        for (path, content) in [
            ("Viaggi/Lisbona/orari.txt", "tram 28"),
            ("Viaggi/spese.csv", "1;2"),
            ("Ricette/pane.txt", "Farina\nAcqua\nLievito"),
            ("lettera.txt", "Gentile"),
            (".nascosto", ""),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        fs::create_dir(&stick).unwrap();
        fs::write(stick.join("foto.jpg"), [0xff, 0xd8, 0]).unwrap();
        let disks = Fake::default();
        let mut window = Self {
            files: Files::new(root.clone(), Box::new(disks.clone())),
            root,
            disks,
            view: View::new(true).unwrap(),
        };
        window.resize(960, 620);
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
        self.view.handle(&mut self.files, event);
        self.view.invalidate();
        let problems = self.view.state(&self.files).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Conclude ciò che è in corso.
    fn wait(&mut self) {
        while self.files.pause() == Some(Duration::ZERO) {
            self.files.work();
        }
        self.view.invalidate();
    }

    /// Fino al prossimo controllo dei dischi.
    fn look(&mut self) {
        let start = Instant::now();
        let mut has_waited = false;
        while !has_waited {
            assert!(start.elapsed() < Duration::from_secs(10));
            let pause = self.files.pause().unwrap();
            std::thread::sleep(pause);
            self.files.work();
            has_waited = self.files.pause().unwrap() > pause;
        }
        self.view.invalidate();
    }

    fn find(&mut self, role: Role, name: &str) -> Option<SemanticNode> {
        let nodes = self.view.semantics(&self.files);
        let mut nodes = nodes.into_iter();
        nodes.find(|node| node.role == role && node.name == name)
    }

    fn click(&mut self, role: Role, name: &str) {
        let node = self.find(role, name);
        self.click_on(node, name);
    }

    fn click_on(&mut self, node: Option<SemanticNode>, name: &str) {
        let node = node.unwrap_or_else(|| panic!("{name} assente"));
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
        self.wait();
    }

    fn press(&mut self, name: &str) {
        // Una domanda sta sopra alla finestra, quindi i suoi pulsanti sono gli ultimi.
        let nodes = self.view.semantics(&self.files);
        let mut nodes = nodes.into_iter();
        let node = nodes.rfind(|node| node.role == Role::Button && node.name == name);
        self.click_on(node, name);
    }

    /// Un posto della colonna a sinistra: viene prima delle schede.
    fn go(&mut self, name: &str) {
        self.click(Role::NavigationItem, name);
    }

    fn item(&mut self, name: &str) {
        self.click(Role::ListItem, name);
    }

    fn key(&mut self, code: u16, control: bool) {
        self.tap(code, control);
        self.wait();
    }

    /// Senza attendere la fine di ciò che è in corso.
    fn tap(&mut self, code: u16, control: bool) {
        let modifiers = Modifiers {
            control,
            ..Modifiers::default()
        };
        self.send(EventKind::Key {
            time: Duration::ZERO,
            code,
            is_pressed: true,
            is_repeated: false,
            modifiers,
        });
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.send(EventKind::Text(letter));
        }
        self.wait();
    }

    fn names(&self) -> Vec<&str> {
        let items = self.files.items().iter();
        items.map(|item| item.name.as_str()).collect()
    }

    fn read(&self, path: impl AsRef<Path>) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    fn message(&self) -> &str {
        self.files.message().unwrap_or_default()
    }
}

#[test]
fn folders_open_in_tabs() {
    let mut window = Window::new();
    assert_eq!(window.names(), ["Ricette", "Viaggi", "lettera.txt"]);
    window.item("Viaggi");
    window.item("Viaggi");
    assert_eq!(window.names(), ["Lisbona", "spese.csv"]);
    assert!(window.find(Role::Heading, "Documenti / Viaggi").is_some());
    window.press("Nuova scheda");
    window.press("Cartella superiore");
    window.item("Ricette");
    window.item("Ricette");
    assert_eq!(window.names(), ["pane.txt"]);
    window.item("pane.txt");
    assert!(window.find(Role::Text, "Farina\nAcqua\nLievito").is_some());
    window.press("Indietro");
    window.press("Indietro");
    assert_eq!(window.names(), ["Lisbona", "spese.csv"]);
    window.press("Avanti");
    assert_eq!(window.names().len(), 3);
    window.press("Chiudi questa scheda");
    assert_eq!(window.names(), ["Lisbona", "spese.csv"]);
    assert!(window.find(Role::Button, "Chiudi questa scheda").is_none());
}

#[test]
fn a_search_looks_inside_folders() {
    let mut window = Window::new();
    window.click(Role::TextField, "Cerca qui");
    window.write("ORÀRI");
    assert_eq!(window.names(), ["orari.txt"]);
    assert_eq!(window.files.items()[0].detail, "In Viaggi/Lisbona");
    window.write("x");
    assert!(window.names().is_empty());
    let nothing = "Nessun elemento con questo nome.";
    assert!(window.find(Role::Text, nothing).is_some());
}

#[test]
fn copies_and_moves_can_be_undone() {
    let mut window = Window::new();
    window.item("lettera.txt");
    window.press("Copia");
    window.item("Viaggi");
    window.item("Viaggi");
    window.press("Incolla");
    assert_eq!(window.message(), "1 elemento copiato.");
    window.press("Incolla");
    assert_eq!(window.read("Viaggi/lettera (2).txt"), "Gentile");
    window.press("Annulla");
    window.press("Annulla");
    assert_eq!(window.names(), ["Lisbona", "spese.csv"]);
    assert_eq!(window.read("lettera.txt"), "Gentile");

    window.item("spese.csv");
    window.press("Taglia");
    window.press("Cartella superiore");
    window.press("Incolla");
    assert_eq!(window.message(), "1 elemento spostato.");
    assert_eq!(window.read("spese.csv"), "1;2");
    window.press("Annulla");
    assert_eq!(window.read("Viaggi/spese.csv"), "1;2");

    // Ciò che si annulla dopo una copia resta nel Cestino.
    window.go("Cestino");
    assert_eq!(window.names().len(), 2);
}

#[test]
fn the_trash_asks_only_before_losing_something() {
    let mut window = Window::new();
    window.click(Role::Switch, "Scegli più elementi");
    window.item("lettera.txt");
    window.item("Viaggi");
    window.key(DELETE, false);
    assert_eq!(window.message(), "2 elementi nel Cestino.");
    assert_eq!(window.names(), ["Ricette"]);
    window.press("Annulla");
    assert_eq!(window.names(), ["Ricette", "Viaggi", "lettera.txt"]);

    window.item("lettera.txt");
    window.press("Elimina");
    window.item("Viaggi");
    window.press("Elimina");
    window.go("Cestino");
    assert_eq!(window.names(), ["Viaggi", "lettera.txt"]);
    window.item("Viaggi");
    window.press("Ripristina");
    assert_eq!(window.read("Viaggi/Lisbona/orari.txt"), "tram 28");

    window.item("lettera.txt");
    window.press("Elimina per sempre");
    // Invio, da solo, sceglie di non eliminare.
    window.key(ENTER, false);
    assert_eq!(window.names(), ["lettera.txt"]);
    window.press("Svuota il Cestino");
    window.press("Elimina per sempre");
    assert_eq!(window.message(), "1 elemento eliminato per sempre.");
    assert!(window.names().is_empty());
    assert_eq!(
        fs::read_dir(window.root.join(".cestino")).unwrap().count(),
        0
    );
    // L'annullamento non può restituire ciò che non c'è più, né altro al suo posto.
    window.press("Annulla");
    assert!(!window.root.join("lettera.txt").exists());
}

#[test]
fn the_trash_has_its_sounds() {
    let mut window = Window::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&events);
    window.files = Files::new(window.root.clone(), Box::new(window.disks.clone()))
        .with_sounds(move |event| heard.borrow_mut().push(event.to_owned()));
    for name in ["lettera.txt", "Ricette"] {
        window.item(name);
        window.press("Elimina");
    }
    assert_eq!(events.take(), ["file.nel-cestino"; 2]);
    window.go("Cestino");
    window.item("lettera.txt");
    window.press("Elimina per sempre");
    window.press("Elimina per sempre");
    // Resta ancora qualcosa.
    assert!(events.take().is_empty());
    window.press("Svuota il Cestino");
    window.press("Elimina per sempre");
    assert_eq!(events.take(), ["file.cestino-svuotato"]);
}

#[test]
fn names_are_checked() {
    let mut window = Window::new();
    window.press("Crea cartella");
    window.click(Role::TextField, "Nome");
    window.write("Viaggi");
    window.key(ENTER, false);
    let field = window.find(Role::TextField, "Nome").unwrap();
    assert!(format!("{field:?}").contains("esiste già"));
    window.write(" 2027");
    window.press("Crea");
    assert_eq!(window.names()[2], "Viaggi 2027");

    window.item("lettera.txt");
    window.key(F2, false);
    window.click(Role::TextField, "Nome");
    window.key(0x4d, false);
    for _ in 0..11 {
        window.key(0x2a, false);
    }
    window.write("a/b");
    window.press("Rinomina");
    let field = window.find(Role::TextField, "Nome").unwrap();
    assert!(format!("{field:?}").contains("non può contenere"));
    window.click(Role::TextField, "Nome");
    window.key(0x4d, false);
    window.key(0x2a, false);
    window.key(0x2a, false);
    window.write(".txt");
    window.press("Rinomina");
    assert_eq!(window.read("a.txt"), "Gentile");
    window.press("Annulla");
    assert_eq!(window.read("lettera.txt"), "Gentile");
}

#[test]
fn a_removed_disk_closes_its_tabs() {
    let mut window = Window::new();
    let path = window.root.with_file_name("chiavetta");
    let disk = Disk {
        name: "Disco da 32,0 GB".into(),
        path: path.clone(),
    };
    window.disks.0.borrow_mut().0.push(disk);
    window.look();
    window.go("Disco da 32,0 GB");
    assert_eq!(window.names(), ["foto.jpg"]);
    window.item("foto.jpg");
    assert!(window.find(Role::Button, "Elimina").unwrap().disabled);
    assert!(window.find(Role::Button, "Taglia").unwrap().disabled);
    window.press("Copia");
    window.go("Documenti");
    window.press("Incolla");
    assert!(window.root.join("foto.jpg").exists());

    // Resta aperto finché si può incollare ancora.
    window.look();
    assert_eq!(window.disks.0.borrow().1, std::slice::from_ref(&path));
    window.item("lettera.txt");
    window.press("Copia");
    window.look();
    assert!(window.disks.0.borrow().1.is_empty());

    window.go("Disco da 32,0 GB");
    window.disks.0.borrow_mut().0.clear();
    window.look();
    assert_eq!(*window.files.place(), Place::Folder(window.root.clone()));
    assert_eq!(window.message(), "Il disco è stato tolto.");
}

#[test]
fn closing_during_a_copy_asks_first() {
    let mut window = Window::new();
    fs::write(window.root.join("video.mkv"), vec![1; 3 << 20]).unwrap();
    window.press("Aggiorna");
    window.item("video.mkv");
    window.press("Copia");
    // Senza attendere: la copia comincia e basta.
    assert!(window.files.close());
    let paste = window
        .find(Role::Button, "Incolla")
        .unwrap()
        .bounds
        .center();
    let unit = Point::UNIT as f32;
    let position = Point {
        x: (paste.x * unit) as i32,
        y: (paste.y * unit) as i32,
    };
    let time = Duration::ZERO;
    window.send(EventKind::PointerMoved { time, position });
    for is_pressed in [true, false] {
        window.send(EventKind::PointerButton {
            time,
            button: Button::Primary,
            is_pressed,
        });
    }
    for _ in 0..5 {
        window.files.work();
    }
    assert!(window.files.is_working() && !window.files.close());
    window.view.invalidate();
    let nodes = window.view.semantics(&window.files);
    // Il pulsante della domanda, non quello che le sta sotto.
    let stop = nodes
        .iter()
        .rfind(|node| node.name == "Interrompi")
        .unwrap();
    assert!(!stop.disabled);
    window.tap(0x2b, false);
    window.tap(ENTER, false);
    assert!(!window.files.is_working() && window.files.close());
    let names: Vec<_> = fs::read_dir(&window.root).unwrap().collect();
    assert_eq!(names.len(), 5, "{names:?}");
}

#[test]
fn everything_fits_with_large_text() {
    let mut window = Window::new();
    let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
    let preferences = nova_preferences::Preferences::default();
    let preferences = preferences.changed("testo = 200%").unwrap();
    window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    for (width, height) in [(640, 640), (960, 620), (1900, 1000)] {
        window.resize(width, height);
    }
}
