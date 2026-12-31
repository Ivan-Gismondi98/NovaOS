//! Un testo trascinato da un campo: nello stesso, in un altro, in un'altra finestra, e da lì in questa.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, Cursor, EventKind, Load, Modifiers, Point as Place, Scale, Size,
};
use nova_ui::core::{
    Action, ButtonStyle, EditCommand, Layer, Length, Motion, Node, Rect, TextEdit, WidgetId,
};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, Cargo, ClipboardRequest, View};

const FIRST: WidgetId = WidgetId::new("primo");
const SECOND: WidgetId = WidgetId::new("secondo");
const SECRET: WidgetId = WidgetId::new("password");
const DONE: WidgetId = WidgetId::new("fatto");
const ROW: i32 = 60;
/// Dove si preme nel testo, in punti.
const INSIDE: i32 = 30;
const FAR: i32 = 380;
const ESCAPE: u16 = 0x29;

struct Form {
    fields: [TextEdit; 3],
}

impl Application for Form {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let row = |node: Node| node.height(Length::Fixed(ROW as f32));
        let [first, second, secret] = &self.fields;
        let page = Node::column([
            row(Node::field(FIRST, "Primo", "", first)),
            row(Node::field(SECOND, "Secondo", "", second)),
            row(Node::field(SECRET, "Password", "", secret)),
            row(Node::button(DONE, "Fatto", ButtonStyle::Secondary)),
        ]);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WidgetId::new("finestra"), "Prova", area, page)]
    }

    fn act(&mut self, action: Action) {
        let Action::Edit(id, command) = action else {
            return;
        };
        let index = [FIRST, SECOND, SECRET]
            .iter()
            .position(|field| *field == id);
        self.fields[index.unwrap()].apply(command);
    }
}

fn place(x: i32, row: i32) -> Place {
    Place {
        x: x * Place::UNIT,
        y: (row * ROW + ROW / 2) * Place::UNIT,
    }
}

struct Window {
    view: View,
    form: Form,
    time: Duration,
}

impl Window {
    fn open(first: &str) -> Self {
        let mut secret = TextEdit::secret();
        first
            .chars()
            .for_each(|letter| secret.apply(EditCommand::Insert(letter)));
        let mut window = Self {
            view: View::new(true).unwrap(),
            form: Form {
                fields: [
                    TextEdit::with_text(first),
                    TextEdit::with_text("nota: "),
                    secret,
                ],
            },
            time: Duration::ZERO,
        };
        window.send(EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(400, 300).unwrap(),
            scale: Scale::NORMAL,
        }));
        window.send(EventKind::Focused(true));
        window
    }

    fn send(&mut self, event: EventKind) {
        self.view.handle(&mut self.form, event);
        self.view.settle(&mut self.form);
    }

    fn move_to(&mut self, x: i32, row: i32) {
        self.send(EventKind::PointerMoved {
            position: place(x, row),
            time: self.time,
        });
    }

    fn press(&mut self, is_pressed: bool) {
        self.time += Duration::from_millis(50);
        self.send(EventKind::PointerButton {
            button: Button::Primary,
            is_pressed,
            time: self.time,
        });
    }

    /// Sceglie tutto il testo di un campo, e poi lo preme di nuovo.
    fn hold(&mut self, row: i32) {
        self.move_to(INSIDE, row);
        for _ in 0..3 {
            self.press(true);
            self.press(false);
        }
        self.time += Duration::from_secs(2);
        self.press(true);
    }

    fn texts(&self) -> [&str; 2] {
        [0, 1].map(|index| self.form.fields[index].text())
    }

    fn cargo(&self) -> Option<Cargo> {
        self.view.cargo(&self.form)
    }
}

#[test]
fn a_click_on_the_chosen_text_still_moves_the_caret() {
    let mut window = Window::open("uno due");
    window.hold(0);
    assert_eq!(window.form.fields[0].selected(), "uno due");
    window.move_to(INSIDE + 2, 0);
    assert_eq!(window.cargo(), None);
    window.press(false);
    let field = &window.form.fields[0];
    assert_eq!(field.selected(), "");
    assert!(!field.before_caret().is_empty() && field.before_caret() != field.text());
}

