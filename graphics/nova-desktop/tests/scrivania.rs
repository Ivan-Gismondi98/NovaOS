//! Ciò che la scrivania mostra e chiede, senza servizio grafico.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::time::Duration;

use nova_app_protocol::{Controls, Network, Opening, Order, System, Volume};
use nova_desktop::{
    BAR, Command, DOCK, Document, Documents, End, Finder, Installed, MENU, Menu, NOTE, Part, State,
    VpnChange, Vpns, Wifi, WifiChange,
};
use nova_device_access_protocol::{Card, Function, MAX_FUNCTIONS, State as CardState};
use nova_display_protocol::{
    Button, Cargo, Configuration, Copied, Desktops, Destination, EventKind, KeyboardLayout, Load,
    Message, Modifiers, News, Notification, OpenWindow, Phase, Place, Point, Pointing, Scale,
    Shortcut, Size, Title,
};
use nova_interaction::Operation;
use nova_permissions::{Evaluation, Resource};
use nova_preferences::{Applications, Component, Folders, Preferences};
use nova_settings_index::Page;
use nova_ui::core::{Action, Command as Drawing, Role, WidgetId};
use nova_ui::theme::{DockPlacement, MinuteOfDay};
use nova_ui::{Application as _, View};
use nova_update_search_control::{Choice, Found, State as SearchState};
use nova_vpn_protocol::{Failure, Phase as VpnPhase};
use nova_wifi_protocol::{Failure as WifiFailure, Phase as WifiPhase};

/// Barra di uno schermo largo 1280 punti, con il tema indicato.
struct Desk {
    state: State,
    bar: View,
    style: EventKind,
}

fn installed(names: &[&str]) -> Vec<Installed> {
    let entry = |name: &&str| Installed {
        name: name.to_lowercase(),
        title: (*name).into(),
        description: String::new(),
        icon: None,
        permissions: Vec::new(),
    };
    names.iter().map(entry).collect()
}

fn configured(size: Size) -> EventKind {
    EventKind::Configured(Configuration {
        number: 1,
        size,
        scale: Scale::new(100).unwrap(),
    })
}

/// 31 dicembre 2026, in minuti dal 1970.
const TODAY: u64 = 20_818 * 24 * 60;

fn open(number: u64, application: u32, title: &str, is_focused: bool) -> News {
    News::Open(OpenWindow {
        number,
        application,
        is_focused,
        is_maximized: false,
        is_minimized: false,
        desktop: 0,
        scale: Scale::NORMAL,
        title: Title::new(title),
    })
}

impl Desk {
    fn new(preferences: &str, names: &[&str]) -> Self {
        let preferences = Preferences::default().changed(preferences).unwrap();
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let style = EventKind::Styled(preferences.at(noon, false).unwrap().1);
        let mut state = State::new("mario");
        state.set_time(TODAY + 10 * 60 + 5);
        state.set_installed(installed(names));
        // Nel dock ci sono le preferite e quelle aperte.
        let mut applications = Applications::default();
        for name in names {
            applications.toggle_favorite(&name.to_lowercase());
        }
        state.set_applications(applications);
        let mut bar = View::clear(true).unwrap();
        bar.handle(&mut state.face(Part::Bar), style);
        let (_, size) = state.place(Part::Bar, &mut bar).unwrap();
        let size = Size::new(1280, size.height()).unwrap();
        bar.handle(&mut state.face(Part::Bar), configured(size));
        state.set_width(1280.0);
        Self { state, bar, style }
    }

    /// Schermata di una parte che si mostra.
    fn view(&mut self, part: Part) -> View {
        let (_, size) = self.state.place(part, &mut self.bar).unwrap();
        let mut view = View::clear(true).unwrap();
        view.handle(&mut self.state.face(part), self.style);
        view.handle(&mut self.state.face(part), configured(size));
        view
    }

    fn click(&mut self, part: Part, view: Option<&mut View>, label: &str) -> Vec<Command> {
        let view = view.unwrap_or(&mut self.bar);
        view.invalidate();
        let nodes = view.semantics(&self.state.face(part));
        let node = nodes.iter().find(|node| node.name == label);
        let Some(node) = node else {
            panic!("{label} assente da {nodes:?}");
        };
        let center = node.bounds.center();
        let unit = Point::UNIT as f32;
        let position = Point {
            x: (center.x * unit) as i32,
            y: (center.y * unit) as i32,
        };
        view.handle(
            &mut self.state.face(part),
            EventKind::PointerMoved {
                time: std::time::Duration::ZERO,
                position,
            },
        );
        for is_pressed in [true, false] {
            let event = EventKind::PointerButton {
                time: std::time::Duration::ZERO,
                button: nova_display_protocol::Button::Primary,
                is_pressed,
            };
            view.handle(&mut self.state.face(part), event);
        }
        let mut commands = self.state.take_commands();
        // Qui le finestre possono essere di applicazioni mai avviate.
        commands.retain(|command| !matches!(command, Command::Identify(_)));
        commands
    }
}

#[test]
fn applications_start_once_and_then_come_forward() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    let mut dock = desk.view(Part::Dock);
    assert_eq!(
        desk.click(Part::Dock, Some(&mut dock), "Lettere"),
        [Command::Launch("lettere".into())]
    );
    // Finché non risponde il gestore, e poi finché non mostra una finestra, non riparte.
    assert_eq!(desk.click(Part::Dock, Some(&mut dock), "Lettere"), []);
    desk.state.launched(4);
    assert_eq!(desk.state.take_commands(), [Command::SaveApplications]);
    assert_eq!(desk.state.applications().recent(), ["lettere"]);
    assert_eq!(desk.click(Part::Dock, Some(&mut dock), "Lettere"), []);
    for (number, is_focused) in [(10, false), (11, false), (12, true)] {
        desk.state.apply(open(number, 4, "Lettera", is_focused));
    }
    desk.state.apply(open(20, 5, "Altro", false));
    // È in uso: tocca alla finestra usata meno di recente.
    assert_eq!(
        desk.click(Part::Dock, Some(&mut dock), "Lettere"),
        [Command::Activate(10)]
    );
    desk.state.apply(open(12, 4, "Lettera", false));
    desk.state.apply(open(20, 5, "Altro", true));
    assert_eq!(
        desk.click(Part::Dock, Some(&mut dock), "Lettere"),
        [Command::Activate(12)]
    );
    desk.state.ended(4, false);
    assert_eq!(
        desk.click(Part::Dock, Some(&mut dock), "Lettere"),
        [Command::Launch("lettere".into())]
    );
}

#[test]
fn menus_open_below_their_button() {
    let mut desk = Desk::new("", &[]);
    assert_eq!(desk.click(Part::Bar, None, "Finestre"), []);
    assert_eq!(desk.state.menu(), Some(&Menu::Windows));
    let (panel, empty) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
    let Place::Menu { x, y } = panel.place else {
        panic!("{panel:?}");
    };
    assert!(x > 100 && x < 300 && y >= 42, "{x} {y}");
    desk.state.apply(open(1, 1, "Lettera", true));
    desk.state.apply(open(2, 1, "", false));
    let (same, size) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
    assert_eq!(panel, same);
    assert!(size.height() > empty.height());
    let mut menu = desk.view(Part::Menu);
    assert_eq!(
        desk.click(Part::Menu, Some(&mut menu), "Lettera"),
        [Command::Activate(1)]
    );
    assert_eq!(desk.state.menu(), None);

    // Quello dell'utente non esce dallo schermo, e premere di nuovo lo chiude.
    desk.click(Part::Bar, None, "mario");
    let (panel, size) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
    let Place::Menu { x, .. } = panel.place else {
        panic!("{panel:?}");
    };
    assert!(u32::from(x) + size.width() - 2 * u32::from(panel.border) <= 1280);
    assert_eq!(
        desk.click(Part::Bar, None, "mario"),
        [Command::ReturnKeyboard]
    );
    desk.click(Part::Bar, None, "mario");
    let mut menu = desk.view(Part::Menu);
    assert_eq!(
        desk.click(Part::Menu, Some(&mut menu), "Esci"),
        [Command::AskToClose(2), Command::AskToClose(1)]
    );
}

#[test]
fn a_menu_closes_when_it_loses_the_keyboard() {
    let mut desk = Desk::new("", &[]);
    desk.click(Part::Bar, None, "Finestre");
    desk.state.started(1, "lettere");
    desk.state.apply(open(1, 1, "Lettera", true));
    // Aperto con il mouse: nessun contorno finché non si usa un tasto.
    assert!(!desk.state.focused(Part::Menu, true));
    // La finestra resta quella in uso, anche se la tastiera è del menu.
    desk.state.apply(open(1, 1, "Lettera", false));
    let mut menu = desk.view(Part::Menu);
    let nodes = menu.semantics(&desk.state.face(Part::Menu));
    let item = nodes.iter().find(|node| node.name == "Lettera").unwrap();
    assert_eq!(item.value.as_deref(), Some("In uso"));
    desk.state.focused(Part::Menu, false);
    assert_eq!(desk.state.menu(), None);
    assert_eq!(desk.state.take_commands(), []);

    assert!(desk.state.focused(Part::Bar, true));
    desk.click(Part::Bar, None, "Finestre");
    desk.state.focused(Part::Bar, false);
    assert!(desk.state.focused(Part::Menu, true));
}

#[test]
fn the_keyboard_reaches_every_part() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    assert_eq!(desk.state.called(Shortcut::Dock), Some(Part::Dock));
    assert_eq!(desk.state.called(Shortcut::Bar), Some(Part::Bar));
    let key = |code| EventKind::Key {
        time: std::time::Duration::ZERO,
        code,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    };
    let mut dock = desk.view(Part::Dock);
    assert!(desk.state.focused(Part::Dock, true));
    dock.show_focus(&mut desk.state.face(Part::Dock));
    // Dal launcher due volte freccia giù, poi Invio.
    for code in [0x51, 0x51, 0x28] {
        dock.handle(&mut desk.state.face(Part::Dock), key(code));
    }
    assert_eq!(
        desk.state.take_commands(),
        [Command::Launch("lettere".into())]
    );
    // Esc.
    dock.handle(&mut desk.state.face(Part::Dock), key(0x29));
    assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);
    // Il launcher prende la tastiera da sé, appena compare.
    assert_eq!(desk.state.called(Shortcut::Launcher), None);
    assert_eq!(desk.state.menu(), Some(&Menu::Launcher));
    assert!(desk.state.focused(Part::Menu, true));
    assert_eq!(desk.state.called(Shortcut::Launcher), None);
    assert_eq!(desk.state.menu(), None);
}

#[test]
fn there_is_one_dock_where_the_user_wants_it() {
    for (preferences, is_side) in [("dock = basso", false), ("dock = lato", true)] {
        let mut desk = Desk::new(preferences, &["Agenda"]);
        let (panel, _) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        assert_eq!(panel.place == Place::Left, is_side);
        let margins = desk.state.margins(&desk.bar.theme().clone());
        assert_eq!((margins.left > 0, margins.bottom > 0), (is_side, !is_side));
        assert!(margins.top > 30);
    }
}

#[test]
fn a_dock_with_too_many_applications_keeps_the_open_ones() {
    let names: Vec<String> = (0..40).map(|index| format!("App{index:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut desk = Desk::new("", &names);
    desk.state.started(1, "app39");
    let (_, size) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
    assert!(size.width() <= 1280 + 48, "{size:?}");
    let mut dock = desk.view(Part::Dock);
    let nodes = dock.semantics(&desk.state.face(Part::Dock));
    assert!(nodes.iter().any(|node| node.name == "App39"));
}

#[test]
fn a_screen_reader_finds_every_part() {
    let mut desk = Desk::new("testo = 200%", &["Agenda"]);
    desk.click(Part::Bar, None, "Finestre");
    for (part, id, controls) in [
        (
            Part::Bar,
            BAR,
            vec![
                "Applicazioni",
                "Finestre",
                "Cerca",
                "Controlli rapidi",
                "Notifiche",
                "mario",
            ],
        ),
        (Part::Dock, DOCK, vec!["Applicazioni", "Agenda"]),
        (Part::Menu, MENU, vec![]),
    ] {
        let mut view = desk.view(part);
        let face = desk.state.face(part);
        let (frame, _) = view.state(&face).unwrap();
        assert_eq!(frame.problems(), [], "{part:?}");
        assert!(frame.rect(id).is_some());
        let nodes = view.semantics(&face);
        let found: Vec<_> = nodes
            .iter()
            .filter(|node| matches!(node.role, Role::Button | Role::DockItem))
            .map(|node| node.name.as_str())
            .collect();
        assert_eq!(found, controls);
    }
}

/// Scrive nel campo che ha la tastiera.
fn write(desk: &mut Desk, view: &mut View, text: &str) {
    for character in text.chars() {
        view.handle(&mut desk.state.face(Part::Menu), EventKind::Text(character));
    }
}

fn names(desk: &mut Desk, view: &mut View, wanted: Role) -> Vec<String> {
    view.invalidate();
    let nodes = view.semantics(&desk.state.face(Part::Menu));
    let nodes = nodes.into_iter().filter(|node| node.role == wanted);
    nodes.map(|node| node.name).collect()
}

#[test]
fn the_launcher_finds_and_opens_applications() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.click(Part::Bar, None, "Applicazioni");
    let mut menu = desk.view(Part::Menu);
    // Le preferite, poi l'elenco completo.
    let all = ["Agenda", "Lettere", "Agenda", "Lettere"];
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), all);
    write(&mut desk, &mut menu, "LÈT");
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), ["Lettere"]);
    write(&mut desk, &mut menu, "x");
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), [""; 0]);
    let texts = names(&mut desk, &mut menu, Role::Text);
    assert!(
        texts.iter().any(|text| text.contains("«LÈTx»")),
        "{texts:?}"
    );
    let key = |code| EventKind::Key {
        time: std::time::Duration::ZERO,
        code,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    };
    // Cancella la x, poi Invio apre la prima.
    for code in [0x2a, 0x28] {
        menu.handle(&mut desk.state.face(Part::Menu), key(code));
    }
    assert_eq!(
        desk.state.take_commands(),
        [Command::ReturnKeyboard, Command::Launch("lettere".into())]
    );
    assert_eq!(desk.state.menu(), None);
    desk.state.refused("Non si può.");
    assert_eq!(desk.state.menu(), Some(&Menu::Notice("Non si può.".into())));
}

#[test]
fn the_launcher_finds_single_settings() {
    let mut desk = Desk::new("", &["Agenda", "Impostazioni"]);
    desk.click(Part::Bar, None, "Applicazioni");
    let mut menu = desk.view(Part::Menu);
    write(&mut desk, &mut menu, "fuso");
    let found = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(found, ["Fuso orario"]);
    let enter = EventKind::Key {
        time: std::time::Duration::ZERO,
        code: 0x28,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    };
    menu.handle(&mut desk.state.face(Part::Menu), enter);
    let commands = desk.state.take_commands();
    let wanted = Command::OpenSettings(Page::Time);
    assert_eq!(commands, [Command::ReturnKeyboard, wanted.clone()]);
    desk.state.launched(7);
    desk.state.take_commands();
    desk.state.apply(open(1, 7, "Impostazioni", true));
    desk.state.take_commands();

    // Se sono già aperte si vede la loro finestra.
    desk.click(Part::Bar, None, "Applicazioni");
    let mut menu = desk.view(Part::Menu);
    write(&mut desk, &mut menu, "fuso");
    desk.state.take_commands();
    let commands = desk.click(Part::Menu, Some(&mut menu), "Fuso orario");
    assert!(
        commands.ends_with(&[Command::Activate(1), wanted]),
        "{commands:?}"
    );
}

fn key(code: u16) -> EventKind {
    EventKind::Key {
        time: Duration::ZERO,
        code,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    }
}

/// Risultato scelto, che è uno solo, e ciò che ne sente chi non vede.
fn chosen(desk: &mut Desk, view: &mut View) -> (String, String) {
    view.invalidate();
    let nodes = view.semantics(&desk.state.face(Part::Menu));
    let mut chosen = nodes.iter().filter(|node| node.selected == Some(true));
    let name = chosen.next().unwrap().name.clone();
    assert!(chosen.next().is_none());
    let field = nodes.iter().find(|node| node.focused).unwrap();
    assert_eq!(field.role, Role::TextField);
    (name, field.description.clone().unwrap())
}

/// Sistema+Spazio, poi un testo.
fn find(desk: &mut Desk, text: &str) -> View {
    assert_eq!(desk.state.called(Shortcut::Search), None);
    assert_eq!(desk.state.menu(), Some(&Menu::Search));
    let mut menu = desk.view(Part::Menu);
    write(desk, &mut menu, text);
    // Il pannello cresce con i risultati.
    desk.view(Part::Menu)
}

const ENTER: u16 = 0x28;
const DOWN: u16 = 0x51;
const UP: u16 = 0x52;

