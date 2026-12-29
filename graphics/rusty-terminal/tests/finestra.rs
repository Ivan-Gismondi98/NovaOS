//! La finestra usata come farebbe una persona, con un programma finto.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Point, Pointing, Scale, Size,
};
use nova_ui::core::{Rect, Role, SemanticNode};
use nova_ui::{Application as _, ClipboardRequest, View};
use rusty_terminal::{Ending, FONT, Program, SIZE, Terminal};

const ENTER: u16 = 0x28;
const UP: u16 = 0x52;
const LETTER_C: u16 = 0x06;
const PAGE_UP: u16 = 0x4b;

const SHIFT: Modifiers = Modifiers {
    shift: true,
    control: false,
    alt: false,
    system: false,
};
const CONTROL: Modifiers = Modifiers {
    shift: false,
    control: true,
    ..SHIFT
};
const BOTH: Modifiers = Modifiers {
    control: true,
    ..SHIFT
};

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    shown: Vec<u8>,
    typed: Vec<u8>,
    size: (usize, usize),
    ending: Option<Ending>,
    is_busy: bool,
    is_closed: bool,
}

impl Program for Fake {
    fn take_shown(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0.borrow_mut().shown)
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        self.0.borrow_mut().typed.extend(bytes);
    }

    fn resize(&mut self, rows: usize, columns: usize, _: (u16, u16)) {
        self.0.borrow_mut().size = (rows, columns);
    }

    fn ending(&mut self) -> Option<Ending> {
        self.0.borrow().ending
    }

    fn is_busy(&self) -> bool {
        self.0.borrow().is_busy
    }

    fn hang_up(&mut self) {
        self.0.borrow_mut().is_closed = true;
    }
}

struct Window {
    program: Fake,
    terminal: Terminal,
    view: View,
}

impl Window {
    fn new() -> Self {
        let program = Fake::default();
        let mut window = Self {
            terminal: Terminal::new("Strumenti", Box::new(program.clone())),
            program,
            view: View::new(true).unwrap(),
        };
        window.view.set_grid_font(FONT);
        window.resize(SIZE);
        window
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        self.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(width, height).unwrap(),
            scale: Scale::new(100).unwrap(),
        }));
        self.update();
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.terminal, event);
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.terminal).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn update(&mut self) {
        self.terminal.work();
        self.check();
    }

    fn show(&mut self, text: &str) {
        self.program.0.borrow_mut().shown.extend(text.as_bytes());
        self.update();
    }

    fn typed(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.program.0.borrow_mut().typed)).unwrap()
    }

    fn press(&mut self, code: u16, modifiers: Modifiers) {
        for is_pressed in [true, false] {
            self.send(EventKind::Key {
                time: Duration::ZERO,
                code,
                is_pressed,
                is_repeated: false,
                modifiers,
            });
        }
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.terminal)
    }

    fn grid(&mut self) -> Rect {
        let nodes = self.nodes();
        let grid = nodes.iter().find(|node| node.role == Role::Terminal);
        grid.unwrap().bounds
    }

    fn has(&mut self, role: Role, name: &str) -> bool {
        let nodes = self.nodes();
        nodes
            .iter()
            .any(|node| node.role == role && node.name == name)
    }

    fn point_at(&mut self, x: f32, y: f32, is_pressed: Option<bool>) {
        self.point_later(x, y, is_pressed, Duration::ZERO);
    }

    fn point_later(&mut self, x: f32, y: f32, is_pressed: Option<bool>, time: Duration) {
        let position = Point {
            x: (x * Point::UNIT as f32) as i32,
            y: (y * Point::UNIT as f32) as i32,
        };
        self.send(EventKind::PointerMoved { position, time });
        if let Some(is_pressed) = is_pressed {
            self.send(EventKind::PointerButton {
                button: Button::Primary,
                is_pressed,
                time,
            });
        }
    }

    /// Centro di una cella, contata da zero.
    fn cell(&mut self, row: usize, column: usize) -> (f32, f32) {
        let area = self.grid();
        let x = area.x + 8.0 * column as f32 + 4.0;
        (x, area.y + 18.0 * row as f32 + 9.0)
    }

    fn drag(&mut self, from: (usize, usize), to: (usize, usize)) {
        let (x, y) = self.cell(from.0, from.1);
        self.point_at(x, y, Some(true));
        let (x, y) = self.cell(to.0, to.1);
        self.point_at(x, y, None);
        self.point_at(x, y, Some(false));
    }

    fn click(&mut self, name: &str) {
        let nodes = self.nodes();
        let node = nodes
            .iter()
            .rfind(|node| node.role == Role::Button && node.name == name)
            .unwrap();
        let (x, y) = (
            node.bounds.x + node.bounds.width / 2.0,
            node.bounds.y + node.bounds.height / 2.0,
        );
        self.point_at(x, y, Some(true));
        self.point_at(x, y, Some(false));
    }

    /// Ciò che chiede il tasto destro.
    fn secondary(&mut self, row: usize, column: usize) -> Option<ClipboardRequest> {
        let (x, y) = self.cell(row, column);
        self.point_at(x, y, None);
        for is_pressed in [true, false] {
            self.send(EventKind::PointerButton {
                button: Button::Secondary,
                is_pressed,
                time: Duration::ZERO,
            });
        }
        self.view.take_clipboard_request()
    }

    fn copied(&mut self) -> Option<String> {
        self.press(LETTER_C, BOTH);
        match self.view.take_clipboard_request() {
            Some(ClipboardRequest::Copy(text)) => Some(text),
            _ => None,
        }
    }

    fn paste(&mut self, text: &str) {
        self.press(0x19, BOTH);
        let request = self.view.take_clipboard_request();
        assert_eq!(request, Some(ClipboardRequest::Paste));
        self.view.paste(&mut self.terminal, text);
        self.check();
    }
}

