#![cfg(test)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

extern crate std;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::control::{Program as Access, Rights};
use nova_display_protocol::{
    Appearance, Button, Cargo, Configuration, Cursor, Damage, Denial, Desktops, Destination,
    EventKind, Image, Images, KeyboardLayout, Layout, Load, MAX_EVENTS, Margins, Message,
    Modifiers, Motion, News, Notification, Operation, Panel, Phase, Place, Point, Pointing,
    Previews, Refusal, Request, Scale, Shortcut, Size, Slot, Speech, ThemeName, Title, TitleImage,
    WindowId,
};

use crate::*;

const STYLE: Style = Style {
    title_height: 40,
    button_width: 30,
    button_margin: 5,
    has_buttons_on_right: false,
    grip: 6,
};
const LEFT: Bounds = Bounds::new(0, 0, 1920, 1080);
const RIGHT: Bounds = Bounds::new(1920, 0, 1280, 720);
const NOW: Duration = Duration::from_secs(1);

fn scale(percent: u16) -> Scale {
    Scale::new(percent).unwrap()
}

fn size(width: u32, height: u32) -> Size {
    Size::new(width, height).unwrap()
}

fn at(x: i32, y: i32) -> Point {
    Point {
        x: x * Point::UNIT,
        y: y * Point::UNIT,
    }
}

fn manager() -> WindowManager {
    WindowManager::new(
        STYLE,
        vec![
            Screen {
                area: LEFT,
                scale: scale(100),
            },
            Screen {
                area: RIGHT,
                scale: scale(200),
            },
        ],
    )
}

/// Programma che rispetta il protocollo.
struct Program {
    client: ClientId,
    received: Vec<(WindowId, EventKind)>,
}

impl Program {
    fn with(manager: &mut WindowManager, name: &str, can_capture: bool, can_paste: bool) -> Self {
        let rights = Rights {
            can_capture,
            can_paste,
            ..Rights::default()
        };
        let access = Access {
            rights,
            ..Access::new(name)
        };
        Self {
            client: manager.connect(access).unwrap(),
            received: Vec::new(),
        }
    }

    fn new(manager: &mut WindowManager) -> Self {
        Self {
            client: manager.connect(Access::new("Prova")).unwrap(),
            received: Vec::new(),
        }
    }

    fn key(&self, window: u32) -> WindowKey {
        WindowKey {
            client: self.client,
            window: WindowId(window),
        }
    }

    fn read(&mut self, manager: &mut WindowManager) {
        loop {
            let events = manager.events(self.client);
            if events.is_empty() {
                break;
            }
            manager.sent(self.client, events.len());
            self.received
                .extend(events.iter().map(|event| (event.window, event.kind)));
        }
    }

    /// Gli eventi di una finestra dall'ultima chiamata.
    fn take(&mut self, manager: &mut WindowManager, window: u32) -> Vec<EventKind> {
        self.read(manager);
        let (taken, rest) = core::mem::take(&mut self.received)
            .into_iter()
            .partition::<Vec<_>, _>(|(id, _)| *id == WindowId(window));
        self.received = rest;
        taken.into_iter().map(|(_, kind)| kind).collect()
    }

    fn open(&self, manager: &mut WindowManager, window: u32) {
        let request = Request::Open {
            window: WindowId(window),
            size: size(600, 400),
            minimum: size(200, 100),
            title: Title::new("Prova"),
        };
        assert_eq!(manager.request(self.client, &request), Ok(()));
    }

    /// Risponde all'ultima configurazione con una memoria e la prima immagine.
    fn draw(&mut self, manager: &mut WindowManager, window: u32) -> (Configuration, MemoryId) {
        let configuration = self
            .take(manager, window)
            .into_iter()
            .rev()
            .find_map(|kind| match kind {
                EventKind::Configured(configuration) => Some(configuration),
                _ => None,
            })
            .expect("nessuna configurazione");
        let layout = Layout::new(configuration.size.scaled(configuration.scale).unwrap());
        let memory = manager
            .attach(
                self.client,
                WindowId(window),
                configuration.number,
                layout.length(),
            )
            .unwrap()
            .unwrap();
        self.present(manager, window, Image::First).unwrap();
        (configuration, memory)
    }

    fn present(
        &self,
        manager: &mut WindowManager,
        window: u32,
        image: Image,
    ) -> Result<(), Violation> {
        let damage = Damage::new(&[], size(1, 1));
        manager.request(
            self.client,
            &Request::Present(WindowId(window), image, damage),
        )
    }

    /// Finestra visibile, senza eventi in attesa.
    fn show(&mut self, manager: &mut WindowManager, window: u32) -> Bounds {
        self.open(manager, window);
        self.draw(manager, window);
        manager.compose(NOW);
        manager.shown(NOW);
        self.read(manager);
        self.received.clear();
        manager.window(self.key(window)).unwrap().content_bounds()
    }
}

fn click(manager: &mut WindowManager, point: Point) {
    manager.pointer_moved(point, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_button(Button::Primary, false, NOW);
}

fn drag(manager: &mut WindowManager, from: (i32, i32), to: (i32, i32)) {
    manager.pointer_moved(at(from.0, from.1), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_moved(at(to.0, to.1), NOW);
    manager.pointer_button(Button::Primary, false, NOW);
}

#[test]
fn a_window_appears_with_its_first_image() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.open(&mut manager, 1);
    assert_eq!(manager.windows().count(), 0);
    let (configuration, memory) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(600, 400));
    assert_eq!(manager.windows().count(), 0);

    let changed = manager.compose(NOW);
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].areas[0].size, size(600, 400));
    let window = manager.windows().next().unwrap();
    assert_eq!(window.title(), "Prova");
    assert_eq!(window.content().unwrap().memory, memory);
    assert_eq!(window.content_bounds(), Bounds::new(660, 360, 600, 400));
    assert_eq!(window.bounds(STYLE), Bounds::new(660, 320, 600, 440));
    assert_eq!(manager.focused(), Some(program.key(1)));

    manager.shown(NOW);
    manager.shown(NOW);
    assert_eq!(
        program.take(&mut manager, 1),
        [EventKind::Focused(true), EventKind::Shown(NOW)]
    );
    assert_eq!(manager.compose(NOW), []);
}

#[test]
fn images_return_when_they_are_replaced() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.show(&mut manager, 1);
    // La prima è visibile.
    let copy = program.present(&mut manager, 1, Image::First);
    assert_eq!(copy, Err(Violation));

    assert_eq!(program.present(&mut manager, 1, Image::Second), Ok(()));
    assert_eq!(program.take(&mut manager, 1), []);
    manager.compose(NOW);
    assert_eq!(
        program.take(&mut manager, 1),
        [EventKind::Released {
            image: Image::First,
            configuration: 1
        }]
    );
}

#[test]
fn a_new_memory_keeps_the_old_image_until_it_is_drawn() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.open(&mut manager, 1);
    let (_, old) = program.draw(&mut manager, 1);
    manager.compose(NOW);
    manager
        .request(
            program.client,
            &Request::Resize(WindowId(1), size(700, 500)),
        )
        .unwrap();
    let (configuration, new) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(700, 500));
    assert!(manager.is_used(old) && manager.is_used(new));
    let window = manager.window(program.key(1)).unwrap();
    assert_eq!(window.content_bounds().width, 600);

    manager.compose(NOW);
    assert!(!manager.is_used(old) && manager.is_used(new));
    let window = manager.window(program.key(1)).unwrap();
    assert_eq!(window.content_bounds().width, 700);
    // La memoria sostituita non serve più: le sue immagini non tornano.
    let events = program.take(&mut manager, 1);
    assert!(
        !events
            .iter()
            .any(|kind| matches!(kind, EventKind::Released { .. }))
    );

    manager
        .request(program.client, &Request::Close(WindowId(1)))
        .unwrap();
    assert!(!manager.is_used(new));
}

#[test]
fn wrong_requests_are_violations() {
    let mut manager = manager();
    let program = Program::new(&mut manager);
    program.open(&mut manager, 1);
    let duplicate = Request::Open {
        window: WindowId(1),
        size: size(1, 1),
        minimum: size(1, 1),
        title: Title::new(""),
    };
    let client = program.client;
    assert_eq!(manager.request(client, &duplicate), Err(Violation));
    // Senza memoria.
    let early = program.present(&mut manager, 1, Image::First);
    assert_eq!(early, Err(Violation));
    let length = Layout::new(size(600, 400)).length();
    let mut attach = |number, length| manager.attach(client, WindowId(1), number, length);
    assert_eq!(attach(2, length), Err(Violation));
    assert_eq!(attach(1, length - 1), Err(Violation));
    assert!(attach(1, length).unwrap().is_some());
    assert_eq!(attach(1, length), Err(Violation));
    // Finestre inesistenti: forse sono state rifiutate, quindi nessun effetto.
    assert_eq!(manager.attach(client, WindowId(9), 1, length), Ok(None));
    assert_eq!(program.present(&mut manager, 9, Image::First), Ok(()));
}

#[test]
fn a_program_reaches_only_its_own_windows() {
    let mut manager = manager();
    let mut first = Program::new(&mut manager);
    let mut second = Program::new(&mut manager);
    first.show(&mut manager, 1);
    // Lo stesso numero indica una finestra diversa.
    manager
        .request(second.client, &Request::Close(WindowId(1)))
        .unwrap();
    manager
        .request(
            second.client,
            &Request::SetTitle(WindowId(1), Title::new("Falso")),
        )
        .unwrap();
    assert_eq!(manager.windows().next().unwrap().title(), "Prova");

    second.show(&mut manager, 1);
    first.take(&mut manager, 1);
    manager.key(4, true, false, Modifiers::default(), NOW);
    manager.text('a');
    manager.disconnect(second.client);
    assert_eq!(manager.windows().count(), 1);
    // Riceve il focus, ma nulla di ciò che è stato scritto altrove, neanche il rilascio del tasto.
    manager.key(4, false, false, Modifiers::default(), NOW);
    assert_eq!(first.take(&mut manager, 1), [EventKind::Focused(true)]);
}

#[test]
fn the_number_of_windows_is_limited() {
    let mut manager = manager();
    let mut programs: Vec<_> = (0..3).map(|_| Program::new(&mut manager)).collect();
    for program in &programs {
        for window in 0..33 {
            program.open(&mut manager, window);
        }
    }
    let refused = |program: &mut Program, manager: &mut WindowManager| {
        program.read(manager);
        program
            .received
            .iter()
            .filter(|(_, kind)| *kind == EventKind::Refused(Refusal::Full))
            .count()
    };
    assert_eq!(refused(&mut programs[0], &mut manager), 1);
    assert_eq!(refused(&mut programs[2], &mut manager), 33);
    let rest = (0..MAX_CLIENTS)
        .filter_map(|_| manager.connect(Access::new("")))
        .count();
    assert_eq!(rest, MAX_CLIENTS - 3);
}

#[test]
fn a_click_raises_the_window_and_gives_it_the_keyboard() {
    let mut manager = manager();
    let mut first = Program::new(&mut manager);
    let mut second = Program::new(&mut manager);
    let below = first.show(&mut manager, 1);
    let above = second.show(&mut manager, 1);
    first.take(&mut manager, 1);
    assert_eq!((above.x, above.y), (below.x + 32, below.y + 32));
    assert_eq!(manager.focused(), Some(second.key(1)));

    // Dove si sovrappongono riceve il clic solo quella davanti.
    click(&mut manager, at(above.x + 10, above.y + 5));
    assert_eq!(first.take(&mut manager, 1), []);
    let button = |is_pressed| EventKind::PointerButton {
        button: Button::Primary,
        is_pressed,
        time: NOW,
    };
    let moved = |x, y| EventKind::PointerMoved {
        position: at(x, y),
        time: NOW,
    };
    assert_eq!(
        second.take(&mut manager, 1),
        [moved(10, 5), button(true), button(false), moved(10, 5)]
    );

    click(&mut manager, at(below.x + 3, below.y + 4));
    assert_eq!(manager.focused(), Some(first.key(1)));
    assert_eq!(
        second.take(&mut manager, 1),
        [EventKind::PointerLeft, EventKind::Focused(false)]
    );
    assert_eq!(
        first.take(&mut manager, 1),
        [
            moved(3, 4),
            EventKind::Focused(true),
            moved(3, 4),
            button(true),
            button(false),
            moved(3, 4)
        ]
    );
}

#[test]
fn a_drag_inside_a_window_continues_outside() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let mut other = Program::new(&mut manager);
    let bounds = other.show(&mut manager, 1);
    program.show(&mut manager, 1);
    let bounds = Bounds::new(bounds.x + 32, bounds.y + 32, bounds.width, bounds.height);
    manager.pointer_moved(at(bounds.x + 1, bounds.y + 1), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    program.take(&mut manager, 1);
    other.take(&mut manager, 1);
    manager.pointer_moved(at(bounds.x - 20, bounds.y - 10), NOW);
    let outside = EventKind::PointerMoved {
        position: at(-20, -10),
        time: NOW,
    };
    assert_eq!(program.take(&mut manager, 1), [outside]);
    manager.pointer_button(Button::Primary, false, NOW);
    let events = program.take(&mut manager, 1);
    assert_eq!(events.last(), Some(&EventKind::PointerLeft));
    // Solo ora il puntatore appartiene all'altra.
    assert!(matches!(
        other.take(&mut manager, 1)[..],
        [EventKind::PointerMoved { .. }]
    ));
}

#[test]
fn windows_move_but_stay_reachable() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let bounds = |manager: &WindowManager| manager.windows().next().unwrap().content_bounds();
    let title = (start.x + 100, start.y - 20);
    drag(&mut manager, title, (title.0 - 50, title.1 + 30));
    assert_eq!(
        bounds(&manager),
        Bounds::new(start.x - 50, start.y + 30, 600, 400)
    );
    // Alla fine il puntatore è ancora sulla barra: il programma non riceve nulla.
    assert_eq!(program.take(&mut manager, 1), []);

    let title = (bounds(&manager).x + 590, bounds(&manager).y - 20);
    drag(&mut manager, title, (10, 10));
    assert_eq!(bounds(&manager), Bounds::new(48 - 600, 40, 600, 400));
    let title = (10, 20);
    drag(&mut manager, title, (900, 1070));
    assert_eq!(bounds(&manager).y, 1080);
}

#[test]
fn a_window_adapts_to_the_scale_of_its_screen() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let title = (start.x + 100, start.y - 20);
    drag(&mut manager, title, (title.0 + 1400, title.1));
    let (configuration, _) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(600, 400));
    assert_eq!(configuration.scale, scale(200));
    manager.compose(NOW);
    let content = manager.windows().next().unwrap().content().unwrap();
    assert_eq!(content.layout.size(), size(1200, 800));

    // Lo schermo viene scollegato: la finestra torna su quello rimasto, tutta visibile.
    manager.set_screens(vec![Screen {
        area: LEFT,
        scale: scale(100),
    }]);
    let bounds = manager.windows().next().unwrap().content_bounds();
    assert_eq!(bounds.x, 1920 - 600);
    assert_eq!(program.draw(&mut manager, 1).0.scale, scale(100));
    // Senza schermi non succede nulla.
    manager.set_screens(Vec::new());
    drag(&mut manager, (bounds.x + 5, bounds.y - 5), (0, 0));
}

#[test]
fn windows_opened_without_a_screen_find_their_place_later() {
    let screens = || {
        vec![Screen {
            area: LEFT,
            scale: scale(100),
        }]
    };
    let places = |has_screen: bool| {
        let mut manager =
            WindowManager::new(STYLE, if has_screen { screens() } else { Vec::new() });
        let mut program = Program::new(&mut manager);
        program.show(&mut manager, 1);
        program.show(&mut manager, 2);
        manager.set_screens(screens());
        let mut bounds: Vec<_> = manager
            .windows()
            .map(|window| window.content_bounds())
            .collect();
        // Le finestre già aperte non si spostano più.
        manager.set_screens(Vec::new());
        manager.set_screens(screens());
        bounds.extend(manager.windows().map(|window| window.content_bounds()));
        bounds
    };
    let bounds = places(false);
    assert_eq!(bounds, places(true));
    assert_ne!(bounds[0], bounds[1]);
}

#[test]
fn windows_opened_together_do_not_cover_each_other() {
    let mut manager = manager();
    let program = Program::new(&mut manager);
    program.open(&mut manager, 1);
    program.open(&mut manager, 2);
    let place = |window| manager.window(program.key(window)).unwrap().target;
    assert_ne!(place(1), place(2));
}

/// Quando il servizio grafico riparte, le applicazioni possono tornare prima della scrivania.
#[test]
fn windows_opened_before_the_desktop_find_the_same_place() {
    let places = |is_desktop_first: bool, is_moved: bool| {
        let mut manager = manager();
        let mut desktop = Program::desktop(&mut manager);
        let mut program = Program::new(&mut manager);
        if is_desktop_first {
            desktop.show_desktop(&mut manager);
        }
        program.show(&mut manager, 1);
        program.show(&mut manager, 2);
        if is_moved {
            let window = manager.window(program.key(2)).unwrap().content_bounds();
            drag(
                &mut manager,
                (window.x + 205, window.y - 5),
                (window.x + 305, window.y + 95),
            );
        }
        if !is_desktop_first {
            desktop.show_desktop(&mut manager);
        }
        [1, 2].map(|window| {
            let window = manager.window(program.key(window)).unwrap();
            window.target
        })
    };
    let expected = places(true, false);
    assert_eq!(places(false, false), expected);
    // Una finestra che l'utente ha spostato resta dove l'ha messa.
    let moved = places(false, true);
    assert_eq!(moved[0], expected[0]);
    assert_ne!(moved[1], expected[1]);
}