#[test]
fn the_search_finds_applications_settings_and_commands() {
    let mut desk = Desk::new("", &["Appunti", "Impostazioni", "Ricette", "RustyShot"]);
    let mut menu = find(&mut desk, "");
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), [""; 0]);
    write(&mut desk, &mut menu, "RI");
    let found = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(found[0], "Ricette");
    assert!(found.contains(&"Riavvia".into()), "{found:?}");
    let (name, spoken) = chosen(&mut desk, &mut menu);
    assert_eq!(name, "Ricette");
    let count = found.len();
    assert_eq!(
        spoken,
        format!("Invio per Ricette, Applicazioni, 1 di {count}")
    );

    // Le frecce scelgono, e intanto si continua a scrivere.
    let mut press = |desk: &mut Desk, code| {
        menu.handle(&mut desk.state.face(Part::Menu), key(code));
        chosen(desk, &mut menu).0
    };
    assert_eq!(press(&mut desk, DOWN), found[1]);
    assert_eq!(press(&mut desk, UP), found[0]);
    assert_eq!(press(&mut desk, UP), found[count - 1]);
    write(&mut desk, &mut menu, "c");
    assert_eq!(chosen(&mut desk, &mut menu).0, "Ricette");
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    assert_eq!(
        desk.state.take_commands(),
        [Command::ReturnKeyboard, Command::Launch("ricette".into())]
    );
    desk.state.launched(4);
    desk.state.take_commands();

    let mut menu = find(&mut desk, "fuso");
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    let wanted = [Command::ReturnKeyboard, Command::OpenSettings(Page::Time)];
    assert_eq!(desk.state.take_commands(), wanted);
    desk.state.launched(5);
    desk.state.take_commands();

    // Lo stesso con il mouse, e senza risultati Invio non fa nulla.
    let mut menu = find(&mut desk, "cattura");
    let commands = desk.click(Part::Menu, Some(&mut menu), "Cattura lo schermo");
    let wanted = [Command::ReturnKeyboard, Command::Launch("rustyshot".into())];
    assert_eq!(commands, wanted);
    let mut menu = find(&mut desk, "xyz");
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    assert_eq!(desk.state.menu(), Some(&Menu::Search));
    assert_eq!(desk.state.take_commands(), []);
    let texts = names(&mut desk, &mut menu, Role::Text);
    assert_eq!(texts, ["Nessun risultato per «xyz»."]);
}

#[test]
fn commands_in_the_search_follow_what_the_user_can_do() {
    let mut desk = Desk::new("", &["Appunti"]);
    for text in ["blocca", "cattura"] {
        let mut menu = find(&mut desk, text);
        assert_eq!(
            names(&mut desk, &mut menu, Role::ListItem),
            [""; 0],
            "{text}"
        );
        desk.state.called(Shortcut::Search);
        assert_eq!(desk.state.menu(), None);
    }
    desk.state.take_commands();
    desk.state.set_can_lock(true);
    let mut menu = find(&mut desk, "blocca");
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    let commands = desk.state.take_commands();
    assert_eq!(commands, [Command::ReturnKeyboard, Command::Lock]);

    let mut menu = find(&mut desk, "sospendi");
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), [""; 0]);
    desk.state.called(Shortcut::Search);
    desk.state.take_commands();
    desk.state.set_can_suspend(true);
    let mut menu = find(&mut desk, "sospendi");
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    let commands = desk.state.take_commands();
    assert_eq!(commands, [Command::ReturnKeyboard, Command::Suspend]);

    for (title, is_quiet) in [
        ("Attiva Non disturbare", true),
        ("Disattiva Non disturbare", false),
    ] {
        let mut menu = find(&mut desk, "disturb");
        assert_eq!(chosen(&mut desk, &mut menu).0, title);
        menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
        assert_eq!(desk.state.notifications().is_quiet, is_quiet);
    }
    desk.state.take_commands();
}

#[test]
fn the_search_never_turns_off_without_a_confirmation() {
    let mut desk = Desk::new("", &["Impostazioni"]);
    for (text, end) in [
        ("esci", End::LogOut),
        ("riavvia", End::Restart),
        ("spegni", End::ShutDown),
    ] {
        // Il nome esatto vince su un'impostazione che inizia allo stesso modo.
        let mut menu = find(&mut desk, text);
        for _ in 0..2 {
            menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
            if desk.state.menu() == Some(&Menu::Confirm(end)) {
                menu = desk.view(Part::Menu);
            }
        }
        // Il secondo Invio ha annullato.
        assert_eq!(desk.state.menu(), None);
        assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);

        let mut menu = find(&mut desk, text);
        menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
        let mut menu = desk.view(Part::Menu);
        let mut answer = text.to_string();
        answer[..1].make_ascii_uppercase();
        let commands = desk.click(Part::Menu, Some(&mut menu), &answer);
        assert_eq!(commands, [Command::End(end)]);
    }
}

/// Cartella temporanea con questi file, che sparisce alla fine.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str, files: &[&str]) -> Self {
        let name = format!("nova-documenti-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        Self(root)
    }

    fn find(&self, text: &str) -> Documents {
        Finder::new(self.0.clone())
            .find(text, &mut || true)
            .unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn documents_are_found_by_name_from_the_closest() {
    let folder = Folder::new(
        "nomi",
        &[
            "Viaggi/Città/orari.txt",
            "Viaggi/spese.csv",
            "vecchie spese.csv",
            "spese di casa.txt",
            "rispese.txt",
            ".spese",
            ".nascosta/spese.txt",
            "Spese/2026.txt",
            "Viaggi/Lisbona/spese2.txt",
        ],
    );
    let found = folder.find(" SPESE ");
    let paths: Vec<&str> = found.first.iter().map(|it| &*it.path).collect();
    let wanted = [
        "Spese",
        "Viaggi/spese.csv",
        "spese di casa.txt",
        "Viaggi/Lisbona/spese2.txt",
        "vecchie spese.csv",
    ];
    assert_eq!(paths, wanted);
    assert!(found.first[0].is_folder);
    assert_eq!(found.count, 6);
    assert_eq!(folder.find("citta").first[0].path, "Viaggi/Città");
    assert_eq!(folder.find("  ").count, 0);
    assert_eq!(folder.find(&"s".repeat(2000)).count, 0);
    // Chi scrive altro interrompe la ricerca.
    let mut finder = Finder::new(folder.0.clone());
    assert_eq!(finder.find("s", &mut || false), None);
    let mut steps = 0;
    let mut is_wanted = || {
        steps += 1;
        steps < 3
    };
    assert_eq!(finder.find("sp", &mut is_wanted), None);
    // La successiva continua da lì, senza perdere e senza ripetere nulla.
    let continued = finder.find(" SPESE ", &mut || true).unwrap();
    assert_eq!(continued, found);
    // Un file nuovo si trova dalla volta dopo.
    std::fs::write(folder.0.join("spese nuove.txt"), "").unwrap();
    assert_eq!(finder.find("spese", &mut || true).unwrap().count, 6);
    finder.forget();
    assert_eq!(finder.find("spese", &mut || true).unwrap().count, 7);
    std::fs::remove_file(folder.0.join("spese nuove.txt")).unwrap();
    // Un collegamento può portare fuori dai documenti.
    std::os::unix::fs::symlink("/etc", folder.0.join("spese-altrui")).unwrap();
    assert_eq!(folder.find("spese").count, 6);
}

fn documents(text: &str, paths: &[&str], count: usize) -> Documents {
    let document = |path: &&str| Document {
        path: path.trim_end_matches('/').into(),
        is_folder: path.ends_with('/'),
    };
    Documents {
        text: text.into(),
        first: paths.iter().map(document).collect(),
        count,
    }
}

#[test]
fn documents_arrive_without_moving_the_other_results() {
    let mut desk = Desk::new("", &["Ricette", "RustyFiles", "RustyPhotos"]);
    let mut menu = find(&mut desk, "ri");
    let asked = ["r", "ri"].map(|text| Command::FindDocuments(text.into()));
    assert_eq!(desk.state.take_commands(), asked);
    let before = names(&mut desk, &mut menu, Role::ListItem);
    // La risposta per il testo di prima non conta.
    desk.state
        .documents_found(documents("r", &["altro.txt"], 1));
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), before);

    let found = documents("ri", &["Ricordi/", "Ricordi/mare.jpg", "righe.txt"], 7);
    desk.state.documents_found(found);
    let mut menu = desk.view(Part::Menu);
    let after = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(after[..before.len()], before);
    let added = ["Ricordi", "mare.jpg", "righe.txt", "Mostra tutti"];
    assert_eq!(after[before.len()..], added);
    assert_eq!(chosen(&mut desk, &mut menu).0, "Ricette");

    // Quello scelto resta al suo posto quando ne arrivano altri.
    for _ in 0..2 {
        menu.handle(&mut desk.state.face(Part::Menu), key(UP));
    }
    assert_eq!(chosen(&mut desk, &mut menu).0, "righe.txt");
    write(&mut desk, &mut menu, "g");
    let left = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(left.last().unwrap(), "righe.txt");
    menu.handle(&mut desk.state.face(Part::Menu), key(UP));
    let (name, _) = chosen(&mut desk, &mut menu);
    assert_eq!(name, "righe.txt");
    let found = documents("rig", &["Rigo/", "righe.txt"], 2);
    desk.state.documents_found(found);
    let names = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(names[names.len() - 2..], ["righe.txt", "Rigo"]);
    assert_eq!(chosen(&mut desk, &mut menu).0, "righe.txt");
}

#[test]
fn documents_open_where_they_can_be_seen() {
    let mut desk = Desk::new("", &["RustyFiles", "RustyPhotos"]);
    let paths = ["Zz/", "Zz/zz.JPG", "zz.txt"];
    let show = |path: &str| Command::ShowDocument(path.into());
    // Chi chiude la ricerca la interrompe, e la prossima rilegge i documenti.
    let stop = Command::FindDocuments(String::new());
    for (index, command) in [
        show("Zz"),
        Command::ShowPicture("Zz/zz.JPG".into()),
        show("zz.txt"),
        Command::SearchDocuments("zz".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut menu = find(&mut desk, "zz");
        let texts = names(&mut desk, &mut menu, Role::Text);
        assert_eq!(texts, ["Cerco tra i documenti…"]);
        desk.state.documents_found(documents("zz", &paths, 9));
        desk.state.take_commands();
        let mut menu = desk.view(Part::Menu);
        for _ in 0..index {
            menu.handle(&mut desk.state.face(Part::Menu), key(DOWN));
        }
        menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
        let commands = desk.state.take_commands();
        assert_eq!(commands, [stop.clone(), Command::ReturnKeyboard, command]);
        desk.state.launched(index as u32 + 1);
        desk.state.take_commands();
    }

    find(&mut desk, "z");
    desk.state.take_commands();
    desk.state.called(Shortcut::Launcher);
    assert!(desk.state.take_commands().contains(&stop));
    // Senza RustyFiles non si aprirebbero.
    let mut desk = Desk::new("", &["Ricette"]);
    find(&mut desk, "z");
    assert_eq!(desk.state.take_commands(), []);
}

/// Con molti risultati e il testo grande il pannello non cresce oltre, e il risultato scelto resta in vista.
#[test]
fn the_chosen_result_stays_in_view() {
    for text in ["testo = 100%", "testo = 200%"] {
        let mut desk = Desk::new(text, &["Impostazioni"]);
        let mut menu = find(&mut desk, "s");
        let (_, size) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
        assert!(size.height() <= 480, "{}", size.height());
        let count = names(&mut desk, &mut menu, Role::ListItem).len();
        assert!(count > 5, "{count}");
        // Una lettera sola non propone di spegnere.
        let (_, spoken) = chosen(&mut desk, &mut menu);
        assert!(!spoken.contains("Comandi"), "{spoken}");
        for _ in 0..count {
            menu.handle(&mut desk.state.face(Part::Menu), key(DOWN));
            menu.invalidate();
            let nodes = menu.semantics(&desk.state.face(Part::Menu));
            let list = nodes.iter().find(|node| node.role == Role::List).unwrap();
            let chosen = nodes.iter().find(|node| node.selected == Some(true));
            let (list, chosen) = (list.bounds, chosen.unwrap().bounds);
            assert!(chosen.y >= list.y - 0.5, "{chosen:?} {list:?}");
            let bottom = list.y + list.height + 0.5;
            assert!(chosen.y + chosen.height <= bottom, "{chosen:?} {list:?}");
        }
    }
}

#[test]
fn favorites_are_chosen_in_the_launcher() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.state.launched(1);
    desk.click(Part::Bar, None, "Applicazioni");
    let mut menu = desk.view(Part::Menu);
    let click = |desk: &mut Desk, menu: &mut View, label| {
        assert_eq!(
            desk.click(Part::Menu, Some(menu), label),
            [Command::SaveApplications]
        );
    };
    click(&mut desk, &mut menu, "Togli Agenda dal dock");
    assert_eq!(desk.state.applications().favorites(), ["lettere"]);
    // Resta aperto: se ne possono scegliere altre.
    click(&mut desk, &mut menu, "Aggiungi Agenda al dock");
    assert_eq!(desk.state.applications().favorites(), ["lettere", "agenda"]);
}

#[test]
fn leaving_waits_for_the_applications() {
    let mut desk = Desk::new("", &["Agenda"]);
    desk.state.started(1, "agenda");
    desk.state.apply(open(7, 1, "Oggi", true));
    desk.click(Part::Bar, None, "mario");
    let mut menu = desk.view(Part::Menu);
    let asked = desk.click(Part::Menu, Some(&mut menu), "Spegni");
    assert_eq!(asked, [Command::AskToClose(7)]);
    assert!(desk.state.is_waiting());
    desk.state.take_sounds();
    desk.state.waited();
    assert_eq!(desk.state.take_sounds(), ["notifiche.conferma"]);
    assert!(!desk.state.is_waiting());
    let mut menu = desk.view(Part::Menu);
    let texts = names(&mut desk, &mut menu, Role::Text);
    assert!(texts[0].starts_with("Ancora aperte: Agenda."), "{texts:?}");
    // L'utente torna al lavoro.
    let cancelled = desk.click(Part::Menu, Some(&mut menu), "Annulla");
    assert_eq!(cancelled, [Command::ReturnKeyboard]);
    desk.state.apply(News::Closed(7));
    assert_eq!(desk.state.take_commands(), []);

    // Questa volta l'applicazione si chiude.
    desk.state.apply(open(8, 1, "Oggi", true));
    desk.click(Part::Bar, None, "mario");
    let mut menu = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut menu), "Riavvia");
    desk.state.apply(News::Closed(8));
    let end = [Command::End(End::Restart)];
    assert_eq!(desk.state.take_commands(), end);

    // Questa volta decide l'utente.
    desk.state.apply(open(9, 1, "Oggi", true));
    desk.click(Part::Bar, None, "mario");
    let mut menu = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut menu), "Riavvia");
    desk.state.waited();
    let mut menu = desk.view(Part::Menu);
    let forced = desk.click(Part::Menu, Some(&mut menu), "Riavvia comunque");
    assert_eq!(forced, end);
}

#[test]
fn the_dock_names_what_is_pointed() {
    for (preferences, is_side) in [("dock = basso", false), ("dock = lato", true)] {
        let mut desk = Desk::new(preferences, &["Agenda"]);
        let mut dock = desk.view(Part::Dock);
        desk.state.observe(Part::Dock, &mut dock);
        assert_eq!(desk.state.place(Part::Note, &mut desk.bar), None);
        let (panel, size) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        dock.show_focus(&mut desk.state.face(Part::Dock));
        desk.state.observe(Part::Dock, &mut dock);
        let mut note = desk.view(Part::Note);
        let nodes = note.semantics(&desk.state.face(Part::Note));
        assert_eq!(nodes[0].name, "Nome");
        assert!(nodes.iter().any(|node| node.name == "Applicazioni"));
        let face = desk.state.face(Part::Note);
        assert!(note.state(&face).unwrap().0.rect(NOTE).is_some());
        let (note, _) = desk.state.place(Part::Note, &mut desk.bar).unwrap();
        assert!(
            note.place.is_note() && panel.place != note.place,
            "{size:?}"
        );
        assert_eq!(matches!(note.place, Place::Note { .. }), is_side);
    }
}

fn notified(application: u32, name: &str, title: &str) -> News {
    News::Notified(Notification {
        application,
        name: Title::new(name),
        message: Message::new(title, "Il testo della notifica."),
    })
}

fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn titles(state: &State) -> Vec<&str> {
    let entries = state.entries().iter();
    entries.map(|entry| entry.title.as_str()).collect()
}

#[test]
fn an_application_opened_by_another_one_is_recognized() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.state.apply(open(9, 7, "Agenda", true));
    assert_eq!(desk.state.take_commands(), [Command::Identify(7)]);
    desk.state.started(7, "agenda");
    desk.state.started(7, "agenda");
    desk.state.apply(open(10, 7, "Agenda", false));
    assert!(desk.state.take_commands().is_empty());
}

#[test]
fn a_notification_appears_and_then_waits_in_the_list() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.state.started(3, "agenda");
    desk.state.set_now(at(100));
    desk.state.apply(notified(3, "Agenda", "Riunione"));
    let mut banner = desk.view(Part::Banner);
    let (panel, _) = desk.state.place(Part::Banner, &mut desk.bar).unwrap();
    assert_eq!(panel.place, Place::Corner);
    let nodes = banner.semantics(&desk.state.face(Part::Banner));
    assert!(nodes.iter().any(|node| node.name == "Riunione"));
    // Dopo un po' scompare, ma resta nell'elenco e la barra lo dice.
    desk.state.set_now(at(107));
    assert!(desk.state.banner().is_some());
    desk.state.set_now(at(108));
    assert!(desk.state.banner().is_none());
    assert!(desk.state.place(Part::Banner, &mut desk.bar).is_none());
    desk.click(Part::Bar, None, "1 nuova");
    assert_eq!(desk.state.menu(), Some(&Menu::Notifications));
    let mut list = desk.view(Part::Menu);
    let nodes = desk.bar.semantics(&desk.state.face(Part::Bar));
    assert!(nodes.iter().any(|node| node.name == "Notifiche"));
    // Con l'elenco aperto non serve un avviso.
    desk.state.apply(notified(3, "Agenda", "Cena"));
    assert!(desk.state.banner().is_none());
    assert_eq!(titles(&desk.state), ["Cena", "Riunione"]);
    desk.state.apply(open(9, 3, "Agenda", false));
    list.invalidate();
    let commands = desk.click(Part::Menu, Some(&mut list), "Apri");
    assert_eq!(commands, [Command::ReturnKeyboard, Command::Activate(9)]);
    assert_eq!(titles(&desk.state), ["Riunione"]);
}

