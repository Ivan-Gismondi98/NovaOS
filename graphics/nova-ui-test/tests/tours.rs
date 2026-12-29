//! L'applicazione si usa con mouse, sola tastiera e tocco, in ognuno dei tre temi.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, Cursor, EventKind, Modifiers, Phase, Point as Position, Scale, Size,
};
use nova_ui::core::{Action, Command, Interaction, Point, Role, SemanticNode, Toggled, WidgetId};
use nova_ui::theme::{TextScale, themes};
use nova_ui::{Application, ClipboardRequest, View};
use nova_ui_test::choices::Choices;
use nova_ui_test::script::{Outcome, Script};
use nova_ui_test::{
    ACTIONS, ADD, CONTRAST, ITEM, LIST, NAME, REMOVE, SIZE, Shopping, TEXT_SIZE, THEME, tour,
};

type Tour = fn(&mut Script, u32) -> Outcome;

fn in_theme(index: u32) -> Script {
    let mut script = Script::new().unwrap();
    script.choose(["aspetto = chiaro", COSMIC, DEEP_BLUE][index as usize]);
    script
}

const COSMIC: &str = "tema-scuro = cosmic\naspetto = scuro";
const DEEP_BLUE: &str = "tema-scuro = deep-blue\naspetto = scuro";

#[test]
fn every_device_works_in_every_theme() {
    let tours: [(&str, Tour, &str); 3] = [
        ("mouse", tour::mouse, "Zucca"),
        ("tastiera", tour::keyboard, "Kiwi"),
        ("tocco", tour::touch, "Ananas"),
    ];
    for theme in 0..themes::ALL.len() as u32 {
        for (device, tour, added) in tours {
            let mut script = in_theme(theme);
            let before = script.app.items().len();
            let next = (theme + 1) % 3;
            tour(&mut script, next).unwrap();
            let items = script.app.items();
            let name = format!("{device}, {}", themes::ALL[theme as usize].name);
            // Una voce aggiunta, una duplicata e una eliminata.
            assert_eq!(items.len(), before + 1, "{name}");
            assert!(items.iter().any(|item| item == added), "{name}");
            assert!(items.is_sorted_by_key(|item| item.to_lowercase()), "{name}");
            assert_eq!(script.app.selected(), None, "{name}");
            let theme = script.app.theme();
            assert!(!theme.increased_contrast, "{name}");
            assert_eq!(theme.text_scale, TextScale::NORMAL, "{name}");
            assert_eq!(theme.theme.id, themes::ALL[next as usize].id, "{name}");
        }
    }
}

struct Bench {
    choices: Choices,
    app: Shopping,
    view: View,
}

impl Bench {
    fn new(size: (u32, u32), percent: u16) -> Self {
        let choices = Choices::default();
        let app = Shopping::new(choices.ask()).unwrap();
        let view = View::new(true).unwrap();
        let mut bench = Self { choices, app, view };
        bench.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(size.0, size.1).unwrap(),
            scale: Scale::new(percent).unwrap(),
        }));
        bench
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.app, event);
        self.follow();
    }

    fn act(&mut self, action: Action) {
        self.app.act(action);
        self.view.invalidate();
        self.follow();
    }

    fn follow(&mut self) {
        if let Some(event) = self.choices.answer() {
            self.view.handle(&mut self.app, event);
        }
    }

    fn center(&mut self, id: WidgetId) -> Point {
        let (frame, _) = self.view.state(&self.app).unwrap();
        frame.rect(id).unwrap().center()
    }

    fn touch(&mut self, finger: u16, phase: Phase, at: Point) {
        self.send(EventKind::Touch {
            finger,
            phase,
            position: position(at),
        });
    }

    fn point(&mut self, at: Point) {
        self.send(EventKind::PointerMoved {
            position: position(at),
            time: Default::default(),
        });
    }

    fn button(&mut self, is_pressed: bool) {
        self.button_at(is_pressed, 0);
    }

    fn button_at(&mut self, is_pressed: bool, milliseconds: u64) {
        self.send(EventKind::PointerButton {
            button: Button::Primary,
            is_pressed,
            time: Duration::from_millis(milliseconds),
        });
    }

    fn key(&mut self, code: u16, control: bool, shift: bool) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code,
                is_pressed,
                is_repeated: false,
                modifiers: Modifiers {
                    control,
                    shift,
                    ..Modifiers::default()
                },
            });
        }
    }

    /// Testo del campo del nome e parte selezionata.
    fn field(&mut self) -> (String, String) {
        let (frame, _) = self.view.state(&self.app).unwrap();
        let edit = frame.edit(NAME).unwrap();
        (edit.text().into(), edit.selected().into())
    }
}

fn position(at: Point) -> Position {
    Position {
        x: (at.x * Position::UNIT as f32) as i32,
        y: (at.y * Position::UNIT as f32) as i32,
    }
}