#[test]
fn resizing_waits_for_the_program_and_holds_the_other_side() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let corner = (start.x - 2, start.y + start.height + 2);
    manager.pointer_moved(at(corner.0, corner.1), NOW);
    assert_eq!(manager.cursor(), Cursor::ResizeRising);
    manager.pointer_button(Button::Primary, true, NOW);
    for step in 1..=50 {
        manager.pointer_moved(at(corner.0 - step, corner.1 + 2 * step), NOW);
    }
    // Una sola configurazione, finché il programma non risponde.
    let (configuration, _) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(601, 402));
    let bounds = |manager: &WindowManager| manager.windows().next().unwrap().content_bounds();
    assert_eq!(bounds(&manager), start);
    manager.compose(NOW);
    assert_eq!(
        bounds(&manager),
        Bounds::new(start.x - 1, start.y, 601, 402)
    );
    let (configuration, _) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(650, 500));
    manager.compose(NOW);
    assert_eq!(
        bounds(&manager),
        Bounds::new(start.x - 50, start.y, 650, 500)
    );

    // Sotto il minimo il lato opposto non si sposta.
    manager.pointer_moved(at(corner.0 + 3000, corner.1 - 3000), NOW);
    let (configuration, _) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(200, 100));
    manager.compose(NOW);
    assert_eq!(bounds(&manager).right(), start.right());
    assert_eq!(bounds(&manager).y, start.y);
}

#[test]
fn the_title_bar_cannot_leave_the_screen_while_resizing() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let top = (start.x + 300, start.y - 40 - 2);
    drag(&mut manager, top, (top.0, -4000));
    let (configuration, _) = program.draw(&mut manager, 1);
    manager.compose(NOW);
    let bounds = manager.windows().next().unwrap().content_bounds();
    assert_eq!(bounds.y, 40);
    assert_eq!(bounds.bottom(), start.bottom());
    assert_eq!(configuration.size.width(), 600);
}

#[test]
fn a_maximized_window_fills_the_screen_and_returns() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    manager.pointer_moved(at(start.x + 80, start.y - 20), NOW);
    manager.toggle_maximized(program.key(1));
    assert_eq!(program.draw(&mut manager, 1).0.size, size(1920, 1040));
    manager.compose(NOW);
    let window = manager.windows().next().unwrap();
    assert!(window.is_maximized());
    assert_eq!(window.bounds(STYLE), LEFT);

    // Un piccolo movimento non la stacca, uno più grande sì, e il puntatore resta sulla barra.
    drag(&mut manager, (960, 10), (963, 12));
    assert!(manager.windows().next().unwrap().is_maximized());
    manager.cancel_pointer(NOW); // Dimentica il clic, che altrimenti sarebbe il primo di due.
    drag(&mut manager, (960, 10), (960, 110));
    let (configuration, _) = program.draw(&mut manager, 1);
    assert_eq!(configuration.size, size(600, 400));
    manager.compose(NOW);
    let window = manager.windows().next().unwrap();
    assert!(!window.is_maximized());
    assert_eq!(window.part_at(STYLE, at(960, 110)), Some(Part::Title));

    manager.toggle_maximized(program.key(1));
    manager.toggle_maximized(program.key(1));
    assert!(!manager.windows().next().unwrap().is_maximized());
}

#[test]
fn a_minimized_window_disappears_until_it_is_called_back() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let first = program.show_key(&mut manager, 1);
    let second = program.show_key(&mut manager, 2);
    news(&mut manager, desktop.client);
    let minimized = |all: &[News]| {
        all.iter()
            .filter_map(|news| match news {
                News::Open(window) => Some((window.number, window.is_minimized)),
                _ => None,
            })
            .filter(|(_, is_minimized)| *is_minimized)
            .count()
    };

    // Il secondo pulsante. La tastiera passa all'altra finestra.
    let bounds = manager.window(second).unwrap().content_bounds();
    let button = at(bounds.x + 50, bounds.y - 20);
    assert_eq!(
        manager.window(second).unwrap().part_at(STYLE, button),
        Some(Part::Minimize)
    );
    click(&mut manager, button);
    assert!(manager.window(second).unwrap().is_minimized());
    assert_eq!(manager.focused(), Some(first));
    assert!(manager.windows().all(|window| window.key() != second));
    let inside = at(bounds.x + 10, bounds.y + 10);
    assert!(manager.hit(inside).is_none_or(|(key, _)| key != second));
    assert_eq!(minimized(&news(&mut manager, desktop.client)), 1);

    // Tra le visibili ce n'è una sola: Alt+Tab non richiama quella nascosta.
    manager.focus_next();
    assert_eq!(manager.focused(), Some(first));

    // Quando non se ne vede nessuna, torna l'ultima usata, dov'era.
    manager.minimize(first);
    assert_eq!(manager.focused(), None);
    manager.focus_next();
    assert_eq!(manager.focused(), Some(first));
    manager.reveal(second);
    assert_eq!(manager.focused(), Some(second));
    assert_eq!(manager.window(second).unwrap().content_bounds(), bounds);
    assert_eq!(minimized(&news(&mut manager, desktop.client)), 0);

    // La scrivania non si riduce a icona.
    manager.minimize(desktop.key(DOCK));
    assert!(!manager.window(desktop.key(DOCK)).unwrap().is_minimized());
}

#[test]
fn a_button_acts_only_when_released_over_it() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let close = (start.x + 10, start.y - 10);
    drag(&mut manager, close, (close.0 + 300, close.1));
    assert_eq!(program.take(&mut manager, 1), []);
    click(&mut manager, at(close.0, close.1));
    assert_eq!(
        program.take(&mut manager, 1),
        [EventKind::CloseRequested, EventKind::Ping]
    );
    // Il programma può non chiuderla.
    assert_eq!(manager.windows().count(), 1);
}

#[test]
fn a_window_that_does_not_respond_can_be_closed() {
    let mut manager = manager();
    let mut stuck = Program::new(&mut manager);
    let mut other = Program::new(&mut manager);
    other.show(&mut manager, 1);
    stuck.show(&mut manager, 1);
    let key = stuck.key(1);
    for second in [1, 2, 5] {
        manager.close_requested(key, Duration::from_secs(second));
    }
    assert_eq!(manager.events(stuck.client).len(), 2);
    assert!(manager.is_responding(stuck.client, Duration::from_secs(5)));
    assert_eq!(manager.windows().count(), 2);

    // Se risponde, la richiesta successiva è una richiesta normale.
    manager.request(stuck.client, &Request::Pong).unwrap();
    manager.close_requested(key, Duration::from_secs(10));
    assert_eq!(manager.windows().count(), 2);

    let late = Duration::from_secs(15);
    assert!(!manager.is_responding(stuck.client, late));
    manager.close_requested(key, late);
    assert_eq!(manager.windows().count(), 1);
    assert_eq!(manager.take_disconnected(), [stuck.client]);
    assert_eq!(manager.take_disconnected(), []);
    assert_eq!(manager.focused(), Some(other.key(1)));
}

#[test]
fn a_program_that_does_not_read_loses_only_its_input() {
    let mut manager = manager();
    let mut slow = Program::new(&mut manager);
    let mut other = Program::new(&mut manager);
    other.show(&mut manager, 1);
    let bounds = slow.show(&mut manager, 1);
    manager.pointer_moved(at(bounds.x + 5, bounds.y + 5), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    // Molti movimenti occupano un solo posto.
    for x in 0..10_000 {
        manager.pointer_moved(at(bounds.x + x % 500, bounds.y + 5), NOW);
    }
    for _ in 0..10_000 {
        manager.key(4, true, true, Modifiers::default(), NOW);
    }
    let mut waiting = 0;
    let mut kinds = Vec::new();
    while !manager.events(slow.client).is_empty() && waiting < MAX_WAITING {
        let events = manager.events(slow.client);
        assert!(events.len() <= MAX_EVENTS);
        manager.sent(slow.client, events.len());
        waiting += events.len();
        kinds.extend(events.iter().map(|event| event.kind));
    }
    assert_eq!(waiting, MAX_WAITING);
    // Dopo il recupero sa di non avere più nulla di premuto e di avere ancora il focus.
    assert_eq!(
        slow.take(&mut manager, 1),
        [
            EventKind::PointerLeft,
            EventKind::Focused(false),
            EventKind::Focused(true),
            // E che non gli passa più nulla sopra.
            EventKind::CargoLeft,
        ]
    );
    manager.text('è');
    assert_eq!(slow.take(&mut manager, 1), [EventKind::Text('è')]);
    let lost = [EventKind::Focused(false)];
    assert_eq!(other.take(&mut manager, 1), lost);
}

#[test]
fn a_program_that_only_asks_is_stopped() {
    let mut manager = manager();
    let program = Program::new(&mut manager);
    let mut requests = 0;
    let result = loop {
        let open = Request::Open {
            window: WindowId(1),
            size: size(10, 10),
            minimum: size(1, 1),
            title: Title::new(""),
        };
        let opened = manager.request(program.client, &open);
        let closed = manager.request(program.client, &Request::Close(WindowId(1)));
        requests += 1;
        if opened.is_err() || closed.is_err() {
            break Err(Violation);
        }
        if requests == 10_000 {
            break Ok(());
        }
    };
    assert_eq!(result, Err(Violation));
}

#[test]
fn a_new_window_does_not_steal_the_keyboard() {
    let mut manager = manager();
    let mut writing = Program::new(&mut manager);
    let mut other = Program::new(&mut manager);
    other.show(&mut manager, 1);
    writing.show(&mut manager, 1);
    other.show(&mut manager, 2);
    assert_eq!(manager.focused(), Some(writing.key(1)));
    let order: Vec<_> = manager.windows().map(Window::key).collect();
    assert_eq!(order, [other.key(1), other.key(2), writing.key(1)]);
    // Il programma in uso può aprirne altre.
    writing.show(&mut manager, 2);
    assert_eq!(manager.focused(), Some(writing.key(2)));
}

#[test]
fn everything_can_be_done_with_the_keyboard() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    for window in 1..=3 {
        program.show(&mut manager, window);
    }
    let mut visited = Vec::new();
    for _ in 0..3 {
        manager.focus_next();
        visited.push(manager.focused().unwrap().window.0);
    }
    assert_eq!(visited, [1, 2, 3]);

    let key = program.key(3);
    let start = manager.window(key).unwrap().content_bounds();
    manager.move_by(key, 10, -20);
    manager.resize_by(key, 30, 40);
    assert_eq!(program.draw(&mut manager, 3).0.size, size(630, 440));
    manager.compose(NOW);
    assert_eq!(
        manager.window(key).unwrap().content_bounds(),
        Bounds::new(start.x + 10, start.y - 20, 630, 440)
    );
}

#[test]
fn touches_follow_the_first_finger() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let bounds = program.show(&mut manager, 1);
    let touch = |finger, phase, x, y| EventKind::Touch {
        finger,
        phase,
        position: at(x, y),
    };
    manager.touch(7, Phase::Down, at(bounds.x + 10, bounds.y + 10));
    manager.touch_frame(NOW);
    // Il secondo dito è fuori, ma il gesto è della finestra.
    manager.touch(8, Phase::Down, at(bounds.x - 100, bounds.y));
    manager.touch(7, Phase::Up, at(bounds.x + 10, bounds.y + 10));
    manager.touch_frame(NOW);
    assert_eq!(
        program.take(&mut manager, 1),
        [
            touch(7, Phase::Down, 10, 10),
            EventKind::TouchFrame(NOW),
            touch(8, Phase::Down, -100, 0),
            touch(7, Phase::Up, 10, 10),
            EventKind::TouchFrame(NOW),
        ]
    );
    // Il sistema riconosce un proprio gesto: il programma non ne vede il seguito.
    manager.cancel_touch(NOW);
    manager.touch(8, Phase::Moved, at(0, 0));
    manager.touch(8, Phase::Up, at(0, 0));
    manager.touch_frame(NOW);
    assert_eq!(
        program.take(&mut manager, 1),
        [
            touch(8, Phase::Cancelled, -100, 0),
            EventKind::TouchFrame(NOW)
        ]
    );

    manager.touch(1, Phase::Down, at(bounds.x + 210, bounds.y - 10));
    manager.touch(1, Phase::Moved, at(bounds.x + 260, bounds.y + 10));
    manager.touch(1, Phase::Up, at(bounds.x + 260, bounds.y + 10));
    manager.touch_frame(NOW);
    let moved = manager.windows().next().unwrap().content_bounds();
    assert_eq!((moved.x, moved.y), (bounds.x + 50, bounds.y + 20));
    let close = at(moved.x + 5, moved.y - 5);
    manager.touch(1, Phase::Down, close);
    manager.touch(1, Phase::Cancelled, close);
    assert_eq!(program.take(&mut manager, 1), []);
    manager.touch(1, Phase::Down, close);
    manager.touch(1, Phase::Up, close);
    assert_eq!(program.take(&mut manager, 1)[0], EventKind::CloseRequested);
}

#[test]
fn closing_during_a_drag_is_harmless() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let mut other = Program::new(&mut manager);
    other.show(&mut manager, 1);
    let bounds = program.show(&mut manager, 1);
    other.take(&mut manager, 1);
    manager.pointer_moved(at(bounds.x + 209, bounds.y - 9), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.disconnect(program.client);
    manager.pointer_moved(at(bounds.x + 9, bounds.y + 90), NOW);
    // La pressione era per l'altra finestra: questa non deve riceverne una parte.
    assert_eq!(other.take(&mut manager, 1), [EventKind::Focused(true)]);
    manager.pointer_button(Button::Primary, false, NOW);
    assert!(matches!(
        other.take(&mut manager, 1)[..],
        [EventKind::PointerMoved { .. }]
    ));
}

#[test]
fn a_reopened_window_does_not_inherit_the_pressure() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let bounds = program.show(&mut manager, 1);
    manager.pointer_moved(at(bounds.x + 90, bounds.y + 90), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager
        .request(program.client, &Request::Close(WindowId(1)))
        .unwrap();
    program.show(&mut manager, 1);
    manager.pointer_moved(at(bounds.x + 95, bounds.y + 95), NOW);
    manager.pointer_button(Button::Middle, true, NOW);
    assert_eq!(program.take(&mut manager, 1), []);
}