#[test]
fn the_user_decides_which_notifications_appear() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.state.started(3, "agenda");
    desk.state.started(4, "lettere");
    desk.state.apply(notified(3, "Agenda", "Riunione"));
    desk.state.called(Shortcut::Notifications);
    let mut list = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut list), "Silenzia");
    assert_eq!(commands, [Command::SaveNotifications]);
    assert!(desk.state.notifications().is_muted("agenda"));
    desk.state.called(Shortcut::Notifications);
    assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);
    desk.state.apply(notified(3, "Agenda", "Cena"));
    assert!(desk.state.banner().is_none());
    desk.state.apply(notified(4, "Lettere", "Nuova lettera"));
    assert_eq!(desk.state.banner().unwrap().title, "Nuova lettera");

    desk.state.called(Shortcut::Notifications);
    let mut list = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut list), "Non disturbare");
    assert_eq!(commands, [Command::SaveNotifications]);
    desk.state.called(Shortcut::Notifications);
    desk.state.apply(notified(4, "Lettere", "Un'altra"));
    assert!(desk.state.banner().is_none());
    assert_eq!(desk.state.entries().len(), 4);

    desk.state.called(Shortcut::Notifications);
    let mut list = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut list), "Cancella tutte");
    assert!(desk.state.entries().is_empty());
}

fn texts(desk: &mut Desk, part: Part) -> Vec<String> {
    let mut view = desk.view(part);
    let nodes = view.semantics(&desk.state.face(part));
    nodes.iter().map(|node| node.name.clone()).collect()
}

#[test]
fn late_controls_do_not_move_the_keyboard_focus() {
    let controls = Controls {
        volume: Volume::new(40, false),
        ..Controls::default()
    };
    let focused = |is_late: bool| {
        let mut desk = Desk::new("", &["Agenda"]);
        desk.state.called(Shortcut::Controls);
        if !is_late {
            desk.state.controls_read(Some(controls));
        }
        let mut menu = desk.view(Part::Menu);
        menu.show_focus(&mut desk.state.face(Part::Menu));
        desk.state.controls_read(Some(controls));
        menu.invalidate();
        let nodes = menu.semantics(&desk.state.face(Part::Menu));
        let focused = nodes.iter().find(|node| node.focused);
        focused.map(|node| node.name.clone())
    };
    assert_eq!(focused(false).as_deref(), Some("Volume"));
    assert_eq!(focused(true), focused(false));
}

#[test]
fn quick_controls_show_only_what_is_known() {
    let mut desk = Desk::new("", &["Agenda"]);
    desk.state.set_now(at(10));
    let commands = desk.click(Part::Bar, None, "Controlli rapidi");
    assert_eq!(commands, [Command::ReadControls]);
    assert_eq!(desk.state.menu(), Some(&Menu::Controls));
    let shown = texts(&mut desk, Part::Menu);
    assert!(shown.iter().any(|text| text == "Un momento…"));

    // Senza schede e senza servizi non si vede alcun comando finto.
    desk.state.controls_read(None);
    let shown = texts(&mut desk, Part::Menu);
    let missing = shown.iter().filter(|text| *text == "Non disponibile");
    assert_eq!(missing.count(), 2);
    assert!(!shown.iter().any(|text| text == "Silenzioso"));

    // Finché sono aperti lo stato si rilegge, una richiesta alla volta.
    assert_eq!(desk.state.next_change(), Some(at(12)));
    desk.state.set_now(at(11));
    assert_eq!(desk.state.take_commands(), []);
    desk.state.set_now(at(12));
    desk.state.set_now(at(20));
    assert_eq!(desk.state.take_commands(), [Command::ReadControls]);
    desk.state.controls_read(Some(Controls {
        network: Some(Network::Unplugged),
        volume: Volume::new(40, false),
        system: Some(System {
            version: [0, 13, 0],
            ready: Some([0, 14, 2]),
        }),
    }));
    let shown = texts(&mut desk, Part::Menu);
    for text in [
        "Cavo scollegato",
        "0.13.0",
        "La versione 0.14.2 è pronta: si userà dal prossimo riavvio.",
    ] {
        assert!(shown.iter().any(|other| other == text), "{text}: {shown:?}");
    }
    desk.state.called(Shortcut::Controls);
    assert_eq!(desk.state.menu(), None);
    assert_eq!(desk.state.next_change(), None);
}

#[test]
fn a_copied_text_is_chosen_with_the_keyboard_or_the_pointer() {
    let mut desk = Desk::new("", &[]);
    let copied = |number, lines, preview: &str| Copied {
        number,
        lines,
        preview: Title::new(preview),
    };
    // Il pannello si apre quando l'elenco è completo.
    let open = |desk: &mut Desk, copies: &[Copied]| {
        desk.state.called(Shortcut::Copies);
        assert_eq!(desk.state.take_commands(), [Command::ListCopies]);
        for copied in copies {
            desk.state.apply(News::Copied(Some(*copied)));
        }
        assert_eq!(desk.state.menu(), None);
        desk.state.apply(News::Copied(None));
        assert_eq!(desk.state.menu(), Some(&Menu::Copies));
        desk.view(Part::Menu)
    };
    let mut menu = open(&mut desk, &[]);
    assert_eq!(names(&mut desk, &mut menu, Role::ListItem), [""; 0]);
    desk.state.called(Shortcut::Copies);
    assert_eq!(desk.state.menu(), None);
    assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);

    let copies = [copied(7, 1, "ultimo"), copied(3, 4, "primo")];
    let mut menu = open(&mut desk, &copies);
    let found = names(&mut desk, &mut menu, Role::ListItem);
    assert_eq!(found, ["ultimo", "primo"]);
    menu.handle(&mut desk.state.face(Part::Menu), key(ENTER));
    assert_eq!(desk.state.take_commands(), [Command::PasteCopy(7)]);
    assert_eq!(desk.state.menu(), None);

    let mut menu = open(&mut desk, &copies);
    let commands = desk.click(Part::Menu, Some(&mut menu), "primo");
    assert_eq!(commands, [Command::PasteCopy(3)]);
}

#[test]
fn a_known_wireless_network_is_switched_from_the_quick_controls() {
    let mut desk = Desk::new("", &["Agenda"]);
    desk.state.offer_wifi();
    desk.state.called(Shortcut::Controls);
    assert_eq!(
        desk.state.take_commands(),
        [
            Command::Wifi(Some(WifiChange::Search)),
            Command::ReadControls
        ]
    );
    let mut menu = desk.view(Part::Menu);
    desk.state.controls_read(Some(Controls {
        network: Some(Network::Unplugged),
        ..Controls::default()
    }));
    let has = |desk: &mut Desk, menu: &mut View, name: &str| {
        menu.invalidate();
        let nodes = menu.semantics(&desk.state.face(Part::Menu));
        nodes.iter().any(|node| node.name == name)
    };
    // Senza una scheda Wi-Fi la rete può arrivare solo dal cavo.
    desk.state.wifi_read(None, true);
    assert!(has(&mut desk, &mut menu, "Cavo scollegato"));

    let mut wifi = Wifi {
        phase: WifiPhase::Idle,
        failure: None,
        ssid: Vec::new(),
        known: Vec::new(),
    };
    desk.state.wifi_read(Some(wifi.clone()), true);
    assert!(has(&mut desk, &mut menu, "Non collegata"));
    assert!(has(&mut desk, &mut menu, "Non collegato"));

    wifi.known = vec![b"Casa".to_vec(), b"Ufficio".to_vec()];
    desk.state.wifi_read(Some(wifi.clone()), true);
    menu.invalidate();
    let commands = desk.click(Part::Menu, Some(&mut menu), "Wi-Fi Ufficio");
    let connect = WifiChange::Connect(b"Ufficio".to_vec());
    assert_eq!(commands, [Command::Wifi(Some(connect))]);
    // Finché non c'è risposta non si chiede altro.
    assert_eq!(desk.click(Part::Menu, Some(&mut menu), "Wi-Fi Casa"), []);

    wifi.phase = WifiPhase::Connected;
    wifi.ssid = b"Ufficio".to_vec();
    desk.state.wifi_read(Some(wifi.clone()), true);
    assert!(!has(&mut desk, &mut menu, "Wi-Fi Casa"));
    let commands = desk.click(Part::Menu, Some(&mut menu), "Wi-Fi Ufficio");
    assert_eq!(commands, [Command::Wifi(Some(WifiChange::Disconnect))]);

    wifi.phase = WifiPhase::Idle;
    wifi.failure = Some(WifiFailure::Silence);
    desk.state.wifi_read(Some(wifi.clone()), true);
    let failed = "Il Wi-Fi non si è collegato: nelle Impostazioni c'è il motivo.";
    assert!(has(&mut desk, &mut menu, failed));
    desk.state.wifi_read(Some(wifi.clone()), false);
    let refused = "Il Wi-Fi non ha accettato la richiesta. Riprova dalle Impostazioni.";
    assert!(has(&mut desk, &mut menu, refused));

    // Una scelta fatta mentre lo stato si rilegge non va persa.
    wifi.failure = None;
    desk.state.wifi_read(Some(wifi.clone()), true);
    desk.state.set_now(desk.state.next_change().unwrap());
    let commands = desk.state.take_commands();
    assert_eq!(commands, [Command::ReadControls, Command::Wifi(None)]);
    menu.invalidate();
    assert_eq!(desk.click(Part::Menu, Some(&mut menu), "Wi-Fi Casa"), []);
    desk.state.wifi_read(Some(wifi), true);
    let connect = WifiChange::Connect(b"Casa".to_vec());
    assert_eq!(desk.state.take_commands(), [Command::Wifi(Some(connect))]);
}

#[test]
fn a_vpn_is_switched_from_the_quick_controls() {
    let mut desk = Desk::new("", &["Agenda"]);
    desk.state.offer_vpns();
    desk.state.called(Shortcut::Controls);
    assert_eq!(
        desk.state.take_commands(),
        [Command::ReadControls, Command::ReadVpns]
    );
    desk.state.controls_read(Some(Controls::default()));
    // Senza VPN conservate non c'è nulla da mostrare.
    desk.state.vpns_read(Some(Vpns::default()));
    let has = |desk: &mut Desk, text: &str| {
        let shown = texts(desk, Part::Menu);
        shown.iter().any(|other| other == text)
    };
    let mut menu = desk.view(Part::Menu);
    let switches = |menu: &mut View, desk: &mut Desk| {
        let nodes = menu.semantics(&desk.state.face(Part::Menu));
        let switches = nodes.iter().filter(|node| node.role == Role::Switch);
        let vpns = switches.filter(|node| node.name.starts_with("VPN"));
        vpns.map(|node| node.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(switches(&mut menu, &mut desk), [""; 0]);
    let names = ["Casa", "Ufficio", "Scuola", "Altra"];
    let mut vpns = Vpns {
        entries: (1..).zip(names.map(String::from)).collect(),
        ..Vpns::default()
    };
    desk.state.vpns_read(Some(vpns.clone()));
    let mut menu = desk.view(Part::Menu);
    assert_eq!(
        switches(&mut menu, &mut desk),
        ["VPN Casa", "VPN Ufficio", "VPN Scuola"]
    );
    assert!(has(&mut desk, "Le altre VPN sono nelle Impostazioni."));

    // Una richiesta alla volta.
    let commands = desk.click(Part::Menu, Some(&mut menu), "VPN Ufficio");
    assert_eq!(commands, [Command::ChangeVpn(VpnChange::Connect(2))]);
    assert_eq!(desk.click(Part::Menu, Some(&mut menu), "VPN Casa"), []);
    vpns.state.phase = VpnPhase::Connecting;
    vpns.state.active = Some(2);
    desk.state.vpns_read(Some(vpns.clone()));
    assert!(has(&mut desk, "Collegamento in corso…"));
    vpns.state.phase = VpnPhase::Silent;
    desk.state.vpns_read(Some(vpns.clone()));
    let stopped =
        "La VPN non risponde e il suo traffico è fermo. Per usare la rete normale spegnila.";
    assert!(has(&mut desk, stopped));
    let mut menu = desk.view(Part::Menu);
    assert_eq!(switches(&mut menu, &mut desk), ["VPN Ufficio"]);
    let commands = desk.click(Part::Menu, Some(&mut menu), "VPN Ufficio");
    assert_eq!(commands, [Command::ChangeVpn(VpnChange::Disconnect)]);

    vpns.state = Default::default();
    vpns.state.active = Some(2);
    vpns.state.failure = Some(Failure::ServerName);
    desk.state.vpns_read(Some(vpns.clone()));
    let failed = "La VPN non si è collegata: nelle Impostazioni c'è il motivo.";
    assert!(has(&mut desk, failed));
    desk.state.vpn_refused(Failure::Locked);
    desk.state.vpns_read(Some(vpns.clone()));
    let refused = "La VPN non ha accettato la richiesta. Riprova dalle Impostazioni.";
    assert!(has(&mut desk, refused));
    // Il servizio non c'è più.
    desk.state.vpns_read(None);
    let mut menu = desk.view(Part::Menu);
    assert_eq!(switches(&mut menu, &mut desk), [""; 0]);

    // Una scelta fatta mentre lo stato si rilegge non va persa.
    desk.state.vpns_read(Some(vpns.clone()));
    desk.state.controls_read(Some(Controls::default()));
    desk.state.set_now(desk.state.next_change().unwrap());
    let commands = desk.state.take_commands();
    assert_eq!(commands, [Command::ReadControls, Command::ReadVpns]);
    let mut menu = desk.view(Part::Menu);
    let name = switches(&mut menu, &mut desk).remove(0);
    assert_eq!(desk.click(Part::Menu, Some(&mut menu), &name), []);
    desk.state.vpns_read(Some(vpns));
    let commands = desk.state.take_commands();
    assert!(matches!(commands[..], [Command::ChangeVpn(_)]));
}

#[test]
fn the_volume_follows_the_slider_and_the_service() {
    let mut desk = Desk::new("", &["Agenda"]);
    let state = |level, is_muted| {
        Some(Controls {
            volume: Volume::new(level, is_muted),
            ..Controls::default()
        })
    };
    desk.state.called(Shortcut::Controls);
    desk.state.controls_read(state(40, true));
    desk.state.take_commands();
    let slide = |desk: &mut Desk, value| {
        let id = WidgetId::new("volume");
        let mut face = desk.state.face(Part::Menu);
        nova_ui::Application::act(&mut face, Action::SetValue(id, value));
        desk.state.take_commands()
    };
    let set = |level| vec![Command::SetVolume(Volume::new(level, false).unwrap())];
    // Alzarlo toglie anche il silenzio. Mentre il servizio risponde conta solo l'ultimo valore.
    assert_eq!(slide(&mut desk, 0.5), set(50));
    assert_eq!(slide(&mut desk, 0.6), []);
    assert_eq!(slide(&mut desk, 0.7), []);
    desk.state.volume_set(state(50, false));
    assert_eq!(desk.state.take_commands(), set(70));
    desk.state.take_sounds();
    desk.state.volume_set(state(70, false));
    assert_eq!(desk.state.take_commands(), []);
    assert_eq!(desk.state.take_sounds(), ["interfaccia.volume"]);

    // Se non riesce si torna a quello vero, e l'utente lo sa.
    assert_eq!(slide(&mut desk, 1.0), set(100));
    desk.state.volume_set(None);
    assert!(desk.state.take_sounds().is_empty());
    let shown = texts(&mut desk, Part::Menu);
    let failure = "Il volume non è cambiato: il servizio audio non risponde.";
    assert!(shown.iter().any(|text| text == failure));
    let mut menu = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut menu), "Silenzioso");
    let muted = Volume::new(70, true).unwrap();
    assert_eq!(commands, [Command::SetVolume(muted)]);
}

#[test]
fn one_application_cannot_flood_the_user() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    desk.state.set_now(at(100));
    for number in 0..30 {
        desk.state
            .apply(notified(3, "Agenda", &format!("Numero {number}")));
    }
    assert_eq!(desk.state.banner().unwrap().title, "Numero 2");
    assert_eq!(desk.state.entries().len(), 10);
    // Le altre applicazioni si vedono comunque.
    desk.state.apply(notified(4, "Lettere", "Nuova lettera"));
    assert_eq!(desk.state.banner().unwrap().title, "Nuova lettera");
    desk.state.set_now(at(140));
    desk.state.apply(notified(3, "Agenda", "Riunione"));
    assert_eq!(desk.state.banner().unwrap().title, "Riunione");
}