#[test]
fn nothing_overflows_at_any_size_of_text() {
    for theme in 0..3 {
        for percent in [100_u16, 150, 200] {
            for size in [SIZE, (1280, 760)] {
                let mut bench = Bench::new(size, 100);
                bench.act(Action::Activate(THEME.item(theme)));
                let value = f32::from(percent - 100) / 100.0;
                bench.act(Action::SetValue(TEXT_SIZE, value));
                bench.act(Action::Activate(ACTIONS));
                bench.view.invalidate();
                let (frame, _) = bench.view.state(&bench.app).unwrap();
                assert_eq!(frame.problems(), [], "{percent}% in {size:?}");
            }
        }
    }
}

#[test]
fn partial_images_match_complete_ones() {
    for percent in [100, 125, 200] {
        let mut bench = Bench::new(SIZE, percent);
        assert_eq!(bench.view.draw(&bench.app).unwrap().len(), 1);
        let item = bench.center(ITEM.item(4));
        bench.point(item);
        let areas = bench.view.draw(&bench.app).unwrap();
        let drawn: u32 = areas.iter().map(|area| area.width * area.height).sum();
        let whole = bench.view.image().unwrap().frame().len() as u32 / 4;
        assert!(drawn > 0 && drawn < whole / 10, "{percent}%: {areas:?}");
        // Senza cambiamenti non si disegna.
        assert!(bench.view.draw(&bench.app).unwrap().is_empty());
        bench.button(true);
        bench.button(false);
        bench.send(EventKind::Scrolled {
            amount: Position {
                x: 0,
                y: 70 * Position::UNIT,
            },
            time: Default::default(),
        });
        bench.view.draw(&bench.app).unwrap();
        let partial = bench.view.image().unwrap().frame().to_vec();

        // La stessa schermata, disegnata da zero.
        let mut other = Bench::new(SIZE, percent);
        std::mem::swap(&mut other.app, &mut bench.app);
        other.view.invalidate();
        other.point(item);
        other.view.draw(&other.app).unwrap();
        let complete = other.view.image().unwrap().frame();
        let gaps = partial.iter().zip(complete).map(|(a, b)| a.abs_diff(*b));
        // Un contorno curvo può arrotondarsi diversamente in qualche pixel isolato.
        assert!(gaps.filter(|gap| *gap > 2).count() <= 8, "{percent}%");
    }
}

#[test]
fn a_moving_finger_scrolls_without_choosing() {
    let mut bench = Bench::new(SIZE, 100);
    let start = bench.center(ITEM.item(8));
    let up = |distance: f32| Point {
        y: start.y - distance,
        ..start
    };
    bench.touch(1, Phase::Down, start);
    // Un piccolo tremore non basta.
    bench.touch(1, Phase::Moved, up(4.0));
    assert_eq!(bench.center(ITEM.item(8)), start);
    // Un secondo dito non interrompe il primo.
    bench.touch(2, Phase::Down, corner());
    for step in 2..=10 {
        bench.touch(1, Phase::Moved, up(step as f32 * 10.0));
    }
    bench.touch(2, Phase::Up, corner());
    bench.touch(1, Phase::Up, up(100.0));
    assert_eq!(bench.center(ITEM.item(8)), up(100.0));
    assert_eq!(bench.app.selected(), None);

    // Un tocco annullato dal sistema non sceglie nulla, uno intero sì.
    bench.touch(1, Phase::Down, start);
    bench.touch(1, Phase::Cancelled, start);
    assert_eq!(bench.app.selected(), None);
    bench.touch(1, Phase::Down, start);
    bench.touch(1, Phase::Up, start);
    assert!(bench.app.selected().is_some());
}

#[test]
fn the_mouse_does_not_move_what_a_finger_holds() {
    let mut bench = Bench::new(SIZE, 100);
    let middle = bench.center(TEXT_SIZE);
    bench.touch(1, Phase::Down, middle);
    let scale = bench.app.theme().text_scale;
    assert_ne!(scale, TextScale::NORMAL);
    bench.point(corner());
    bench.send(EventKind::PointerLeft);
    assert_eq!(bench.app.theme().text_scale, scale);
    // Il dito continua da dove si trova.
    bench.touch(1, Phase::Moved, corner());
    assert_eq!(bench.app.theme().text_scale, TextScale::NORMAL);
}

fn corner() -> Point {
    Point { x: 20.0, y: 500.0 }
}