/// Azioni a caso di programmi e utente. Il modello del programma deve restare d'accordo con il servizio.
#[test]
fn random_sessions_keep_the_rules() {
    struct Model {
        program: Program,
        windows: Windows,
        opened: u32,
    }
    /// Configurazione senza memoria, e numero e immagini dell'ultima memoria.
    type Windows = std::collections::BTreeMap<u32, (Option<Configuration>, Option<(u32, Images)>)>;
    let mut state = 0x9e37_79b9_u32;
    let mut random = move |limit: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % limit
    };
    let mut manager = manager();
    let mut models: Vec<Model> = Vec::new();
    let mut presented = 0;
    for step in 0..60_000_u32 {
        let time = Duration::from_millis(step.into());
        let position = at(
            random(3400).cast_signed() - 100,
            random(1300).cast_signed() - 100,
        );
        match random(16) {
            0 if models.len() < 4 => models.push(Model {
                program: Program::new(&mut manager),
                windows: Windows::new(),
                opened: 0,
            }),
            1 if !models.is_empty() && random(40) == 0 => {
                let model = models.swap_remove(random(models.len() as u32) as usize);
                manager.disconnect(model.program.client);
            }
            2..=4 => manager.pointer_moved(position, time),
            5 if random(3) == 0 => {
                if let Some(end) = manager.next_edges() {
                    manager.show_edges(end);
                }
            }
            5 | 6 => {
                let button = Button::ALL[random(3) as usize];
                manager.pointer_button(button, random(2) == 0, time);
            }
            7 => {
                let phase = Phase::ALL[random(4) as usize];
                manager.touch(random(3) as u16, phase, position);
                manager.touch_frame(time);
            }
            8 => manager.key(
                random(5) as u16,
                random(2) == 0,
                false,
                Modifiers::default(),
                time,
            ),
            9 => {
                manager.compose(time);
                manager.shown(time);
            }
            10 if random(4) == 0 => {
                if let Some(focused) = manager.focused() {
                    manager.minimize(focused);
                }
            }
            10 if random(4) == 0 => manager.focus_next(),
            10 if random(4) == 0 => {
                if let Some(focused) = manager.focused() {
                    manager.toggle_full_screen(focused);
                }
            }
            10 if random(20) == 0 => {
                let area = if random(2) == 0 { LEFT } else { RIGHT };
                manager.set_screens(vec![Screen {
                    area,
                    scale: scale(100 + random(300) as u16),
                }]);
            }
            _ if !models.is_empty() => {
                let index = random(models.len() as u32) as usize;
                let model = &mut models[index];
                let open = model.windows.keys().copied().collect::<Vec<_>>();
                let id = open
                    .get(random(3) as usize)
                    .copied()
                    .unwrap_or(model.opened);
                let client = model.program.client;
                match (random(8), model.windows.get_mut(&id)) {
                    (0, None) => {
                        model.program.open(&mut manager, id);
                        model.windows.insert(id, (None, None));
                        model.opened += 1;
                    }
                    (0, Some(_)) if random(5) == 0 => {
                        let close = Request::Close(WindowId(id));
                        manager.request(client, &close).unwrap();
                        model.windows.remove(&id);
                    }
                    (1, Some(_)) => {
                        let size = size(1 + random(2000), 1 + random(1500));
                        manager
                            .request(client, &Request::Resize(WindowId(id), size))
                            .unwrap();
                    }
                    (2 | 3, Some((configured @ Some(_), images))) => {
                        let configuration = configured.take().unwrap();
                        let pixels = configuration.size.scaled(configuration.scale).unwrap();
                        let memory = manager
                            .attach(
                                client,
                                WindowId(id),
                                configuration.number,
                                Layout::new(pixels).length(),
                            )
                            .unwrap()
                            .unwrap();
                        assert!(manager.is_used(memory));
                        *images = Some((configuration.number, Images::default()));
                    }
                    (4 | 5, Some((_, Some((_, images))))) => {
                        if let Some(image) = images.drawable() {
                            images.present(image).unwrap();
                            model.program.present(&mut manager, id, image).unwrap();
                            presented += 1;
                        }
                    }
                    _ => read(&mut model.program, &mut manager, &mut model.windows),
                }
            }
            _ => {}
        }
        check(&manager);
    }
    // La prova ha davvero mostrato molte immagini.
    assert!(presented > 1000, "{presented}");

    fn read(program: &mut Program, manager: &mut WindowManager, windows: &mut Windows) {
        program.read(manager);
        for (id, kind) in core::mem::take(&mut program.received) {
            // Evento già in coda quando la finestra è stata chiusa.
            let Some((configured, images)) = windows.get_mut(&id.0) else {
                continue;
            };
            match kind {
                EventKind::Configured(configuration) => {
                    assert!(configured.replace(configuration).is_none());
                }
                EventKind::Released {
                    image,
                    configuration,
                } => {
                    if let Some((number, images)) = images
                        && *number == configuration
                    {
                        images.release(image);
                    }
                }
                _ => {}
            }
        }
    }

    fn check(manager: &WindowManager) {
        if let Some(focus) = manager.focused() {
            // Chi ha il focus è sempre davanti.
            let front = manager.windows().last().map(Window::key);
            assert_eq!(front, Some(focus));
        } else {
            assert_eq!(manager.windows().count(), 0);
        }
        assert!(manager.windows.len() <= MAX_WINDOWS);
    }
}

#[test]
fn a_double_click_on_the_title_maximizes() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let is_maximized =
        |manager: &WindowManager| manager.window(program.key(1)).unwrap().is_maximized();
    let press = |manager: &mut WindowManager, x: i32, time: Duration| {
        manager.pointer_moved(at(x, start.y - 20), time);
        manager.pointer_button(Button::Primary, true, time);
        manager.pointer_button(Button::Primary, false, time);
    };
    // Troppo lenti, poi troppo lontani.
    press(&mut manager, start.x + 100, NOW);
    press(
        &mut manager,
        start.x + 100,
        NOW + Duration::from_millis(600),
    );
    press(
        &mut manager,
        start.x + 200,
        NOW + Duration::from_millis(700),
    );
    assert!(!is_maximized(&manager));
    press(
        &mut manager,
        start.x + 200,
        NOW + Duration::from_millis(900),
    );
    assert!(is_maximized(&manager));
}

#[test]
fn clicks_on_the_title_do_what_the_user_chose() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let title = at(start.x + 200, start.y - 20);
    let fill = |manager: &WindowManager| manager.windows().next().map(Window::fill);
    let press = |manager: &mut WindowManager, button| {
        manager.pointer_moved(title, NOW);
        manager.pointer_button(button, true, NOW);
        manager.pointer_button(button, false, NOW);
    };
    // All'inizio gli altri pulsanti non fanno nulla.
    press(&mut manager, Button::Middle);
    press(&mut manager, Button::Secondary);
    assert_eq!(fill(&manager), Some(None));

    manager.set_title_clicks(TitleClicks {
        double: None,
        middle: Some(TitleAction::Minimize),
        secondary: Some(TitleAction::Fill(Fill::LeftHalf)),
    });
    press(&mut manager, Button::Primary);
    press(&mut manager, Button::Primary);
    assert_eq!(fill(&manager), Some(None));
    press(&mut manager, Button::Middle);
    assert_eq!(fill(&manager), None);
    manager.focus_next();
    // Nel contenuto il clic resta del programma.
    manager.pointer_moved(at(start.x + 20, start.y + 20), NOW);
    manager.pointer_button(Button::Middle, true, NOW);
    manager.pointer_button(Button::Middle, false, NOW);
    assert_eq!(manager.focused(), Some(program.key(1)));
    press(&mut manager, Button::Secondary);
    assert_eq!(fill(&manager), Some(Some(Fill::LeftHalf)));
}

#[test]
fn a_removed_mouse_does_not_click() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    // Sul pulsante di chiusura.
    manager.pointer_moved(at(start.right() - 20, start.y - 20), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.cancel_pointer(NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    let events = program.take(&mut manager, 1);
    assert!(!events.contains(&EventKind::CloseRequested), "{events:?}");

    // Trascinando la barra del titolo, la finestra resta dov'è arrivata.
    manager.pointer_moved(at(start.x + 100, start.y - 20), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_moved(at(start.x + 150, start.y - 20), NOW);
    manager.cancel_pointer(NOW);
    manager.pointer_moved(at(start.x + 300, start.y - 20), NOW);
    let window = manager.window(program.key(1)).unwrap();
    assert_eq!(window.normal_bounds().x, start.x + 50);
}

fn denied(operation: Operation, denial: Denial) -> Vec<EventKind> {
    vec![EventKind::Denied(operation, denial)]
}

#[test]
fn only_a_permitted_program_in_use_reads_the_clipboard() {
    let mut manager = manager();
    let mut writer = Program::with(&mut manager, "Note", false, false);
    let mut reader = Program::with(&mut manager, "Editor", false, true);
    let mut spy = Program::with(&mut manager, "Gioco", true, false);
    for program in [&mut writer, &mut reader, &mut spy] {
        program.show(&mut manager, 1);
        program.read(&mut manager);
        program.received.clear();
    }
    let paste = |manager: &mut WindowManager, program: &Program| {
        let mut found = None;
        let result = manager.paste(program.client, |text| found = Some(text.to_vec()));
        assert_eq!(result, Ok(()));
        found
    };

    // Chi non è in uso non cambia gli appunti, e la sua memoria non si legge nemmeno.
    let copied = manager.copy(writer.client, None, || panic!("memoria letta"));
    assert_eq!(copied, Ok(()));
    let expected = denied(Operation::Copy, Denial::Focus);
    assert_eq!(writer.take(&mut manager, 0), expected);

    manager.focus(writer.key(1));
    manager.copy(writer.client, None, || "però".into()).unwrap();
    // Ciò che ha copiato da sé lo legge anche senza permesso.
    assert_eq!(paste(&mut manager, &writer), Some("però".into()));
    assert_eq!(writer.take(&mut manager, 0), [EventKind::Pasted(5)]);

    // Il permesso non basta senza il focus, né il focus senza il permesso.
    assert_eq!(paste(&mut manager, &reader), None);
    let expected = denied(Operation::Paste, Denial::Focus);
    assert_eq!(reader.take(&mut manager, 0), expected);
    manager.focus(spy.key(1));
    assert_eq!(paste(&mut manager, &spy), None);
    let expected = denied(Operation::Paste, Denial::Permission);
    assert_eq!(spy.take(&mut manager, 0), expected);

    // Con Ctrl+V è l'utente a volerlo, una volta sola e in quella finestra.
    let press = |manager: &mut WindowManager, code, control| {
        let modifiers = Modifiers {
            control,
            ..Modifiers::default()
        };
        manager.key(code, true, false, modifiers, Duration::ZERO);
        manager.key(code, false, false, modifiers, Duration::ZERO);
    };
    const V: u16 = 0x19;
    press(&mut manager, V, true);
    assert_eq!(paste(&mut manager, &spy), Some("però".into()));
    assert_eq!(paste(&mut manager, &spy), None);
    press(&mut manager, V, false);
    assert_eq!(paste(&mut manager, &spy), None);
    press(&mut manager, V, true);
    press(&mut manager, 0x04, false);
    assert_eq!(paste(&mut manager, &spy), None);
    press(&mut manager, V, true);
    manager.focus(reader.key(1));
    assert_eq!(paste(&mut manager, &spy), None);
    manager.focus(spy.key(1));
    assert_eq!(paste(&mut manager, &spy), None);
    spy.read(&mut manager);

    // Il testo resta quando chi l'ha copiato finisce.
    manager.disconnect(writer.client);
    manager.focus(reader.key(1));
    assert_eq!(paste(&mut manager, &reader), Some("però".into()));
    assert_eq!(reader.take(&mut manager, 0), [EventKind::Pasted(5)]);
    let wrong = manager.copy(reader.client, None, || vec![0xff]);
    assert_eq!(wrong, Err(Violation));
    manager.clear_clipboard();
    assert_eq!(paste(&mut manager, &reader), Some(Vec::new()));

    // Una password sparisce da sola, a meno che nel frattempo l'utente non copi altro.
    let end = Duration::from_secs(60);
    let copy = |manager: &mut WindowManager, text: &str, until| {
        let copied = manager.copy(reader.client, until, || text.into());
        assert_eq!(copied, Ok(()));
    };
    copy(&mut manager, "segreta", Some(end));
    let almost = end - Duration::from_millis(1);
    assert_eq!(manager.next_clipboard_end(almost), Some(end));
    assert_eq!(paste(&mut manager, &reader), Some("segreta".into()));
    assert_eq!(manager.next_clipboard_end(end), None);
    assert_eq!(paste(&mut manager, &reader), Some(Vec::new()));
    copy(&mut manager, "segreta", Some(end));
    copy(&mut manager, "ricetta", None);
    assert_eq!(manager.next_clipboard_end(end), None);
    assert_eq!(paste(&mut manager, &reader), Some("ricetta".into()));
}

#[test]
fn the_clipboard_is_shared_with_the_host() {
    let mut manager = manager();
    let mut editor = Program::with(&mut manager, "Editor", false, true);
    let mut game = Program::with(&mut manager, "Gioco", false, false);
    for program in [&mut editor, &mut game] {
        program.show(&mut manager, 1);
        program.read(&mut manager);
        program.received.clear();
    }
    let read = |manager: &mut WindowManager, client| {
        let mut found = None;
        let write = |text: &[u8]| found = Some(text.to_vec());
        assert_eq!(manager.finish_paste(client, write), Ok(()));
        found
    };
    let copy = |manager: &mut WindowManager, client, text: &str, until| {
        assert_eq!(manager.copy(client, until, || text.into()), Ok(()));
    };
    assert_eq!(manager.take_outgoing(), None);
    manager.focus(editor.key(1));
    // Esce una volta sola, e solo l'ultimo testo.
    copy(&mut manager, editor.client, "uno", None);
    copy(&mut manager, editor.client, "due", None);
    assert_eq!(manager.take_outgoing(), Some(Outgoing::Text(b"due")));
    assert_eq!(manager.take_outgoing(), None);
    // Una password non esce.
    let until = Some(Duration::from_secs(60));
    copy(&mut manager, editor.client, "segreta", until);
    assert_eq!(manager.take_outgoing(), Some(Outgoing::Private));

    // Un testo di fuori non torna indietro, e non sostituisce una copia più recente.
    assert!(manager.copy_from_outside("però".into()));
    assert!(!manager.has_outgoing());
    assert!(!manager.copy_from_outside([0xff].into()));
    let source = manager.request_paste(editor.client);
    assert_eq!(source, Ok(PasteSource::Any));
    assert_eq!(read(&mut manager, editor.client), Some("però".into()));
    copy(&mut manager, editor.client, "tre", None);
    assert!(!manager.copy_from_outside("tardi".into()));
    assert_eq!(read(&mut manager, editor.client), Some("tre".into()));

    // Senza permesso si legge solo ciò che si è copiato da sé.
    manager.focus(game.key(1));
    let source = manager.request_paste(game.client);
    assert_eq!(source, Ok(PasteSource::Nothing));
    copy(&mut manager, game.client, "punti", None);
    let source = manager.request_paste(game.client);
    assert_eq!(source, Ok(PasteSource::Own));
    manager.take_outgoing();
    assert!(manager.copy_from_outside("però".into()));
    let source = manager.request_paste(game.client);
    assert_eq!(source, Ok(PasteSource::Nothing));

    // Mentre la risposta arrivava l'utente è passato ad altro, o ha bloccato lo schermo.
    assert_eq!(read(&mut manager, editor.client), None);
    manager.focus(editor.key(1));
    manager.lock();
    assert_eq!(read(&mut manager, editor.client), None);
    // Il programma può anche essere finito.
    manager.disconnect(editor.client);
    let _ = manager.finish_paste(editor.client, |_| panic!("appunti letti"));
    manager.end_session();
    assert!(!manager.has_outgoing());
}

#[test]
fn the_user_sees_who_reads_the_screen() {
    let mut manager = manager();
    let mut spy = Program::with(&mut manager, "Gioco", false, true);
    let mut recorder = Program::with(&mut manager, "Registratore", true, false);
    assert_eq!(manager.request_capture(spy.client, 0), Ok(false));
    let expected = denied(Operation::Capture, Denial::Permission);
    assert_eq!(spy.take(&mut manager, 0), expected);
    assert_eq!(manager.request_capture(recorder.client, 2), Ok(false));
    let expected = denied(Operation::Capture, Denial::Screen);
    assert_eq!(recorder.take(&mut manager, 0), expected);
    assert_eq!(manager.next_capture(), None);

    assert_eq!(manager.request_capture(recorder.client, 1), Ok(true));
    // Una alla volta.
    let again = manager.request_capture(recorder.client, 1);
    assert_eq!(again, Err(Violation));
    assert_eq!(manager.next_capture(), Some((recorder.client, 1)));
    assert_eq!(manager.readers(NOW).count(), 0);
    let image = size(2560, 1440);
    manager.captured(recorder.client, Some(image), NOW);
    let events = recorder.take(&mut manager, 0);
    assert_eq!(events, [EventKind::Captured(image)]);
    assert_eq!(manager.next_capture(), None);

    // L'avviso resta anche se il programma è già finito.
    manager.disconnect(recorder.client);
    let readers = |manager: &WindowManager, time| manager.readers(time).count();
    assert_eq!(manager.readers(NOW).next(), Some("Registratore"));
    let end = NOW + NOTICE_TIME;
    assert_eq!(manager.next_reader_end(NOW), Some(end));
    assert_eq!(readers(&manager, end), 0);
    assert_eq!(manager.next_reader_end(end), None);
}

#[test]
fn a_finished_program_does_not_wait_for_the_screen() {
    let mut manager = manager();
    let first = Program::with(&mut manager, "Primo", true, false);
    let second = Program::with(&mut manager, "Secondo", true, false);
    for program in [&first, &second] {
        assert_eq!(manager.request_capture(program.client, 0), Ok(true));
    }
    manager.disconnect(first.client);
    assert_eq!(manager.next_capture(), Some((second.client, 0)));
    // Lo schermo è stato scollegato nel frattempo.
    manager.captured(second.client, None, NOW);
    assert_eq!(manager.readers(NOW).count(), 0);
}

fn appearance(name: &str) -> Appearance {
    Appearance {
        theme: ThemeName::new(name).unwrap(),
        is_dark: false,
        accent: None,
        increased_contrast: false,
        motion: Motion::Full,
        text_percent: 100,
        has_side_dock: false,
        dock_percent: 100,
        is_transparent: false,
        is_read_aloud: false,
        utc_quarters: 0,
    }
}

#[test]
fn programs_learn_the_latest_appearance() {
    let mut manager = manager();
    let mut early = Program::new(&mut manager);
    early.read(&mut manager);
    assert_eq!(early.received, []);
    // Chi non legge non accumula aspetti.
    for name in ["cosmic", "pure", "deep-blue", "deep-blue"] {
        manager.set_style(STYLE, appearance(name));
    }
    let latest = EventKind::Styled(appearance("deep-blue"));
    assert_eq!(early.take(&mut manager, 0), [latest]);
    // Chi arriva dopo lo riceve prima di ogni altra cosa.
    let late = Program::new(&mut manager);
    late.open(&mut manager, 1);
    assert_eq!(manager.events(late.client)[0].kind, latest);
    // Lo stesso aspetto non si ripete.
    manager.set_style(STYLE, appearance("deep-blue"));
    assert_eq!(early.take(&mut manager, 0), []);
    // A meno che non sia cambiata la data.
    manager.repeat_style();
    assert_eq!(early.take(&mut manager, 0), [latest]);
}

#[test]
fn programs_learn_how_the_user_clicks() {
    let mut manager = manager();
    let mut early = Program::new(&mut manager);
    let pointing = |milliseconds, movement_percent| Pointing {
        double_click: Duration::from_millis(milliseconds),
        movement_percent,
    };
    // Chi non legge riceve solo l'ultima scelta.
    for (milliseconds, percent) in [(500, 100), (800, 100), (900, 100), (900, 200)] {
        manager.set_pointing(pointing(milliseconds, percent));
    }
    let latest = [EventKind::PointingSet(pointing(900, 200))];
    assert_eq!(early.take(&mut manager, 0), latest);
    assert_eq!(Program::new(&mut manager).take(&mut manager, 0), latest);
    // La stessa scelta non si ripete.
    manager.set_pointing(pointing(900, 200));
    assert_eq!(early.take(&mut manager, 0), []);
}

#[test]
fn hidden_programs_are_the_first_to_free_memory() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut programs: Vec<_> = (0..3).map(|_| Program::new(&mut manager)).collect();
    let mut windows: Vec<_> = programs
        .iter_mut()
        .map(|program| program.show_key(&mut manager, 1))
        .collect();
    // Il secondo ha un'altra finestra in vista.
    windows.push(programs[1].show_key(&mut manager, 2));
    manager.minimize(windows[0]);
    manager.minimize(windows[1]);
    programs.push(desktop);
    let told = |manager: &mut WindowManager, programs: &mut Vec<Program>| -> Vec<_> {
        let programs = programs.iter_mut();
        let events = programs.map(|program| program.take(manager, 0));
        events
            .map(|events| {
                let requests = events.iter().filter(|kind| **kind == EventKind::MemoryLow);
                requests.count()
            })
            .collect()
    };
    told(&mut manager, &mut programs);
    // Chi non legge non accumula richieste.
    manager.free_memory(false);
    manager.free_memory(false);
    assert_eq!(told(&mut manager, &mut programs), [1, 0, 0, 0]);
    manager.free_memory(true);
    assert_eq!(told(&mut manager, &mut programs), [1; 4]);
}

#[test]
fn the_pointer_and_the_windows_stay_in_place_when_everything_grows() {
    let mut manager = manager();
    let at = |x, y| Point {
        x: x * Point::UNIT,
        y: y * Point::UNIT,
    };
    let screen = |width, height, percent| Screen {
        area: Bounds::new(0, 0, width, height),
        scale: Scale::new(percent).unwrap(),
    };
    manager.set_screens(vec![screen(1920, 1080, 100)]);
    manager.pointer_moved(at(1500, 900), NOW);
    let mut program = Program::new(&mut manager);
    program.show(&mut manager, 1);
    let content = |manager: &WindowManager| manager.window(program.key(1)).unwrap().target;
    let before = content(&manager);
    manager.set_screens(vec![screen(1280, 720, 150)]);
    assert_eq!(manager.pointer_position(), at(1000, 600));
    // La finestra è larga 600 punti e resta al centro.
    let grown = content(&manager);
    assert_eq!((grown.width, grown.height), (before.width, before.height));
    assert_eq!(grown.x + 300, (before.x + 300) * 2 / 3);
    // Su uno schermo troppo piccolo si restringe, ma si vede per intero.
    manager.set_screens(vec![screen(480, 270, 400)]);
    let small = content(&manager);
    let area = Bounds::new(0, 0, 480, 270);
    assert_eq!(
        area.common_area(small),
        i64::from(small.width * small.height)
    );
    assert_eq!(small.width, 480);
    manager.set_screens(vec![screen(1920, 1080, 100)]);
    assert_eq!(manager.pointer_position(), at(1500, 900));
}

#[test]
fn unused_screens_go_dark_until_someone_comes_back() {
    let mut manager = manager();
    let minutes = |count: u64| Duration::from_secs(60 * count);
    manager.used(minutes(1));
    manager.sleep_if_unused(minutes(100));
    assert!(!manager.is_asleep());
    manager.set_sleep_delay(Some(minutes(5)));
    assert_eq!(manager.next_sleep(), Some(minutes(6)));
    manager.sleep_if_unused(minutes(5));
    assert!(!manager.is_asleep());
    manager.sleep_if_unused(minutes(6));
    assert!(manager.is_asleep());
    assert_eq!(manager.next_sleep(), None);
    manager.used(minutes(7));
    assert!(!manager.is_asleep());
    assert_eq!(manager.next_sleep(), Some(minutes(12)));
}

#[test]
fn a_taller_title_leaves_the_content_in_place() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let before = program.show(&mut manager, 1);
    program.show(&mut manager, 2);
    manager.toggle_maximized(program.key(2));
    program.draw(&mut manager, 2);
    let taller = Style {
        title_height: 60,
        ..STYLE
    };
    manager.set_style(taller, appearance("cosmic"));
    let (configuration, _) = program.draw(&mut manager, 2);
    manager.compose(NOW);
    let bounds = |manager: &WindowManager, window| {
        let window = manager.window(program.key(window)).unwrap();
        window.content_bounds()
    };
    assert_eq!(bounds(&manager, 1), before);
    // Quella ingrandita riempie ancora lo schermo, meno la barra.
    assert_eq!(configuration.size, size(1920, 1020));
    assert_eq!(bounds(&manager, 2), Bounds::new(0, 60, 1920, 1020));
}