#[test]
fn only_the_system_speaks_for_the_system() {
    let mut desk = Desk::new("", &["Agenda"]);
    let sender = |desk: &mut Desk| {
        let mut banner = desk.view(Part::Banner);
        let nodes = banner.semantics(&desk.state.face(Part::Banner));
        let mut texts = nodes.iter().filter(|node| node.role == Role::Text);
        texts.next().unwrap().name.clone()
    };
    for name in ["NOVA OS", "nova-os", "Sistema", "Avvisi di NOVA OS"] {
        desk.state.apply(notified(5, name, "Inserisci la password"));
        assert_eq!(sender(&mut desk), format!("Applicazione «{name}»"));
        desk.state
            .set_now(desk.state.banner_end().unwrap() + at(30));
    }
    desk.state.started(3, "agenda");
    desk.state.ended(3, false);
    assert!(desk.state.banner().is_none());
    desk.state.started(4, "agenda");
    desk.state.ended(4, true);
    assert_eq!(sender(&mut desk), "NOVA OS");
    let mut banner = desk.view(Part::Banner);
    let commands = desk.click(Part::Banner, Some(&mut banner), "Apri");
    assert_eq!(commands, [Command::Launch("agenda".into())]);
}

#[test]
fn a_full_memory_is_told_with_the_programs_that_use_most() {
    let mut desk = Desk::new("", &["Appunti", "Agenda"]);
    desk.state.started(3, "agenda");
    desk.state.started(4, "agenda");
    desk.state.started(5, "appunti");
    let end = "Salva il tuo lavoro e chiudi ciò che non ti serve.";
    for (heaviest, who) in [
        ([5, 3], "Appunti e Agenda ne usano di più. "),
        // Avviata due volte, si nomina una volta sola.
        ([3, 4], "Agenda ne usa di più. "),
        // Intanto è finita.
        ([9, 5], "Appunti ne usa di più. "),
        ([0, 0], ""),
    ] {
        desk.state.memory_is_low(heaviest);
        let banner = desk.state.banner().unwrap();
        assert_eq!(banner.title, "La memoria è quasi piena");
        assert_eq!(banner.text, format!("{who}{end}"));
        assert_eq!(banner.application.as_deref(), Some("rustymonitor"));
    }
}

fn button(button: Button, is_pressed: bool) -> EventKind {
    EventKind::PointerButton {
        time: Duration::ZERO,
        button,
        is_pressed,
    }
}

/// Ultimo aspetto del dock da mostrare, se è stato chiesto.
fn shown_dock(commands: &[Command]) -> Option<&Command> {
    let mut commands = commands.iter().rev();
    commands.find(|command| matches!(command, Command::ShowDock(_)))
}

#[test]
fn a_change_of_the_dock_is_shown_at_once_and_saved_only_when_confirmed() {
    let mut desk = Desk::new("", &["Appunti", "Ricette", "Note"]);
    desk.state
        .pressed(Part::Dock, button(Button::Secondary, true));
    assert_eq!(desk.state.menu(), Some(&Menu::Editing));
    let mut panel = desk.view(Part::Menu);

    let commands = desk.click(Part::Menu, Some(&mut panel), "A sinistra");
    let Some(Command::ShowDock(Some(look))) = shown_dock(&commands) else {
        panic!("{commands:?}");
    };
    assert_eq!(look.placement, DockPlacement::Side);
    // Annullare torna al dock di prima, e chiudere non salva nulla.
    let commands = desk.click(Part::Menu, Some(&mut panel), "Annulla modifica");
    assert!(matches!(
        shown_dock(&commands),
        Some(Command::ShowDock(Some(look))) if look.placement == DockPlacement::Bottom
    ));
    desk.click(Part::Menu, Some(&mut panel), "Sposta Ricette prima");
    desk.click(Part::Menu, Some(&mut panel), "A sinistra");
    let commands = desk.click(Part::Menu, Some(&mut panel), "Esci senza salvare");
    assert_eq!(shown_dock(&commands), Some(&Command::ShowDock(None)));
    assert!(!commands.contains(&Command::SaveApplications));
    assert_eq!(desk.state.applications().favorites()[0], "appunti");

    desk.state.called(Shortcut::Edit);
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "Sposta Note prima");
    desk.click(Part::Menu, Some(&mut panel), "Sposta Note prima");
    desk.click(Part::Menu, Some(&mut panel), "Togli Appunti dal dock");
    desk.click(Part::Menu, Some(&mut panel), "A sinistra");
    let commands = desk.click(Part::Menu, Some(&mut panel), "Fine");
    assert!(commands.contains(&Command::SaveDock("dock = lato\n".into())));
    assert!(commands.contains(&Command::SaveApplications));
    assert_eq!(desk.state.applications().favorites(), ["note", "ricette"]);
    assert_eq!(desk.state.menu(), None);
}

#[test]
fn moving_the_slider_is_a_single_change() {
    let mut desk = Desk::new("dock = lato\ndimensione-dock = 120%", &["Appunti"]);
    desk.state.called(Shortcut::Edit);
    let size = WidgetId::new("dimensione-del-dock");
    for value in [0.5, 0.3, 0.0] {
        desk.state
            .face(Part::Menu)
            .act(Action::SetValue(size, value));
    }
    let mut panel = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut panel), "Annulla modifica");
    let Some(Command::ShowDock(Some(look))) = shown_dock(&commands) else {
        panic!("{commands:?}");
    };
    assert_eq!(look.size.percent(), 120);
    desk.click(Part::Menu, Some(&mut panel), "Ripristina");
    let commands = desk.click(Part::Menu, Some(&mut panel), "Fine");
    let saved = "dock = tema\ndimensione-dock = 100%\n";
    assert!(commands.contains(&Command::SaveDock(saved.into())));
}

#[test]
fn a_press_outside_keeps_the_changes_and_the_dock_does_not_launch() {
    let mut desk = Desk::new("", &["Appunti"]);
    desk.state.called(Shortcut::Edit);
    desk.state.focused(Part::Menu, true);
    desk.state.focused(Part::Menu, false);
    assert_eq!(desk.state.menu(), Some(&Menu::Editing));
    let mut dock = desk.view(Part::Dock);
    let commands = desk.click(Part::Dock, Some(&mut dock), "Appunti");
    assert_eq!(commands, []);
}

#[test]
fn a_ring_shows_how_much_of_a_press_is_left() {
    let two = [
        (Operation::QuickControls, 1000),
        (Operation::Launcher, 2000),
    ];
    let at = Duration::from_millis;
    for (preferences, shares) in [
        ("", [0.25, 0.5, 0.75]),
        ("movimento = ridotto", [0.0, 0.5, 0.5]),
    ] {
        let mut desk = Desk::new(preferences, &["Appunti"]);
        let mut dock = desk.view(Part::Dock);
        desk.state.observe(Part::Dock, &mut dock);
        let press = EventKind::Touch {
            finger: 4,
            phase: Phase::Down,
            position: Point::default(),
        };
        desk.state.pressed(Part::Dock, press);
        desk.state.hold_read(two.into_iter());
        // Un clic normale finisce prima.
        desk.state.set_now(at(249));
        assert_eq!(desk.state.place(Part::Note, &mut desk.bar), None);
        assert_eq!(desk.state.next_change(), Some(at(250)));
        for (time, share) in [500, 1000, 1500].into_iter().zip(shares) {
            desk.state.set_now(at(time));
            desk.state.check_hold();
            let mut note = desk.view(Part::Note);
            let nodes = note.semantics(&desk.state.face(Part::Note));
            let has = |name: &str| nodes.iter().any(|node| node.name == name);
            assert_eq!(has("Rilascia: Controlli rapidi"), time >= 1000);
            assert!(has(if time >= 1000 {
                "Continua: Applicazioni"
            } else {
                "Continua: Controlli rapidi"
            }));
            let face = desk.state.face(Part::Note);
            let (frame, interaction) = note.state(&face).unwrap();
            let scene = frame.paint(interaction);
            let rings = scene.commands.iter().filter_map(|command| match command {
                Drawing::Ring { share, .. } => Some(*share),
                _ => None,
            });
            // Il fondo è un anello intero.
            assert_eq!(rings.fold(0.0, |_, share| share % 1.0), share, "{time}");
        }
    }
}

#[test]
fn only_a_still_press_long_enough_opens_the_changes() {
    const WAIT: &[(Operation, u32)] = &[(Operation::EditMode, 3000)];
    let touch = |phase, x: i32| EventKind::Touch {
        finger: 4,
        phase,
        position: Point {
            x: x * Point::UNIT,
            y: 0,
        },
    };
    let mut desk = Desk::new("", &["Appunti"]);
    let state = &mut desk.state;
    state.pressed(Part::Dock, touch(Phase::Down, 10));
    assert_eq!(state.take_commands(), [Command::ReadHold]);
    state.hold_read(WAIT.iter().copied());
    state.set_now(Duration::from_millis(2_900));
    assert_eq!(state.check_hold(), None);
    state.pressed(Part::Dock, touch(Phase::Moved, 14));
    state.set_now(Duration::from_secs(3));
    assert_eq!(
        state.check_hold(),
        Some((Part::Dock, touch(Phase::Cancelled, 10)))
    );
    assert_eq!(state.menu(), Some(&Menu::Editing));
    state.called(Shortcut::Edit);
    assert_eq!(state.menu(), None);

    // Due gradi: il primo vale rilasciando, il secondo da sé. Spostarsi annulla anche dopo il primo.
    let two = [(Operation::QuickControls, 500), (Operation::Launcher, 1500)];
    for (time, moved, menu) in [
        (500, false, Some(Menu::Controls)),
        (1500, false, Some(Menu::Launcher)),
        (500, true, None),
    ] {
        state.set_now(Duration::ZERO);
        state.pressed(Part::Bar, touch(Phase::Down, 10));
        state.hold_read(two.into_iter());
        state.set_now(Duration::from_millis(500));
        assert!(state.check_hold().is_some());
        state.set_now(Duration::from_millis(time));
        assert_eq!(state.check_hold(), None);
        if moved {
            state.pressed(Part::Bar, touch(Phase::Moved, 40));
        }
        state.pressed(Part::Bar, touch(Phase::Up, 10));
        assert_eq!(state.menu(), menu.as_ref(), "{time}");
        let commands = state.take_commands();
        assert!(commands.contains(&Command::TakeKeyboard(Part::Bar)));
        assert!(commands.contains(&Command::ReturnKeyboard));
        if menu.is_some() {
            state
                .face(Part::Menu)
                .act(nova_ui::core::Action::Dismiss(nova_desktop::MENU));
        }
    }
    state.set_now(Duration::ZERO);
    state.take_commands();

    for (event, wait) in [
        // Il dito si alza, si sposta, o l'utente non usa le pressioni.
        (Some(touch(Phase::Up, 10)), WAIT),
        (Some(touch(Phase::Moved, 40)), WAIT),
        (None, &[]),
    ] {
        state.pressed(Part::Dock, touch(Phase::Down, 10));
        state.hold_read(wait.iter().copied());
        if let Some(event) = event {
            state.pressed(Part::Dock, event);
        }
        state.set_now(Duration::from_secs(60));
        assert_eq!(state.check_hold(), None);
        assert_eq!(state.menu(), None);
        state.set_now(Duration::ZERO);
    }

    // Chi non tiene ferma la mano può scegliere che un movimento più ampio non conti.
    state.set_pointing(Pointing {
        movement_percent: 400,
        ..Pointing::default()
    });
    state.pressed(Part::Dock, touch(Phase::Down, 10));
    state.hold_read(WAIT.iter().copied());
    state.pressed(Part::Dock, touch(Phase::Moved, 40));
    state.set_now(Duration::from_secs(3));
    assert_eq!(state.menu(), None);
    assert!(state.check_hold().is_some());
}

fn labels(desk: &mut Desk, part: Part) -> Vec<String> {
    let mut view = desk.view(part);
    let nodes = view.semantics(&desk.state.face(part));
    nodes.into_iter().map(|node| node.name).collect()
}

#[test]
fn parts_of_the_desktop_can_be_hidden() {
    let mut desk = Desk::new("", &["Appunti", "Ricette"]);
    let has =
        |desk: &mut Desk, part: Part, name: &str| labels(desk, part).iter().any(|it| it == name);
    assert!(has(&mut desk, Part::Bar, "NOVA OS"));

    // Il pulsante secondario sulla barra apre la sua parte. Si vede subito, e senza conferma torna come prima.
    desk.state
        .pressed(Part::Bar, button(Button::Secondary, true));
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "Nome del sistema");
    assert!(!has(&mut desk, Part::Bar, "NOVA OS"));
    desk.click(Part::Menu, Some(&mut panel), "Annulla modifica");
    assert!(has(&mut desk, Part::Bar, "NOVA OS"));
    desk.click(Part::Menu, Some(&mut panel), "Nome del sistema");
    let commands = desk.click(Part::Menu, Some(&mut panel), "Esci senza salvare");
    assert!(!commands.contains(&Command::SaveApplications));
    assert!(has(&mut desk, Part::Bar, "NOVA OS"));

    // L'anteprima dei controlli chiede lo stato del computer, e non si può usare.
    desk.state.called(Shortcut::Edit);
    let mut panel = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut panel), "Controlli");
    assert!(commands.contains(&Command::ReadControls));
    desk.state.controls_read(Some(Controls {
        volume: Volume::new(40, false),
        ..Controls::default()
    }));
    assert!(has(&mut desk, Part::Menu, "Silenzioso"));
    let commands = desk.click(Part::Menu, Some(&mut panel), "Silenzioso");
    assert_eq!(commands, []);
    desk.click(Part::Menu, Some(&mut panel), "Volume");
    assert!(!has(&mut desk, Part::Menu, "Silenzioso"));

    // «Ripristina» riguarda solo la parte scelta.
    desk.click(Part::Menu, Some(&mut panel), "Barra");
    desk.click(Part::Menu, Some(&mut panel), "Nome dell'utente");
    desk.click(Part::Menu, Some(&mut panel), "Ripristina");
    desk.click(Part::Menu, Some(&mut panel), "Data");
    let commands = desk.click(Part::Menu, Some(&mut panel), "Fine");
    assert!(commands.contains(&Command::SaveApplications));
    let hidden = desk.state.applications().hidden;
    assert!(hidden.contains(Component::Volume) && hidden.contains(Component::Date));
    assert!(!hidden.contains(Component::UserName));
    desk.state.called(Shortcut::Controls);
    assert!(!has(&mut desk, Part::Menu, "Silenzioso"));
    assert!(has(&mut desk, Part::Menu, "Non disturbare"));
}

#[test]
fn parts_of_the_desktop_can_be_ordered() {
    let mut desk = Desk::new("", &["Appunti"]);
    let place = |desk: &mut Desk, name: &str| {
        let names = labels(desk, Part::Bar);
        names.iter().position(|it| it == name).unwrap()
    };
    let user = labels(&mut desk, Part::Bar).last().unwrap().clone();
    desk.state
        .pressed(Part::Bar, button(Button::Secondary, true));
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "Sposta Controlli rapidi dopo");
    desk.click(Part::Menu, Some(&mut panel), "Sposta Controlli rapidi dopo");
    assert!(place(&mut desk, "Controlli rapidi") > place(&mut desk, &user));
    // Oltre la fine non si va, e «Ripristina» riguarda solo la parte scelta.
    desk.click(Part::Menu, Some(&mut panel), "Controlli");
    desk.click(Part::Menu, Some(&mut panel), "Sposta Non disturbare prima");
    desk.click(Part::Menu, Some(&mut panel), "Ripristina");
    desk.click(
        Part::Menu,
        Some(&mut panel),
        "Sposta Versione del sistema prima",
    );
    let commands = desk.click(Part::Menu, Some(&mut panel), "Fine");
    assert!(commands.contains(&Command::SaveApplications));
    let text = desk.state.applications().to_string();
    assert!(text.ends_with("ordine = onuc pr tves\n"));

    // Senza conferma torna l'ordine di prima.
    desk.state
        .pressed(Part::Bar, button(Button::Secondary, true));
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "Ripristina");
    assert!(place(&mut desk, "Controlli rapidi") < place(&mut desk, &user));
    desk.click(Part::Menu, Some(&mut panel), "Esci senza salvare");
    assert!(place(&mut desk, "Controlli rapidi") > place(&mut desk, &user));
}

#[test]
fn the_bar_can_stay_at_the_bottom() {
    let mut desk = Desk::new("dock = basso", &["Appunti"]);
    let place = |desk: &mut Desk, part| desk.state.place(part, &mut desk.bar).unwrap().0;
    let theme = *desk.bar.theme();
    let (dock, free) = (place(&mut desk, Part::Dock), desk.state.margins(&theme));
    desk.state
        .pressed(Part::Bar, button(Button::Secondary, true));
    let editing = place(&mut desk, Part::Menu);
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "In basso");
    assert_eq!(place(&mut desk, Part::Bar).place, Place::Bottom);
    // Il dock le sta sopra, le finestre hanno lo stesso spazio, e il pannello non si sposta.
    assert_eq!(place(&mut desk, Part::Dock).gap, dock.gap + free.top);
    let margins = desk.state.margins(&theme);
    assert_eq!((margins.top, margins.bottom), (0, free.bottom + free.top));
    assert_eq!(place(&mut desk, Part::Menu), editing);
    let commands = desk.click(Part::Menu, Some(&mut panel), "Fine");
    assert!(commands.contains(&Command::SaveApplications));
    let text = desk.state.applications().to_string();
    assert!(text.ends_with("barra = basso\n"));

    // I menu si aprono verso l'alto.
    desk.click(Part::Bar, None, "Controlli rapidi");
    let Place::MenuAbove { y, .. } = place(&mut desk, Part::Menu).place else {
        panic!("un menu della barra in basso");
    };
    assert!(y > free.top);
    desk.state
        .pressed(Part::Bar, button(Button::Secondary, true));
    let mut panel = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut panel), "Ripristina");
    assert_eq!(place(&mut desk, Part::Bar).place, Place::Top);
    desk.click(Part::Menu, Some(&mut panel), "Esci senza salvare");
    assert_eq!(place(&mut desk, Part::Bar).place, Place::Bottom);
}