#[test]
fn the_program_learns_the_size() {
    let mut window = Window::new();
    assert_eq!(window.program.0.borrow().size, (28, 90));
    window.resize((400, 300));
    assert_eq!(window.program.0.borrow().size, (15, 48));
}

#[test]
fn keys_reach_the_program() {
    let mut window = Window::new();
    window.send(EventKind::Text('è'));
    window.press(ENTER, Modifiers::default());
    window.press(LETTER_C, CONTROL);
    window.press(UP, Modifiers::default());
    // Altrove sposta il focus.
    window.press(0x2b, Modifiers::default());
    assert_eq!(window.typed(), "è\r\x03\x1b[A\t");
    // Il programma chiede dov'è il cursore.
    window.show("ab\x1b[6n");
    assert_eq!(window.typed(), "\x1b[1;3R");
}

#[test]
fn text_can_be_selected_and_copied() {
    let mut window = Window::new();
    window.show("prima riga   \r\nseconda /usr/bin riga\r\n");
    assert_eq!(window.copied(), None);
    window.drag((0, 6), (1, 6));
    assert_eq!(window.copied().as_deref(), Some("riga\nseconda"));
    // Verso l'alto è lo stesso.
    window.drag((1, 6), (0, 6));
    assert_eq!(window.copied().as_deref(), Some("riga\nseconda"));
    let (x, y) = window.cell(1, 10);
    for _ in 0..2 {
        window.point_at(x, y, Some(true));
        window.point_at(x, y, Some(false));
    }
    assert_eq!(window.copied().as_deref(), Some("/usr/bin"));
    // Copiare non scrive nulla al programma, e scrivere toglie la selezione.
    assert_eq!(window.typed(), "");
    window.send(EventKind::Text('a'));
    assert_eq!(window.copied(), None);
}

#[test]
fn the_right_button_copies_the_selection_or_pastes() {
    let mut window = Window::new();
    // Anche in un programma che usa il puntatore, e che non deve accorgersene.
    window.show("prima riga\x1b[?1000h\x1b[?1006h");
    window.press(0xe1, SHIFT);
    window.drag((0, 6), (0, 9));
    window.press(0xe1, Modifiers::default());
    let copied = ClipboardRequest::Copy("riga".into());
    assert_eq!(window.secondary(0, 2), Some(copied));
    // La selezione è finita: ora incolla.
    assert_eq!(window.secondary(0, 2), Some(ClipboardRequest::Paste));
    window.view.paste(&mut window.terminal, "ciao");
    window.check();
    assert_eq!(window.typed(), "ciao");
    // Più righe chiedono conferma, come con i tasti.
    assert_eq!(window.secondary(3, 3), Some(ClipboardRequest::Paste));
    window.view.paste(&mut window.terminal, "uno\ndue\n");
    window.check();
    assert_eq!(window.typed(), "");
    assert!(window.has(Role::Button, "Incolla"));
}

#[test]
fn the_usual_keys_copy_the_selection_and_paste() {
    let mut window = Window::new();
    window.show("prima riga");
    window.drag((0, 6), (0, 9));
    window.press(LETTER_C, CONTROL);
    let copied = ClipboardRequest::Copy("riga".into());
    assert_eq!(window.view.take_clipboard_request(), Some(copied));
    assert_eq!(window.typed(), "");
    // La seconda volta interrompe il programma.
    window.press(LETTER_C, CONTROL);
    assert_eq!(window.view.take_clipboard_request(), None);
    assert_eq!(window.typed(), "\x03");
    window.press(0x19, CONTROL);
    let request = window.view.take_clipboard_request();
    assert_eq!(request, Some(ClipboardRequest::Paste));
    assert_eq!(window.typed(), "");
}

#[test]
fn a_selection_can_start_from_the_margin() {
    let mut window = Window::new();
    window.show("prima riga");
    let (_, y) = window.cell(0, 0);
    let left = window.grid().x;
    window.point_at(left - 3.0, y, Some(true));
    let (x, _) = window.cell(0, 4);
    window.point_at(x, y, None);
    window.point_at(x, y, Some(false));
    let copied = ClipboardRequest::Copy("prima".into());
    assert_eq!(window.secondary(0, 2), Some(copied));
}