const BAR: u32 = 1;
const DOCK: u32 = 2;
const MENU: u32 = 3;
const MARGINS: Margins = Margins {
    top: 40,
    bottom: 80,
    left: 0,
};

impl Program {
    fn desktop(manager: &mut WindowManager) -> Self {
        let access = Access {
            rights: Rights {
                is_desktop: true,
                ..Rights::default()
            },
            ..Access::new("Scrivania")
        };
        Self {
            client: manager.connect(access).unwrap(),
            received: Vec::new(),
        }
    }

    fn ask(&self, manager: &mut WindowManager, request: &Request) {
        assert_eq!(manager.request(self.client, request), Ok(()));
    }

    fn panel(&mut self, manager: &mut WindowManager, window: u32, panel: Panel, size: Size) {
        let window_id = WindowId(window);
        let request = Request::OpenPanel {
            window: window_id,
            panel,
            size,
        };
        self.ask(manager, &request);
        self.draw(manager, window);
        manager.compose(NOW);
    }

    /// Barra in alto e dock in basso, con lo spazio riservato.
    fn show_desktop(&mut self, manager: &mut WindowManager) {
        self.ask(manager, &Request::Reserve(MARGINS));
        let bar = Panel {
            place: Place::Top,
            border: 0,
            gap: 0,
            radius: 0,
        };
        self.panel(manager, BAR, bar, size(1, 40));
        let dock = Panel {
            place: Place::Bottom,
            border: 20,
            gap: 12,
            radius: 0,
        };
        self.panel(manager, DOCK, dock, size(340, 102));
    }

    /// Finestra già visibile.
    fn show_key(&mut self, manager: &mut WindowManager, window: u32) -> WindowKey {
        self.open(manager, window);
        self.draw(manager, window);
        manager.compose(NOW);
        self.key(window)
    }
}

fn news(manager: &mut WindowManager, client: ClientId) -> Vec<News> {
    let mut all = Vec::new();
    while let Some(news) = manager.news(client) {
        manager.news_sent(client, &news);
        all.push(news);
    }
    all
}

#[test]
fn notifications_reach_only_the_desktop() {
    let mut manager = manager();
    let access = |name: &str, number, can_notify| Access {
        rights: Rights {
            can_notify,
            ..Rights::default()
        },
        number,
        ..Access::new(name)
    };
    let allowed = manager.connect(access("Ricette", 7, true)).unwrap();
    let denied = manager.connect(access("Giochi", 8, false)).unwrap();
    let request = Request::Notify(Message::new("Pronto", "Togli la torta dal forno."));
    for client in [denied, allowed] {
        assert_eq!(manager.request(client, &request), Ok(()));
        assert_eq!(manager.news(client), None);
    }
    // La scrivania la trova anche se arriva dopo.
    let desktop = Program::desktop(&mut manager).client;
    let expected = News::Notified(Notification {
        application: 7,
        name: Title::new("Ricette"),
        message: Message::new("Pronto", "Togli la torta dal forno."),
    });
    assert_eq!(news(&mut manager, desktop), [expected]);
    // Chi ne invia troppe perde le altre, e chi usa il computer dopo non le vede.
    for _ in 0..100 {
        manager.request(allowed, &request).unwrap();
    }
    assert_eq!(news(&mut manager, desktop).len(), 32);
    manager.request(allowed, &request).unwrap();
    manager.end_session();
    assert_eq!(news(&mut manager, desktop), []);
}

#[test]
fn a_corner_surface_does_not_take_the_keyboard() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show_key(&mut manager, 1);
    let corner = Panel {
        place: Place::Corner,
        border: 20,
        gap: 12,
        radius: 0,
    };
    desktop.panel(&mut manager, 9, corner, size(340, 140));
    let useful = manager.window(desktop.key(9)).unwrap().useful_bounds();
    let screen = manager.screens()[0].area;
    assert_eq!(useful.right(), screen.right() - 12);
    let dock = i32::from(MARGINS.bottom);
    assert_eq!(useful.bottom(), screen.bottom() - dock - 12);
    assert_eq!(manager.focus, Some(window));
}

#[test]
fn windows_leave_room_for_the_desktop() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let bounds = |manager: &WindowManager, key| manager.window(key).unwrap().content_bounds();
    assert_eq!(
        bounds(&manager, desktop.key(BAR)),
        Bounds::new(0, 0, 1920, 40)
    );
    // La parte utile finisce a 12 punti dal lato dello schermo.
    assert_eq!(
        bounds(&manager, desktop.key(DOCK)),
        Bounds::new(790, 1080 - 12 - 62 - 20, 340, 102)
    );

    let mut program = Program::new(&mut manager);
    let key = program.show_key(&mut manager, 1);
    manager.toggle_maximized(key);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    let maximized = Bounds::new(0, 80, 1920, 1080 - 40 - 80 - 40);
    assert_eq!(bounds(&manager, key), maximized);

    // La scrivania si interrompe: lo spazio resta, e la finestra non si muove.
    manager.disconnect(desktop.client);
    assert_eq!(bounds(&manager, key), maximized);
    assert_eq!(manager.windows().count(), 1);
    assert_eq!(manager.focused(), Some(key));
    // Chi usava il computer esce: lo spazio torna libero.
    manager.end_session();
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    assert_eq!(bounds(&manager, key), Bounds::new(0, 40, 1920, 1080 - 40));

    // Un margine enorme non toglie tutto lo spazio, e gli altri schermi non cambiano.
    let desktop = Program::desktop(&mut manager);
    let huge = Margins {
        top: u16::MAX,
        bottom: u16::MAX,
        left: u16::MAX,
    };
    desktop.ask(&mut manager, &Request::Reserve(huge));
    let screens = manager.screens().to_vec();
    assert_eq!(
        manager.work_area(screens[0]),
        Bounds::new(480, 270, 1440, 540)
    );
    assert_eq!(manager.work_area(screens[1]), RIGHT);
}

#[test]
fn a_side_dock_starts_under_the_bar() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    let margins = Margins {
        top: 40,
        bottom: 0,
        left: 120,
    };
    desktop.ask(&mut manager, &Request::Reserve(margins));
    let dock = Panel {
        place: Place::Left,
        border: 10,
        gap: 16,
        radius: 0,
    };
    desktop.panel(&mut manager, DOCK, dock, size(116, 300));
    let shown = manager.window(desktop.key(DOCK)).unwrap();
    assert_eq!(shown.content_bounds(), Bounds::new(6, 46, 116, 300));

    // Dimensioni nuove, stesso posto. In basso resta al centro anche prima della nuova immagine.
    let resize = |desktop: &Program, manager: &mut WindowManager, window, size| {
        desktop.ask(manager, &Request::Resize(WindowId(window), size));
    };
    resize(&desktop, &mut manager, DOCK, size(116, 400));
    desktop.draw(&mut manager, DOCK);
    manager.compose(NOW);
    let shown = manager.window(desktop.key(DOCK)).unwrap();
    assert_eq!(shown.content_bounds(), Bounds::new(6, 46, 116, 400));
    let bottom = Panel {
        place: Place::Bottom,
        ..dock
    };
    desktop.panel(&mut manager, MENU, bottom, size(200, 80));
    resize(&desktop, &mut manager, MENU, size(300, 100));
    let shown = manager.window(desktop.key(MENU)).unwrap();
    assert_eq!(
        shown.content_bounds(),
        Bounds::new(860, 1080 - 16 + 10 - 80, 200, 80)
    );
}

#[test]
fn a_menu_of_a_low_bar_grows_upwards() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    let menu = Panel {
        place: Place::MenuAbove { x: 100, y: 44 },
        border: 24,
        gap: 0,
        radius: 0,
    };
    let bottom = 1080 - 44 + 24;
    desktop.panel(&mut manager, MENU, menu, size(248, 200));
    let bounds = |manager: &WindowManager| {
        let window = manager.window(desktop.key(MENU)).unwrap();
        window.content_bounds()
    };
    assert_eq!(bounds(&manager), Bounds::new(76, bottom - 200, 248, 200));
    assert_eq!(manager.focused(), Some(desktop.key(MENU)));
    // Il lato inferiore resta fermo anche prima della nuova immagine.
    let larger = Request::Resize(WindowId(MENU), size(248, 300));
    desktop.ask(&mut manager, &larger);
    assert_eq!(bounds(&manager), Bounds::new(76, bottom - 200, 248, 200));
}

#[test]
fn panels_stay_above_windows_and_leave_them_the_keyboard() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    assert_eq!(manager.focused(), None);
    let mut program = Program::new(&mut manager);
    let first = program.show_key(&mut manager, 1);
    let second = program.show_key(&mut manager, 2);
    let order = |manager: &WindowManager| {
        let keys: Vec<_> = manager.windows().map(Window::key).collect();
        keys
    };
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    assert_eq!(order(&manager), [first, second, bar, dock]);
    // Il passaggio da una finestra all'altra non si ferma sulla barra.
    manager.focus_next();
    assert_eq!(order(&manager), [second, first, bar, dock]);
    assert_eq!(manager.focused(), Some(first));

    // Un clic sul dock arriva alla scrivania, ma la tastiera resta alla finestra. Il bordo non riceve nulla.
    let middle = at(960, 1080 - 12 - 30);
    manager.pointer_moved(middle, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    assert_eq!(manager.focused(), Some(first));
    let clicks = desktop.take(&mut manager, DOCK);
    let is_click = |kind: &&EventKind| matches!(kind, EventKind::PointerButton { .. });
    assert_eq!(clicks.iter().filter(is_click).count(), 2);
    assert_eq!(manager.hit(at(960, 1080 - 5)), None);

    // Con la tastiera: la scrivania la prende e la restituisce.
    assert!(manager.call_desktop(Shortcut::Dock));
    assert_eq!(
        desktop.take(&mut manager, 0),
        [EventKind::Called(Shortcut::Dock)]
    );
    desktop.ask(&mut manager, &Request::TakeKeyboard(WindowId(DOCK)));
    assert_eq!(manager.focused(), Some(dock));
    assert_eq!(manager.active(), None);
    assert_eq!(order(&manager), [second, first, bar, dock]);
    desktop.ask(&mut manager, &Request::ReturnKeyboard);
    assert_eq!(manager.focused(), Some(first));
}

#[test]
fn a_desktop_menu_closes_when_the_user_presses_elsewhere() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show_key(&mut manager, 1);
    let menu = Panel {
        place: Place::Menu { x: 1900, y: 44 },
        border: 24,
        gap: 0,
        radius: 0,
    };
    desktop.panel(&mut manager, MENU, menu, size(248, 200));
    // Non esce dallo schermo.
    let bounds = manager.window(desktop.key(MENU)).unwrap().content_bounds();
    assert_eq!(bounds, Bounds::new(1920 + 24 - 248, 44 - 24, 248, 200));
    assert_eq!(manager.focused(), Some(desktop.key(MENU)));
    let press = |manager: &mut WindowManager, position| {
        manager.pointer_moved(position, NOW);
        manager.pointer_button(Button::Primary, true, NOW);
        manager.pointer_button(Button::Primary, false, NOW);
    };
    // Sulla barra decide la scrivania, sullo sfondo il menu perde la tastiera.
    press(&mut manager, at(100, 10));
    assert_eq!(manager.focused(), Some(desktop.key(MENU)));
    press(&mut manager, at(10, 600));
    assert_eq!(manager.focused(), Some(window));
    let events = desktop.take(&mut manager, MENU);
    assert_eq!(events.last(), Some(&EventKind::Focused(false)));

    // Chiudere il menu restituisce la tastiera.
    desktop.ask(&mut manager, &Request::TakeKeyboard(WindowId(MENU)));
    desktop.ask(&mut manager, &Request::Close(WindowId(MENU)));
    assert_eq!(manager.focused(), Some(window));
}

