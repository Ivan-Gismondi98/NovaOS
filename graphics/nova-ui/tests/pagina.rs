//! Una pagina disegnata da altri dentro una finestra: posto, pixel, puntatore, dita e tastiera.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::time::Duration;

use nova_display_protocol::{
    Button, Configuration, Cursor, EventKind, Modifiers, Phase, Point as Place, Scale, Size,
};
use nova_ui::core::{
    Action, Bitmap, ButtonStyle, Layer, Length, Node, Point, Rect, TextEdit, WidgetId,
};
use nova_ui::theme::ResolvedTheme;
use nova_ui::{Application, ClipboardRequest, PageEvent, Shortcut, View};

const PAGE: WidgetId = WidgetId::new("pagina");
const FIELD: WidgetId = WidgetId::new("indirizzo");
const RELOAD: WidgetId = WidgetId::new("ricarica");
const BAR: f32 = 41.0;
const LETTER_V: u16 = 0x19;
const CONTROL: Modifiers = Modifiers {
    shift: false,
    control: true,
    alt: false,
    system: false,
};

#[derive(Default)]
struct Browser {
    address: TextEdit,
    picture: Option<(Bitmap, f32)>,
    events: Vec<PageEvent>,
    actions: Vec<Action>,
    request: Option<ClipboardRequest>,
}

impl Application for Browser {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let (picture, scale) = self.picture.clone().unzip();
        let bar = Node::row([
            Node::button(RELOAD, "Ricarica", ButtonStyle::Secondary).width(Length::Fixed(100.0)),
            Node::field(FIELD, "Indirizzo", "", &self.address),
        ])
        .height(Length::Fixed(BAR));
        let page = Node::page(PAGE, "Pagina", picture, scale.unwrap_or(1.0));
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(
            WidgetId::new("finestra"),
            "Prova",
            area,
            Node::column([bar, page]),
        )]
    }

    fn act(&mut self, action: Action) {
        self.actions.push(action);
    }

    fn page(&mut self, event: PageEvent) {
        if let PageEvent::Key {
            key,
            is_pressed: true,
        } = event
            && key.code == LETTER_V
            && key.modifiers.control
        {
            self.request = Some(ClipboardRequest::Paste);
        }
        self.events.push(event);
    }

    fn page_cursor(&self) -> Cursor {
        Cursor::Hand
    }

    fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        self.request.take()
    }
}

fn open(app: &mut Browser, percent: u16) -> View {
    let mut view = View::new(true).unwrap();
    let configuration = Configuration {
        number: 1,
        size: Size::new(400, 300).unwrap(),
        scale: Scale::new(percent).unwrap(),
    };
    view.handle(app, EventKind::Configured(configuration));
    view.handle(app, EventKind::Focused(true));
    view.settle(app);
    view
}

fn place(x: i32, y: i32) -> Place {
    Place {
        x: x * Place::UNIT,
        y: y * Place::UNIT,
    }
}

fn moved(x: i32, y: i32) -> EventKind {
    EventKind::PointerMoved {
        position: place(x, y),
        time: Duration::ZERO,
    }
}

fn button(is_pressed: bool) -> EventKind {
    EventKind::PointerButton {
        button: Button::Primary,
        is_pressed,
        time: Duration::ZERO,
    }
}

fn finger(phase: Phase, x: i32, y: i32) -> EventKind {
    EventKind::Touch {
        finger: 1,
        phase,
        position: place(x, y),
    }
}

fn key(code: u16, is_pressed: bool, modifiers: Modifiers) -> EventKind {
    EventKind::Key {
        code,
        is_pressed,
        is_repeated: false,
        modifiers,
        time: Duration::ZERO,
    }
}

/// Eventi della pagina prodotti da questi, nell'ordine.
fn send(view: &mut View, app: &mut Browser, events: &[EventKind]) -> Vec<PageEvent> {
    app.events.clear();
    for event in events {
        view.handle(app, *event);
        view.settle(app);
    }
    std::mem::take(&mut app.events)
}

#[test]
fn a_window_without_its_picture_looks_the_same_when_it_changes() {
    let (mut view, mut app) = (View::new(true).unwrap(), Browser::default());
    let configuration = Configuration {
        number: 1,
        size: Size::new(400, 300).unwrap(),
        scale: Scale::new(100).unwrap(),
    };
    view.handle(&mut app, EventKind::Configured(configuration));
    view.draw(&app).unwrap();
    let pixels = |view: &View| view.image().unwrap().frame().to_vec();
    let first = pixels(&view);
    view.handle(&mut app, EventKind::MemoryLow);
    // Finché non cambia nulla non serve ridisegnare.
    assert_eq!(view.draw(&app).unwrap(), []);
    assert_eq!(pixels(&view), []);
    let position = Place {
        x: 30 * Place::UNIT,
        y: 20 * Place::UNIT,
    };
    let time = Duration::ZERO;
    view.handle(&mut app, EventKind::PointerMoved { position, time });
    let areas = view.draw(&app).unwrap();
    assert_eq!(areas.len(), 1);
    assert_eq!((areas[0].width, areas[0].height), (400, 300));
    view.handle(&mut app, EventKind::PointerLeft);
    view.draw(&app).unwrap();
    assert!(pixels(&view) == first, "immagine diversa");
}