/// Un punto della superficie del dock, da uno schermo su cui il dock ha quell'elemento.
fn middle(desk: &mut Desk, name: &str) -> Point {
    let mut dock = desk.view(Part::Dock);
    let nodes = dock.semantics(&desk.state.face(Part::Dock));
    let node = nodes.iter().find(|node| node.name.starts_with(name));
    let center = node.unwrap().bounds.center();
    Point {
        x: (center.x * Point::UNIT as f32) as i32,
        y: (center.y * Point::UNIT as f32) as i32,
    }
}

/// Applicazioni preferite, nell'ordine del pannello di Edit Mode.
fn order(desk: &mut Desk) -> Vec<String> {
    let mut panel = desk.view(Part::Menu);
    let nodes = panel.semantics(&desk.state.face(Part::Menu));
    let names = nodes.iter().filter_map(|node| {
        let name = node.name.strip_prefix("Togli ")?;
        Some(name.strip_suffix(" dal dock")?.to_lowercase())
    });
    names.collect()
}

#[test]
fn favorites_are_dragged_while_the_dock_changes() {
    for style in ["", "dock = lato\ndimensione-dock = 140%"] {
        let mut desk = Desk::new(style, &["Appunti", "Ricette", "Note"]);
        let [first, second, third] =
            ["Appunti", "Ricette", "Note"].map(|name| middle(&mut desk, name));
        let launcher = middle(&mut desk, "Applicazioni");
        desk.state.called(Shortcut::Edit);
        let time = Duration::ZERO;
        let moved = |position| EventKind::PointerMoved { time, position };
        for event in [
            moved(first),
            button(Button::Primary, true),
            moved(second),
            moved(third),
        ] {
            desk.state.pressed(Part::Dock, event);
        }
        assert_eq!(order(&mut desk), ["ricette", "note", "appunti"], "{style}");
        // Verso l'inizio si ferma dopo il launcher.
        desk.state.pressed(Part::Dock, moved(launcher));
        assert_eq!(order(&mut desk), ["appunti", "ricette", "note"]);
        desk.state.pressed(Part::Dock, moved(second));
        desk.state
            .pressed(Part::Dock, button(Button::Primary, false));
        desk.state.pressed(Part::Dock, moved(third));
        assert_eq!(order(&mut desk), ["ricette", "appunti", "note"]);

        // Il launcher non si sposta. Un trascinamento interrotto non lascia nulla.
        let touch = |phase, position| EventKind::Touch {
            finger: 2,
            phase,
            position,
        };
        for (start, phase) in [(launcher, Phase::Up), (first, Phase::Cancelled)] {
            for event in [
                touch(Phase::Down, start),
                touch(Phase::Moved, third),
                touch(phase, third),
            ] {
                desk.state.pressed(Part::Dock, event);
            }
            assert_eq!(order(&mut desk), ["ricette", "appunti", "note"]);
        }

        // Tutto il primo trascinamento è una sola modifica.
        let mut panel = desk.view(Part::Menu);
        desk.click(Part::Menu, Some(&mut panel), "Annulla modifica");
        assert_eq!(order(&mut desk), ["appunti", "ricette", "note"]);
    }
}

#[test]
fn the_print_key_takes_a_picture_and_leaves_the_menu_open() {
    let mut desk = Desk::new("", &["Agenda"]);
    desk.state.called(Shortcut::Screenshot);
    assert!(desk.state.take_commands().is_empty(), "RustyShot non c'è");

    let mut desk = Desk::new("", &["Agenda", "RustyShot"]);
    desk.state.called(Shortcut::Launcher);
    desk.state.take_sounds();
    desk.state.take_commands();
    for number in [5, 6] {
        desk.state.called(Shortcut::Screenshot);
        // Anche se la finestra precedente è ancora aperta.
        assert_eq!(
            desk.state.take_commands(),
            [Command::Launch("rustyshot".into())]
        );
        assert!(desk.state.menu().is_some());
        desk.state.launched(number);
        assert_eq!(desk.state.take_sounds(), ["interfaccia.schermata"]);
        desk.state.take_commands();
    }
}

#[test]
fn windows_menus_and_warnings_have_their_sounds() {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    // Era già aperta quando la scrivania è ripartita.
    desk.state.resumed(3, "agenda");
    desk.state.apply(open(9, 3, "Agenda", true));
    assert!(desk.state.take_sounds().is_empty());
    desk.state.started(4, "lettere");
    desk.state.apply(open(10, 4, "Lettere", true));
    // Cambia solo il titolo.
    desk.state.apply(open(10, 4, "Lettera a Luca", true));
    assert_eq!(desk.state.take_sounds(), ["interfaccia.finestra-aperta"]);
    let News::Open(window) = open(10, 4, "Lettera a Luca", true) else {
        unreachable!();
    };
    for is_maximized in [true, true, false] {
        desk.state.apply(News::Open(OpenWindow {
            is_maximized,
            ..window
        }));
    }
    assert_eq!(
        desk.state.take_sounds(),
        ["interfaccia.finestra-massimizzata"]
    );
    for is_minimized in [true, true, false] {
        desk.state.apply(News::Open(OpenWindow {
            is_minimized,
            ..window
        }));
    }
    assert_eq!(
        desk.state.take_sounds(),
        ["interfaccia.finestra-minimizzata"]
    );
    desk.state.called(Shortcut::Launcher);
    assert_eq!(desk.state.take_sounds(), ["interfaccia.menu-aperto"]);
    desk.state.called(Shortcut::Launcher);
    desk.state.apply(notified(4, "Lettere", "Nuova lettera"));
    desk.state.apply(News::Closed(10));
    desk.state.ended(4, true);
    assert_eq!(
        desk.state.take_sounds(),
        [
            "notifiche.ordinaria",
            "interfaccia.finestra-chiusa",
            "notifiche.avviso"
        ]
    );
    // Il servizio grafico riparte, e le finestre arrivano di nuovo.
    desk.state.forget_windows();
    desk.state.apply(open(11, 3, "Agenda", true));
    assert!(desk.state.take_sounds().is_empty());

    desk.state.called(Shortcut::Notifications);
    let mut list = desk.view(Part::Menu);
    desk.click(Part::Menu, Some(&mut list), "Non disturbare");
    desk.state.called(Shortcut::Notifications);
    desk.state.take_sounds();
    desk.state.apply(notified(3, "Agenda", "Riunione"));
    assert!(desk.state.take_sounds().is_empty());
}

fn open_in(number: u64, desktop: u8, is_focused: bool) -> News {
    let News::Open(window) = open(number, 1, &format!("Finestra {number}"), is_focused) else {
        unreachable!();
    };
    News::Open(OpenWindow { desktop, ..window })
}

#[test]
fn desktops_are_offered_only_when_they_help() {
    let mut desk = Desk::new("", &[]);
    desk.click(Part::Bar, None, "Finestre");
    let names = texts(&mut desk, Part::Menu);
    assert!(
        !names.iter().any(|name| name.contains("esktop")),
        "{names:?}"
    );

    // Una finestra sola non si sposta in un desktop nuovo.
    desk.state.apply(open_in(1, 0, true));
    let names = texts(&mut desk, Part::Menu);
    assert!(names.iter().any(|name| name == "Nuovo desktop"));
    assert!(!names.iter().any(|name| name.starts_with("Sposta")));

    desk.state.apply(News::Desktops(Desktops {
        current: 1,
        count: 2,
    }));
    desk.state.apply(open_in(2, 1, true));
    let names = texts(&mut desk, Part::Bar);
    assert!(
        names.iter().any(|name| name == "Desktop 2 di 2"),
        "{names:?}"
    );

    let mut menu = desk.view(Part::Menu);
    assert_eq!(
        desk.click(Part::Menu, Some(&mut menu), "Sposta nel desktop precedente"),
        [Command::MoveToDesktop(2, 0)]
    );
    assert_eq!(desk.state.menu(), None);
    desk.click(Part::Bar, None, "Finestre");
    let mut menu = desk.view(Part::Menu);
    assert_eq!(
        desk.click(Part::Menu, Some(&mut menu), "Desktop 1"),
        [Command::ShowDesktop(0)]
    );
}

#[test]
fn the_overview_places_the_windows_of_the_visible_desktop() {
    let mut desk = Desk::new("", &[]);
    desk.state.apply(News::Desktops(Desktops {
        current: 0,
        count: 2,
    }));
    for number in 1..=3 {
        desk.state.apply(open_in(number, 0, number == 3));
    }
    desk.state.apply(open_in(9, 1, false));
    desk.state.called(Shortcut::Overview);
    assert_eq!(desk.state.menu(), Some(&Menu::Overview));
    let (panel, _) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
    assert_eq!(panel.place, Place::Free);
    let mut view = desk.view(Part::Menu);
    let size = Size::new(1300, 700).unwrap();
    view.handle(&mut desk.state.face(Part::Menu), configured(size));

    let previews = desk.state.previews(Part::Menu, &mut view).unwrap();
    let slots: Vec<_> = previews.slots().collect();
    let mut numbers: Vec<u64> = slots.iter().map(|slot| slot.number).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, [1, 2, 3]);
    for slot in &slots {
        assert!(slot.width > 100 && slot.height > 100, "{slot:?}");
        assert!(slot.x + slot.width <= 1300 && slot.y + slot.height <= 700);
    }

    // Si può guardare un altro desktop senza chiuderla, poi scegliere una finestra.
    assert_eq!(
        desk.click(Part::Menu, Some(&mut view), "Desktop 2"),
        [Command::ShowDesktop(1)]
    );
    assert_eq!(desk.state.menu(), Some(&Menu::Overview));
    desk.state.apply(News::Desktops(Desktops {
        current: 1,
        count: 2,
    }));
    view.invalidate();
    let previews = desk.state.previews(Part::Menu, &mut view).unwrap();
    assert_eq!(previews.slots().map(|slot| slot.number).next(), Some(9));
    assert_eq!(
        desk.click(Part::Menu, Some(&mut view), "Finestra 9"),
        [Command::Activate(9)]
    );
    assert_eq!(desk.state.menu(), None);
    assert_eq!(desk.state.previews(Part::Menu, &mut view), None);

    // Esc la chiude senza scegliere.
    desk.state.called(Shortcut::Overview);
    let mut view = desk.view(Part::Menu);
    let escape = EventKind::Key {
        time: Duration::ZERO,
        code: 0x29,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    };
    view.handle(&mut desk.state.face(Part::Menu), escape);
    assert_eq!(desk.state.menu(), None);
    assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);
}

/// Un'applicazione che dichiara la rete, lo schermo e la fotocamera, che il sistema non ha ancora.
fn asking_desk() -> Desk {
    let mut desk = Desk::new("", &["Agenda", "Lettere"]);
    let mut all = installed(&["Agenda", "Lettere"]);
    all[1].permissions = [Resource::Network, Resource::Camera, Resource::Screen]
        .map(|resource| (resource, "Serve per la prova.".into()))
        .into();
    desk.state.set_installed(all);
    let launched = desk.click(Part::Dock, None, "Lettere");
    assert_eq!(launched, [Command::Evaluate("lettere".into())]);
    // Finché non si sa nulla, un altro clic non chiede di nuovo.
    assert_eq!(desk.click(Part::Dock, None, "Lettere"), []);
    desk
}

fn missing(resources: &[Resource]) -> Evaluation {
    Evaluation {
        ask: resources.iter().copied().collect(),
        session_only: [Resource::Screen].into_iter().collect(),
        ..Evaluation::default()
    }
}

fn choice(resource: Resource, is_allowed: bool, is_permanent: bool) -> Command {
    Command::Choose {
        name: "lettere".into(),
        resource,
        is_allowed,
        is_permanent,
    }
}

#[test]
fn an_application_starts_after_every_answer() {
    let mut desk = asking_desk();
    let all = [Resource::Network, Resource::Camera, Resource::Screen];
    desk.state.evaluated("lettere", &missing(&all));
    assert_eq!(desk.state.menu(), Some(&Menu::Permission));
    // Una risposta immediata non vale: può essere un doppio clic.
    assert_eq!(desk.click(Part::Menu, None, "Consenti sempre"), []);
    desk.state.set_now(std::time::Duration::from_secs(1));
    assert_eq!(
        desk.click(Part::Menu, None, "Consenti sempre"),
        [choice(Resource::Network, true, true)]
    );
    // Lo schermo si concede al massimo fino all'uscita, e la fotocamera non si chiede.
    let mut menu = desk.view(Part::Menu);
    let names = menu.semantics(&desk.state.face(Part::Menu));
    assert!(names.iter().all(|node| node.name != "Consenti sempre"));
    assert_eq!(desk.click(Part::Menu, None, "Consenti fino all'uscita"), []);
    desk.state.set_now(std::time::Duration::from_secs(2));
    assert_eq!(
        desk.click(Part::Menu, None, "Consenti fino all'uscita"),
        [
            choice(Resource::Screen, true, false),
            Command::ReturnKeyboard,
            Command::Launch("lettere".into())
        ]
    );
    assert_eq!(desk.state.menu(), None);
}

#[test]
fn an_unanswered_question_does_not_start_the_application() {
    let mut desk = asking_desk();
    desk.state
        .evaluated("lettere", &missing(&[Resource::Network]));
    desk.state
        .face(Part::Menu)
        .act(Action::Dismiss(nova_desktop::MENU));
    assert_eq!(desk.state.take_commands(), [Command::ReturnKeyboard]);
    // La volta dopo la ritrova, e un'altra applicazione prende il suo posto.
    assert_eq!(
        desk.click(Part::Dock, None, "Lettere"),
        [Command::Evaluate("lettere".into())]
    );
    desk.state
        .evaluated("lettere", &missing(&[Resource::Network]));
    desk.click(Part::Bar, None, "Applicazioni");
    assert_eq!(desk.state.menu(), Some(&Menu::Launcher));
    desk.state
        .evaluated("lettere", &missing(&[Resource::Network]));
    assert_eq!(desk.state.menu(), Some(&Menu::Launcher));
}

#[test]
fn nothing_is_asked_when_everything_is_decided() {
    let mut desk = asking_desk();
    desk.state
        .evaluated("lettere", &missing(&[Resource::Camera]));
    assert_eq!(
        desk.state.take_commands(),
        [Command::Launch("lettere".into())]
    );
    let mut desk = asking_desk();
    desk.state.not_evaluated("lettere", "Non si può.");
    assert_eq!(desk.state.menu(), Some(&Menu::Notice("Non si può.".into())));
    assert_eq!(desk.state.take_commands(), []);
}

#[test]
fn enter_does_not_grant_anything() {
    let mut desk = asking_desk();
    desk.state
        .evaluated("lettere", &missing(&[Resource::Network]));
    desk.state.set_now(std::time::Duration::from_secs(1));
    let mut menu = desk.view(Part::Menu);
    menu.show_focus(&mut desk.state.face(Part::Menu));
    let event = EventKind::Key {
        time: std::time::Duration::ZERO,
        code: 0x28,
        is_pressed: true,
        is_repeated: false,
        modifiers: Modifiers::default(),
    };
    menu.handle(&mut desk.state.face(Part::Menu), event);
    let commands = desk.state.take_commands();
    assert_eq!(commands[0], choice(Resource::Network, false, true));
}

#[test]
fn the_bar_shows_the_date_of_the_chosen_place() {
    let mut desk = Desk::new("", &["Appunti"]);
    let texts = |desk: &mut Desk| {
        desk.bar.invalidate();
        let nodes = desk.bar.semantics(&desk.state.face(Part::Bar));
        let names = nodes.into_iter().map(|node| node.name);
        names
            .filter(|name| name.contains(':') || name.contains(" gen") || name.contains(" dic"))
            .collect::<Vec<_>>()
    };
    let zoned = |desk: &mut Desk, text: &str, utc_quarters| {
        let preferences = Preferences::default().changed(text).unwrap();
        let noon = MinuteOfDay::new(12, 0).unwrap();
        let (_, mut appearance) = preferences.at(noon, false).unwrap();
        appearance.utc_quarters = utc_quarters;
        desk.bar.handle(
            &mut desk.state.face(Part::Bar),
            EventKind::Styled(appearance),
        );
    };
    assert_eq!(texts(&mut desk), ["gio 31 dic", "10:05"]);
    // Ad Auckland è già l'anno nuovo, a Honolulu manca poco alla mezzanotte.
    zoned(&mut desk, "", 56);
    assert_eq!(texts(&mut desk), ["ven 1 gen", "00:05"]);
    zoned(&mut desk, "", -44);
    assert_eq!(texts(&mut desk), ["mer 30 dic", "23:05"]);
    // Con il testo grande resta solo l'ora, e senza orologio non si inventa un giorno.
    zoned(&mut desk, "testo = 200%", 0);
    assert_eq!(texts(&mut desk), ["10:05"]);
    zoned(&mut desk, "", 0);
    desk.state.set_time(12 * 60);
    assert_eq!(texts(&mut desk), ["12:00"]);
}

