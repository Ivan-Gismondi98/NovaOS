//! La finestra usata come farebbe una persona, su una cartella di immagini vere.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};
use std::{env, fs};

use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Phase, Point, Scale, Size,
};
use nova_preferences::Preferences;
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_photos::{MINIMUM, Photos};

const LEFT: u16 = 0x50;
const RIGHT: u16 = 0x4f;
const PAGE_DOWN: u16 = 0x4e;
const PLUS: u16 = 0x57;

struct Window {
    folder: PathBuf,
    photos: Photos,
    view: View,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Window {
    fn new(name: Option<&str>) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("nova-foto-{}-{number}", std::process::id()));
        fs::create_dir_all(folder.join("cartella.png")).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nova-pictures/tests/immagini");
        for name in ["colori.png", "girata.jpg", "panorama.jpg"] {
            fs::copy(samples.join(name), folder.join(name)).unwrap();
        }
        fs::write(folder.join("rotta.JPG"), [0xff, 0xd8, 0xff, 0]).unwrap();
        fs::write(folder.join(".rustyfiles-incompleto-0.png"), "").unwrap();
        fs::write(folder.join("orari.txt"), "tram 28").unwrap();
        let later = SystemTime::now() + Duration::from_secs(60);
        let last = fs::File::options()
            .write(true)
            .open(folder.join("girata.jpg"));
        last.unwrap().set_modified(later).unwrap();
        let mut window = Self {
            photos: Photos::new(folder.clone(), name),
            folder,
            view: View::new(true).unwrap(),
        };
        window.resize(800, 600);
        window
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
    }

    /// Conclude anche la lettura che ne segue.
    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.photos, event);
        while self.photos.pause() == Some(Duration::ZERO) {
            self.photos.work();
        }
        self.view.invalidate();
        let problems = self.view.state(&self.photos).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.photos)
    }

    fn state(&mut self) -> String {
        let nodes = self.nodes();
        let text = nodes.into_iter().rfind(|node| node.role == Role::Text);
        text.unwrap().name
    }

    fn button(&mut self, name: &str) -> SemanticNode {
        let mut nodes = self.nodes().into_iter();
        let found = nodes.find(|node| node.role == Role::Button && node.name == name);
        found.unwrap_or_else(|| panic!("{name} assente"))
    }

    fn picture(&mut self) -> Option<SemanticNode> {
        self.nodes()
            .into_iter()
            .find(|node| node.role == Role::Image)
    }

    fn move_to(&mut self, x: f32, y: f32) {
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (x * unit) as i32,
            y: (y * unit) as i32,
        };
        let time = Duration::ZERO;
        self.send(EventKind::PointerMoved { time, position });
    }

    fn touch(&mut self, phase: Phase, x: f32, y: f32) {
        self.finger(1, phase, x, y);
    }

    fn finger(&mut self, finger: u16, phase: Phase, x: f32, y: f32) {
        let unit = Point::UNIT as f32;
        self.send(EventKind::Touch {
            finger,
            phase,
            position: Point {
                x: (x * unit) as i32,
                y: (y * unit) as i32,
            },
        });
    }

    fn hold(&mut self, is_pressed: bool) {
        self.send(EventKind::PointerButton {
            time: Duration::ZERO,
            button: Button::Primary,
            is_pressed,
        });
    }

    fn press(&mut self, name: &str) {
        let button = self.button(name);
        assert!(!button.disabled, "{name} non disponibile");
        let center = button.bounds.center();
        self.move_to(center.x, center.y);
        self.hold(true);
        self.hold(false);
    }

    fn key(&mut self, code: u16) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                code,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers::default(),
                time: Duration::ZERO,
            });
        }
    }

    /// Pixel della finestra disegnata.
    fn frame(&mut self) -> Vec<u8> {
        self.view.draw(&self.photos).unwrap();
        self.view.image().unwrap().frame().to_vec()
    }
}