#[test]
fn the_picture_is_shown_pixel_by_pixel() {
    for percent in [100, 125, 150, 200] {
        let mut app = Browser::default();
        let mut view = open(&mut app, percent);
        let [
            PageEvent::Resized {
                width,
                height,
                scale,
            },
        ] = app.events[..]
        else {
            panic!("{:?}", app.events);
        };
        assert_eq!(scale, f32::from(percent) / 100.0);
        let whole = |points: f32| (points * scale).round() as u32;
        assert_eq!((width, height), (whole(400.0), whole(300.0) - whole(BAR)));
        let noise = (0..width * height)
            .flat_map(|index| {
                let [red, green, blue, _] = index.wrapping_mul(0x9e37_79b9).to_le_bytes();
                [red, green, blue, 255]
            })
            .collect();
        let bitmap = Bitmap::new(width as u16, height as u16, noise).unwrap();
        app.picture = Some((bitmap.clone(), scale));
        view.invalidate();
        view.draw(&app).unwrap();
        let shown = view.image().unwrap().frame();
        let from = shown.len() - bitmap.pixels().len();
        assert!(shown[from..] == *bitmap.pixels(), "al {percent}%");
    }
}

#[test]
fn the_pointer_belongs_to_the_page_while_pressed() {
    let mut app = Browser::default();
    let mut view = open(&mut app, 200);
    let at = |x, y| Point { x, y };
    let start = at(20.0, 18.0);
    let events = send(&mut view, &mut app, &[moved(10, 50), button(true)]);
    let pressed = PageEvent::Pressed(Button::Primary, start);
    assert_eq!(
        events,
        [PageEvent::Moved(start), pressed, PageEvent::Focused(true)]
    );
    assert_eq!(view.cursor(&app), Cursor::Hand);
    // Sopra al pulsante della barra, che non deve accorgersene.
    let out = at(20.0, -62.0);
    let events = send(&mut view, &mut app, &[moved(10, 10), button(false)]);
    let released = PageEvent::Released(Button::Primary, out);
    assert_eq!(events, [PageEvent::Moved(out), released]);
    assert_eq!(app.actions, []);
    let events = send(&mut view, &mut app, &[moved(11, 10), button(true)]);
    assert_eq!(events, [PageEvent::Left, PageEvent::Focused(false)]);
    send(&mut view, &mut app, &[button(false)]);
    assert_eq!(app.actions, [Action::Activate(RELOAD)]);
    // Uscire dalla finestra annulla ciò che era premuto.
    send(&mut view, &mut app, &[moved(10, 50), button(true)]);
    let events = send(&mut view, &mut app, &[EventKind::PointerLeft]);
    let released = PageEvent::Released(Button::Primary, start);
    assert_eq!(events, [released, PageEvent::Left]);
}

#[test]
fn a_finger_taps_and_scrolls() {
    let mut app = Browser::default();
    let mut view = open(&mut app, 100);
    let tap = [finger(Phase::Down, 30, 61), finger(Phase::Up, 31, 61)];
    let events = send(&mut view, &mut app, &tap);
    let at = Point { x: 31.0, y: 20.0 };
    assert_eq!(
        events,
        [
            PageEvent::Focused(true),
            PageEvent::Moved(at),
            PageEvent::Pressed(Button::Primary, at),
            PageEvent::Released(Button::Primary, at),
            PageEvent::Left,
        ]
    );
    let swipe = [
        finger(Phase::Down, 30, 200),
        finger(Phase::Moved, 30, 170),
        finger(Phase::Up, 30, 170),
    ];
    let scrolled = PageEvent::Scrolled {
        at: Point { x: 30.0, y: 159.0 },
        amount: Point { x: 0.0, y: 30.0 },
    };
    assert_eq!(send(&mut view, &mut app, &swipe), [scrolled]);
}

#[test]
fn the_keyboard_goes_where_the_focus_is() {
    const TAB: u16 = 0x2b;

    let mut app = Browser::default();
    let mut view = open(&mut app, 100);
    let none = Modifiers::default();
    // Nella barra scrive nel campo.
    let click = [moved(200, 20), button(true), button(false)];
    send(&mut view, &mut app, &click);
    assert_eq!(send(&mut view, &mut app, &[EventKind::Text('a')]), []);
    assert!(matches!(app.actions[..], [Action::Edit(FIELD, _), ..]));
    // Nella pagina arriva tutto, anche il tasto che altrove sposta il focus.
    let click = [moved(200, 100), button(true), button(false)];
    send(&mut view, &mut app, &click);
    let keys = [
        key(TAB, true, none),
        key(TAB, false, none),
        EventKind::Text('b'),
    ];
    let tab = Shortcut {
        code: TAB,
        modifiers: none,
    };
    assert_eq!(
        send(&mut view, &mut app, &keys),
        [
            PageEvent::Key {
                key: tab,
                is_pressed: true
            },
            PageEvent::Key {
                key: tab,
                is_pressed: false
            },
            PageEvent::Text('b'),
        ]
    );
    // Gli appunti arrivano solo se li chiede l'applicazione.
    view.paste(&mut app, "non chiesto");
    send(&mut view, &mut app, &[key(LETTER_V, true, CONTROL)]);
    assert_eq!(view.take_clipboard_request(), Some(ClipboardRequest::Paste));
    view.paste(&mut app, "due\nrighe");
    assert_eq!(app.events, [PageEvent::Pasted("due\nrighe".into())]);
    let events = send(&mut view, &mut app, &[EventKind::Focused(false)]);
    assert_eq!(events, [PageEvent::Focused(false)]);
}