#[test]
fn the_user_chooses_how_slow_a_double_click_can_be() {
    let mut window = Window::new();
    window.show("una riga");
    let (x, y) = window.cell(0, 5);
    // Millisecondi tra i due clic, e tempo scelto.
    for (start, pause, limit, selected) in [
        (0, 700, None, None),
        (10_000, 700, Some(1000), Some("riga")),
        (20_000, 700, Some(200), None),
    ] {
        if let Some(limit) = limit {
            window.send(EventKind::PointingSet(Pointing {
                double_click: Duration::from_millis(limit),
                ..Pointing::default()
            }));
        }
        for time in [start, start + pause] {
            let time = Duration::from_millis(time);
            window.point_later(x, y, Some(true), time);
            window.point_later(x, y, Some(false), time);
        }
        assert_eq!(window.copied().as_deref(), selected, "{pause} ms");
    }
}

#[test]
fn several_lines_are_pasted_only_after_a_question() {
    let mut window = Window::new();
    window.paste("una riga");
    assert_eq!(window.typed(), "una riga");
    window.paste("prima\nseconda\n");
    assert_eq!(window.typed(), "");
    assert!(window.has(Role::Heading, "Incollare 2 righe?"));
    // Invio non incolla: il focus è sulla scelta che non fa nulla.
    window.press(ENTER, Modifiers::default());
    assert_eq!(window.typed(), "");
    window.paste("prima\nseconda\n");
    window.click("Incolla");
    assert_eq!(window.typed(), "prima\rseconda\r");
    // Un programma che distingue il testo incollato non lo esegue.
    window.show("\x1b[?2004h");
    window.paste("prima\nseconda");
    assert_eq!(window.typed(), "\x1b[200~prima\rseconda\x1b[201~");
}

#[test]
fn the_history_stays_where_it_is() {
    let mut window = Window::new();
    let lines: Vec<_> = (0..100).map(|line| format!("riga {line}")).collect();
    window.show(&lines.join("\r\n"));
    window.drag((0, 0), (0, 9));
    assert_eq!(window.copied().as_deref(), Some("riga 72"));
    window.press(PAGE_UP, SHIFT);
    window.drag((0, 0), (0, 9));
    assert_eq!(window.copied().as_deref(), Some("riga 45"));
    window.show("\r\naltra\r\naltra");
    window.drag((0, 0), (0, 9));
    assert_eq!(window.copied().as_deref(), Some("riga 45"));
    window.send(EventKind::Text('a'));
    window.drag((0, 0), (0, 9));
    assert_eq!(window.copied().as_deref(), Some("riga 74"));
    assert_eq!(window.typed(), "a");
}

#[test]
fn a_program_can_use_the_pointer() {
    let mut window = Window::new();
    window.show("\x1b[?1002h\x1b[?1006h");
    window.drag((2, 3), (2, 5));
    assert_eq!(window.typed(), "\x1b[<0;4;3M\x1b[<32;6;3M\x1b[<0;6;3m");
}

#[test]
fn closing_asks_only_if_something_would_stop() {
    let mut window = Window::new();
    window.program.0.borrow_mut().is_busy = true;
    assert!(!window.terminal.close());
    window.check();
    window.click("Continua");
    assert!(!window.program.0.borrow().is_closed);
    assert!(!window.terminal.close());
    window.check();
    window.click("Chiudi");
    assert!(window.program.0.borrow().is_closed);
    assert!(window.terminal.is_finished());

    let mut window = Window::new();
    assert!(window.terminal.close());
}

#[test]
fn only_a_failure_stays_on_the_screen() {
    let mut window = Window::new();
    window.program.0.borrow_mut().ending = Some(Ending::Exited(0));
    window.update();
    assert!(window.terminal.is_finished());

    let mut window = Window::new();
    window.program.0.borrow_mut().ending = Some(Ending::Exited(3));
    window.show("errore grave");
    assert!(!window.terminal.is_finished());
    let text = "Il programma è finito con il codice 3.";
    assert!(window.has(Role::Text, text));
    window.press(ENTER, Modifiers::default());
    assert!(window.terminal.is_finished());
}

#[test]
fn the_title_says_first_which_application_it_is() {
    let mut window = Window::new();
    assert_eq!(window.terminal.title(), Some("Strumenti"));
    window.show("\x1b]2;Impostazioni di NOVA\x07");
    let title = window.terminal.title();
    assert_eq!(title, Some("Strumenti: Impostazioni di NOVA"));
}

#[test]
fn every_text_size_fits() {
    let mut window = Window::new();
    window.show("\x1b[1;4;31mrosso\x1b[0m 漢字 \x1b[7mscambiato\x1b[0m ┌─┐ e\u{301}\r\n");
    for size in [SIZE, rusty_terminal::MINIMUM] {
        window.resize(size);
    }
}