#[test]
fn the_text_moves_in_its_field_and_is_copied_into_another() {
    let mut window = Window::open("uno due");
    window.hold(0);
    window.move_to(FAR, 1);
    assert_eq!(window.cargo(), Some(Cargo::text()));
    assert_eq!(window.view.cursor(&window.form), Cursor::Arrow);
    window.move_to(FAR, 3);
    assert_eq!(window.view.cursor(&window.form), Cursor::Forbidden);
    window.move_to(FAR, 1);
    window.press(false);
    assert_eq!(window.texts(), ["uno due", "nota: uno due"]);
    assert_eq!(window.cargo(), None);

    // Una parola, che si sposta in fondo.
    let mut window = Window::open("uno due");
    window.move_to(INSIDE, 0);
    window.press(true);
    window.press(false);
    for motion in [
        EditCommand::Move(Motion::To(0)),
        EditCommand::Select(Motion::To(4)),
    ] {
        window.form.fields[0].apply(motion);
    }
    window.view.invalidate();
    window.time += Duration::from_secs(2);
    window.press(true);
    window.move_to(FAR, 0);
    window.press(false);
    assert_eq!(window.texts()[0], "dueuno ");

    // Rinunciando, o lasciandolo dove non si scrive, non cambia nulla.
    for gives_up in [true, false] {
        let mut window = Window::open("uno due");
        window.hold(0);
        window.move_to(FAR, 1);
        if gives_up {
            window.send(EventKind::Key {
                code: ESCAPE,
                is_pressed: true,
                is_repeated: false,
                modifiers: Modifiers::default(),
                time: window.time,
            });
            assert_eq!(window.cargo(), None);
        } else {
            window.move_to(FAR, 3);
        }
        window.press(false);
        assert_eq!(window.texts(), ["uno due", "nota: "]);
    }
}

#[test]
fn another_window_asks_for_the_text_only_after_the_drop() {
    let mut window = Window::open("uno due");
    window.hold(0);
    window.move_to(FAR, 1);
    window.send(EventKind::CargoOut(Some(Load::Text)));
    assert_eq!(window.view.take_clipboard_request(), None);
    window.send(EventKind::CargoWanted);
    let given = ClipboardRequest::Give("uno due".into());
    assert_eq!(window.view.take_clipboard_request(), Some(given));
    window.press(false);
    assert_eq!(window.texts(), ["uno due", "nota: "]);
    // Finito il trascinamento non c'è più nulla da consegnare.
    window.send(EventKind::CargoWanted);
    assert_eq!(window.view.take_clipboard_request(), None);

    // Una password non esce: spostandosi si sceglie e basta.
    window.hold(2);
    window.move_to(FAR, 1);
    assert_eq!(window.cargo(), None);
    window.send(EventKind::CargoWanted);
    assert_eq!(window.view.take_clipboard_request(), None);
}

#[test]
fn a_field_receives_the_text_of_another_program() {
    let mut window = Window::open("uno due");
    let over = |load, row| EventKind::CargoOver {
        load,
        position: place(FAR, row),
    };
    for (event, answer) in [
        (over(Load::Files, 1), None),
        (over(Load::Text, 3), None),
        (over(Load::Text, 1), Some(true)),
        (over(Load::Text, 0), None),
        (over(Load::Text, 3), Some(false)),
        (over(Load::Text, 1), Some(true)),
        (EventKind::CargoLeft, None),
        (over(Load::Text, 1), Some(true)),
    ] {
        window.send(event);
        assert_eq!(window.view.take_answer(), answer, "{event:?}");
    }
    window.send(EventKind::CargoLanded);
    let request = window.view.take_clipboard_request();
    assert_eq!(request, Some(ClipboardRequest::Receive));
    window.view.paste(&mut window.form, "da fuori\n");
    assert_eq!(window.texts(), ["uno due", "nota: da fuori"]);

    // Non è passato di qui.
    window.send(EventKind::CargoLeft);
    window.send(EventKind::CargoLanded);
    assert_eq!(window.view.take_clipboard_request(), None);
}