#[test]
fn only_the_desktop_knows_the_windows() {
    let mut manager = manager();
    let desktop = Program::desktop(&mut manager);
    let access = Access {
        number: 5,
        ..Access::new("Editor")
    };
    let mut program = Program {
        client: manager.connect(access).unwrap(),
        received: Vec::new(),
    };
    program.open(&mut manager, 1);
    assert_eq!(news(&mut manager, desktop.client), []);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    let all = news(&mut manager, desktop.client);
    let [News::Open(first)] = all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((first.application, first.is_focused), (5, true));
    assert_eq!(first.title, Title::new("Prova"));
    program.show_key(&mut manager, 2);
    let all = news(&mut manager, desktop.client);
    let [News::Open(old), News::Open(second)] = all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((old.number, old.is_focused), (first.number, false));
    assert_ne!(second.number, first.number);

    // La scrivania porta davanti la prima. Un numero sconosciuto non ha effetto.
    desktop.ask(&mut manager, &Request::Activate(first.number));
    assert_eq!(manager.focused(), Some(program.key(1)));
    desktop.ask(&mut manager, &Request::Activate(u64::MAX));
    let title = Request::SetTitle(WindowId(1), Title::new("Lettera"));
    program.ask(&mut manager, &title);
    news(&mut manager, desktop.client);
    program.ask(&mut manager, &Request::Close(WindowId(1)));
    let all = news(&mut manager, desktop.client);
    assert_eq!(all[0], News::Closed(first.number));
    assert_eq!(all.len(), 2);

    // Una scrivania ripartita le riceve tutte, un programma mai.
    let again = Program::desktop(&mut manager);
    assert_eq!(news(&mut manager, again.client).len(), 1);
    assert_eq!(news(&mut manager, program.client), []);
}

#[test]
fn notes_are_only_seen() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show_key(&mut manager, 1);
    let mut place = |number, place| {
        let panel = Panel {
            place,
            border: 2,
            gap: 0,
            radius: 0,
        };
        desktop.panel(&mut manager, number, panel, size(104, 24));
        let key = desktop.key(number);
        manager.window(key).unwrap().content_bounds()
    };
    let above = place(BAR, Place::NoteAbove { x: 960, y: 90 });
    assert_eq!(above, Bounds::new(960 - 52, 1080 - 90 - 22, 104, 24));
    let beside = place(DOCK, Place::Note { x: 90, y: 200 });
    assert_eq!(beside, Bounds::new(88, 198, 104, 24));
    assert_eq!(manager.focused(), Some(window));
    let hit = manager.hit(at(100, 210));
    assert!(hit.is_none_or(|(key, _)| key.client == program.client));
}

#[test]
fn what_is_carried_follows_the_hand_and_the_dock_knows_where() {
    const CARRIED: u32 = 60;
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let dock = manager.window(desktop.key(DOCK)).unwrap().content_bounds();
    let start = at(dock.x + 30, dock.y + 40);
    manager.pointer_moved(start, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    let panel = Panel {
        place: Place::Carried,
        border: 50,
        gap: 0,
        radius: 0,
    };
    desktop.panel(&mut manager, CARRIED, panel, size(100, 100));
    let carried = desktop.key(CARRIED);
    let client = desktop.client;
    let bounds = |manager: &WindowManager| {
        let window = manager.window(carried).unwrap();
        window.content_bounds()
    };
    let around = |x: i32, y: i32| Bounds::new(x - 50, y - 50, 100, 100);
    assert_eq!(bounds(&manager), around(dock.x + 30, dock.y + 40));

    let known = |manager: &mut WindowManager| {
        let events = manager.events(client);
        manager.sent(client, events.len());
        let mut events = events.into_iter().rev();
        events.find_map(|event| match event.kind {
            EventKind::CarriedMoved(position) if event.window == WindowId(DOCK) => Some(position),
            _ => None,
        })
    };
    known(&mut manager);
    // Anche fuori dallo schermo, e fuori dal dock.
    manager.pointer_moved(at(3, 5), NOW);
    assert_eq!(bounds(&manager), around(3, 5));
    assert_eq!(known(&mut manager), Some(at(3 - dock.x, 5 - dock.y)));
    // Non copre ciò che ha sotto, e chi non si muove non riceve nulla.
    assert!(
        manager
            .hit(at(3, 5))
            .is_none_or(|(key, _)| key != desktop.key(CARRIED))
    );
    manager.pointer_moved(at(3, 5), NOW);
    assert_eq!(known(&mut manager), None);
    manager.pointer_button(Button::Primary, false, NOW);
    desktop.ask(&mut manager, &Request::Close(WindowId(CARRIED)));

    // Con un dito, che vale anche dopo essersi alzato.
    manager.touch(1, Phase::Down, start);
    desktop.panel(&mut manager, CARRIED, panel, size(100, 100));
    manager.touch(1, Phase::Moved, at(200, 300));
    assert_eq!(bounds(&manager), around(200, 300));
    manager.touch(1, Phase::Up, at(200, 300));
    manager.compose(NOW);
    assert_eq!(bounds(&manager), around(200, 300));

    // Solo la scrivania può mostrarla.
    let mut program = Program::new(&mut manager);
    let request = Request::OpenPanel {
        window: WindowId(1),
        panel,
        size: size(100, 100),
    };
    assert_eq!(manager.request(program.client, &request), Ok(()));
    assert_eq!(
        program.take(&mut manager, 1),
        [EventKind::Refused(Refusal::Forbidden)]
    );
}

#[test]
fn previews_beside_the_dock_leave_windows_and_keyboard_alone() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show_key(&mut manager, 1);
    let mut place = |manager: &mut WindowManager, number, place| {
        let panel = Panel {
            place,
            border: 2,
            gap: 0,
            radius: 0,
        };
        desktop.panel(manager, number, panel, size(204, 104));
        let key = desktop.key(number);
        (key, manager.window(key).unwrap().content_bounds())
    };
    let (_, beside) = place(&mut manager, 8, Place::Previews { x: 90, y: 200 });
    assert_eq!(beside, Bounds::new(88, 198, 204, 104));
    let (key, above) = place(&mut manager, 9, Place::PreviewsAbove { x: 960, y: 90 });
    assert_eq!(above, Bounds::new(960 - 102, 1080 - 90 - 102, 204, 104));
    assert_eq!(manager.focused(), Some(window));
    assert!(!manager.is_covered(manager.screens()[0]));
    assert_eq!(manager.hit(at(960, 950)), Some((key, Part::Content)));

    let number = manager.window(window).unwrap().number;
    let slot = Slot {
        number,
        x: 10,
        y: 10,
        width: 90,
        height: 90,
        corner: 0,
    };
    let previews = Previews::new([slot]);
    // Anche di una finestra che non si vede.
    manager.minimize(window);
    for (panel, count) in [(key.window, 1), (WindowId(DOCK), 1), (WindowId(BAR), 0)] {
        desktop.ask(&mut manager, &Request::ShowPreviews(panel, previews));
        assert_eq!(manager.previews(desktop.key(panel.0)).count(), count);
    }

    // Aperta dalla tastiera, la riceve appena si vede.
    desktop.ask(&mut manager, &Request::Close(key.window));
    let panel = Panel {
        place: Place::PreviewsAbove { x: 960, y: 90 },
        border: 0,
        gap: 0,
        radius: 0,
    };
    let opened = Request::OpenPanel {
        window: WindowId(10),
        panel,
        size: size(204, 104),
    };
    desktop.ask(&mut manager, &opened);
    desktop.ask(&mut manager, &Request::TakeKeyboard(WindowId(10)));
    assert_ne!(manager.focused(), Some(desktop.key(10)));
    desktop.draw(&mut manager, 10);
    manager.compose(NOW);
    assert_eq!(manager.focused(), Some(desktop.key(10)));

    // Un programma qualsiasi non può aprire una superficie così.
    let request = Request::OpenPanel {
        window: WindowId(9),
        panel: Panel {
            place: Place::Previews { x: 0, y: 0 },
            border: 0,
            gap: 0,
            radius: 0,
        },
        size: size(100, 100),
    };
    program.ask(&mut manager, &request);
    let refused = EventKind::Refused(Refusal::Forbidden);
    assert!(program.take(&mut manager, 9).contains(&refused));
    let request = Request::ShowPreviews(window.window, previews);
    assert_eq!(manager.request(program.client, &request), Err(Violation));
}

#[test]
fn the_desktop_asks_a_window_to_close() {
    let mut manager = manager();
    let desktop = Program::desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    program.show_key(&mut manager, 1);
    let all = news(&mut manager, desktop.client);
    let [News::Open(window)] = all[..] else {
        panic!("{all:?}");
    };
    program.take(&mut manager, 1);
    for number in [window.number, window.number, u64::MAX] {
        desktop.ask(&mut manager, &Request::AskToClose(number));
    }
    assert_eq!(program.take(&mut manager, 1), [EventKind::CloseRequested]);
}

/// Numero e inizio dei testi copiati, come li riceve la scrivania.
fn copies(manager: &mut WindowManager, desktop: &Program) -> Vec<(u32, String)> {
    desktop.ask(manager, &Request::ListCopies);
    let all: Vec<News> = news(manager, desktop.client);
    let copied = all.iter().filter_map(|news| match news {
        News::Copied(copied) => Some(copied),
        _ => None,
    });
    let copied: Vec<_> = copied.collect();
    let (end, copied) = copied.split_last().unwrap();
    assert_eq!(**end, None);
    let copied = copied.iter().map(|copied| copied.unwrap());
    copied
        .map(|copied| (copied.number, copied.preview.as_str().into()))
        .collect()
}

#[test]
fn copied_texts_can_be_pasted_again() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    program.show_key(&mut manager, 1);
    assert_eq!(copies(&mut manager, &desktop), []);
    let client = program.client;
    let copy = |manager: &mut WindowManager, text: &str, until| {
        manager.copy(client, until, || text.into()).unwrap();
    };
    copy(&mut manager, "primo", None);
    copy(&mut manager, "  due\n\trighe\n", None);
    // Una password e un testo vuoto non restano.
    copy(&mut manager, "segreta", Some(Duration::from_secs(60)));
    copy(&mut manager, " \n", None);
    let previews = |all: Vec<(u32, String)>| -> Vec<String> {
        all.into_iter().map(|(_, preview)| preview).collect()
    };
    let all = copies(&mut manager, &desktop);
    let first = all[1].0;
    assert_eq!(previews(all), ["due righe", "primo"]);
    // Dopo la risposta non c'è altro da dire.
    assert_eq!(news(&mut manager, desktop.client), []);

    // Anche ciò che si incolla da fuori. Un testo già copiato torna in cima.
    manager.take_outgoing();
    assert!(manager.copy_from_outside("da fuori".into()));
    copy(&mut manager, "due", None);
    copy(&mut manager, "da fuori", None);
    let expected = ["da fuori", "due", "due righe", "primo"];
    assert_eq!(previews(copies(&mut manager, &desktop)), expected);
    manager.take_outgoing();

    // Il testo scelto si incolla nella finestra di prima, anche se il programma non ha il permesso.
    desktop.ask(&mut manager, &Request::TakeKeyboard(WindowId(DOCK)));
    program.read(&mut manager);
    program.received.clear();
    desktop.ask(&mut manager, &Request::PasteCopy(first));
    assert_eq!(manager.focused(), Some(program.key(1)));
    let key = |is_pressed, control, shift| EventKind::Key {
        code: 0x19,
        is_pressed,
        is_repeated: false,
        modifiers: Modifiers {
            control,
            shift,
            ..Modifiers::default()
        },
        time: NOW,
    };
    let keys = |program: &mut Program, manager: &mut WindowManager| -> Vec<EventKind> {
        let events = program.take(manager, 1).into_iter();
        events
            .filter(|event| matches!(event, EventKind::Key { .. }))
            .collect()
    };
    let expected = [key(true, true, false), key(false, false, false)];
    assert_eq!(keys(&mut program, &mut manager), expected);
    assert_eq!(manager.take_outgoing(), Some(Outgoing::Text(b"primo")));
    let mut pasted = Vec::new();
    let read = |text: &[u8]| pasted = text.to_vec();
    assert_eq!(manager.paste(client, read), Ok(()));
    assert_eq!(pasted, b"primo");
    let expected = ["primo", "da fuori", "due", "due righe"];
    assert_eq!(previews(copies(&mut manager, &desktop)), expected);

    // Un terminale ha un'altra combinazione.
    let rights = Rights {
        can_paste: true,
        is_terminal: true,
        ..Rights::default()
    };
    let access = Access {
        rights,
        ..Access::new("Terminale")
    };
    let mut terminal = Program {
        client: manager.connect(access).unwrap(),
        received: Vec::new(),
    };
    terminal.show_key(&mut manager, 1);
    desktop.ask(&mut manager, &Request::PasteCopy(first));
    let expected = [key(true, true, true), key(false, false, false)];
    assert_eq!(keys(&mut terminal, &mut manager), expected);

    // Un testo che non c'è non fa nulla. Chi entra dopo non trova niente.
    desktop.ask(&mut manager, &Request::PasteCopy(999));
    assert_eq!(keys(&mut terminal, &mut manager), []);
    manager.end_session();
    assert_eq!(copies(&mut manager, &desktop), []);
}

#[test]
fn copied_texts_do_not_fill_the_memory() {
    let mut manager = manager();
    let desktop = Program::desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    program.show_key(&mut manager, 1);
    for index in 0..60 {
        let text = format!("testo {index}");
        manager
            .copy(program.client, None, || text.into_bytes())
            .unwrap();
    }
    let all = copies(&mut manager, &desktop);
    assert_eq!((all.len(), all[49].1.as_str()), (50, "testo 10"));
    for letter in b'a'..=b'l' {
        let text = vec![letter; 1 << 20];
        manager.copy(program.client, None, || text).unwrap();
    }
    let all = copies(&mut manager, &desktop);
    assert_eq!((all.len(), all[0].1.len()), (8, 256));
}

#[test]
fn programs_cannot_act_as_the_desktop() {
    for request in [
        Request::Reserve(MARGINS),
        Request::Activate(1),
        Request::TakeKeyboard(WindowId(1)),
        Request::ReturnKeyboard,
        Request::ListCopies,
        Request::PasteCopy(0),
        Request::AskToClose(1),
    ] {
        let mut manager = manager();
        let program = Program::with(&mut manager, "Intruso", true, true);
        assert_eq!(manager.request(program.client, &request), Err(Violation));
        assert_eq!(manager.margins, Margins::default());
    }
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let panel = Request::OpenPanel {
        window: WindowId(1),
        panel: Panel {
            place: Place::Top,
            border: 0,
            gap: 0,
            radius: 0,
        },
        size: size(1920, 40),
    };
    program.ask(&mut manager, &panel);
    let refused = EventKind::Refused(Refusal::Forbidden);
    assert_eq!(program.take(&mut manager, 1), [refused]);
    assert!(!manager.call_desktop(Shortcut::Bar));
    // Può continuare a usare finestre normali.
    program.show_key(&mut manager, 1);
    assert_eq!(manager.windows().count(), 1);
}

fn desktops(current: u8, count: u8) -> Desktops {
    Desktops { current, count }
}

/// Finestre visibili, dalla più lontana.
fn visible(manager: &WindowManager) -> Vec<WindowKey> {
    manager.windows().map(Window::key).collect()
}

#[test]
fn each_window_stays_in_its_desktop() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    // Da un desktop vuoto non se ne apre un altro.
    manager.next_desktop();
    manager.previous_desktop();
    assert_eq!(manager.desktops(), desktops(0, 1));
    program.show(&mut manager, 1);
    program.show(&mut manager, 2);
    manager.next_desktop();
    assert_eq!(manager.desktops(), desktops(1, 2));
    assert_eq!(visible(&manager), []);
    assert_eq!(manager.focused(), None);
    assert_eq!(manager.hit(at(960, 540)), None);
    program.show(&mut manager, 3);
    assert_eq!(visible(&manager), [program.key(3)]);
    assert_eq!(manager.focused(), Some(program.key(3)));
    // Alt+Tab resta nel desktop.
    manager.focus_next();
    assert_eq!(manager.focused(), Some(program.key(3)));

    manager.previous_desktop();
    assert_eq!(visible(&manager), [program.key(1), program.key(2)]);
    assert_eq!(manager.focused(), Some(program.key(2)));
    // L'ultima finestra di un desktop che non si vede lo chiude alla prima occasione.
    program.ask(&mut manager, &Request::Close(WindowId(3)));
    manager.next_desktop();
    assert_eq!(manager.desktops(), desktops(1, 2));
    manager.previous_desktop();
    assert_eq!(manager.desktops(), desktops(0, 1));
}

#[test]
fn a_window_that_was_opening_does_not_change_desktop() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.show(&mut manager, 1);
    program.open(&mut manager, 2);
    manager.next_desktop();
    program.draw(&mut manager, 2);
    manager.compose(NOW);
    assert_eq!(manager.desktops(), desktops(1, 2));
    assert_eq!(visible(&manager), []);
    assert_eq!(manager.focused(), None);
}