#[test]
fn closing_a_menu_does_not_use_what_is_below() {
    let mut bench = Bench::new(SIZE, 100);
    let field = bench.center(NAME);
    bench.point(field);
    assert_eq!(bench.view.cursor(&bench.app), Cursor::Text);
    bench.act(Action::Activate(ACTIONS));
    bench.view.invalidate();
    let is_open = |bench: &mut Bench| {
        let (frame, _) = bench.view.state(&bench.app).unwrap();
        frame.is_modal()
    };
    assert!(is_open(&mut bench));
    // Il campo non si può usare finché il menu è aperto.
    assert_eq!(bench.view.cursor(&bench.app), Cursor::Arrow);
    bench.button(true);
    bench.button(false);
    assert!(!is_open(&mut bench));
    let (_, interaction) = bench.view.state(&bench.app).unwrap();
    assert_ne!(interaction.focus(), Some(NAME));
}

#[test]
fn letters_with_control_are_not_written() {
    let mut bench = Bench::new(SIZE, 100);
    let field = bench.center(NAME);
    bench.point(field);
    bench.button(true);
    bench.button(false);
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    // Ctrl+D senza una voce scelta non fa nulla.
    let before = bench.app.items().to_vec();
    bench.send(EventKind::Key {
        code: 0x07,
        is_pressed: true,
        is_repeated: false,
        modifiers: control,
        time: Default::default(),
    });
    assert_eq!(bench.app.items(), before);
}

#[test]
fn an_inactive_window_shows_no_caret() {
    let mut bench = Bench::new(SIZE, 100);
    bench.send(EventKind::Focused(true));
    let field = bench.center(NAME);
    bench.point(field);
    bench.button(true);
    bench.button(false);
    let carets = |bench: &mut Bench| {
        let (frame, interaction): (_, &Interaction) = bench.view.state(&bench.app).unwrap();
        let scene = frame.paint(interaction);
        let is_caret =
            |command: &&Command| matches!(command, Command::Fill { rect, .. } if rect.width == 1.5);
        scene.commands.iter().filter(is_caret).count()
    };
    assert_eq!(carets(&mut bench), 1);
    bench.send(EventKind::Focused(false));
    assert_eq!(carets(&mut bench), 0);
}

#[test]
fn a_list_can_be_resized_while_scrolled() {
    let mut bench = Bench::new(SIZE, 100);
    bench.act(Action::Scroll(LIST, 10_000.0));
    bench.view.invalidate();
    let last = ITEM.item(bench.app.items().len() as u32 - 1);
    let (frame, _) = bench.view.state(&bench.app).unwrap();
    let list = frame.rect(LIST).unwrap();
    assert!(frame.rect(last).unwrap().bottom() <= list.bottom());
    bench.send(EventKind::Configured(Configuration {
        number: 2,
        size: Size::new(900, 1000).unwrap(),
        scale: Scale::NORMAL,
    }));
    // Ora ci stanno tutte.
    let (frame, _) = bench.view.state(&bench.app).unwrap();
    assert!(frame.rect(ITEM.item(0)).unwrap().y >= frame.rect(LIST).unwrap().y);
}

#[test]
fn a_still_pointer_is_over_what_moved_below_it() {
    let mut bench = Bench::new(SIZE, 100);
    let item = bench.center(ITEM.item(5));
    bench.point(item);
    bench.act(Action::Scroll(LIST, 100.0));
    bench.view.invalidate();
    let (frame, interaction) = bench.view.state(&bench.app).unwrap();
    let still = frame.paint(interaction).commands;
    bench.point(item);
    let (frame, interaction) = bench.view.state(&bench.app).unwrap();
    assert_eq!(frame.paint(interaction).commands, still);
}

/// Preme Tab finché il focus torna al primo componente e restituisce ciò che il lettore schermo può dire di ognuno.
fn read_with_tab(bench: &mut Bench) -> Vec<SemanticNode> {
    let mut read: Vec<SemanticNode> = Vec::new();
    loop {
        bench.send(EventKind::Key {
            code: 0x2b,
            is_pressed: true,
            is_repeated: false,
            modifiers: Modifiers::default(),
            time: Default::default(),
        });
        let nodes = bench.view.semantics(&bench.app);
        let mut focused = nodes.into_iter().filter(|node| node.focused);
        let node = focused.next().unwrap();
        assert_eq!(focused.next(), None);
        if read.first().is_some_and(|first| first.id == node.id) {
            return read;
        }
        assert!(read.len() < 100);
        read.push(node);
    }
}