/// Sullo schermo più piccolo tra quelli provati, 1280×800, restano sotto la barra 720 punti.
#[test]
fn the_editing_panel_fits_on_the_screen() {
    let names = ["Appunti", "Ricette", "Conti", "Carte"];
    let mut desk = Desk::new("testo = 150%", &names);
    desk.state.called(Shortcut::Edit);
    desk.state.controls_read(Some(Controls {
        volume: Volume::new(40, false),
        ..Controls::default()
    }));
    for section in ["Dock", "Barra", "Launcher", "Controlli"] {
        let mut panel = desk.view(Part::Menu);
        desk.click(Part::Menu, Some(&mut panel), section);
        let (_, size) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
        assert!(size.height() <= 720, "{section}: {}", size.height());
    }
}

#[test]
fn the_bar_shows_the_keyboard_only_when_there_is_another() {
    let mut desk = Desk::new("", &[]);
    let is_shown = |desk: &mut Desk, name: &str| {
        desk.bar.invalidate();
        let nodes = desk.bar.semantics(&desk.state.face(Part::Bar));
        nodes.iter().any(|node| node.name == name)
    };
    assert!(!is_shown(&mut desk, "Italiana"));
    let (greek, american) = (KeyboardLayout::Greek, KeyboardLayout::American);
    desk.state.set_layout(greek, Some(american));
    let commands = desk.click(Part::Bar, None, "Greca");
    assert_eq!(commands, [Command::SwitchKeyboard]);
    desk.state.set_layout(american, Some(greek));
    assert!(is_shown(&mut desk, "Americana"));
    desk.state.set_layout(KeyboardLayout::Italian, None);
    assert!(!is_shown(&mut desk, "Italiana"));
}

#[test]
fn a_new_card_is_announced_until_someone_decides() {
    let mut desk = Desk::new("", &["Impostazioni"]);
    let mut functions = [None; MAX_FUNCTIONS];
    functions[0] = Some(Function {
        vendor: 0x1b36,
        model: 0x10,
        class: 1,
        subclass: 8,
    });
    let mut card = Card {
        id: 4,
        state: CardState::Waiting,
        has_serial: true,
        is_known: false,
        is_system: false,
        functions,
    };
    desk.state.cards_read(&[card]);
    let text = "Disco: resta ferma finché un amministratore non la autorizza.";
    assert_eq!(desk.state.banner().unwrap().text, text);
    assert_eq!(desk.state.take_sounds(), ["notifiche.avviso"]);
    // Una seconda lettura non ripete l'avviso, e la decisione lo toglie.
    desk.state.cards_read(&[card]);
    assert_eq!(titles(&desk.state), ["Nuova scheda collegata"]);
    card.state = CardState::Allowed;
    desk.state.cards_read(&[card]);
    assert!(desk.state.banner().is_none());
    assert_eq!(titles(&desk.state), [""; 0]);

    card.state = CardState::Stuck;
    desk.state.cards_read(&[card]);
    let mut banner = desk.view(Part::Banner);
    let commands = desk.click(Part::Banner, Some(&mut banner), "Apri");
    assert_eq!(commands, [Command::OpenSettings(Page::Cards)]);
}

/// Ricerca delle nuove versioni di un computer che sa dove cercarle.
fn search_state(choice: Choice, found: Option<[u32; 3]>) -> SearchState {
    SearchState {
        choice,
        is_configured: true,
        found: found.map(|version| Found {
            version,
            length: 1 << 20,
        }),
        ..SearchState::default()
    }
}

#[test]
fn the_daily_search_is_asked_once() {
    let mut desk = Desk::new("", &["Impostazioni"]);
    desk.state.search_read(SearchState::default());
    assert_eq!(desk.state.menu(), None);

    let unasked = search_state(Choice::Unasked, None);
    desk.state.search_read(unasked);
    assert_eq!(desk.state.menu(), Some(&Menu::Updates));
    let daily = "Cerca una volta al giorno";
    // Chi stava scrivendo non risponde a una domanda che non ha letto.
    let mut menu = desk.view(Part::Menu);
    assert_eq!(desk.click(Part::Menu, Some(&mut menu), daily), []);
    desk.state.set_now(Duration::from_secs(1));
    let commands = desk.click(Part::Menu, Some(&mut menu), daily);
    let expected = [Command::ReturnKeyboard, Command::SearchDaily(true)];
    assert_eq!(commands, expected);
    // Prima della risposta lo stato può arrivare ancora com'era.
    desk.state.search_read(unasked);
    assert_eq!(desk.state.menu(), None);

    // Con un menu aperto attende.
    let mut desk = Desk::new("", &["Impostazioni"]);
    desk.state.called(Shortcut::Launcher);
    desk.state.search_read(unasked);
    assert_eq!(desk.state.menu(), Some(&Menu::Launcher));
    desk.state.called(Shortcut::Launcher);
    desk.state.take_commands();
    desk.state.set_now(Duration::from_secs(1));
    assert_eq!(desk.state.menu(), Some(&Menu::Updates));
    desk.state.set_now(Duration::from_secs(2));
    let mut menu = desk.view(Part::Menu);
    let commands = desk.click(Part::Menu, Some(&mut menu), "Decidi più tardi");
    assert_eq!(commands, [Command::ReturnKeyboard]);
    desk.state.set_now(Duration::from_secs(3));
    assert_eq!(desk.state.menu(), None);
}

#[test]
fn a_new_version_is_announced_once() {
    let version = Some([1, 2, 0]);
    let mut desk = Desk::new("", &["Impostazioni"]);
    // Chi cerca solo a mano la vede nelle Impostazioni.
    desk.state.search_read(search_state(Choice::Off, version));
    assert!(desk.state.entries().is_empty());
    let found = search_state(Choice::Daily, version);
    desk.state.search_read(found);
    assert_eq!(desk.state.banner().unwrap().title, "C'è NOVA OS 1.2.0");
    assert_eq!(desk.state.take_sounds(), ["aggiornamenti.disponibile"]);
    assert_eq!(desk.state.take_commands(), [Command::SaveNotifications]);
    desk.state.search_read(found);
    assert_eq!(desk.state.entries().len(), 1);
    assert_eq!(desk.state.take_sounds(), [""; 0]);
    let mut banner = desk.view(Part::Banner);
    let commands = desk.click(Part::Banner, Some(&mut banner), "Apri");
    assert_eq!(commands, [Command::OpenSettings(Page::Updates)]);

    // Neanche all'accesso successivo.
    let saved = desk.state.notifications().clone();
    let mut desk = Desk::new("", &["Impostazioni"]);
    desk.state.set_notifications(saved);
    desk.state.search_read(found);
    assert!(desk.state.entries().is_empty());
    let newer = search_state(Choice::Daily, Some([1, 3, 0]));
    desk.state.search_read(newer);
    assert_eq!(titles(&desk.state), ["C'è NOVA OS 1.3.0"]);
    // Una volta installata l'avviso non serve più.
    desk.state.search_read(search_state(Choice::Daily, None));
    assert!(desk.state.entries().is_empty() && desk.state.banner().is_none());
}

#[test]
fn a_version_found_from_the_settings_makes_no_noise() {
    let mut desk = Desk::new("", &["Impostazioni"]);
    desk.state.started(7, "impostazioni");
    desk.state.apply(open(3, 7, "Impostazioni", true));
    desk.state.take_sounds();
    desk.state
        .search_read(search_state(Choice::Daily, Some([1, 2, 0])));
    assert!(desk.state.banner().is_none());
    assert_eq!(desk.state.entries().len(), 1);
    assert_eq!(desk.state.take_sounds(), [""; 0]);
}

fn move_to(desk: &mut Desk, dock: &mut View, x: f32, y: f32) {
    let unit = Point::UNIT as f32;
    let event = EventKind::PointerMoved {
        time: Duration::ZERO,
        position: Point {
            x: (x * unit) as i32,
            y: (y * unit) as i32,
        },
    };
    send(desk, dock, event);
}

/// Come `program.rs`.
fn send(desk: &mut Desk, dock: &mut View, event: EventKind) {
    desk.state.pressed(Part::Dock, event);
    dock.handle(&mut desk.state.face(Part::Dock), event);
    desk.state.observe(Part::Dock, dock);
}

/// Lato e bordo inferiore delle icone, nell'ordine del dock.
fn icons(desk: &mut Desk, dock: &mut View) -> Vec<(f32, f32)> {
    dock.invalidate();
    let face = desk.state.face(Part::Dock);
    let (frame, interaction) = dock.state(&face).unwrap();
    let commands = frame.paint(interaction).commands;
    let icon = |command: &Drawing| match command {
        Drawing::Icon { rect, .. } | Drawing::ScaledIcon { rect, .. } => {
            Some((rect.width, rect.bottom()))
        }
        _ => None,
    };
    commands.iter().filter_map(icon).collect()
}

#[test]
fn icons_near_the_pointer_grow_and_go_back() {
    let names = ["Agenda", "Banca", "Conti", "Diario", "Elenco"];
    let mut desk = Desk::new("dock = basso", &names);
    let mut dock = desk.view(Part::Dock);
    let rest = icons(&mut desk, &mut dock);
    assert!(rest.iter().all(|icon| *icon == rest[0]));
    let size = desk.state.place(Part::Dock, &mut desk.bar);

    // Il centro della terza icona.
    move_to(&mut desk, &mut dock, 24.0 + 4.0 + 2.5 * 60.0, 55.0);
    assert_eq!(icons(&mut desk, &mut dock), rest);
    let frame = desk.state.next_change().unwrap();
    assert!(frame <= Duration::from_millis(16));
    let mut last = rest[2].0;
    for time in [40, 80, 120, 160, 200] {
        desk.state.set_now(Duration::from_millis(time));
        let icons = icons(&mut desk, &mut dock);
        assert!(icons[2].0 > last, "{time} ms: {icons:?}");
        last = icons[2].0;
    }
    let grown = icons(&mut desk, &mut dock);
    assert!((grown[2].0 - 68.0).abs() < 0.1);
    // Le vicine crescono meno, allo stesso modo dai due lati, e le lontane restano com'erano.
    assert_eq!(grown[1].0, grown[3].0);
    assert!(grown[2].0 > grown[3].0 && grown[3].0 > grown[4].0 && grown[4].0 > rest[4].0);
    assert_eq!(grown[5], rest[5]);
    // Poggiano tutte sulla stessa linea e il dock resta com'era. Il disegno occupa meno di nove decimi dell'icona, e
    // quelli vicini non si toccano.
    assert!(grown.iter().all(|icon| (icon.1 - rest[0].1).abs() < 0.01));
    let is_apart = |pair: &[(f32, f32)]| 0.9 * pair[0].0.midpoint(pair[1].0) < 60.0;
    assert!(grown.windows(2).all(is_apart), "{grown:?}");
    assert_eq!(desk.state.place(Part::Dock, &mut desk.bar), size);
    // Ferme, non serve disegnarle ancora.
    assert_eq!(desk.state.next_change(), None);

    // Il puntatore esce a metà strada e poi rientra: nessun salto.
    send(&mut desk, &mut dock, EventKind::PointerLeft);
    desk.state.set_now(Duration::from_millis(230));
    let leaving = icons(&mut desk, &mut dock)[2].0;
    assert!(leaving < 68.0 && leaving > 40.0);
    move_to(&mut desk, &mut dock, 24.0 + 4.0 + 2.5 * 60.0, 55.0);
    let again = icons(&mut desk, &mut dock)[2].0;
    assert!((again - leaving).abs() < 0.1, "{leaving} {again}");
    send(&mut desk, &mut dock, EventKind::PointerLeft);
    desk.state.set_now(Duration::from_millis(500));
    assert_eq!(icons(&mut desk, &mut dock), rest);
}

#[test]
fn a_grown_icon_leaves_the_dock_without_being_cut() {
    let mut desk = Desk::new("dock = basso", &["Agenda", "Banca"]);
    let mut dock = desk.view(Part::Dock);
    let mut above = |desk: &mut Desk| {
        dock.invalidate();
        dock.draw(&desk.state.face(Part::Dock)).unwrap();
        // Una riga tra il dock, che comincia a 24 punti, e la cima dell'icona, che sta a metà del secondo posto.
        dock.image().unwrap().row(24 + 4 + 60 + 25, 18, 10).to_vec()
    };
    let rest = above(&mut desk);
    assert!(rest.as_chunks::<4>().0.iter().all(|pixel| pixel[3] < 128));
    let position = Point {
        x: (24 + 4 + 90) * Point::UNIT,
        y: 55 * Point::UNIT,
    };
    let time = Duration::ZERO;
    desk.state
        .pressed(Part::Dock, EventKind::PointerMoved { time, position });
    desk.state.set_now(Duration::from_secs(1));
    let grown = above(&mut desk);
    assert!(grown.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
}

#[test]
fn a_grown_icon_can_be_pressed_everywhere() {
    let mut desk = Desk::new("dock = basso", &["Agenda", "Banca"]);
    let mut dock = desk.view(Part::Dock);
    // Fuori dalla seconda icona a riposo, dentro a quella ingrandita.
    let x = 24.0 + 4.0 + 1.5 * 60.0 + 27.0;
    move_to(&mut desk, &mut dock, x, 55.0);
    desk.state.set_now(Duration::from_secs(1));
    for is_pressed in [true, false] {
        send(&mut desk, &mut dock, button(Button::Primary, is_pressed));
    }
    let commands = desk.state.take_commands();
    assert!(
        matches!(&commands[..], [.., Command::Launch(name)] if name == "agenda"),
        "{commands:?}"
    );
}

#[test]
fn icons_stay_still_for_those_who_want_it_and_under_a_finger() {
    let grows = |preferences: &str, touches: bool| {
        let mut desk = Desk::new(preferences, &["Agenda"]);
        let mut dock = desk.view(Part::Dock);
        let rest = icons(&mut desk, &mut dock);
        if touches {
            let event = EventKind::Touch {
                finger: 1,
                phase: Phase::Down,
                position: Point {
                    x: 60 * Point::UNIT,
                    y: 55 * Point::UNIT,
                },
            };
            send(&mut desk, &mut dock, event);
        }
        move_to(&mut desk, &mut dock, 60.0, 55.0);
        desk.state.set_now(Duration::from_secs(1));
        icons(&mut desk, &mut dock) != rest
    };
    assert!(grows("dock = basso", false));
    assert!(grows("dock = lato", false));
    assert!(!grows("dock = basso", true));
    assert!(!grows("movimento = ridotto", false));
    assert!(!grows("movimento = spento", false));
}

/// Muove il mouse sull'icona dell'applicazione in questo posto del dock: lo zero è il launcher.
fn move_to_icon(desk: &mut Desk, dock: &mut View, place: f32) {
    move_to(desk, dock, 28.0 + (place + 0.5) * 60.0, 55.0);
}

fn leave(desk: &mut Desk, dock: &mut View) {
    send(desk, dock, EventKind::PointerLeft);
}

fn millis(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Finestre nel pannello delle anteprime, se è aperto.
fn previewed(desk: &mut Desk) -> Option<Vec<u64>> {
    desk.state.place(Part::Peek, &mut desk.bar)?;
    let mut view = desk.view(Part::Peek);
    let previews = desk.state.previews(Part::Peek, &mut view)?;
    Some(previews.slots().map(|slot| slot.number).collect())
}

/// Agenda ha due finestre, Banca una e Carte nessuna.
fn peeking_desk(preferences: &str) -> (Desk, View) {
    let mut desk = Desk::new(preferences, &["Agenda", "Banca", "Carte"]);
    desk.state.started(1, "agenda");
    desk.state.started(2, "banca");
    for (number, application) in [(10, 1), (20, 2), (11, 1)] {
        desk.state.apply(open(
            number,
            application,
            &format!("Finestra {number}"),
            false,
        ));
    }
    let dock = desk.view(Part::Dock);
    (desk, dock)
}

#[test]
fn a_still_pointer_shows_the_windows_of_an_application() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    desk.state.set_now(millis(1000));
    move_to_icon(&mut desk, &mut dock, 1.0);
    assert!(desk.state.place(Part::Note, &mut desk.bar).is_some());
    desk.state.set_now(millis(1499));
    assert_eq!(previewed(&mut desk), None);
    assert!(desk.state.next_change().unwrap() <= millis(1500));
    desk.state.set_now(millis(1500));
    assert_eq!(previewed(&mut desk), Some(vec![10, 11]));
    // Il nome lascia il posto al pannello, che sta sullo stesso lato del dock.
    assert_eq!(desk.state.place(Part::Note, &mut desk.bar), None);
    let (panel, _) = desk.state.place(Part::Peek, &mut desk.bar).unwrap();
    assert!(matches!(panel.place, Place::PreviewsAbove { .. }));

    // Un'altra icona non fa attendere, e una senza finestre mostra solo il nome.
    move_to_icon(&mut desk, &mut dock, 2.0);
    assert_eq!(previewed(&mut desk), Some(vec![20]));
    move_to_icon(&mut desk, &mut dock, 3.0);
    assert_eq!(previewed(&mut desk), None);
    assert!(desk.state.place(Part::Note, &mut desk.bar).is_some());
    desk.state.set_now(millis(9000));
    assert_eq!(previewed(&mut desk), None);
    assert_eq!(desk.state.take_commands(), []);
}

#[test]
fn a_passing_pointer_shows_only_names() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    for step in 0..20 {
        desk.state.set_now(millis(1000 + 400 * step));
        move_to_icon(&mut desk, &mut dock, 1.0 + (step % 2) as f32);
        assert_eq!(previewed(&mut desk), None);
    }
}