#[test]
fn leaving_a_desktop_releases_what_the_user_was_holding() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.show(&mut manager, 1);
    manager.pointer_moved(at(960, 560), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    program.take(&mut manager, 1);
    manager.next_desktop();
    let events = program.take(&mut manager, 1);
    assert_eq!(events, [EventKind::PointerLeft, EventKind::Focused(false)]);
    manager.pointer_moved(at(970, 560), NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    assert_eq!(program.take(&mut manager, 1), []);
}

#[test]
fn only_the_shell_manages_desktops() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let refused = manager.request(program.client, &Request::ShowDesktop(1));
    assert_eq!(refused, Err(Violation));
    let shell = Program::desktop(&mut manager);
    for window in 1..=3 {
        program.show(&mut manager, window);
    }
    let number =
        |manager: &WindowManager, window| manager.window(program.key(window)).unwrap().number;
    let [first, second] = [1, 2].map(|window| number(&manager, window));

    shell.ask(&mut manager, &Request::MoveToDesktop(first, 1));
    assert_eq!(manager.desktops(), desktops(1, 2));
    assert_eq!(visible(&manager), [program.key(1)]);
    assert_eq!(manager.focused(), Some(program.key(1)));
    let news = |manager: &mut WindowManager| {
        let mut found = None;
        while let Some(news) = manager.news(shell.client) {
            manager.news_sent(shell.client, &news);
            if let News::Desktops(desktops) = news {
                found = Some(desktops);
            }
        }
        found
    };
    assert_eq!(news(&mut manager), Some(desktops(1, 2)));
    // Da sola non ha bisogno di un altro desktop, e troppo lontano non si va.
    for index in [1, 2, 3, u8::MAX] {
        shell.ask(&mut manager, &Request::MoveToDesktop(first, index));
    }
    shell.ask(&mut manager, &Request::ShowDesktop(9));
    assert_eq!(manager.desktops(), desktops(1, 2));
    // Una finestra scelta dall'elenco si raggiunge ovunque sia.
    shell.ask(&mut manager, &Request::Activate(second));
    assert_eq!(manager.desktops(), desktops(0, 2));
    assert_eq!(manager.focused(), Some(program.key(2)));
    // Tornando insieme alle altre lascia vuoto il suo desktop, che si chiude.
    shell.ask(&mut manager, &Request::MoveToDesktop(first, 0));
    assert_eq!(manager.desktops(), desktops(0, 1));

    assert_eq!(news(&mut manager), Some(desktops(0, 1)));
    // Una scrivania ripartita parte da un desktop solo: gli altri li scopre.
    manager.next_desktop();
    manager.disconnect(shell.client);
    let shell = Program::desktop(&mut manager);
    assert_eq!(
        manager.news(shell.client),
        Some(News::Desktops(desktops(1, 2)))
    );
}

/// Schermata di accesso.
fn guard(manager: &mut WindowManager) -> Program {
    let access = Access {
        rights: Rights {
            is_guard: true,
            ..Rights::default()
        },
        ..Access::new("Accesso")
    };
    Program {
        client: manager.connect(access).unwrap(),
        received: Vec::new(),
    }
}

#[test]
fn only_the_guard_knows_and_changes_the_keyboard() {
    let mut manager = manager();
    let mut app = Program::new(&mut manager);
    let mut guard = guard(&mut manager);
    let set = |layout| {
        [EventKind::KeyboardSet {
            layout,
            other: None,
        }]
    };
    assert_eq!(guard.take(&mut manager, 0), set(KeyboardLayout::Italian));
    let refused = manager.request(app.client, &Request::NextKeyboard);
    assert_eq!(refused, Err(Violation));
    assert_eq!(manager.keyboard(), KeyboardLayout::Italian);
    guard.ask(&mut manager, &Request::NextKeyboard);
    assert_eq!(guard.take(&mut manager, 0), set(KeyboardLayout::American));
    manager.set_keyboard(KeyboardLayout::American);
    assert_eq!(guard.take(&mut manager, 0), []);
    let told = app.take(&mut manager, 0);
    let is_set = |kind: &EventKind| matches!(kind, EventKind::KeyboardSet { .. });
    assert!(!told.iter().any(is_set), "{told:?}");
}

#[test]
fn a_keyboard_without_latin_letters_has_another() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    let told = |program: &mut Program, manager: &mut WindowManager| {
        let events = program.take(manager, 0).into_iter();
        let mut sets = events.filter(|kind| matches!(kind, EventKind::KeyboardSet { .. }));
        let set = sets.next();
        assert_eq!(sets.next(), None);
        set
    };
    let set = |layout, other| Some(EventKind::KeyboardSet { layout, other });
    let (greek, american) = (KeyboardLayout::Greek, KeyboardLayout::American);
    assert_eq!(told(&mut desktop, &mut manager), None);
    // Tra due latine alla scrivania non cambia nulla.
    manager.set_keyboard(KeyboardLayout::German);
    assert!(!manager.switch_keyboard());
    assert_eq!(told(&mut desktop, &mut manager), None);

    manager.set_keyboard(greek);
    assert_eq!(told(&mut desktop, &mut manager), set(greek, Some(american)));
    desktop.ask(&mut manager, &Request::SwitchKeyboard);
    assert_eq!(manager.keyboard(), american);
    assert_eq!(told(&mut desktop, &mut manager), set(american, Some(greek)));
    // La stessa scelta, riletta, non annulla il passaggio.
    manager.set_keyboard(greek);
    assert_eq!(manager.keyboard(), american);
    assert!(manager.switch_keyboard());
    assert_eq!(manager.keyboard(), greek);

    manager.set_keyboard(KeyboardLayout::Italian);
    let italian = set(KeyboardLayout::Italian, None);
    assert_eq!(told(&mut desktop, &mut manager), italian);
    let app = Program::new(&mut manager);
    let refused = manager.request(app.client, &Request::SwitchKeyboard);
    assert_eq!(refused, Err(Violation));
}

const CENTER: Panel = Panel {
    place: Place::Center,
    border: 0,
    gap: 0,
    radius: 0,
};

fn open_center(manager: &mut WindowManager, program: &mut Program) {
    program.panel(manager, 1, CENTER, size(400, 300));
}

#[test]
fn a_locked_screen_belongs_only_to_the_guard() {
    let mut manager = manager();
    let desktop = Program::desktop(&mut manager);
    let mut app = Program::with(&mut manager, "Diario", true, true);
    let place = app.show(&mut manager, 1);
    let inside = at(place.x + 20, place.y + 20);
    manager.pointer_moved(inside, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    assert_eq!(manager.request_capture(app.client, 0), Ok(true));
    assert_eq!(
        manager.copy(app.client, None, || b"segreto".to_vec()),
        Ok(())
    );
    app.take(&mut manager, 1);

    // Senza il consenso di chi avvia il sistema non si può bloccare: poi non si potrebbe sbloccare.
    assert!(!manager.ask_lock());
    assert!(!manager.is_locked());
    manager.set_can_lock(true);
    assert!(manager.ask_lock());
    assert!(manager.take_lock_request() && !manager.take_lock_request());

    // Nessuna finestra, nessun nome, nessuna cattura, nemmeno quella già chiesta.
    assert_eq!(manager.windows().count(), 0);
    assert_eq!(manager.focused(), None);
    assert_eq!(manager.hit(inside), None);
    assert_eq!(manager.next_capture(), None);
    assert_eq!(manager.readers(NOW).count(), 0);
    let locked = denied(Operation::Capture, Denial::Locked);
    assert_eq!(app.take(&mut manager, 0), locked);
    assert_eq!(manager.request_capture(app.client, 0), Ok(false));
    assert_eq!(app.take(&mut manager, 0), locked);
    // Il pulsante premuto prima non riguarda più la finestra.
    let seen = app.take(&mut manager, 1);
    assert!(seen.contains(&EventKind::PointerLeft) && seen.contains(&EventKind::Focused(false)));

    // Prima che la schermata compaia ciò che si scrive non arriva a nessuno.
    manager.key(30, true, false, Modifiers::default(), NOW);
    manager.text('a');
    manager.pointer_button(Button::Primary, false, NOW);
    assert_eq!(app.take(&mut manager, 1), []);

    let mut guard = guard(&mut manager);
    open_center(&mut manager, &mut guard);
    assert_eq!(manager.focused(), Some(guard.key(1)));
    assert!(manager.windows().map(Window::key).eq([guard.key(1)]));
    let middle = manager.window(guard.key(1)).unwrap().content_bounds();
    assert_eq!(middle, Bounds::new(760, 390, 400, 300));
    guard.take(&mut manager, 1);

    // Applicazioni e scrivania non possono riprendersi lo schermo né la tastiera.
    let number = manager.window(app.key(1)).unwrap().number;
    for request in [
        Request::Activate(number),
        Request::ShowDesktop(1),
        Request::MoveToDesktop(number, 1),
        Request::TakeKeyboard(WindowId(1)),
        Request::ReturnKeyboard,
        Request::Lock,
    ] {
        desktop.ask(&mut manager, &request);
        assert_eq!(manager.focused(), Some(guard.key(1)), "{request:?}");
    }
    app.show_key(&mut manager, 2);
    app.take(&mut manager, 1);
    app.take(&mut manager, 2);
    assert!(manager.windows().map(Window::key).eq([guard.key(1)]));
    manager.focus_next();
    assert!(!manager.call_desktop(Shortcut::Launcher));
    // Un clic fuori dalla schermata non le toglie la tastiera.
    manager.pointer_moved(at(5, 5), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    manager.touch(1, Phase::Down, inside);
    manager.touch(1, Phase::Up, inside);
    manager.touch_frame(NOW);
    manager.text('b');
    assert!(guard.take(&mut manager, 1).contains(&EventKind::Text('b')));
    assert_eq!(app.take(&mut manager, 1), []);
    assert_eq!(app.take(&mut manager, 2), []);
    // Chi conosce la password non deve vedere gli appunti di chi è uscito, né il contrario.
    for client in [guard.client, app.client] {
        let read = |_: &[u8]| panic!("appunti letti a schermo bloccato");
        assert_eq!(manager.paste(client, read), Ok(()));
    }

    // Se la schermata si interrompe lo schermo resta vuoto.
    manager.disconnect(guard.client);
    assert_eq!(manager.windows().count(), 0);
    assert_eq!(manager.focused(), None);

    manager.unlock();
    assert_eq!(manager.windows().count(), 2);
    assert_eq!(manager.focused(), Some(app.key(2)));
    assert_eq!(manager.window(app.key(1)).unwrap().content_bounds(), place);
}

#[test]
fn only_the_guard_opens_the_login_screen() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    let mut app = Program::new(&mut manager);
    let request = Request::OpenPanel {
        window: WindowId(1),
        panel: CENTER,
        size: size(400, 300),
    };
    for program in [&mut desktop, &mut app] {
        program.ask(&mut manager, &request);
        let refused = [EventKind::Refused(Refusal::Forbidden)];
        assert_eq!(program.take(&mut manager, 1), refused);
    }
    assert_eq!(manager.request(app.client, &Request::Lock), Err(Violation));
    // C'è posto anche quando i programmi sono al massimo.
    while manager.connect(Access::new("Altro")).is_some() {}
    let mut guard = guard(&mut manager);
    open_center(&mut manager, &mut guard);
    // Con lo schermo sbloccato non si vede.
    assert_eq!(manager.windows().count(), 0);
    manager.lock();
    assert_eq!(manager.focused(), Some(guard.key(1)));
}

#[test]
fn only_the_window_in_use_is_read_aloud() {
    let mut manager = manager();
    let mut first = Program::new(&mut manager);
    let mut second = Program::new(&mut manager);
    first.show(&mut manager, 1);
    second.show(&mut manager, 1);
    let describe = |text| Request::Describe(WindowId(1), Speech::new(text));
    first.ask(&mut manager, &describe("dietro"));
    assert_eq!(manager.take_description(), None);
    second.ask(&mut manager, &describe("prima"));
    second.ask(&mut manager, &describe("dopo"));
    assert_eq!(manager.take_description(), Some(Speech::new("dopo")));
    assert_eq!(manager.take_description(), None);

    // Ciò che non è stato detto non resta quando si passa a un'altra finestra, o allo schermo bloccato.
    second.ask(&mut manager, &describe("dopo"));
    manager.focus(first.key(1));
    assert_eq!(manager.take_description(), None);
    first.ask(&mut manager, &describe("segreto"));
    manager.lock();
    first.ask(&mut manager, &describe("segreto"));
    assert_eq!(manager.take_description(), None);
}

#[test]
fn an_unused_computer_locks_by_itself() {
    let mut manager = manager();
    let minutes = |minutes: u64| NOW + Duration::from_secs(60 * minutes);
    manager.set_lock_delay(Some(Duration::from_secs(300)));
    manager.used(NOW);
    // Senza una password lo schermo non si potrebbe più sbloccare.
    assert_eq!(manager.next_lock(), None);
    manager.lock_if_unused(minutes(9));
    assert!(!manager.is_locked());

    manager.set_can_lock(true);
    assert_eq!(manager.next_lock(), Some(minutes(5)));
    manager.used(minutes(3));
    manager.lock_if_unused(minutes(5));
    assert!(!manager.is_locked());
    manager.lock_if_unused(minutes(8));
    assert!(manager.is_locked() && manager.take_lock_request());
    assert_eq!(manager.next_lock(), None);

    manager.unlock();
    manager.used(minutes(20));
    assert_eq!(manager.next_lock(), Some(minutes(25)));
    manager.set_lock_delay(None);
    assert_eq!(manager.next_lock(), None);
}

#[test]
fn a_window_takes_half_of_the_screen_and_returns() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let key = program.key(1);
    let fill = |manager: &mut WindowManager, program: &mut Program, fill| {
        let before = manager.window(key).unwrap().target;
        manager.toggle_fill(key, fill);
        // Le due metà sono uguali: il programma non deve ridisegnare.
        if manager.window(key).unwrap().target.width != before.width {
            program.draw(manager, 1);
        }
        manager.compose(NOW);
        manager.window(key).unwrap().bounds(STYLE)
    };
    assert_eq!(
        fill(&mut manager, &mut program, Fill::LeftHalf),
        Bounds::new(0, 0, 960, 1080)
    );
    // Dall'altro lato, poi intera: il posto da riprendere resta quello iniziale.
    assert_eq!(
        fill(&mut manager, &mut program, Fill::RightHalf),
        Bounds::new(960, 0, 960, 1080)
    );
    assert!(!manager.window(key).unwrap().is_maximized());
    assert_eq!(fill(&mut manager, &mut program, Fill::Whole), LEFT);
    fill(&mut manager, &mut program, Fill::LeftHalf);
    fill(&mut manager, &mut program, Fill::LeftHalf);
    assert_eq!(manager.window(key).unwrap().content_bounds(), start);

    // Allargata da un lato non è più affiancata.
    fill(&mut manager, &mut program, Fill::LeftHalf);
    drag(&mut manager, (962, 500), (1062, 500));
    let window = manager.window(key).unwrap();
    assert_eq!((window.fill(), window.target.width), (None, 1060));
}

#[test]
fn a_window_wider_than_half_stays_on_the_screen() {
    let area = Bounds::new(80, 30, 1001, 600);
    let minimum = size(700, 200);
    let small = size(100, 100);
    let place = |fill, minimum| crate::manager::filled(area, fill, minimum, 40);
    assert_eq!(place(Fill::LeftHalf, small), Bounds::new(80, 70, 500, 560));
    assert_eq!(
        place(Fill::RightHalf, small),
        Bounds::new(580, 70, 501, 560)
    );
    assert_eq!(
        place(Fill::RightHalf, minimum),
        Bounds::new(381, 70, 700, 560)
    );
    assert_eq!(place(Fill::LeftHalf, size(5000, 10)).width, area.width);
}

#[test]
fn a_window_dragged_to_an_edge_lands_there() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let key = program.key(1);
    let title = at(start.x + 100, start.y - 20);
    let half = Bounds::new(0, 0, 960, 1080);

    // Un clic vicino al bordo non è un trascinamento.
    manager.pointer_moved(title, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    assert_eq!(manager.landing(), None);
    manager.pointer_moved(at(0, 500), NOW);
    assert_eq!(manager.landing(), Some(half));
    // Ci si può ripensare.
    manager.pointer_moved(at(300, 500), NOW);
    assert_eq!(manager.landing(), None);
    manager.pointer_moved(at(500, 0), NOW);
    assert_eq!(manager.landing(), Some(LEFT));
    manager.pointer_moved(at(0, 500), NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    assert_eq!(manager.landing(), None);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    assert_eq!(manager.window(key).unwrap().bounds(STYLE), half);
    manager.toggle_fill(key, Fill::LeftHalf);
    assert_eq!(manager.window(key).unwrap().target, start);

    // Con un dito basta avvicinarsi, e un tocco annullato non sposta nulla.
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    for phase in [Phase::Cancelled, Phase::Up] {
        manager.put_back(key, start, None);
        let title = manager.window(key).unwrap().target;
        manager.touch(1, Phase::Down, at(title.x + 100, title.y - 20));
        manager.touch(1, Phase::Moved, at(3190, 300));
        assert_eq!(manager.landing(), Some(Bounds::new(2560, 0, 640, 720)));
        manager.touch(1, phase, at(3190, 300));
        manager.touch_frame(NOW);
        assert_eq!(manager.landing(), None);
        let is_filled = manager.window(key).unwrap().fill().is_some();
        assert_eq!(is_filled, phase == Phase::Up);
    }
}

#[test]
fn title_buttons_stand_on_the_side_the_user_chose() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let expected = [
        (0, Part::Close),
        (34, Part::Close),
        (35, Part::Minimize),
        (64, Part::Minimize),
        (65, Part::Maximize),
        (99, Part::Maximize),
    ];
    let part = |style, x| {
        let window = manager.window(program.key(1)).unwrap();
        window.part_at(style, at(x, start.y - 20)).unwrap()
    };
    let right = Style {
        has_buttons_on_right: true,
        ..STYLE
    };
    for (x, button) in expected {
        assert_eq!(part(STYLE, start.x + x), button, "{x}");
        assert_eq!(part(right, start.right() - 100 + x), button, "{x}");
    }
    assert_eq!(part(STYLE, start.x + 100), Part::Title);
    assert_eq!(part(right, start.right() - 101), Part::Title);
    assert_eq!(part(right, start.x), Part::Title);
}