#[test]
fn a_screen_reader_knows_role_name_and_state_of_every_component() {
    let situations: [(&str, &[WidgetId]); 5] = [
        ("inizio", &[]),
        ("contrasto", &[CONTRAST]),
        ("errore", &[ADD]),
        ("menu", &[ITEM.item(2), ACTIONS]),
        ("domanda", &[ITEM.item(2), REMOVE]),
    ];
    for (name, actions) in situations {
        let mut bench = Bench::new(SIZE, 100);
        for id in actions {
            bench.act(Action::Activate(*id));
        }
        bench.view.invalidate();
        for node in read_with_tab(&mut bench) {
            assert!(!node.name.trim().is_empty(), "{name}: {node:?}");
            assert!(!node.disabled, "{name}: {node:?}");
            let has_state = match node.role {
                Role::Button => true,
                Role::Switch => node.toggled.is_some(),
                Role::Slider | Role::TextField => node.value.is_some(),
                Role::NavigationItem => node.selected.is_some() && node.position.is_some(),
                Role::MenuItem => node.position.is_some(),
                _ => false,
            };
            assert!(has_state, "{name}: {node:?}");
        }
    }

    let mut bench = Bench::new(SIZE, 100);
    for id in [CONTRAST, ADD, ITEM.item(2)] {
        bench.act(Action::Activate(id));
    }
    bench.view.invalidate();
    let nodes = bench.view.semantics(&bench.app);
    let node = |id: WidgetId| nodes.iter().find(|node| node.id == Some(id)).unwrap();
    let item = node(ITEM.item(2));
    let position = item.position.unwrap();
    assert_eq!((position.index, position.count), (3, 24));
    assert_eq!(item.selected, Some(true));
    // Anche le voci fuori vista appartengono all'elenco.
    let list = nodes.iter().position(|node| node.id == Some(LIST)).unwrap();
    assert_eq!(nodes[list].role, Role::List);
    let count = nodes
        .iter()
        .filter(|node| node.parent == Some(list))
        .count();
    assert_eq!(count, 24);
    assert_eq!(node(CONTRAST).toggled, Some(Toggled::On));
    assert_eq!(node(TEXT_SIZE).value.as_deref(), Some("100%"));
    let field = node(NAME);
    assert!(field.invalid);
    assert_eq!(
        field.description.as_deref(),
        Some("Scrivi che cosa aggiungere")
    );
}

#[test]
fn text_is_selected_with_the_mouse_and_moved_with_the_clipboard() {
    const C: u16 = 0x06;
    const V: u16 = 0x19;
    const X: u16 = 0x1b;
    const LEFT: u16 = 0x50;
    let mut bench = Bench::new(SIZE, 100);
    bench.send(EventKind::Focused(true));
    let field = bench.center(NAME);
    let (frame, _) = bench.view.state(&bench.app).unwrap();
    let first = Point {
        x: frame.rect(NAME).unwrap().x + 13.0,
        ..field
    };
    bench.point(first);
    bench.button_at(true, 0);
    bench.button_at(false, 50);
    for letter in "pane fresco".chars() {
        bench.send(EventKind::Text(letter));
    }

    // Trascinando si estende la selezione anche fuori dal campo.
    bench.button_at(true, 10_000);
    let outside = Point { x: 2_000.0, y: 0.0 };
    bench.point(outside);
    bench.button_at(false, 10_100);
    let text = String::from("pane fresco");
    assert_eq!(bench.field(), (text.clone(), text.clone()));
    // Un clic toglie la selezione, il secondo sceglie la parola, il terzo tutto. Più tardi si ricomincia.
    bench.point(first);
    for (time, expected) in [
        (20_000, ""),
        (20_200, "pane"),
        (20_400, "pane fresco"),
        (21_000, ""),
        (21_200, "pane"),
    ] {
        bench.button_at(true, time);
        bench.button_at(false, time + 50);
        assert_eq!(bench.field().1, expected, "{time}");
    }

    bench.key(C, true, false);
    let copied = Some(ClipboardRequest::Copy("pane".into()));
    assert_eq!(bench.view.take_clipboard_request(), copied);
    bench.key(X, true, false);
    assert_eq!(bench.view.take_clipboard_request(), copied);
    assert_eq!(bench.field().0, " fresco");
    // Senza una selezione gli appunti non cambiano.
    bench.key(C, true, false);
    assert_eq!(bench.view.take_clipboard_request(), None);

    bench.key(V, true, false);
    let asked = Some(ClipboardRequest::Paste);
    assert_eq!(bench.view.take_clipboard_request(), asked);
    bench.view.paste(&mut bench.app, "latte\ne miele\n");
    assert_eq!(bench.field().0, "latte e miele fresco");
    // Ciò che si incolla e ciò che si taglia si annullano in un colpo.
    const Y: u16 = 0x1c;
    const Z: u16 = 0x1d;
    bench.key(Z, true, false);
    assert_eq!(bench.field().0, " fresco");
    bench.key(Z, true, false);
    assert_eq!(bench.field().0, "pane fresco");
    bench.key(Y, true, false);
    bench.key(Z, true, true);
    assert_eq!(bench.field().0, "latte e miele fresco");
    // Una risposta che nessuno attende non scrive nulla.
    bench.view.paste(&mut bench.app, "altro");
    bench.key(LEFT, true, true);
    assert_eq!(
        bench.field(),
        ("latte e miele fresco".into(), "miele".into())
    );
}
