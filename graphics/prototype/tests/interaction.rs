//! Prove del percorso dell'input: gesti, menu, profili ed Edit Mode.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
use std::fs;
use std::path::PathBuf;

use nova_interaction::{Button, Key, Millis, Modifiers, Operation};
use nova_renderer::VelloEngine;
use nova_theme::{Theme, base, themes};
use nova_ui_core::{Command, Point, Rect, WidgetId};
use nova_ui_prototype::desktop::*;
use nova_ui_prototype::session::{DeviceEvent, Session};

const WIDTH: f32 = 1536.0;
const HEIGHT: f32 = 864.0;

/// Utente simulato, con un orologio che avanza solo quando lo si chiede.
struct User {
    session: Session,
    engine: VelloEngine,
    now: Millis,
}

impl User {
    fn new(theme: &Theme, folder: Folder) -> Self {
        let desktop = Desktop::new(theme.id, folder).unwrap();
        Self {
            session: Session::new(desktop, WIDTH, HEIGHT),
            engine: VelloEngine::new(true),
            now: 1_000,
        }
    }

    fn with_files(theme: &Theme) -> Self {
        let files = [
            ("documenti", true),
            ("leggimi.md", false),
            ("dati.bin", false),
        ];
        Self::new(theme, Folder::fixed("Progetti", &files))
    }

    fn send(&mut self, event: DeviceEvent) {
        self.session.handle(&self.engine, event, self.now).unwrap();
    }

    fn wait(&mut self, time: Millis) {
        let end = self.now + time;
        while self.now < end {
            self.now = (self.now + 50).min(end);
            self.session.tick(&self.engine, self.now).unwrap();
        }
    }

    fn rect(&self, id: WidgetId) -> Rect {
        let frame = self.session.frame(&self.engine, self.now);
        frame.rect(id).unwrap()
    }

    fn exists(&self, id: WidgetId) -> bool {
        let frame = self.session.frame(&self.engine, self.now);
        frame.rect(id).is_some()
    }

    fn click_with(&mut self, button: Button, point: Point) {
        self.send(DeviceEvent::PointerMoved(point));
        self.send(DeviceEvent::ButtonPressed(button, point));
        self.wait(50);
        self.send(DeviceEvent::ButtonReleased(button, point));
    }

    fn click(&mut self, id: WidgetId) {
        self.wait(1_000);
        self.click_with(Button::Left, self.rect(id).center());
    }

    fn double_click(&mut self, id: WidgetId) {
        self.click(id);
        self.wait(100);
        self.click_with(Button::Left, self.rect(id).center());
    }

    fn hold(&mut self, point: Point, time: Millis) {
        self.wait(1_000);
        self.send(DeviceEvent::PointerMoved(point));
        self.send(DeviceEvent::ButtonPressed(Button::Left, point));
        self.wait(time);
        self.send(DeviceEvent::ButtonReleased(Button::Left, point));
    }

    fn drag(&mut self, from: Point, x: f32, y: f32) {
        self.wait(1_000);
        self.send(DeviceEvent::PointerMoved(from));
        self.send(DeviceEvent::ButtonPressed(Button::Left, from));
        for step in 1..=10 {
            let share = step as f32 / 10.0;
            let point = moved(from, x * share, y * share);
            self.send(DeviceEvent::PointerMoved(point));
        }
        let end = moved(from, x, y);
        self.send(DeviceEvent::ButtonReleased(Button::Left, end));
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        let text = match key {
            Key::Character(character) => Some(character),
            _ => None,
        };
        self.send(DeviceEvent::KeyPressed {
            modifiers,
            key,
            text,
        });
    }

    fn press_key(&mut self, key: Key) {
        self.key(Modifiers::NONE, key);
    }

    fn selected(&self) -> Vec<u32> {
        self.session.desktop.selected().collect()
    }

    fn names(&self) -> Vec<String> {
        let entries = self.session.desktop.visible_entries();
        entries.map(|(_, entry)| entry.name.clone()).collect()
    }
}