#[test]
fn a_part_of_the_title_stays_on_the_screen_beside_the_buttons() {
    let mut manager = manager();
    manager.set_screens(vec![Screen {
        area: LEFT,
        scale: scale(100),
    }]);
    let mut program = Program::new(&mut manager);
    for has_buttons_on_right in [false, true] {
        let style = Style {
            has_buttons_on_right,
            ..STYLE
        };
        manager.style = style;
        for x in [-9000, 9000] {
            let start = program.show(&mut manager, 1);
            let from = (start.x + 200, start.y - 20);
            drag(&mut manager, from, (from.0 + x, from.1 + 50));
            let window = manager.window(program.key(1)).unwrap();
            let bounds = window.bounds(style);
            let title = (LEFT.x..LEFT.right())
                .filter(|x| window.part_at(style, at(*x, bounds.y + 10)) == Some(Part::Title));
            assert!(title.count() >= 48, "{has_buttons_on_right} {x}");
            program.ask(&mut manager, &Request::Close(WindowId(1)));
        }
    }
}

#[test]
fn title_buttons_follow_the_pointer_and_the_fingers() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let key = program.key(1);
    let (close, title) = (
        at(start.x + 10, start.y - 20),
        at(start.x + 200, start.y - 20),
    );
    let pointed = |is_pressed| TitleButtons {
        pointed: Some(Part::Close),
        is_pressed,
        has_symbols: true,
    };
    assert_eq!(manager.title_buttons(key), TitleButtons::default());
    manager.pointer_moved(close, NOW);
    assert_eq!(manager.title_buttons(key), pointed(false));
    manager.pointer_button(Button::Primary, true, NOW);
    assert_eq!(manager.title_buttons(key), pointed(true));
    // Lontano dal pulsante il rilascio non farebbe nulla.
    manager.pointer_moved(title, NOW);
    assert_eq!(manager.title_buttons(key), TitleButtons::default());
    manager.pointer_button(Button::Primary, false, NOW);

    // Dopo un tocco i simboli restano, ma nessun pulsante è indicato.
    manager.pointer_moved(close, NOW);
    manager.touch(1, Phase::Down, title);
    let named = TitleButtons {
        has_symbols: true,
        ..TitleButtons::default()
    };
    assert_eq!(manager.title_buttons(key), named);
    manager.touch(1, Phase::Up, title);
    manager.touch_frame(NOW);
    assert_eq!(manager.title_buttons(key), named);
    manager.touch(1, Phase::Down, close);
    assert_eq!(manager.title_buttons(key), pointed(true));
    manager.touch(1, Phase::Cancelled, close);
    manager.touch_frame(NOW);
    manager.pointer_moved(title, NOW);
    assert_eq!(manager.title_buttons(key), TitleButtons::default());

    // Senza più il mouse, nulla resta indicato.
    manager.pointer_moved(close, NOW);
    manager.cancel_pointer(NOW);
    assert_eq!(manager.title_buttons(key), TitleButtons::default());
}

#[test]
fn title_buttons_are_named_for_who_needs_it() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    let key = program.key(1);
    let place = |x| at(start.x + x, start.y - 20);
    let base = appearance("pure");
    manager.set_style(STYLE, base);
    manager.pointer_moved(place(10), NOW);
    assert_eq!(manager.take_description(), None);
    manager.pointer_moved(place(200), NOW);
    let contrast = Appearance {
        increased_contrast: true,
        ..base
    };
    manager.set_style(STYLE, contrast);
    assert!(manager.title_buttons(key).has_symbols);

    let aloud = Appearance {
        is_read_aloud: true,
        ..base
    };
    manager.set_style(STYLE, aloud);
    assert!(manager.title_buttons(key).has_symbols);
    let said = |manager: &mut WindowManager, x| {
        manager.pointer_moved(place(x), NOW);
        manager.take_description()
    };
    let speech = |text| Some(Speech::new(text));
    assert_eq!(said(&mut manager, 10), speech("Chiudi, pulsante"));
    // Una volta sola, finché resta lì.
    assert_eq!(said(&mut manager, 12), None);
    assert_eq!(said(&mut manager, 50), speech("Riduci a icona, pulsante"));
    assert_eq!(said(&mut manager, 80), speech("Schermo intero, pulsante"));
    assert_eq!(said(&mut manager, 200), None);
    assert_eq!(said(&mut manager, 80), speech("Schermo intero, pulsante"));
    manager.toggle_full_screen(key);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    rest(&mut manager, 300, 0);
    manager.pointer_moved(at(80, 20), NOW);
    let leave = speech("Esci da schermo intero, pulsante");
    assert_eq!(manager.take_description(), leave);
}

/// Eventi su ciò che si trascina, per la scrivania e per la finestra 1 del programma.
fn cargo_events(
    manager: &mut WindowManager,
    desktop: &mut Program,
    program: &mut Program,
) -> (Vec<EventKind>, Vec<EventKind>) {
    let is_cargo = |kind: &EventKind| {
        matches!(
            kind,
            EventKind::CargoOut(_) | EventKind::CargoDropped | EventKind::CargoDiscarded
        )
    };
    let mut take = |program: &mut Program, window| {
        let events = program.take(manager, window);
        events.into_iter().filter(is_cargo).collect()
    };
    (take(desktop, 0), take(program, 1))
}

#[test]
fn a_window_hands_over_what_the_user_drops_on_the_desktop() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show(&mut manager, 1);
    let inside = at(window.x + 10, window.y + 10);
    let folder = Cargo::named(Load::Folder, "Viaggi").unwrap();
    let carry = |cargo| Request::Carry(WindowId(1), cargo);
    let out = EventKind::CargoOut(Some(Load::Folder));
    let back = EventKind::CargoOut(None);
    news(&mut manager, desktop.client);

    // Senza un pulsante premuto non esce nulla.
    manager.pointer_moved(at(5, 500), NOW);
    program.ask(&mut manager, &carry(Some(folder)));
    let none = (vec![], vec![]);
    assert_eq!(cargo_events(&mut manager, &mut desktop, &mut program), none);

    // Dentro alla finestra la scrivania non sa nulla; fuori sa il genere, e non il nome.
    manager.pointer_moved(inside, NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    program.ask(&mut manager, &carry(Some(folder)));
    assert_eq!(cargo_events(&mut manager, &mut desktop, &mut program), none);
    for (position, event) in [(at(5, 500), out), (inside, back), (at(5, 500), out)] {
        manager.pointer_moved(position, NOW);
        let expected = (vec![event], vec![event]);
        assert_eq!(
            cargo_events(&mut manager, &mut desktop, &mut program),
            expected
        );
    }
    // Prima del rilascio nemmeno se lo chiede.
    desktop.ask(&mut manager, &Request::TakeCargo(Destination::Dock));
    assert_eq!(news(&mut manager, desktop.client), []);
    let still_out = (vec![out], vec![]);
    assert_eq!(
        cargo_events(&mut manager, &mut desktop, &mut program),
        still_out
    );
    manager.pointer_button(Button::Primary, false, NOW);
    program.ask(&mut manager, &carry(None));
    let dropped = (vec![EventKind::CargoDropped], vec![]);
    assert_eq!(
        cargo_events(&mut manager, &mut desktop, &mut program),
        dropped
    );
    desktop.ask(&mut manager, &Request::TakeCargo(Destination::Dock));
    desktop.ask(&mut manager, &Request::TakeCargo(Destination::Dock));
    assert_eq!(news(&mut manager, desktop.client), [News::Cargo(folder)]);
    let over = (vec![back], vec![]);
    assert_eq!(cargo_events(&mut manager, &mut desktop, &mut program), over);

    // Con un dito, verso il Cestino: lo sa solo la finestra di partenza.
    manager.touch(1, Phase::Down, inside);
    program.ask(&mut manager, &carry(Some(Cargo::items())));
    manager.touch(1, Phase::Moved, at(5, 500));
    manager.touch(1, Phase::Up, at(5, 500));
    desktop.ask(&mut manager, &Request::TakeCargo(Destination::Trash));
    let out = EventKind::CargoOut(Some(Load::Items));
    let expected = (
        vec![out, EventKind::CargoDropped],
        vec![out, EventKind::CargoDiscarded],
    );
    assert_eq!(
        cargo_events(&mut manager, &mut desktop, &mut program),
        expected
    );
    assert_eq!(news(&mut manager, desktop.client), []);

    // Lasciato dentro, annullato, interrotto dal blocco dello schermo: non arriva nulla.
    let press = |manager: &mut WindowManager| {
        manager.pointer_moved(inside, NOW);
        manager.pointer_button(Button::Primary, true, NOW);
        let request = carry(Some(folder));
        assert_eq!(manager.request(program.client, &request), Ok(()));
        manager.pointer_moved(at(5, 500), NOW);
    };
    press(&mut manager);
    manager.pointer_moved(inside, NOW);
    manager.pointer_button(Button::Primary, false, NOW);
    press(&mut manager);
    manager.cancel_pointer(NOW);
    press(&mut manager);
    manager.pointer_moved(at(5, 400), NOW);
    assert_eq!(manager.request(program.client, &carry(None)), Ok(()));
    manager.pointer_button(Button::Primary, false, NOW);
    press(&mut manager);
    manager
        .request(program.client, &Request::Close(WindowId(1)))
        .unwrap();
    manager.pointer_button(Button::Primary, false, NOW);
    let (known, _) = cargo_events(&mut manager, &mut desktop, &mut program);
    let out = EventKind::CargoOut(Some(Load::Folder));
    assert_eq!(known, [out, back].repeat(4));
    desktop.ask(&mut manager, &Request::TakeCargo(Destination::Dock));
    assert_eq!(
        news(&mut manager, desktop.client)
            .iter()
            .filter(|news| matches!(news, News::Cargo(_)))
            .count(),
        0
    );

    // Solo la scrivania può riceverlo.
    let request = Request::TakeCargo(Destination::Dock);
    assert_eq!(manager.request(program.client, &request), Err(Violation));
}

#[test]
fn the_lock_and_other_programs_stop_what_is_carried() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let window = program.show(&mut manager, 1);
    let mut other = Program::new(&mut manager);
    other.open(&mut manager, 1);
    let cargo = Cargo::named(Load::Application, "org.nova.prova");
    manager.pointer_moved(at(window.x + 10, window.y + 10), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    // Non la finestra che l'utente sta usando.
    other.ask(&mut manager, &Request::Carry(WindowId(1), cargo));
    manager.pointer_moved(at(5, 500), NOW);
    let none = (vec![], vec![]);
    assert_eq!(cargo_events(&mut manager, &mut desktop, &mut other), none);
    program.ask(&mut manager, &Request::Carry(WindowId(1), cargo));
    manager.lock();
    manager.pointer_button(Button::Primary, false, NOW);
    let out = EventKind::CargoOut(Some(Load::Application));
    let both = vec![out, EventKind::CargoOut(None)];
    assert_eq!(
        cargo_events(&mut manager, &mut desktop, &mut program),
        (both.clone(), both)
    );
}

/// Eventi di una finestra su ciò che un altro programma le trascina sopra, o che le si chiede.
fn passing(manager: &mut WindowManager, program: &mut Program) -> Vec<EventKind> {
    let is_passing = |kind: &EventKind| {
        matches!(
            kind,
            EventKind::CargoOver { .. }
                | EventKind::CargoLeft
                | EventKind::CargoLanded
                | EventKind::CargoWanted
        )
    };
    let events = program.take(manager, 1);
    events.into_iter().filter(is_passing).collect()
}

#[test]
fn another_window_receives_only_what_the_user_drops_on_it() {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut source = Program::new(&mut manager);
    let from = source.show(&mut manager, 1);
    let mut target = Program::new(&mut manager);
    let to = target.show(&mut manager, 1);
    // Il bordo in alto a sinistra della prima resta scoperto.
    let start = at(from.x + 2, from.y + 2);
    let end = at(to.right() - 5, to.bottom() - 5);
    let over = |load| {
        let position = at(to.width - 5, to.height - 5);
        EventKind::CargoOver { load, position }
    };
    let carry = |cargo| Request::Carry(WindowId(1), cargo);
    let accept = |is_accepted| Request::AcceptCargo(WindowId(1), is_accepted);
    let begin = |manager: &mut WindowManager, source: &mut Program, cargo| {
        manager.pointer_moved(start, NOW);
        manager.pointer_button(Button::Primary, true, NOW);
        source.ask(manager, &carry(Some(cargo)));
        manager.pointer_moved(end, NOW);
    };
    let release = |manager: &mut WindowManager| manager.pointer_button(Button::Primary, false, NOW);
    let unread = || panic!("nessuno lo attende");

    // Ciò che è solo per la scrivania, o per le finestre dello stesso programma, non si annuncia.
    let folder = Cargo::named(Load::Folder, "Viaggi").unwrap();
    for cargo in [folder, Cargo::items(), Cargo::private()] {
        begin(&mut manager, &mut source, cargo);
        target.ask(&mut manager, &accept(true));
        release(&mut manager);
        assert_eq!(passing(&mut manager, &mut target), []);
        assert_eq!(passing(&mut manager, &mut source), []);
    }

    // Senza una risposta non passa nulla.
    begin(&mut manager, &mut source, Cargo::text());
    assert_eq!(manager.cursor(), Cursor::Forbidden);
    release(&mut manager);
    let expected = [over(Load::Text), EventKind::CargoLeft];
    assert_eq!(passing(&mut manager, &mut target), expected);
    assert_eq!(passing(&mut manager, &mut source), []);
    assert_eq!(manager.give_cargo(source.client, unread), Ok(()));

    // Accettato: chi parte lo consegna dopo il rilascio, e una sola finestra lo legge una volta.
    begin(&mut manager, &mut source, Cargo::text());
    target.ask(&mut manager, &accept(true));
    assert_eq!(manager.cursor(), Cursor::Arrow);
    assert_eq!(manager.give_cargo(source.client, unread), Ok(()));
    release(&mut manager);
    assert_eq!(passing(&mut manager, &mut target), [over(Load::Text)]);
    let wanted = [EventKind::CargoWanted];
    assert_eq!(passing(&mut manager, &mut source), wanted);
    assert_eq!(manager.give_cargo(target.client, unread), Ok(()));
    let read = |manager: &mut WindowManager, client| {
        let mut text = Vec::new();
        let write = |content: &[u8]| text.extend(content);
        assert_eq!(manager.read_cargo(client, write), Ok(()));
        String::from_utf8(text).unwrap()
    };
    assert_eq!(read(&mut manager, target.client), "");
    let sender = source.client;
    let give = |manager: &mut WindowManager| manager.give_cargo(sender, || b"testo".into());
    assert_eq!(give(&mut manager), Ok(()));
    assert_eq!(manager.give_cargo(source.client, unread), Ok(()));
    assert_eq!(passing(&mut manager, &mut target), [EventKind::CargoLanded]);
    assert_eq!(read(&mut manager, source.client), "");
    assert_eq!(read(&mut manager, desktop.client), "");
    assert_eq!(read(&mut manager, target.client), "testo");
    assert_eq!(read(&mut manager, target.client), "");

    // Annullato, poi interrotto dal blocco dello schermo prima della consegna e prima della lettura.
    source.ask(&mut manager, &carry(None));
    begin(&mut manager, &mut source, Cargo::files());
    target.ask(&mut manager, &accept(true));
    source.ask(&mut manager, &carry(None));
    release(&mut manager);
    let expected = [over(Load::Files), EventKind::CargoLeft];
    assert_eq!(passing(&mut manager, &mut target), expected);
    for is_given in [false, true] {
        begin(&mut manager, &mut source, Cargo::text());
        target.ask(&mut manager, &accept(true));
        release(&mut manager);
        if is_given {
            assert_eq!(give(&mut manager), Ok(()));
        }
        manager.lock();
        assert_eq!(give(&mut manager), Ok(()));
        assert_eq!(read(&mut manager, target.client), "");
        manager.unlock();
    }

    // Un testo errato, o la finestra che si chiude.
    begin(&mut manager, &mut source, Cargo::text());
    target.ask(&mut manager, &accept(true));
    release(&mut manager);
    let wrong = manager.give_cargo(source.client, || vec![0xff]);
    assert_eq!(wrong, Err(Violation));
    begin(&mut manager, &mut source, Cargo::text());
    target.ask(&mut manager, &accept(true));
    target.ask(&mut manager, &Request::Close(WindowId(1)));
    passing(&mut manager, &mut source);
    release(&mut manager);
    assert_eq!(passing(&mut manager, &mut source), []);
}