#[test]
fn the_pictures_of_a_folder_follow_one_another() {
    let mut window = Window::new(Some("colori.png"));
    assert_eq!(window.state(), "colori.png, 1 di 4, 48 x 32 pixel, 100%");
    assert_eq!(window.photos.title(), Some("colori.png"));
    let picture = window.picture().unwrap();
    assert_eq!(picture.name, "Immagine colori.png");
    // Una piccola non viene ingrandita.
    assert_eq!((picture.bounds.width, picture.bounds.height), (48.0, 32.0));
    window.press("Immagine successiva");
    assert_eq!(window.state(), "girata.jpg, 2 di 4, 32 x 48 pixel, 100%");
    window.key(RIGHT);
    assert_eq!(window.state(), "panorama.jpg, 3 di 4, 900 x 506 pixel, 86%");
    window.key(PAGE_DOWN);
    assert_eq!(window.state(), "rotta.JPG, 4 di 4");
    assert!(window.picture().is_none());
    assert!(window.button("Ruota").disabled);
    window.key(RIGHT);
    window.key(LEFT);
    window.press("Immagine precedente");
    assert!(window.state().starts_with("panorama.jpg"));
}

#[test]
fn without_a_name_the_last_picture_is_shown() {
    let mut window = Window::new(None);
    assert!(window.state().starts_with("girata.jpg, 2 di 4"));
    // Un file che nel frattempo è sparito, o che non è un'immagine, si nota.
    let mut window = Window::new(Some("orari.txt"));
    assert_eq!(window.state(), "orari.txt, 1 di 5");
    let reason = "Il file non si può leggere, o non è un'immagine JPEG o PNG.";
    assert!(window.nodes().iter().any(|node| node.name == reason));

    let empty = env::temp_dir().join(format!("nova-foto-vuota-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    let mut window = Window::new(None);
    window.photos = Photos::new(empty.clone(), None);
    window.view.invalidate();
    fs::remove_dir(empty).unwrap();
    let reason = "In questa cartella non ci sono immagini JPEG o PNG.";
    assert!(window.nodes().iter().any(|node| node.name == reason));
    assert!(window.button("Immagine successiva").disabled);
}

#[test]
fn the_folder_is_followed() {
    let mut window = Window::new(Some("girata.jpg"));
    assert!(!window.photos.look());
    let from = window.folder.join("colori.png");
    fs::copy(&from, window.folder.join("fiume.png")).unwrap();
    assert!(window.photos.look());
    window.view.invalidate();
    assert!(window.state().starts_with("girata.jpg, 3 di 5"));
    // L'immagine che si guarda resta, anche se il suo file non c'è più.
    fs::remove_file(window.folder.join("girata.jpg")).unwrap();
    assert!(!window.photos.look());
    assert!(window.picture().is_some());
    window.press("Immagine precedente");
    assert!(window.photos.look());
    window.view.invalidate();
    assert!(window.state().starts_with("fiume.png, 2 di 4"));

    // Una cartella vuota mostra la prima che arriva.
    let empty = window.folder.join("cartella.png");
    window.photos = Photos::new(empty.clone(), None);
    assert!(!window.photos.look());
    fs::rename(from, empty.join("nuova.png")).unwrap();
    assert!(window.photos.look());
    window.key(PLUS);
    assert!(window.state().starts_with("nuova.png") && window.picture().is_some());
}

#[test]
fn an_enlarged_picture_can_be_moved() {
    let mut window = Window::new(Some("panorama.jpg"));
    assert!(window.button("Riduci").disabled && window.button("Adatta").disabled);
    let fitted = window.frame();
    // Finché entra per intero non si sposta.
    window.move_to(400.0, 250.0);
    window.hold(true);
    window.move_to(300.0, 250.0);
    window.hold(false);
    assert!(window.state().ends_with("86%"));
    for _ in 0..3 {
        window.press("Ingrandisci");
    }
    assert!(window.state().ends_with("168%"));
    let centered = window.frame();
    assert_ne!(centered, fitted);

    window.move_to(400.0, 250.0);
    window.hold(true);
    for x in [390.0, 350.0, 300.0] {
        window.move_to(x, 250.0);
    }
    window.hold(false);
    let moved = window.frame();
    assert_ne!(moved, centered);
    // Anche con un dito.
    for (phase, x) in [
        (Phase::Down, 300.0),
        (Phase::Moved, 280.0),
        (Phase::Moved, 260.0),
        (Phase::Up, 260.0),
    ] {
        window.touch(phase, x, 250.0);
    }
    let touched = window.frame();
    assert_ne!(touched, moved);
    // Oltre il bordo non c'è nulla da mostrare.
    for _ in 0..20 {
        window.key(RIGHT);
    }
    window.move_to(1.0, 1.0);
    let edge = window.frame();
    window.key(RIGHT);
    assert!(edge != moved && window.frame() == edge);
    assert!(window.state().starts_with("panorama.jpg"));

    window.press("Adatta");
    window.key(LEFT);
    assert!(window.state().starts_with("girata.jpg"));
}

#[test]
fn the_wheel_and_the_keys_change_the_size() {
    let mut window = Window::new(Some("panorama.jpg"));
    let time = Duration::ZERO;
    let wheel = |y: i32| EventKind::Scrolled {
        time,
        amount: Point { x: 0, y },
    };
    window.move_to(400.0, 250.0);
    window.send(wheel(-48 * Point::UNIT));
    assert!(window.state().ends_with("108%"));
    window.key(PLUS);
    assert!(window.state().ends_with("135%"));
    for _ in 0..3 {
        window.send(wheel(48 * Point::UNIT));
    }
    assert!(window.state().ends_with("86%"));
    for _ in 0..30 {
        window.key(PLUS);
    }
    assert!(window.state().ends_with("800%") && window.button("Ingrandisci").disabled);
    window.frame();
}

/// Percentuale scritta sotto l'immagine.
fn percentage(window: &mut Window) -> u32 {
    let state = window.state();
    let number = state.rsplit(", ").next().unwrap();
    number.trim_end_matches('%').parse().unwrap()
}

#[test]
fn two_fingers_enlarge_the_picture() {
    let mut window = Window::new(Some("panorama.jpg"));
    assert_eq!(percentage(&mut window), 86);
    window.finger(1, Phase::Down, 350.0, 250.0);
    window.finger(2, Phase::Down, 450.0, 250.0);
    window.finger(2, Phase::Moved, 500.0, 250.0);
    window.finger(1, Phase::Moved, 300.0, 250.0);
    // Il doppio della distanza, il doppio delle dimensioni.
    assert!(percentage(&mut window).abs_diff(172) <= 1);
    let enlarged = window.frame();
    // Le due dita insieme la spostano.
    window.finger(1, Phase::Moved, 260.0, 250.0);
    window.finger(2, Phase::Moved, 460.0, 250.0);
    assert!(percentage(&mut window).abs_diff(172) <= 1);
    let moved = window.frame();
    assert_ne!(moved, enlarged);
    // Il dito che resta non la sposta, e un terzo non conta.
    window.finger(3, Phase::Down, 100.0, 250.0);
    window.finger(1, Phase::Up, 260.0, 250.0);
    window.finger(2, Phase::Moved, 600.0, 250.0);
    window.finger(2, Phase::Up, 600.0, 250.0);
    window.finger(3, Phase::Up, 100.0, 250.0);
    assert!(window.frame() == moved);

    // Avvicinandole si torna all'immagine intera, e non più piccola.
    window.finger(1, Phase::Down, 200.0, 250.0);
    window.finger(2, Phase::Down, 600.0, 250.0);
    window.finger(1, Phase::Moved, 395.0, 250.0);
    window.finger(2, Phase::Moved, 405.0, 250.0);
    window.finger(2, Phase::Cancelled, 405.0, 250.0);
    window.finger(1, Phase::Cancelled, 395.0, 250.0);
    assert_eq!(percentage(&mut window), 86);
}

#[test]
fn a_turned_picture_fits_again() {
    let mut window = Window::new(Some("panorama.jpg"));
    let before = window.frame();
    window.press("Ruota");
    assert!(window.state().contains("506 x 900 pixel"));
    let bounds = window.picture().unwrap().bounds;
    assert!(bounds.height > bounds.width && bounds.height < 600.0);
    for _ in 0..3 {
        window.press("Ruota");
    }
    window.move_to(1.0, 1.0);
    let after = window.frame();
    let differences = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    // Il focus è passato a un altro pulsante.
    assert!(differences * 50 < before.len(), "{differences}");
}

#[test]
fn large_text_fits_in_the_smallest_window() {
    let mut window = Window::new(Some("panorama.jpg"));
    let preferences = Preferences::default().changed("testo = 200%").unwrap();
    let noon = nova_ui::theme::MinuteOfDay::new(12, 0).unwrap();
    window.send(EventKind::Styled(preferences.at(noon, false).unwrap().1));
    window.resize(MINIMUM.0, MINIMUM.1);
    for name in [
        "Ingrandisci",
        "Ruota",
        "Immagine successiva",
        "Immagine successiva",
    ] {
        window.press(name);
    }
    assert!(window.picture().is_some());
}