fn moved(point: Point, x: f32, y: f32) -> Point {
    Point {
        x: point.x + x,
        y: point.y + y,
    }
}

fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nova-{name}-{}", std::process::id()));
    fs::create_dir_all(root.join("interna/profonda")).unwrap();
    fs::write(root.join("nota.txt"), "Prima riga\nSeconda riga\n").unwrap();
    fs::write(root.join("immagine.bin"), [0xff, 0xfe, 0x00]).unwrap();
    root
}

#[test]
fn a_double_click_opens_real_folders() {
    let root = folder("doppio");
    let mut user = User::new(&themes::PURE, Folder::read(root.clone()).unwrap());
    assert_eq!(user.names(), ["interna", "immagine.bin", "nota.txt"]);
    // Due clic lontani nel tempo selezionano soltanto.
    user.click(ENTRY);
    user.click(ENTRY);
    assert_eq!(user.selected(), [0]);
    assert_eq!(user.names().len(), 3);
    user.double_click(ENTRY);
    assert_eq!(user.session.desktop.folder_name(), "interna");

    user.click(UP);
    user.click(SEARCH);
    for character in "NOT".chars() {
        user.press_key(Key::Character(character));
    }
    assert_eq!(user.names(), ["nota.txt"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn enter_opens_the_focused_folder() {
    let root = folder("invio");
    let mut user = User::new(&themes::PURE, Folder::read(root.clone()).unwrap());
    user.click(ENTRY);
    user.press_key(Key::Enter);
    assert_eq!(user.session.desktop.folder_name(), "interna");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn each_hold_stage_has_its_own_operation() {
    let mut user = User::with_files(&themes::COSMIC);
    let entry = user.rect(ENTRY.item(1)).center();
    user.hold(entry, 700);
    assert!(user.exists(PREVIEW));
    user.press_key(Key::Escape);
    assert!(!user.exists(PREVIEW));

    user.hold(entry, 1_700);
    let settings = nova_ui_core::Action::Activate(PAGE.item(1));
    user.session.desktop.apply(settings).unwrap();
    let frame = user.session.frame(&user.engine, user.now);
    let nodes = frame.semantics(&user.session.interaction);
    let last = "Ultima: pressione prolungata, grado 2: Menu contestuale";
    assert!(nodes.iter().any(|node| node.name == last));
    let expected = [Operation::Open, Operation::Preview, Operation::SelectMany];
    assert_eq!(user.session.desktop.context_operations(), expected);
    user.press_key(Key::Escape);

    // L'ultimo grado parte da solo, e il rilascio non aggiunge un clic.
    user.hold(entry, 3_200);
    assert!(user.session.desktop.is_selecting());
    assert_eq!(user.selected(), [1]);
    user.click(ENTRY.item(2));
    assert_eq!(user.selected(), [1, 2]);
    user.click(ENTRY.item(1));
    assert_eq!(user.selected(), [2]);
    user.press_key(Key::Escape);
    assert_eq!(user.selected(), []);
}

#[test]
fn a_hold_does_not_press_the_button_below() {
    let mut user = User::with_files(&themes::COSMIC);
    let theme = user.session.desktop.theme().theme.id;
    user.hold(user.rect(DARK).center(), 1_700);
    assert_eq!(
        user.session.desktop.context_operations(),
        [Operation::EditMode]
    );
    assert_eq!(user.session.desktop.theme().theme.id, theme);
}

#[test]
fn the_indicator_announces_what_releasing_would_do() {
    let mut user = User::with_files(&themes::PURE);
    let point = user.rect(ENTRY.item(1)).center();
    let ring = |user: &User| {
        let scene = user.session.scene(&user.engine, user.now);
        let mut shares = scene.commands.iter().filter_map(|command| match command {
            Command::Ring { share, .. } => Some(*share),
            _ => None,
        });
        shares.next_back()
    };
    let hint = WidgetId::new("suggerimento-pressione");
    user.send(DeviceEvent::ButtonPressed(Button::Left, point));
    user.wait(200);
    assert_eq!(ring(&user), None);
    user.wait(200);
    assert!(ring(&user).is_some() && !user.exists(hint));
    user.wait(300);
    assert!(user.exists(hint));
    // Esc annulla: il rilascio non seleziona e non apre nulla.
    user.press_key(Key::Escape);
    assert_eq!(ring(&user), None);
    user.send(DeviceEvent::ButtonReleased(Button::Left, point));
    assert_eq!(user.selected(), []);
    assert!(!user.exists(PREVIEW));

    // Dove non c'è nulla da fare l'indicatore non compare.
    let title = moved(user.rect(FILES).center(), 0.0, 200.0);
    user.send(DeviceEvent::ButtonPressed(Button::Left, title));
    user.wait(1_000);
    assert_eq!(ring(&user), None);
}

#[test]
fn the_preview_shows_only_real_data() {
    let root = folder("anteprima");
    let mut user = User::new(&themes::PURE, Folder::read(root.clone()).unwrap());
    let texts = |user: &User| {
        let frame = user.session.frame(&user.engine, user.now);
        let nodes = frame.semantics(&user.session.interaction);
        nodes.into_iter().map(|node| node.name).collect::<Vec<_>>()
    };
    let has = |texts: &[String], expected: &str| texts.iter().any(|text| text == expected);
    user.hold(user.rect(ENTRY.item(2)).center(), 700);
    let found = texts(&user);
    assert!(
        has(&found, "24 byte") && has(&found, "Seconda riga"),
        "{found:?}"
    );
    user.click(CLOSE_PREVIEW);
    user.hold(user.rect(ENTRY.item(1)).center(), 700);
    let binary = "Contenuto non testuale: anteprima non disponibile";
    assert!(has(&texts(&user), binary));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn menus_open_with_the_right_button_and_close_outside() {
    let mut user = User::with_files(&themes::PURE);
    let entry = user.rect(ENTRY.item(2)).center();
    user.click_with(Button::Right, entry);
    assert_eq!(user.selected(), [2]);
    // Il clic fuori chiude il menu e non agisce su ciò che c'è sotto.
    user.click(ENTRY);
    assert!(!user.exists(CONTEXT));
    assert_eq!(user.selected(), [2]);
    user.click_with(Button::Right, entry);
    user.click(CHOICE.item(1));
    assert!(user.exists(PREVIEW));
}

#[test]
fn settings_change_how_items_open() {
    let mut user = User::with_files(&themes::PURE);
    user.click(PAGE.item(1));
    user.click(SINGLE_CLICK);
    assert_eq!(
        user.session.desktop.profiles().active().name,
        "Personalizzato"
    );
    user.click(ENTRY.item(1));
    let missing = Some("Nessuna applicazione per aprirlo");
    assert_eq!(user.session.desktop.message(), missing);
    user.click(SINGLE_CLICK);
    user.click(ENTRY.item(1));
    assert_eq!(user.selected(), [1]);
    // Il profilo di partenza resta intatto.
    user.click(PROFILE);
    assert_eq!(user.session.desktop.profiles().active().name, "Standard");

    user.click(SIMPLE_ONLY);
    user.hold(user.rect(ENTRY.item(1)).center(), 1_700);
    assert!(!user.exists(CONTEXT) && !user.exists(PREVIEW));
}

#[test]
fn longer_holds_follow_the_accessibility_setting() {
    let mut user = User::with_files(&themes::PURE);
    user.click(PAGE.item(1));
    let slider = user.rect(HOLD_TIME);
    let end = Point {
        x: slider.right() - 4.0,
        y: slider.center().y,
    };
    user.click_with(Button::Left, end);
    assert_eq!(user.session.desktop.rules().assistance().time_percent, 300);
    let entry = user.rect(ENTRY.item(1)).center();
    user.hold(entry, 1_000);
    assert!(!user.exists(PREVIEW));
    user.hold(entry, 2_000);
    assert!(user.exists(PREVIEW));
}

#[test]
fn shortcuts_reach_the_same_operations() {
    let mut user = User::with_files(&themes::PURE);
    user.click(ENTRY.item(1));
    user.key(Modifiers::SYSTEM, Key::Character('p'));
    assert!(user.exists(PREVIEW));
    user.press_key(Key::Escape);
    user.key(Modifiers::SYSTEM, Key::Character('f'));
    assert_eq!(user.session.interaction.focus(), Some(SEARCH));
    let shift = Modifiers {
        shift: true,
        ..Modifiers::SYSTEM
    };
    user.key(shift, Key::Space);
    assert!(user.exists(MENU));
    user.press_key(Key::Escape);
    // Ciò che manca viene dichiarato, non simulato.
    user.key(Modifiers::SYSTEM, Key::Character('l'));
    let missing = Some("Blocca lo schermo: assente nel prototipo");
    assert_eq!(user.session.desktop.message(), missing);
}

#[test]
fn a_second_finger_turns_the_touch_into_a_gesture() {
    let mut user = User::with_files(&themes::PURE);
    let start = user.rect(ENTRY.item(1)).center();
    for (id, x) in [(1, 0.0), (2, 40.0), (3, 80.0)] {
        user.send(DeviceEvent::TouchDown(id, moved(start, x, 0.0)));
    }
    user.wait(200);
    for step in 1..=10 {
        for (id, x) in [(1, 0.0), (2, 40.0), (3, 80.0)] {
            let point = moved(start, x - 20.0 * step as f32, 0.0);
            user.send(DeviceEvent::TouchMoved(id, point));
        }
        user.send(DeviceEvent::TouchFrame);
    }
    for (id, x) in [(1, 0.0), (2, 40.0), (3, 80.0)] {
        user.send(DeviceEvent::TouchUp(id, moved(start, x - 200.0, 0.0)));
    }
    assert_eq!(user.selected(), []);
    let missing = Some("Desktop successivo: assente nel prototipo");
    assert_eq!(user.session.desktop.message(), missing);

    // Con un dito solo il tocco resta un clic.
    user.wait(1_000);
    user.send(DeviceEvent::TouchDown(1, start));
    user.send(DeviceEvent::TouchUp(1, start));
    assert_eq!(user.selected(), [1]);
}

#[test]
fn edit_mode_moves_and_resizes_the_dock() {
    let mut user = User::with_files(&themes::PURE);
    let start = user.rect(DOCK);
    // Tre secondi sul dock, lontano dalle icone, aprono la modifica.
    let edge = Point {
        x: start.x + 4.0,
        y: start.center().y,
    };
    user.hold(edge, 3_100);
    assert_eq!(user.session.desktop.editor().unwrap().selected, DOCK);

    user.drag(start.center(), -203.0, -97.0);
    let placed = user.rect(DOCK);
    assert_eq!((placed.x % 8.0, placed.y % 8.0), (0.0, 0.0));
    assert!((placed.x - start.x + 203.0).abs() <= 4.0);
    let side = Point {
        x: placed.right() + 6.0,
        y: placed.center().y,
    };
    user.drag(side, 60.0, 0.0);
    let wide = user.rect(DOCK);
    assert!(
        (wide.width - placed.width - 60.0).abs() < 0.5,
        "{placed:?} {wide:?}"
    );
    assert!((wide.x - placed.x).abs() < 0.5);
    // Fuori dallo schermo non si va.
    user.drag(wide.center(), -5_000.0, 5_000.0);
    let corner = user.rect(DOCK);
    assert!(corner.x >= 0.0 && corner.bottom() <= HEIGHT);

    // Annulla riporta tutto com'era; Fine conserva.
    user.press_key(Key::Escape);
    assert_eq!(user.rect(DOCK), start);
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    user.drag(start.center(), 0.0, -104.0);
    user.click(EDIT_DONE);
    assert!(user.session.desktop.editor().is_none());
    assert!((user.rect(DOCK).y - start.y + 104.0).abs() <= 4.0);
}

#[test]
fn components_never_overlap_while_editing() {
    let mut user = User::with_files(&themes::PURE);
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    let dock = user.rect(DOCK);
    let panel = user.rect(QUICK).center();
    user.drag(
        dock.center(),
        panel.x - dock.center().x,
        panel.y - dock.center().y,
    );
    let (dock, panel) = (user.rect(DOCK), user.rect(QUICK));
    assert!(dock.y >= panel.bottom() || dock.right() <= panel.x);
    let message = Some("Lo spazio è già occupato");
    assert_eq!(user.session.desktop.message(), message);
}

#[test]
fn escape_during_a_drag_restores_only_that_move() {
    let mut user = User::with_files(&themes::PURE);
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    let start = user.rect(DOCK);
    user.send(DeviceEvent::ButtonPressed(Button::Left, start.center()));
    user.send(DeviceEvent::PointerMoved(moved(
        start.center(),
        0.0,
        -200.0,
    )));
    assert_ne!(user.rect(DOCK), start);
    user.press_key(Key::Escape);
    assert_eq!(user.rect(DOCK), start);
    assert!(user.session.desktop.editor().is_some());
}

#[test]
fn edit_mode_works_with_the_keyboard_alone() {
    let mut user = User::with_files(&themes::COSMIC);
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    let first = user.session.desktop.editor().unwrap().selected;
    let start = user.rect(first);
    user.press_key(Key::Right);
    user.press_key(Key::Down);
    let placed = user.rect(first);
    assert!(placed.x > start.x && placed.y > start.y);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    user.key(shift, Key::Right);
    assert!((user.rect(first).width - placed.width - 8.0).abs() < 0.5);
    user.press_key(Key::Tab);
    let second = user.session.desktop.editor().unwrap().selected;
    assert_ne!(first, second);
    user.press_key(Key::Enter);
    assert!(user.session.desktop.editor().is_none());
    assert!(user.rect(first).x > start.x);
}

#[test]
fn opacity_never_goes_below_the_theme() {
    let mut user = User::with_files(&themes::COSMIC);
    user.click(TRANSPARENCY.item(1));
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    let minimum = user.session.desktop.theme().theme.materials.panel;
    for x in [1.0_f32, 0.0] {
        user.wait(1_000);
        let slider = user.rect(EDIT_OPACITY);
        let at = Point {
            x: slider.x + 2.0 + x * (slider.width - 4.0),
            y: slider.center().y,
        };
        user.click_with(Button::Left, at);
        let opacity = user.session.desktop.editor().unwrap().current().opacity;
        assert_eq!(opacity, Some(minimum + x * (1.0 - minimum)));
    }
    // Con il colore dei titoli serve più opacità perché il testo resti leggibile.
    user.click(EDIT_COLOR.item(2));
    let theme = user.session.desktop.theme().theme;
    let color = user.session.desktop.editor().unwrap().current().color;
    assert!(color.unwrap().minimum_opacity(&theme) > minimum);
    user.click(EDIT_RESET);
    let current = user.session.desktop.editor().unwrap().current();
    assert_eq!(current, Default::default());
}

#[test]
fn a_hidden_component_comes_back_in_edit_mode() {
    let mut user = User::with_files(&themes::PURE);
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    user.click(EDIT_VISIBLE);
    assert!(user.exists(DOCK));
    user.click(EDIT_DONE);
    assert!(!user.exists(DOCK));
    user.key(Modifiers::SYSTEM, Key::Character('e'));
    assert!(user.exists(DOCK));
    assert!(user.rect(GRIP).width >= base::SIZE_HIT_MIN);
}