#[test]
fn the_pointer_can_reach_the_previews_and_choose_one() {
    for preferences in ["dock = basso", "dock = lato", "movimento = spento"] {
        let (mut desk, mut dock) = peeking_desk(preferences);
        if preferences == "dock = lato" {
            move_to(&mut desk, &mut dock, 55.0, 24.0 + 16.0 + 60.0 + 20.0);
        } else {
            move_to_icon(&mut desk, &mut dock, 1.0);
        }
        desk.state.set_now(millis(500));
        let before = desk.state.place(Part::Peek, &mut desk.bar).unwrap();
        let mut view = desk.view(Part::Peek);
        leave(&mut desk, &mut dock);
        // Le icone tornano piccole, ma il pannello non si sposta.
        desk.state.set_now(millis(799));
        assert_eq!(desk.state.place(Part::Peek, &mut desk.bar), Some(before));
        let moved = EventKind::PointerMoved {
            time: Duration::ZERO,
            position: Point {
                x: 40 * Point::UNIT,
                y: 40 * Point::UNIT,
            },
        };
        desk.state.pressed(Part::Peek, moved);
        desk.state.set_now(millis(5000));
        assert_eq!(previewed(&mut desk), Some(vec![10, 11]), "{preferences}");
        assert_eq!(
            desk.click(Part::Peek, Some(&mut view), "Finestra 11"),
            [Command::Activate(11)]
        );
        assert_eq!(previewed(&mut desk), None);
    }
}

#[test]
fn previews_close_when_the_pointer_goes_away() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.set_now(millis(500));
    leave(&mut desk, &mut dock);
    // Se torna in tempo resta aperto.
    desk.state.set_now(millis(700));
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.set_now(millis(3000));
    assert!(previewed(&mut desk).is_some());
    leave(&mut desk, &mut dock);
    assert!(desk.state.next_change().unwrap() <= millis(3300));
    desk.state.set_now(millis(3300));
    assert_eq!(previewed(&mut desk), None);
    assert_eq!(desk.state.next_change(), None);
}

#[test]
fn a_press_a_finger_or_a_menu_hide_the_previews() {
    let finger = EventKind::Touch {
        finger: 1,
        phase: Phase::Down,
        position: Point::default(),
    };
    let lifted = EventKind::Touch {
        finger: 1,
        phase: Phase::Up,
        position: Point::default(),
    };
    let press = [true, false].map(|is_pressed| button(Button::Primary, is_pressed));
    for events in [press, [finger, lifted]] {
        let (mut desk, mut dock) = peeking_desk("dock = basso");
        move_to_icon(&mut desk, &mut dock, 1.0);
        desk.state.set_now(millis(500));
        assert!(previewed(&mut desk).is_some());
        for event in events {
            send(&mut desk, &mut dock, event);
        }
        // Restando sull'icona il pannello non torna davanti alla finestra appena scelta, nemmeno se il servizio ripete
        // il posto del mouse.
        move_to_icon(&mut desk, &mut dock, 1.0);
        desk.state.set_now(millis(5000));
        assert_eq!(previewed(&mut desk), None);
        // Indicandone un'altra sì.
        move_to_icon(&mut desk, &mut dock, 2.0);
        desk.state.set_now(millis(5500));
        assert_eq!(previewed(&mut desk), Some(vec![20]));
    }
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.called(Shortcut::Launcher);
    desk.state.set_now(millis(5000));
    assert_eq!(previewed(&mut desk), None);
}

#[test]
fn the_keyboard_alone_does_not_open_previews() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    dock.show_focus(&mut desk.state.face(Part::Dock));
    desk.state.observe(Part::Dock, &mut dock);
    desk.state.set_now(millis(5000));
    assert_eq!(previewed(&mut desk), None);
}

const RIGHT: u16 = 0x4f;
const TAB: u16 = 0x2b;
const ESCAPE: u16 = 0x29;

/// La tastiera arriva a una parte.
fn focus(desk: &mut Desk, part: Part, view: &mut View) {
    view.handle(&mut desk.state.face(part), EventKind::Focused(true));
    if desk.state.focused(part, true) {
        view.show_focus(&mut desk.state.face(part));
    }
    desk.state.observe(part, view);
}

/// La tastiera nel dock sull'icona dell'agenda.
fn focus_on_agenda(desk: &mut Desk, dock: &mut View, next: u16) {
    focus(desk, Part::Dock, dock);
    send(desk, dock, key(next));
}

#[test]
fn an_arrow_from_the_dock_brings_the_keyboard_to_the_previews() {
    for (preferences, next, toward) in [("dock = basso", RIGHT, UP), ("dock = lato", 0x51, RIGHT)] {
        let (mut desk, mut dock) = peeking_desk(preferences);
        // Sull'elenco delle applicazioni non succede nulla.
        focus(&mut desk, Part::Dock, &mut dock);
        send(&mut desk, &mut dock, key(toward));
        assert_eq!(previewed(&mut desk), None);
        send(&mut desk, &mut dock, key(next));
        send(&mut desk, &mut dock, key(toward));
        assert_eq!(previewed(&mut desk), Some(vec![10, 11]), "{preferences}");
        assert!(!desk.state.takes_keyboard(Part::Dock));
        assert!(desk.state.takes_keyboard(Part::Peek));
        assert!(!desk.state.takes_keyboard(Part::Peek));
        let mut view = desk.view(Part::Peek);
        assert!(!desk.state.focused(Part::Dock, false));
        focus(&mut desk, Part::Peek, &mut view);
        // Resta aperto anche senza mouse, ed Esc torna al dock.
        desk.state.set_now(millis(9000));
        assert!(previewed(&mut desk).is_some());
        view.handle(&mut desk.state.face(Part::Peek), key(ESCAPE));
        assert_eq!(previewed(&mut desk), None);
        let commands = desk.state.take_commands();
        assert_eq!(commands, [Command::TakeKeyboard(Part::Dock)]);

        focus(&mut desk, Part::Dock, &mut dock);
        send(&mut desk, &mut dock, key(toward));
        let mut view = desk.view(Part::Peek);
        focus(&mut desk, Part::Peek, &mut view);
        view.handle(&mut desk.state.face(Part::Peek), key(RIGHT));
        view.handle(&mut desk.state.face(Part::Peek), key(ENTER));
        assert_eq!(desk.state.take_commands(), [Command::Activate(11)]);
        assert_eq!(previewed(&mut desk), None);
    }
}

#[test]
fn the_window_in_use_stays_marked_from_the_keyboard() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    desk.state.apply(open(10, 1, "Finestra 10", true));
    // La finestra lascia la tastiera prima che il dock la riceva.
    assert_eq!(desk.state.called(Shortcut::Dock), Some(Part::Dock));
    desk.state.apply(open(10, 1, "Finestra 10", false));
    focus_on_agenda(&mut desk, &mut dock, RIGHT);
    send(&mut desk, &mut dock, key(UP));
    let mut view = desk.view(Part::Peek);
    let nodes = view.semantics(&desk.state.face(Part::Peek));
    let marked = nodes.iter().filter(|node| node.selected == Some(true));
    assert_eq!(
        marked.map(|node| &*node.name).collect::<Vec<_>>(),
        ["Finestra 10"]
    );
}

#[test]
fn a_press_elsewhere_closes_previews_opened_by_the_keyboard() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    focus_on_agenda(&mut desk, &mut dock, RIGHT);
    send(&mut desk, &mut dock, key(UP));
    let mut view = desk.view(Part::Peek);
    focus(&mut desk, Part::Peek, &mut view);
    desk.state.focused(Part::Peek, false);
    assert_eq!(previewed(&mut desk), None);
    assert_eq!(desk.state.take_commands(), []);
}

#[test]
fn a_window_closes_from_its_preview() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.set_now(millis(500));
    let mut view = desk.view(Part::Peek);
    let commands = desk.click(Part::Peek, Some(&mut view), "Chiudi Finestra 10");
    assert_eq!(commands, [Command::AskToClose(10)]);
    desk.state.apply(News::Closed(10));
    // Il pannello resta per le altre, e non si attende più nulla.
    assert_eq!(previewed(&mut desk), Some(vec![11]));
    assert_eq!(desk.state.next_change(), None);

    // Questa non si chiude: forse chiede se salvare, quindi si mostra.
    let mut view = desk.view(Part::Peek);
    desk.click(Part::Peek, Some(&mut view), "Chiudi Finestra 11");
    assert_eq!(desk.state.next_change(), Some(millis(2500)));
    desk.state.set_now(millis(2499));
    assert_eq!(desk.state.take_commands(), []);
    desk.state.set_now(millis(2500));
    assert_eq!(desk.state.take_commands(), [Command::Activate(11)]);
    assert_eq!(previewed(&mut desk), None);
}

#[test]
fn closing_the_last_window_from_the_keyboard_returns_to_the_dock() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    focus_on_agenda(&mut desk, &mut dock, RIGHT);
    send(&mut desk, &mut dock, key(RIGHT));
    send(&mut desk, &mut dock, key(UP));
    assert_eq!(previewed(&mut desk), Some(vec![20]));
    let mut view = desk.view(Part::Peek);
    focus(&mut desk, Part::Peek, &mut view);
    view.handle(&mut desk.state.face(Part::Peek), key(TAB));
    view.handle(&mut desk.state.face(Part::Peek), key(ENTER));
    assert_eq!(desk.state.take_commands(), [Command::AskToClose(20)]);
    desk.state.apply(News::Closed(20));
    desk.state.set_now(millis(100));
    assert_eq!(previewed(&mut desk), None);
    let commands = desk.state.take_commands();
    assert_eq!(commands, [Command::TakeKeyboard(Part::Dock)]);
}

#[test]
fn previews_follow_the_windows_of_the_application() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.set_now(millis(500));
    desk.state.apply(News::Closed(10));
    desk.state.set_now(millis(501));
    assert_eq!(previewed(&mut desk), Some(vec![11]));
    // In 1280 punti ne entrano cinque: quelle usate per ultime, nell'ordine in cui sono state aperte.
    for number in 12..=19 {
        desk.state.apply(open(number, 1, "", false));
    }
    let shown = previewed(&mut desk).unwrap();
    assert_eq!(shown, [15, 16, 17, 18, 19]);
    assert!(texts(&mut desk, Part::Peek).contains(&"Altre 4 nella panoramica".into()));
    let (_, size) = desk.state.place(Part::Peek, &mut desk.bar).unwrap();
    assert!(size.width() <= 1280 + 48, "{size:?}");
    for number in 11..=19 {
        desk.state.apply(News::Closed(number));
    }
    desk.state.set_now(millis(502));
    assert_eq!(previewed(&mut desk), None);
    assert!(
        desk.state
            .next_change()
            .is_none_or(|next| next > millis(502))
    );
}

#[test]
fn hidden_windows_say_where_they_are() {
    let (mut desk, mut dock) = peeking_desk("dock = basso");
    desk.state.apply(News::Desktops(Desktops {
        current: 0,
        count: 2,
    }));
    desk.state.apply(News::Open(OpenWindow {
        number: 10,
        application: 1,
        is_focused: false,
        is_maximized: false,
        is_minimized: true,
        desktop: 1,
        scale: Scale::NORMAL,
        title: Title::new("Finestra 10"),
    }));
    move_to_icon(&mut desk, &mut dock, 1.0);
    desk.state.set_now(millis(500));
    let texts = texts(&mut desk, Part::Peek);
    assert!(
        texts.contains(&"Ridotta a icona, Desktop 2".into()),
        "{texts:?}"
    );
}

fn minimized(number: u64, application: u32, title: &str) -> News {
    let News::Open(window) = open(number, application, title, false) else {
        unreachable!()
    };
    News::Open(OpenWindow {
        is_minimized: true,
        ..window
    })
}

/// Nomi nel dock, nell'ordine in cui si vedono.
fn docked(desk: &mut Desk) -> Vec<String> {
    let mut dock = desk.view(Part::Dock);
    let nodes = dock.semantics(&desk.state.face(Part::Dock));
    let items = (nodes.into_iter()).filter(|node| node.role == Role::DockItem);
    items.map(|node| node.name).collect()
}

#[test]
fn the_dock_has_three_parts() {
    let mut desk = Desk::new("", &["Agenda", "Banca", "RustyFiles"]);
    let mut applications = Applications::default();
    applications.toggle_favorite("agenda");
    desk.state.set_applications(applications);
    assert_eq!(docked(&mut desk), ["Applicazioni", "Agenda", "Cestino"]);
    let (_, closed) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();

    desk.state.started(1, "agenda");
    desk.state.started(2, "banca");
    desk.state.apply(open(10, 1, "Oggi", false));
    let (_, one) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
    // Un'icona e una linea in più.
    assert_eq!(one.width() - closed.width(), 60 + 21);
    // Nell'ordine di apertura, non in quello d'uso.
    desk.state.apply(minimized(30, 1, "Domani"));
    desk.state.apply(minimized(20, 2, ""));
    let all = [
        "Applicazioni",
        "Agenda",
        "Banca",
        "Banca",
        "Domani",
        "Cestino",
    ];
    assert_eq!(docked(&mut desk), all);
    let mut dock = desk.view(Part::Dock);
    let commands = desk.click(Part::Dock, Some(&mut dock), "Domani");
    assert_eq!(commands, [Command::Activate(30)]);
    desk.state.set_has_trash(true);
    assert_eq!(docked(&mut desk).last().unwrap(), "Cestino, non vuoto");

    // Senza RustyFiles non c'è un cestino da aprire.
    desk.state.set_installed(installed(&["Agenda", "Banca"]));
    assert_eq!(docked(&mut desk)[4..], ["Domani"]);
}

#[test]
fn minimized_windows_leave_a_corner_to_their_application() {
    for preferences in [
        "dock = basso",
        "dock = lato",
        "dock = basso\ndimensione-dock = 80%",
        "dock = lato\ndimensione-dock = 140%",
    ] {
        let mut desk = Desk::new(preferences, &["Agenda", "RustyFiles"]);
        desk.state.started(1, "agenda");
        desk.state.apply(open(10, 1, "Aperta", false));
        desk.state.apply(minimized(20, 1, "Ridotta"));
        let mut dock = desk.view(Part::Dock);
        let previews = desk.state.previews(Part::Dock, &mut dock).unwrap();
        let slots: Vec<_> = previews.slots().collect();
        assert_eq!(slots.len(), 1);
        let nodes = dock.semantics(&desk.state.face(Part::Dock));
        let node = nodes.iter().find(|node| node.name == "Ridotta").unwrap();
        let (slot, bounds) = (slots[0], node.bounds);
        assert_eq!(slot.number, 20);
        assert_eq!(f32::from(slot.x), bounds.x + 1.0);
        assert_eq!(f32::from(slot.width), bounds.width - 2.0);
        assert!(slot.corner > slot.height / 3 && slot.corner < slot.height / 3 * 2);
        // Dentro al dock.
        let area = nodes[0].bounds;
        assert!(
            bounds.x > area.x && bounds.right() < area.right(),
            "{nodes:?}"
        );
        assert!(bounds.y > area.y && bounds.bottom() < area.bottom());
    }
}

#[test]
fn a_full_dock_gives_up_previews_before_applications() {
    for (preferences, length) in [("dock = basso", 1280 + 48), ("dock = lato", 640)] {
        let mut desk = Desk::new(preferences, &["Agenda", "Banca", "Conti", "RustyFiles"]);
        desk.state.started(1, "agenda");
        for number in 0..30 {
            desk.state
                .apply(minimized(number, 1, &format!("F{number:02}")));
        }
        let (_, size) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        assert!(size.width().min(size.height()) < 160);
        assert!(size.width().max(size.height()) <= length, "{size:?}");
        let names = docked(&mut desk);
        assert_eq!(names[..4], ["Applicazioni", "Agenda", "Banca", "Conti"]);
        assert_eq!(names.last().unwrap(), "Cestino");
        // Restano quelle usate per ultime.
        assert_eq!(names[names.len() - 2], "F29");
        assert!(names.len() < 20 && !names.contains(&"F00".into()));
    }
}

#[test]
fn the_dock_opens_all_the_applications() {
    let every = [
        "Agenda",
        "Banca",
        "Conti",
        "Diario",
        "Elenco",
        "Fogli",
        "RustyFiles",
    ];
    for (preferences, is_side) in [("dock = basso", false), ("dock = lato\ntesto = 200%", true)] {
        let mut desk = Desk::new(preferences, &every);
        let mut applications = Applications::default();
        applications.toggle_favorite("banca");
        desk.state.set_applications(applications);
        let mut dock = desk.view(Part::Dock);
        desk.click(Part::Dock, Some(&mut dock), "Applicazioni");
        assert_eq!(desk.state.menu(), Some(&Menu::Applications));
        let (panel, size) = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
        assert_eq!(matches!(panel.place, Place::Menu { .. }), is_side);
        assert_eq!(matches!(panel.place, Place::MenuAbove { .. }), !is_side);
        // Su uno schermo di 720 punti, con barra e dock.
        assert!(size.height() < 48 + 600, "{size:?}");
        let mut menu = desk.view(Part::Menu);
        assert_eq!(names(&mut desk, &mut menu, Role::ListItem), every);
        write(&mut desk, &mut menu, "dia");
        assert_eq!(names(&mut desk, &mut menu, Role::ListItem), ["Diario"]);
        assert_eq!(desk.state.place(Part::Menu, &mut desk.bar).unwrap().1, size);
        let commands = desk.click(Part::Menu, Some(&mut menu), "Diario");
        assert_eq!(
            commands,
            [Command::ReturnKeyboard, Command::Launch("diario".into())]
        );
        assert_eq!(desk.state.menu(), None);
    }
}

