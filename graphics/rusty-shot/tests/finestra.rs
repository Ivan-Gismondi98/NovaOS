//! La finestra usata come farebbe una persona, con uno schermo finto.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nova_display_protocol::{Button, Configuration, EventKind, Point, Scale, Size};
use nova_ui::core::{Role, SemanticNode};
use nova_ui::{Application as _, View};
use rusty_shot::{Picture, Shot, save};

/// Colore di ogni punto dello schermo finto. Il quarto byte non conta.
fn color(x: u32, y: u32) -> [u8; 4] {
    [x as u8, y as u8, (x / 256 + y / 256) as u8, 7]
}

fn picture(width: u32, height: u32) -> Picture {
    Picture::new(width, height, |y, row| {
        for (x, pixel) in (0..).zip(row.as_chunks_mut::<4>().0) {
            *pixel = color(x, y);
        }
    })
    .unwrap()
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rusty-shot-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Window {
    shot: Shot,
    view: View,
}

impl Window {
    fn new(pictures: Result<Vec<Picture>, &'static str>, folder: &Path) -> Self {
        let mut window = Self {
            shot: Shot::new(pictures, folder.into()),
            view: View::new(true).unwrap(),
        };
        window.resize(640, 480);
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
        self.view.handle(&mut self.shot, event);
        self.view.invalidate();
        let problems = self.view.state(&self.shot).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.shot)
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
}

#[test]
fn a_saved_picture_has_the_pixels_of_the_screen() {
    let folder = Folder::new("pixel");
    let mut window = Window::new(Ok(vec![picture(1600, 900)]), &folder.0);
    assert!(window.says("1600 x 900 pixel"));
    let preview = window.node(Role::Image, "Anteprima dello schermo").bounds;
    let ratio = preview.width / preview.height;
    assert!((ratio - 16.0 / 9.0).abs() < 0.01, "{preview:?}");
    assert!(folder.names().is_empty(), "salvata senza chiederlo");

    window.click(Role::Button, "Salva");
    assert!(window.says("«Schermo 1.png» è in Documenti, Immagini."));
    assert_eq!(folder.names(), ["Schermo 1.png"]);
    let file = std::io::BufReader::new(fs::File::open(folder.0.join("Schermo 1.png")).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1600, 900));
    for (index, pixel) in (0..).zip(pixels.as_chunks::<3>().0) {
        let expected = color(index % 1600, index / 1600);
        assert_eq!(pixel[..], expected[..3], "punto {index}");
    }

    window.click(Role::Button, "Chiudi");
    assert!(window.shot.is_finished());
}

#[test]
fn a_picture_can_be_thrown_away() {
    let folder = Folder::new("scarta");
    let mut window = Window::new(Ok(vec![picture(64, 64)]), &folder.0);
    window.click(Role::Button, "Scarta");
    assert!(window.shot.is_finished());
    assert!(folder.names().is_empty());
}

#[test]
fn each_screen_has_its_picture() {
    let folder = Folder::new("schermi");
    let pictures = vec![picture(64, 64), picture(32, 96)];
    let mut window = Window::new(Ok(pictures), &folder.0);
    window.click(Role::Button, "Salva");
    window.click(Role::Radio, "Schermo 2");
    assert!(window.says("32 x 96 pixel"));
    window.click(Role::Button, "Salva");
    assert_eq!(folder.names(), ["Schermo 1.png", "Schermo 2.png"]);
}

#[test]
fn problems_are_told() {
    let folder = Folder::new("problemi");
    let mut window = Window::new(Err("Non si può leggere."), &folder.0);
    assert!(window.says("Non si può leggere."));
    window.click(Role::Button, "Chiudi");
    assert!(window.shot.is_finished());

    let missing = folder.0.join("assente");
    let mut window = Window::new(Ok(vec![picture(64, 64)]), &missing);
    window.click(Role::Button, "Salva");
    assert!(window.says("L'immagine non si può salvare. Riprova."));
    // Si può riprovare.
    window.node(Role::Button, "Salva");
}

#[test]
fn existing_pictures_are_never_replaced() {
    let folder = Folder::new("nomi");
    fs::write(folder.0.join("Schermo 1.png"), "mia").unwrap();
    // Un'altra finestra sta salvando la seconda.
    fs::write(folder.0.join(".rustyfiles-incompleto-schermo-2"), "").unwrap();
    assert_eq!(save(&folder.0, b"nuova").unwrap(), "Schermo 3.png");
    assert_eq!(fs::read(folder.0.join("Schermo 1.png")).unwrap(), b"mia");
    assert_eq!(fs::read(folder.0.join("Schermo 3.png")).unwrap(), b"nuova");
}

#[test]
fn a_small_window_scrolls() {
    let folder = Folder::new("piccola");
    let mut window = Window::new(Ok(vec![picture(1280, 800)]), &folder.0);
    window.resize(420, 320);
    window.node(Role::Button, "Salva");
}