/// Barra, dock e finestra 1, che è a schermo intero.
fn full_screen() -> (WindowManager, Program, Program, WindowKey, Bounds) {
    let mut manager = manager();
    let mut desktop = Program::desktop(&mut manager);
    desktop.show_desktop(&mut manager);
    let mut program = Program::new(&mut manager);
    let start = program.show(&mut manager, 1);
    // Il terzo pulsante della barra del titolo.
    click(&mut manager, at(start.x + 80, start.y - 20));
    assert_eq!(program.draw(&mut manager, 1).0.size, size(1920, 1080));
    manager.compose(NOW);
    let key = program.key(1);
    (manager, desktop, program, key, start)
}

fn top_of(manager: &WindowManager, key: WindowKey) -> i32 {
    manager.window(key).unwrap().content_bounds().y
}

/// Distanza dal bordo e altezza della barra del titolo.
fn title_of(manager: &WindowManager, key: WindowKey) -> (i32, i32) {
    let title = manager.window(key).unwrap().title_bounds(STYLE);
    (title.y, title.height)
}

/// Il puntatore va su un bordo e ci resta.
fn rest(manager: &mut WindowManager, x: i32, y: i32) {
    manager.pointer_moved(at(x, y), NOW);
    let end = manager.next_edges().unwrap();
    assert_eq!(end, NOW + Duration::from_millis(500));
    manager.show_edges(end);
    assert_eq!(manager.next_edges(), None);
}

#[test]
fn a_full_screen_window_hides_bar_and_dock_until_the_pointer_reaches_the_edge() {
    let (mut manager, desktop, _program, key, start) = full_screen();
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    let window = manager.window(key).unwrap();
    assert!(window.is_maximized() && window.is_full_screen());
    assert_eq!(window.bounds(STYLE), LEFT);
    assert_eq!(visible(&manager), [key]);
    // Fino all'ultimo punto riceve tutto la finestra.
    assert_eq!(manager.hit(at(960, 1040)), Some((key, Part::Content)));
    manager.pointer_moved(at(960, 1077), NOW);
    assert_eq!(visible(&manager), [key]);
    assert_eq!(manager.next_edges(), None);

    // Il dock copre la finestra, che non si muove, e resta finché il puntatore gli sta vicino.
    rest(&mut manager, 960, 1079);
    assert_eq!(visible(&manager), [key, dock]);
    assert_eq!(top_of(&manager, key), 0);
    assert_eq!(manager.hit(at(960, 1040)), Some((dock, Part::Content)));
    manager.pointer_moved(at(960, 980), NOW);
    assert_eq!(visible(&manager), [key, dock]);
    manager.pointer_moved(at(960, 960), NOW);
    assert_eq!(visible(&manager), [key]);

    // In alto barra e titolo coprono i primi punti della finestra, che resta ferma.
    rest(&mut manager, 300, 0);
    assert_eq!(visible(&manager), [key, bar]);
    assert_eq!(top_of(&manager, key), 0);
    assert_eq!(title_of(&manager, key), (40, 40));
    assert_eq!(manager.window(key).unwrap().bounds(STYLE), LEFT);
    assert_eq!(manager.hit(at(300, 20)), Some((bar, Part::Content)));
    assert_eq!(manager.hit(at(300, 60)), Some((key, Part::Title)));
    assert_eq!(manager.hit(at(300, 80)), Some((key, Part::Content)));
    manager.pointer_moved(at(300, 90), NOW);
    assert_eq!(title_of(&manager, key), (40, 40));
    manager.pointer_moved(at(300, 100), NOW);
    assert_eq!(title_of(&manager, key), (0, 0));
    assert_eq!(top_of(&manager, key), 0);
    assert_eq!(visible(&manager), [key]);

    // Il pulsante la fa tornare com'era.
    rest(&mut manager, 300, 0);
    click(&mut manager, at(80, 60));
    assert_eq!(manager.window(key).unwrap().normal_bounds(), start);
    assert!(!manager.window(key).unwrap().is_maximized());
    assert_eq!(visible(&manager), [key, bar, dock]);
}

#[test]
fn passing_over_the_edge_or_pressing_there_brings_nothing_back() {
    let (mut manager, _desktop, mut program, key, _) = full_screen();
    let after = |milliseconds| NOW + Duration::from_millis(milliseconds);
    program.read(&mut manager);
    program.received.clear();
    // Sfiora il bordo e preme subito una scheda, a pochi punti: il clic arriva dove si è premuto.
    manager.pointer_moved(at(290, 1), NOW);
    manager.pointer_moved(at(293, 17), after(100));
    assert_eq!(manager.next_edges(), None);
    manager.pointer_button(Button::Primary, true, after(200));
    manager.pointer_button(Button::Primary, false, after(250));
    assert!(!manager.show_edges(after(5000)));
    assert_eq!(visible(&manager), [key]);
    let events = program.take(&mut manager, 1);
    let place = |kind: &EventKind| match kind {
        EventKind::PointerMoved { position, .. } => Some(*position),
        _ => None,
    };
    assert_eq!(events.iter().rev().find_map(place), Some(at(293, 17)));
    let is_press = |kind: &&EventKind| matches!(kind, EventKind::PointerButton { .. });
    assert_eq!(events.iter().filter(is_press).count(), 2);

    // Preme proprio sul bordo: finché non se ne allontana sta usando la finestra.
    manager.pointer_moved(at(290, 0), after(6000));
    manager.pointer_button(Button::Primary, true, after(6100));
    manager.pointer_button(Button::Primary, false, after(6200));
    manager.pointer_moved(at(400, 1), after(6300));
    assert_eq!(manager.next_edges(), None);
    assert!(!manager.show_edges(after(9000)));
    assert_eq!(visible(&manager), [key]);

    // Scorrere lungo il bordo non è fermarsi; un piccolo tremolio non conta.
    manager.pointer_moved(at(400, 50), after(9000));
    manager.pointer_moved(at(400, 0), after(9100));
    manager.pointer_moved(at(500, 0), after(9500));
    assert!(!manager.show_edges(after(9600)));
    manager.pointer_moved(at(503, 1), after(9800));
    assert!(!manager.show_edges(after(9999)));
    assert!(manager.show_edges(after(10_000)));
    assert_eq!(title_of(&manager, key), (40, 40));
    assert_eq!(top_of(&manager, key), 0);
}

#[test]
fn the_full_screen_ends_when_another_window_comes_forward() {
    let (mut manager, desktop, mut program, key, _) = full_screen();
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    let other = program.show_key(&mut manager, 2);
    assert_eq!(visible(&manager), [key, other, bar, dock]);
    assert_eq!(top_of(&manager, key), 0);
    manager.focus(key);
    manager.compose(NOW);
    manager.focus_next();
    assert_eq!(visible(&manager), [key, other, bar, dock]);
    // Torna davanti con un clic, e barra e dock si nascondono di nuovo.
    click(&mut manager, at(20, 300));
    assert_eq!(visible(&manager), [other, key]);
    // Ridotta a icona, chiusa o in un altro desktop non nasconde più nulla.
    manager.minimize(key);
    assert_eq!(visible(&manager), [other, bar, dock]);
    desktop.ask(&mut manager, &Request::ShowDesktop(1));
    assert_eq!(visible(&manager), [bar, dock]);
    manager
        .request(program.client, &Request::Close(WindowId(1)))
        .unwrap();
    assert_eq!(visible(&manager), [bar, dock]);
}

#[test]
fn a_full_screen_window_returns_to_the_part_it_had() {
    let (mut manager, _desktop, mut program, key, start) = full_screen();
    manager.toggle_full_screen(key);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    for fill in [Fill::Whole, Fill::LeftHalf] {
        manager.toggle_fill(key, fill);
        program.draw(&mut manager, 1);
        manager.compose(NOW);
        let before = manager.window(key).unwrap().content_bounds();
        manager.toggle_full_screen(key);
        program.draw(&mut manager, 1);
        manager.compose(NOW);
        manager.toggle_full_screen(key);
        program.draw(&mut manager, 1);
        manager.compose(NOW);
        let window = manager.window(key).unwrap();
        assert_eq!(window.fill(), Some(fill));
        assert_eq!(window.content_bounds(), before);
        manager.toggle_fill(key, fill);
        program.draw(&mut manager, 1);
        manager.compose(NOW);
        assert_eq!(manager.window(key).unwrap().content_bounds(), start);
    }
    // Trascinando il titolo si stacca.
    manager.toggle_full_screen(key);
    program.draw(&mut manager, 1);
    manager.compose(NOW);
    rest(&mut manager, 960, 0);
    drag(&mut manager, (960, 60), (960, 300));
    let window = manager.window(key).unwrap();
    assert_eq!((window.fill(), window.target.width), (None, 600));
    // Il puntatore tiene ancora il titolo nello stesso punto.
    assert_eq!(window.target.y, 320);
}

#[test]
fn the_keyboard_and_menus_bring_bar_and_dock_back() {
    let (mut manager, mut desktop, _program, key, _) = full_screen();
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    desktop.ask(&mut manager, &Request::TakeKeyboard(WindowId(DOCK)));
    assert_eq!(manager.focused(), Some(dock));
    assert_eq!(visible(&manager), [key, bar, dock]);
    // La finestra non si sposta.
    assert_eq!(top_of(&manager, key), 0);
    desktop.ask(&mut manager, &Request::ReturnKeyboard);
    assert_eq!(manager.focused(), Some(key));
    assert_eq!(visible(&manager), [key]);

    // Un menu tiene barra e dock dove sono, qualunque cosa faccia il puntatore.
    let menu = Panel {
        place: Place::Menu { x: 100, y: 40 },
        border: 10,
        gap: 0,
        radius: 0,
    };
    desktop.panel(&mut manager, MENU, menu, size(300, 200));
    let menu = desktop.key(MENU);
    assert_eq!(visible(&manager), [key, bar, dock, menu]);
    manager.pointer_moved(at(1500, 500), NOW);
    assert_eq!(visible(&manager), [key, bar, dock, menu]);
    desktop.ask(&mut manager, &Request::Close(WindowId(MENU)));
    assert_eq!(visible(&manager), [key]);

    // Bloccando e sbloccando lo schermo resta tutto com'era.
    manager.lock();
    assert_eq!(visible(&manager), []);
    manager.unlock();
    assert_eq!(visible(&manager), [key]);
}

#[test]
fn a_finger_on_the_edge_brings_bar_and_dock_back() {
    let (mut manager, desktop, mut program, key, _) = full_screen();
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    program.read(&mut manager);
    program.received.clear();
    let tap = |manager: &mut WindowManager, x, y| {
        manager.touch(1, Phase::Down, at(x, y));
        manager.touch_frame(NOW);
        let during = title_of(manager, key).1;
        manager.touch(1, Phase::Up, at(x, y));
        manager.touch_frame(NOW);
        during
    };
    let touches = |manager: &mut WindowManager, program: &mut Program| {
        let events = program.take(manager, 1).into_iter();
        let is_touch = |kind: &EventKind| matches!(kind, EventKind::Touch { .. });
        events.filter(is_touch).count()
    };
    tap(&mut manager, 960, 1070);
    assert_eq!(visible(&manager), [key, dock]);
    assert_eq!(touches(&mut manager, &mut program), 0);
    assert_eq!(tap(&mut manager, 960, 5), 40);
    assert_eq!(visible(&manager), [key, bar]);
    assert_eq!(touches(&mut manager, &mut program), 0);
    // Il primo tocco altrove è per la finestra: barra e titolo spariscono quando il dito si alza.
    assert_eq!(tap(&mut manager, 960, 500), 40);
    assert_eq!(visible(&manager), [key]);
    assert_eq!(title_of(&manager, key), (0, 0));
    assert_eq!(top_of(&manager, key), 0);
    assert_eq!(touches(&mut manager, &mut program), 2);
}

#[test]
fn bar_and_dock_stay_hidden_while_the_user_presses_in_the_window() {
    let (mut manager, mut desktop, mut program, key, _) = full_screen();
    let (bar, dock) = (desktop.key(BAR), desktop.key(DOCK));
    // Per esempio selezionando un testo fino al bordo.
    manager.pointer_moved(at(500, 500), NOW);
    manager.pointer_button(Button::Primary, true, NOW);
    manager.pointer_moved(at(500, 0), NOW);
    assert_eq!(visible(&manager), [key]);
    manager.pointer_moved(at(960, 1079), NOW);
    assert_eq!(visible(&manager), [key]);
    assert_eq!(manager.next_edges(), None);
    // Un file trascinato invece deve poter arrivare al dock.
    let folder = Cargo::named(Load::Folder, "Viaggi");
    program.ask(&mut manager, &Request::Carry(WindowId(1), folder));
    manager.pointer_moved(at(961, 1079), NOW);
    assert_eq!(visible(&manager), [key, dock]);
    manager.pointer_moved(at(961, 1040), NOW);
    let (known, _) = cargo_events(&mut manager, &mut desktop, &mut program);
    assert_eq!(known, [EventKind::CargoOut(Some(Load::Folder))]);
    manager.pointer_button(Button::Primary, false, NOW);
    assert_eq!(visible(&manager), [key, dock]);
    assert!(!visible(&manager).contains(&bar));
}

#[test]
fn a_second_screen_hides_only_its_title() {
    let (mut manager, desktop, mut program, first, _) = full_screen();
    let other = program.show_key(&mut manager, 2);
    let bounds = manager.window(other).unwrap().content_bounds();
    let title = (bounds.x + 300, bounds.y - 20);
    drag(&mut manager, title, (2500, 300));
    program.draw(&mut manager, 2);
    manager.toggle_full_screen(other);
    program.draw(&mut manager, 2);
    manager.compose(NOW);
    let window = manager.window(other).unwrap();
    assert_eq!(window.bounds(STYLE), RIGHT);
    // Sul primo schermo, che ha di nuovo davanti la sua finestra, barra e dock restano nascosti.
    assert_eq!(visible(&manager), [first, other]);
    rest(&mut manager, 2500, 0);
    assert_eq!(title_of(&manager, other), (0, 40));
    assert_eq!(top_of(&manager, other), 0);
    assert_eq!(title_of(&manager, first), (0, 0));
    manager.pointer_moved(at(2500, 719), NOW);
    assert_eq!(visible(&manager), [first, other]);
    // Senza il secondo schermo torna sul primo, e lo occupa tutto.
    manager.set_screens(vec![Screen {
        area: LEFT,
        scale: scale(100),
    }]);
    program.draw(&mut manager, 2);
    manager.compose(NOW);
    let window = manager.window(other).unwrap();
    assert_eq!(window.bounds(STYLE), LEFT);
    assert!(!visible(&manager).contains(&desktop.key(DOCK)));
}

#[test]
fn only_the_desktop_draws_titles_and_only_the_current_one() {
    let mut manager = manager();
    let mut program = Program::new(&mut manager);
    program.show(&mut manager, 1);
    let desktop = Program::desktop(&mut manager);
    let known = news(&mut manager, desktop.client);
    let opened = known.into_iter().find_map(|news| match news {
        News::Open(window) => Some(window),
        _ => None,
    });
    let opened = opened.unwrap();
    let image = TitleImage {
        number: opened.number,
        title: opened.title,
        scale: opened.scale,
        width: 3,
        height: 2,
    };
    let drawn = |manager: &WindowManager| {
        let window = manager.windows().find(|window| !window.is_panel()).unwrap();
        window.drawn_title().map(|drawn| drawn.coverage.clone())
    };
    let read = || vec![7; 6];
    assert_eq!(
        manager.draw_title(program.client, &image, read),
        Err(Violation)
    );
    assert_eq!(
        manager.draw_title(desktop.client, &image, || vec![7; 5]),
        Err(Violation)
    );
    assert_eq!(drawn(&manager), None);
    assert_eq!(manager.draw_title(desktop.client, &image, read), Ok(()));
    assert_eq!(drawn(&manager), Some(vec![7; 6]));

    // Lo stesso titolo resta, uno nuovo toglie l'immagine, e quella del vecchio arriva tardi.
    program.ask(&mut manager, &Request::SetTitle(WindowId(1), opened.title));
    assert_eq!(drawn(&manager), Some(vec![7; 6]));
    let title = Title::new("Altro");
    program.ask(&mut manager, &Request::SetTitle(WindowId(1), title));
    assert_eq!(drawn(&manager), None);
    let unused = || panic!("non serve");
    assert_eq!(manager.draw_title(desktop.client, &image, unused), Ok(()));
    assert_eq!(drawn(&manager), None);
}