#[test]
fn the_trash_opens_in_rustyfiles() {
    let mut desk = Desk::new("", &["RustyFiles"]);
    let mut dock = desk.view(Part::Dock);
    let commands = desk.click(Part::Dock, Some(&mut dock), "Cestino");
    assert_eq!(commands, [Command::OpenTrash]);
    // Finché non si apre un altro clic non serve.
    assert_eq!(desk.click(Part::Dock, Some(&mut dock), "Cestino"), []);
    desk.state.launched(1);
    desk.state.take_commands();
    desk.state.apply(open(10, 1, "RustyFiles", false));
    let mut dock = desk.view(Part::Dock);
    let commands = desk.click(Part::Dock, Some(&mut dock), "Cestino");
    assert_eq!(commands, [Command::Activate(10), Command::OpenTrash]);
}

#[test]
fn another_application_can_ask_for_a_page_or_a_search() {
    let mut desk = Desk::new("", &["RustyFiles", "Impostazioni"]);
    let ask = |desk: &mut Desk, text: &str| {
        desk.state.open(Opening::parse(text));
        desk.state.take_commands()
    };
    let page = Command::OpenSettings(Page::Wifi);
    assert_eq!(ask(&mut desk, "impostazioni wifi"), [page]);
    let search = Command::SearchDocuments("orari di Lisbona".into());
    assert_eq!(
        ask(&mut desk, "rustyfiles cerca orari di Lisbona"),
        [search]
    );
    // La prima finestra si sta ancora aprendo.
    let mut desk = Desk::new("", &["RustyFiles", "Impostazioni"]);
    let tidy = Command::TidyDocuments(Order::Month, "Viaggi/Lisbona 2026".into());
    let asked = ask(&mut desk, "rustyfiles riordina mese Viaggi/Lisbona 2026");
    assert_eq!(asked, [tidy]);
    // Ciò che non esiste, o che cambierebbe qualcosa, non si apre.
    for text in [
        "impostazioni altrove",
        "rustyfiles cestino",
        "rustyfiles mostra ../segreto",
        "assente",
    ] {
        assert_eq!(ask(&mut desk, text), [], "{text}");
    }
}

#[test]
fn the_trash_is_full_only_with_something_to_restore() {
    let folder = std::env::temp_dir().join(format!("nova-cestino-{}", std::process::id()));
    let trash = folder.join(".cestino");
    assert!(!nova_desktop::has_trash(&folder));
    std::fs::create_dir_all(trash.join("3-eliminato")).unwrap();
    assert!(!nova_desktop::has_trash(&folder));
    std::fs::create_dir(trash.join("4")).unwrap();
    assert!(nova_desktop::has_trash(&folder));
    std::fs::remove_dir_all(folder).unwrap();
}

fn carried(position: Point) -> EventKind {
    EventKind::CarriedMoved(position)
}

fn moved(position: Point) -> EventKind {
    EventKind::PointerMoved {
        time: Duration::ZERO,
        position,
    }
}

/// Centro di un componente di una parte.
fn center(desk: &mut Desk, part: Part, name: &str) -> Point {
    let mut view = desk.view(part);
    let nodes = view.semantics(&desk.state.face(part));
    let node = nodes.iter().find(|node| node.name == name);
    let center = node.unwrap().bounds.center();
    Point {
        x: (center.x * Point::UNIT as f32) as i32,
        y: (center.y * Point::UNIT as f32) as i32,
    }
}

/// Preme un'applicazione e la sposta quanto basta per trascinarla.
fn lift(desk: &mut Desk, part: Part, name: &str) -> View {
    let start = center(desk, part, name);
    let mut view = desk.view(part);
    let away = Point {
        x: start.x + 40 * Point::UNIT,
        y: start.y - 40 * Point::UNIT,
    };
    for event in [moved(start), button(Button::Primary, true), moved(away)] {
        view.handle(&mut desk.state.face(part), event);
    }
    view
}

const FAR: Point = Point {
    x: 100 * Point::UNIT,
    y: -300 * Point::UNIT,
};

#[test]
fn applications_are_dragged_into_the_dock_and_out() {
    for style in ["", "dock = lato\ndimensione-dock = 140%"] {
        let mut desk = Desk::new(style, &["Agenda", "Banca", "Calcolo"]);
        let mut applications = Applications::default();
        applications.toggle_favorite("agenda");
        applications.toggle_favorite("calcolo");
        desk.state.set_applications(applications);
        let last = middle(&mut desk, "Calcolo");
        desk.click(Part::Dock, None, "Applicazioni");
        let menu = desk.state.place(Part::Menu, &mut desk.bar).unwrap();
        assert!(desk.state.place(Part::Carried, &mut desk.bar).is_none());

        // Dal pannello: l'icona segue il puntatore, e le altre fanno posto quando arriva sul dock.
        let mut view = lift(&mut desk, Part::Menu, "Banca");
        let (panel, size) = desk.state.place(Part::Carried, &mut desk.bar).unwrap();
        assert_eq!(panel.place, Place::Carried);
        assert!(panel.place.is_note() && size.width() == size.height());
        let (_, closed) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        desk.state.pressed(Part::Dock, carried(FAR));
        assert_eq!(docked(&mut desk), ["Applicazioni", "Agenda", "Calcolo"]);
        desk.state.pressed(Part::Dock, carried(last));
        let (_, open) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        assert!(open.width() > closed.width() || open.height() > closed.height());
        // Il pannello resta dov'era.
        assert_eq!(desk.state.place(Part::Menu, &mut desk.bar), Some(menu));
        view.handle(
            &mut desk.state.face(Part::Menu),
            button(Button::Primary, false),
        );
        let commands = desk.state.take_commands();
        assert_eq!(commands, [Command::SaveApplications]);
        let all = ["Applicazioni", "Agenda", "Calcolo", "Banca"];
        let first = ["Applicazioni", "Agenda", "Banca", "Calcolo"];
        let after = docked(&mut desk);
        assert!(after == all || after == first, "{after:?}");
        assert_eq!(desk.state.menu(), Some(&Menu::Applications));

        // Esc annulla, anche se era già fuori dal dock.
        let mut view = lift(&mut desk, Part::Dock, "Agenda");
        desk.state.pressed(Part::Dock, carried(FAR));
        assert!(!docked(&mut desk).contains(&"Agenda".into()));
        assert_eq!(labels(&mut desk, Part::Carried)[1], "Togli dal dock");
        view.handle(&mut desk.state.face(Part::Dock), key(0x29));
        assert_eq!(docked(&mut desk), after);
        let commands = desk.state.take_commands();
        assert!(!commands.contains(&Command::SaveApplications));

        // Rilasciata fuori, un'applicazione aperta passa alla seconda parte.
        desk.state.started(1, "agenda");
        let mut view = lift(&mut desk, Part::Dock, "Agenda");
        desk.state.pressed(Part::Dock, carried(FAR));
        view.handle(
            &mut desk.state.face(Part::Dock),
            button(Button::Primary, false),
        );
        let commands = desk.state.take_commands();
        assert!(commands.contains(&Command::SaveApplications));
        assert!(commands.contains(&Command::ReturnKeyboard));
        assert_eq!(docked(&mut desk).last().unwrap(), "Agenda");
        assert!(!desk.state.applications().is_favorite("agenda"));
    }
}

#[test]
fn a_full_dock_refuses_a_dragged_application() {
    let names: Vec<String> = (0..13).map(|index| format!("App{index:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut desk = Desk::new("", &names);
    let mut applications = Applications::default();
    for index in 0..12 {
        applications.toggle_favorite(&format!("app{index:02}"));
    }
    desk.state.set_applications(applications);
    let place = middle(&mut desk, "App03");
    desk.click(Part::Dock, None, "Applicazioni");
    let mut view = lift(&mut desk, Part::Menu, "App12");
    desk.state.pressed(Part::Dock, carried(place));
    assert_eq!(labels(&mut desk, Part::Carried)[1], "Il dock è pieno");
    view.handle(
        &mut desk.state.face(Part::Menu),
        button(Button::Primary, false),
    );
    assert_eq!(desk.state.take_commands(), []);
    assert!(!desk.state.applications().is_favorite("app12"));
}

#[test]
fn a_finger_scrolls_the_list_or_drags_what_it_held() {
    let mut desk = Desk::new("", &["Agenda", "Banca"]);
    desk.click(Part::Dock, None, "Applicazioni");
    let start = center(&mut desk, Part::Menu, "Agenda");
    let away = Point {
        x: start.x,
        y: start.y - 60 * Point::UNIT,
    };
    for (wait, is_dragged) in [(100, false), (600, true)] {
        let mut view = desk.view(Part::Menu);
        let touch = |phase, position| EventKind::Touch {
            finger: 1,
            phase,
            position,
        };
        let frame = |time| EventKind::TouchFrame(Duration::from_millis(time));
        for event in [
            touch(Phase::Down, start),
            frame(1000),
            touch(Phase::Moved, away),
            frame(1000 + wait),
        ] {
            view.handle(&mut desk.state.face(Part::Menu), event);
        }
        let place = desk.state.place(Part::Carried, &mut desk.bar);
        assert_eq!(place.is_some(), is_dragged);
        view.handle(&mut desk.state.face(Part::Menu), touch(Phase::Up, away));
        assert!(desk.state.place(Part::Carried, &mut desk.bar).is_none());
        assert_eq!(desk.state.take_commands(), []);
    }
}

fn folders(paths: &[&str]) -> Folders {
    let mut folders = Folders::default();
    for path in paths {
        folders.place(path, usize::MAX).unwrap();
    }
    folders
}

#[test]
fn a_window_brings_applications_and_folders_to_the_dock() {
    for style in ["", "dock = lato\ndimensione-dock = 140%"] {
        let mut desk = Desk::new(style, &["Agenda", "Banca", "RustyFiles"]);
        let mut applications = Applications::default();
        applications.toggle_favorite("agenda");
        desk.state.set_applications(applications);
        desk.state.set_folders(folders(&["Foto/estate"]));
        let first = ["Applicazioni", "Agenda", "estate", "Cestino"];
        assert_eq!(docked(&mut desk), first);
        let agenda = middle(&mut desk, "Agenda");
        let estate = middle(&mut desk, "estate");

        // Finché non la si lascia si vede solo che è un'applicazione.
        desk.state.cargo_out(Some(Load::Application));
        assert_eq!(labels(&mut desk, Part::Carried)[1], "Applicazione");
        let (_, closed) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        desk.state.pressed(Part::Dock, carried(agenda));
        let (_, open) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        assert_ne!(open, closed);
        assert_eq!(desk.state.take_commands(), []);
        desk.state.cargo_dropped();
        let take = Command::TakeCargo(Destination::Dock);
        assert_eq!(desk.state.take_commands(), std::slice::from_ref(&take));
        // Intanto il posto resta, anche se la mano si sposta.
        desk.state.pressed(Part::Dock, carried(FAR));
        let (_, waiting) = desk.state.place(Part::Dock, &mut desk.bar).unwrap();
        assert_eq!(waiting, open);
        let banca = Cargo::named(Load::Application, "banca").unwrap();
        desk.state.apply(News::Cargo(banca));
        assert_eq!(desk.state.take_commands(), [Command::SaveApplications]);
        assert!(desk.state.applications().is_favorite("banca"));
        assert!(desk.state.place(Part::Carried, &mut desk.bar).is_none());
        // Senza averla accettata non si aggiunge nulla.
        let ignota = Cargo::named(Load::Application, "rustyfiles").unwrap();
        desk.state.apply(News::Cargo(ignota));
        assert_eq!(desk.state.take_commands(), []);

        // Una cartella va tra le altre, anche se la si lascia sulle applicazioni.
        desk.state.cargo_out(Some(Load::Folder));
        desk.state.pressed(Part::Dock, carried(agenda));
        desk.state.cargo_dropped();
        assert_eq!(desk.state.take_commands(), [take]);
        let viaggi = Cargo::named(Load::Folder, "Viaggi").unwrap();
        desk.state.apply(News::Cargo(viaggi));
        assert_eq!(desk.state.take_commands(), [Command::SaveFolders]);
        assert_eq!(desk.state.folders().paths(), ["Viaggi", "Foto/estate"]);

        // Rientrata nella finestra, o lasciata altrove, non succede nulla.
        for (position, is_dropped) in [(estate, false), (FAR, true)] {
            desk.state.cargo_out(Some(Load::Folder));
            desk.state.pressed(Part::Dock, carried(position));
            if is_dropped {
                desk.state.cargo_dropped();
            } else {
                desk.state.cargo_out(None);
            }
            assert!(desk.state.place(Part::Carried, &mut desk.bar).is_none());
            assert_eq!(desk.state.take_commands(), []);
        }

        // Un'applicazione tolta nel frattempo.
        desk.state.cargo_out(Some(Load::Application));
        desk.state.pressed(Part::Dock, carried(agenda));
        desk.state.cargo_dropped();
        let missing = Cargo::named(Load::Application, "sparita").unwrap();
        desk.state.apply(News::Cargo(missing));
        assert!(matches!(desk.state.menu(), Some(Menu::Notice(_))));
    }
}

#[test]
fn the_trash_of_the_dock_receives_documents() {
    for style in ["", "dock = lato\ntesto = 200%"] {
        let mut desk = Desk::new(style, &["RustyFiles"]);
        desk.state.set_folders(folders(&["a", "b", "c", "d"]));
        let trash = middle(&mut desk, "Cestino");
        let folder = middle(&mut desk, "b");
        for (load, position, text) in [
            (Load::Items, trash, Some("Sposta nel Cestino")),
            (Load::Folder, trash, Some("Sposta nel Cestino")),
            (
                Load::Folder,
                folder,
                Some("Il dock ha già quattro cartelle"),
            ),
            (Load::Items, folder, None),
            (Load::Application, trash, None),
        ] {
            desk.state.cargo_out(Some(load));
            desk.state.pressed(Part::Dock, carried(position));
            // Il titolo, la scritta se c'è, e l'icona.
            let shown = labels(&mut desk, Part::Carried);
            let shown = (shown.len() == 3).then(|| shown[1].as_str());
            assert_eq!(shown, text);
            desk.state.cargo_dropped();
            let expected = match (load, text) {
                (_, Some("Sposta nel Cestino")) => vec![Command::TakeCargo(Destination::Trash)],
                (Load::Application, _) => vec![Command::TakeCargo(Destination::Dock)],
                _ => vec![],
            };
            assert_eq!(desk.state.take_commands(), expected);
            desk.state.cargo_out(None);
        }
        assert_eq!(desk.state.folders().paths().len(), 4);
    }
}

#[test]
fn folders_of_the_dock_open_move_and_leave() {
    let mut desk = Desk::new("", &["RustyFiles"]);
    desk.state.set_folders(folders(&["Viaggi", "Foto/estate"]));
    let mut dock = desk.view(Part::Dock);
    let commands = desk.click(Part::Dock, Some(&mut dock), "estate");
    assert_eq!(commands, [Command::ShowDocument("Foto/estate".into())]);

    // Al suo interno: sul Cestino resta tra le cartelle, perché non elimina nulla.
    let trash = middle(&mut desk, "Cestino");
    let release = |desk: &mut Desk, name: &str, position| {
        let start = middle(desk, name);
        let mut view = lift(desk, Part::Dock, name);
        desk.state.pressed(Part::Dock, carried(start));
        desk.state.pressed(Part::Dock, carried(position));
        let event = button(Button::Primary, false);
        view.handle(&mut desk.state.face(Part::Dock), event);
        let commands = desk.state.take_commands();
        assert!(!commands.contains(&Command::TakeCargo(Destination::Trash)));
        assert!(commands.contains(&Command::SaveFolders));
    };
    release(&mut desk, "Viaggi", trash);
    assert_eq!(desk.state.folders().paths(), ["Foto/estate", "Viaggi"]);
    release(&mut desk, "estate", FAR);
    assert_eq!(desk.state.folders().paths(), ["Viaggi"]);

    // Con Canc, dopo averla raggiunta con la tastiera.
    let mut dock = desk.view(Part::Dock);
    dock.handle(&mut desk.state.face(Part::Dock), EventKind::Focused(true));
    for _ in 0..8 {
        dock.handle(&mut desk.state.face(Part::Dock), key(0x2b));
        desk.state.observe(Part::Dock, &mut dock);
        let commands = desk.state.take_commands();
        assert_eq!(commands, []);
        let nodes = dock.semantics(&desk.state.face(Part::Dock));
        if nodes
            .iter()
            .any(|node| node.focused && node.name == "Viaggi")
        {
            break;
        }
    }
    dock.handle(&mut desk.state.face(Part::Dock), key(0x4c));
    assert_eq!(desk.state.take_commands(), [Command::SaveFolders]);
    assert_eq!(docked(&mut desk), ["Applicazioni", "RustyFiles", "Cestino"]);
    // Un altro Canc, sul Cestino o su niente, non fa nulla.
    dock.handle(&mut desk.state.face(Part::Dock), key(0x4c));
    assert_eq!(desk.state.take_commands(), []);
}
