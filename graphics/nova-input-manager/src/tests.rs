#![allow(clippy::unwrap_used, clippy::expect_used)]

extern crate std;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{
    Button, Cursor, Damage, EventKind as WindowEvent, Image, KeyboardLayout, Layout as ImageLayout,
    Phase, Point, Request, Scale, Size, Title, WindowId,
};
use nova_gestures::Recognizer;
use nova_input::{Event, EventKind, MAX_POSITION, NOTCH};
use nova_interaction::{Assistance, Engine, Key, Operation, Preset};
use nova_preferences::Gestures;
use nova_window_manager::{Bounds, ClientId, Screen, Style, WindowKey, WindowManager};

use crate::layout::{Layout, code};
use crate::{DeviceId, InputManager};

const KEYBOARD: DeviceId = DeviceId(0);
const MOUSE: DeviceId = DeviceId(1);
const TOUCH: DeviceId = DeviceId(2);
const WINDOW: WindowId = WindowId(1);
const STYLE: Style = Style {
    title_height: 40,
    button_width: 28,
    button_margin: 7,
    has_buttons_on_right: false,
    grip: 6,
};

const A: u16 = 0x04;
const TAB: u16 = 0x2b;
const F4: u16 = 0x3d;
const F7: u16 = 0x40;
const F8: u16 = 0x41;

struct Desk {
    input: InputManager,
    /// `None` come quando il servizio dei gesti si è interrotto.
    gestures: Option<Recognizer>,
    windows: WindowManager,
    client: ClientId,
    now: Duration,
}

impl Desk {
    fn new(layout: KeyboardLayout) -> Self {
        let engine = Engine::new(Preset::Standard.profile(), Assistance::default()).unwrap();
        let mut input = InputManager::new(engine);
        for device in [KEYBOARD, MOUSE, TOUCH] {
            input.add(device);
        }
        let screen = |area| Screen {
            area,
            scale: Scale::new(100).unwrap(),
        };
        let mut windows = WindowManager::new(
            STYLE,
            vec![
                screen(Bounds::new(0, 0, 1920, 1080)),
                screen(Bounds::new(1920, 0, 1280, 720)),
            ],
        );
        windows.set_keyboard(layout);
        let client = windows
            .connect(nova_display_protocol::control::Program {
                application: Title::new("prova"),
                ..nova_display_protocol::control::Program::new("Prova")
            })
            .unwrap();
        let mut desk = Self {
            input,
            gestures: Some(Recognizer::new(&Gestures::default()).unwrap()),
            windows,
            client,
            now: Duration::from_secs(1),
        };
        desk.open(WINDOW);
        desk
    }

    fn open(&mut self, window: WindowId) {
        let size = Size::new(600, 400).unwrap();
        let request = Request::Open {
            window,
            size,
            minimum: Size::new(200, 100).unwrap(),
            title: Title::new("Prova"),
        };
        self.windows.request(self.client, &request).unwrap();
        let configuration = self.events(window).into_iter().find_map(|kind| match kind {
            WindowEvent::Configured(configuration) => Some(configuration),
            _ => None,
        });
        let number = configuration.unwrap().number;
        let length = ImageLayout::new(size).length();
        self.windows
            .attach(self.client, window, number, length)
            .unwrap();
        let damage = Damage::new(&[], size);
        let request = Request::Present(window, Image::First, damage);
        self.windows.request(self.client, &request).unwrap();
        self.windows.compose(self.now);
        self.windows.shown(self.now);
        self.events(window);
    }

    /// Eventi arrivati alla finestra dall'ultima chiamata.
    fn events(&mut self, window: WindowId) -> Vec<WindowEvent> {
        let mut received = Vec::new();
        loop {
            let events = self.windows.events(self.client);
            if events.is_empty() {
                return received;
            }
            self.windows.sent(self.client, events.len());
            let events = events.iter().filter(|event| event.window == window);
            received.extend(events.map(|event| event.kind));
        }
    }

    fn text(&mut self) -> String {
        let events = self.events(WINDOW).into_iter();
        events
            .filter_map(|kind| match kind {
                WindowEvent::Text(character) => Some(character),
                _ => None,
            })
            .collect()
    }

    fn bounds(&self) -> Bounds {
        let key = self.windows.focused().unwrap();
        self.windows.window(key).unwrap().normal_bounds()
    }

    fn send(&mut self, device: DeviceId, kinds: &[EventKind]) -> Option<Operation> {
        self.now += Duration::from_millis(10);
        let mut operation = None;
        for (index, kind) in kinds.iter().enumerate() {
            let event = Event {
                time: self.now,
                is_last: index + 1 == kinds.len(),
                kind: *kind,
            };
            let asked = self.input.event(device, event, &mut self.windows);
            operation = operation.or(asked);
            for request in self.input.take_requests() {
                if let Some(gestures) = &mut self.gestures {
                    let outcome = gestures.handle(&request);
                    let asked = self.input.gesture(outcome, &mut self.windows, self.now);
                    operation = operation.or(asked);
                }
            }
        }
        operation
    }

    fn key(&mut self, code: u16, is_pressed: bool) -> Option<Operation> {
        self.send(KEYBOARD, &[EventKind::Key { code, is_pressed }])
    }

    /// Preme l'ultimo tasto mentre gli altri sono premuti, poi li rilascia tutti.
    fn keys(&mut self, codes: &[u16]) -> Option<Operation> {
        let mut operation = None;
        for code in codes {
            operation = operation.or(self.key(*code, true));
        }
        for code in codes.iter().rev() {
            assert_eq!(self.key(*code, false), None);
        }
        operation
    }

    fn button(&mut self, is_pressed: bool) {
        let button = nova_input::Button::Left;
        self.send(MOUSE, &[EventKind::Button { button, is_pressed }]);
    }

    /// Sposta il puntatore in un punto dello schermo.
    fn point(&mut self, x: i32, y: i32) {
        self.send(MOUSE, &[EventKind::Moved { x: 0, y: 0 }]);
        let from = self.windows.pointer_position();
        let (x, y) = (x - from.x / Point::UNIT, y - from.y / Point::UNIT);
        self.send(MOUSE, &[EventKind::Moved { x, y }]);
    }

    /// Dita sullo schermo tattile, nello stesso istante.
    fn fingers(&mut self, phase: nova_input::Phase, count: u8, y: u16) -> Option<Operation> {
        let kinds: Vec<_> = (0..count)
            .map(|finger| EventKind::Touch {
                finger,
                phase,
                x: 30_000 + 2_000 * u16::from(finger),
                y,
            })
            .collect();
        self.send(TOUCH, &kinds)
    }
}

fn at(x: i32, y: i32) -> Point {
    Point {
        x: x * Point::UNIT,
        y: y * Point::UNIT,
    }
}

#[test]
fn italian_keyboard_writes_accents_and_third_level() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    let (shift, alt_gr) = (code::SHIFT[0], code::ALT_GR);
    let written: [(&[u16], &str); 16] = [
        (&[A], "a"),
        (&[shift, A], "A"),
        (&[0x2f], "è"),
        (&[shift, 0x2f], "é"),
        (&[0x33], "ò"),
        (&[0x34], "à"),
        (&[0x32], "ù"),
        (&[0x2e], "ì"),
        (&[alt_gr, 0x33], "@"),
        (&[alt_gr, 0x34], "#"),
        (&[alt_gr, 0x2f], "["),
        (&[alt_gr, shift, 0x30], "}"),
        (&[alt_gr, 0x08], "€"),
        (&[shift, 0x24], "/"),
        (&[0x64], "<"),
        (&[0x2c], " "),
    ];
    for (keys, expected) in written {
        desk.keys(keys);
        assert_eq!(desk.text(), expected, "{keys:x?}");
    }
    // Un tasto senza carattere arriva comunque come tasto.
    desk.keys(&[alt_gr, A]);
    let events = desk.events(WINDOW);
    assert!(events.iter().any(|kind| matches!(
        kind,
        WindowEvent::Key {
            code: A,
            is_pressed: true,
            ..
        }
    )));
    assert!(
        !events
            .iter()
            .any(|kind| matches!(kind, WindowEvent::Text(_)))
    );
}

#[test]
fn locks_change_letters_and_the_keypad() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.keys(&[code::CAPS_LOCK]);
    desk.keys(&[A]);
    desk.keys(&[code::SHIFT[1], A]);
    desk.keys(&[0x2f]);
    desk.keys(&[0x1e]);
    assert_eq!(desk.text(), "AaÈ1");
    desk.keys(&[0x59]);
    desk.keys(&[code::NUM_LOCK]);
    desk.keys(&[0x59]);
    desk.keys(&[0x57]);
    assert_eq!(desk.text(), "1+");

    let mut american = Desk::new(KeyboardLayout::American);
    american.keys(&[0x33]);
    american.keys(&[code::SHIFT[0], 0x1f]);
    american.keys(&[0x64]);
    assert_eq!(american.text(), ";@");
}

#[test]
fn other_layouts_write_what_is_printed_on_the_keys() {
    let (shift, alt_gr) = (code::SHIFT[0], code::ALT_GR);
    let write = |layout, keys: &[&[u16]]| {
        let mut desk = Desk::new(layout);
        for keys in keys {
            desk.keys(keys);
        }
        desk.text()
    };
    // Dalla fila in alto: Q, W, poi A, Z, M, e le cifre con Maiusc.
    let french: [&[u16]; 9] = [
        &[0x14],
        &[0x1a],
        &[A],
        &[0x1d],
        &[0x33],
        &[0x10],
        &[0x1f],
        &[shift, 0x1f],
        &[alt_gr, 0x27],
    ];
    assert_eq!(write(KeyboardLayout::French, &french), "azqwm,é2@");
    let german: [&[u16]; 6] = [
        &[0x1c],
        &[0x1d],
        &[0x2d],
        &[shift, 0x33],
        &[alt_gr, 0x14],
        &[alt_gr, 0x10],
    ];
    assert_eq!(write(KeyboardLayout::German, &german), "zyßÖ@µ");
    let spanish: [&[u16]; 4] = [&[0x33], &[0x2e], &[shift, 0x2e], &[alt_gr, 0x1f]];
    assert_eq!(write(KeyboardLayout::Spanish, &spanish), "ñ¡¿@");
    let british: [&[u16]; 5] = [
        &[shift, 0x20],
        &[0x32],
        &[shift, 0x1f],
        &[0x64],
        &[alt_gr, shift, 0x08],
    ];
    assert_eq!(write(KeyboardLayout::British, &british), "£#\"\\É");
    // Con Bloc Maiusc i segni su AltGr restano quelli.
    let capital: [&[u16]; 3] = [&[code::CAPS_LOCK], &[alt_gr, 0x10], &[0x2d]];
    assert_eq!(write(KeyboardLayout::German, &capital), "µß");
}

/// Ciò che scrivono tutti i tasti delle lettere e dei segni, con Maiusc o senza.
fn all_keys(layout: KeyboardLayout, held: &[u16]) -> String {
    let mut desk = Desk::new(layout);
    let codes = (0x04..=0x27).chain(0x2d..=0x31).chain(0x33..=0x38);
    for code in codes.chain([0x64]) {
        let mut keys = held.to_vec();
        keys.push(code);
        desk.keys(&keys);
    }
    desk.text()
}

/// Confrontato con le tabelle `xkeyboard-config` di Linux.
#[test]
fn other_alphabets_are_where_linux_puts_them() {
    let shift = [code::SHIFT[0]];
    for (layout, plain, shifted) in [
        (
            KeyboardLayout::Russian,
            "фисвуапршолдьтщзйкыегмцчня1234567890-=хъ\\жэёбю./",
            "ФИСВУАПРШОЛДЬТЩЗЙКЫЕГМЦЧНЯ!\"№;%:?*()_+ХЪ/ЖЭЁБЮ,|",
        ),
        (
            KeyboardLayout::Ukrainian,
            "фисвуапршолдьтщзйкіегмцчня1234567890-=хїґжє'бю./",
            "ФИСВУАПРШОЛДЬТЩЗЙКІЕГМЦЧНЯ!\"№;%:?*()_+ХЇҐЖЄʼБЮ,|",
        ),
        (
            KeyboardLayout::Greek,
            // L'accento sta sul tasto dopo la lambda, e qui precede un apostrofo.
            "αβψδεφγηιξκλμνοπ;ρστθωςχυζ1234567890-=[]\\´'`,./<",
            "ΑΒΨΔΕΦΓΗΙΞΚΛΜΝΟΠ:ΡΣΤΘΩΣΧΥΖ!@#$%^&*()_+{}|¨\"~<>?>",
        ),
        (
            KeyboardLayout::Hebrew,
            "שנבגקכעיןחלךצמםפ/רדאוה'סטז1234567890-=][\\ף,;תץ.<",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ!@#$%^&*)(_+}{|:\"~><?>",
        ),
        (
            KeyboardLayout::Arabic,
            // Il tasto della B scrive due lettere.
            "شلاؤيثبلاهتنمةىخحضقسفعرصءغئ1234567890-=جد\\كطذوزظ|",
            concat!(
                "\u{650}لآ}]\u{64f}[لأأ÷ـ،/'آ×؛\u{64e}\u{64c}\u{64d}لإ`{\u{64b}\u{652}إ~",
                "!@#$%^&*)(_+<>|:\"\u{651},.؟…"
            ),
        ),
    ] {
        assert_eq!(all_keys(layout, &[]), plain, "{layout:?}");
        assert_eq!(all_keys(layout, &shift), shifted, "{layout:?}");
    }
    let mut desk = Desk::new(KeyboardLayout::Greek);
    let keys: [&[u16]; 6] = [
        &[0x33],
        &[0x04],
        &[shift[0], 0x33],
        &[0x0c],
        &[code::ALT_GR, 0x0c],
        &[code::ALT_GR, 0x08],
    ];
    for keys in keys {
        desk.keys(keys);
    }
    assert_eq!(desk.text(), "άϊΐ€");

    let mut desk = Desk::new(KeyboardLayout::Polish);
    for keys in [&[code::ALT_GR, 0x0f][..], &[code::ALT_GR, shift[0], 0x1d]] {
        desk.keys(keys);
    }
    // Bloc Maiusc e Maiusc si annullano in ogni alfabeto.
    assert_eq!(desk.text(), "łŻ");
    let mut desk = Desk::new(KeyboardLayout::Russian);
    desk.keys(&[code::CAPS_LOCK]);
    desk.keys(&[0x04]);
    desk.keys(&[shift[0], 0x04]);
    desk.keys(&[0x2f]);
    assert_eq!(desk.text(), "ФфХ");
}

#[test]
fn a_shortcut_switches_to_latin_letters_and_back() {
    let switch = [code::CONTROL[0], code::SYSTEM[0], 0x2c];
    let mut desk = Desk::new(KeyboardLayout::Ukrainian);
    desk.keys(&[0x04]);
    desk.keys(&switch);
    desk.keys(&[0x04]);
    desk.keys(&switch);
    desk.keys(&[0x04]);
    assert_eq!(desk.text(), "фaф");
    // Con le lettere latine non cambia nulla.
    let mut desk = Desk::new(KeyboardLayout::German);
    desk.keys(&switch);
    desk.keys(&[0x33]);
    assert_eq!(desk.text(), "ö");
}

#[test]
fn shortcuts_keep_their_latin_letters() {
    // Il primo tasto delle lettere, che in greco scrive un segno.
    for layout in [KeyboardLayout::Greek, KeyboardLayout::Russian] {
        let key = <&Layout>::from(layout).key(0x14);
        assert_eq!(key, Some(Key::Character('q')));
    }
}

#[test]
fn a_dead_key_puts_an_accent_on_the_next_letter() {
    const ACUTE: u16 = 0x34;
    let mut desk = Desk::new(KeyboardLayout::Spanish);
    let shift = code::SHIFT[0];
    let e = 0x08;
    desk.keys(&[ACUTE]);
    assert_eq!(desk.text(), "");
    desk.keys(&[e]);
    desk.keys(&[e]);
    // Maiusc tra i due tasti non annulla l'accento.
    desk.keys(&[shift, ACUTE]);
    desk.keys(&[shift, 0x18]);
    assert_eq!(desk.text(), "éeÜ");
    desk.keys(&[ACUTE]);
    desk.keys(&[0x2c]);
    desk.keys(&[ACUTE]);
    desk.keys(&[0x15]);
    desk.keys(&[ACUTE]);
    desk.keys(&[ACUTE]);
    assert_eq!(desk.text(), "´´r´´");
    // Un tasto che non scrive lo annulla, e così un'altra finestra.
    desk.keys(&[ACUTE]);
    desk.keys(&[code::LEFT]);
    desk.keys(&[e]);
    assert_eq!(desk.text(), "e");
    desk.keys(&[ACUTE]);
    desk.open(WindowId(WINDOW.0 + 1));
    desk.keys(&[e]);
    let events = desk.events(WindowId(WINDOW.0 + 1));
    assert!(events.contains(&WindowEvent::Text('e')));
}

#[test]
fn a_new_layout_is_used_from_the_next_key() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.keys(&[0x33]);
    desk.windows.set_keyboard(KeyboardLayout::American);
    desk.keys(&[0x33]);
    assert_eq!(desk.text(), "ò;");
}

#[test]
fn control_and_system_do_not_write() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.keys(&[code::CONTROL[0], A]);
    desk.keys(&[code::ALT, A]);
    let events = desk.events(WINDOW);
    let keys = |wanted: fn(nova_display_protocol::Modifiers) -> bool| {
        events.iter().any(|kind| {
            matches!(kind, WindowEvent::Key { code: A, is_pressed: true, modifiers, .. } if wanted(*modifiers))
        })
    };
    assert!(keys(|held| held.control && !held.alt));
    assert!(keys(|held| held.alt && !held.control));
    assert!(
        !events
            .iter()
            .any(|kind| matches!(kind, WindowEvent::Text(_)))
    );
}

#[test]
fn a_held_key_repeats_until_released() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.key(A, true);
    let first = desk.input.next_tick().unwrap();
    assert_eq!(first, desk.now + Duration::from_millis(500));
    desk.input
        .tick(first - Duration::from_millis(1), &mut desk.windows);
    assert_eq!(desk.text(), "a");
    // Un lungo ritardo produce una sola ripetizione.
    let late = first + Duration::from_secs(1);
    desk.input.tick(late, &mut desk.windows);
    assert_eq!(desk.text(), "a");
    assert_eq!(
        desk.input.next_tick(),
        Some(late + Duration::from_millis(33))
    );
    desk.key(A, false);
    assert_eq!(desk.input.next_tick(), None);
    // I modificatori non si ripetono.
    desk.key(code::SHIFT[0], true);
    assert_eq!(desk.input.next_tick(), None);
}

#[test]
fn a_key_released_before_a_delay_does_not_repeat() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.key(A, true);
    let due = desk.input.next_tick().unwrap();
    // Il servizio si ferma oltre l'attesa, e trova insieme il rilascio e l'ora di ripetere: legge prima gli eventi.
    desk.key(A, false);
    assert_eq!(desk.input.next_tick(), None);
    desk.input
        .tick(due + Duration::from_secs(1), &mut desk.windows);
    assert_eq!(desk.text(), "a");
}

#[test]
fn a_lost_device_releases_what_it_held() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.point(960, 560);
    desk.button(true);
    desk.key(A, true);
    desk.events(WINDOW);
    desk.send(KEYBOARD, &[EventKind::Lost]);
    assert_eq!(desk.input.next_tick(), None);
    assert!(desk.events(WINDOW).iter().any(|kind| matches!(
        kind,
        WindowEvent::Key {
            code: A,
            is_pressed: false,
            ..
        }
    )));
    desk.input.remove(MOUSE, &mut desk.windows, desk.now);
    let events = desk.events(WINDOW);
    assert!(events.contains(&WindowEvent::PointerLeft), "{events:?}");
    let is_click = |kind: &WindowEvent| matches!(kind, WindowEvent::PointerButton { .. });
    assert!(!events.iter().any(is_click), "{events:?}");
    // Un dispositivo sconosciuto non ha effetto.
    desk.button(true);
    assert!(!desk.events(WINDOW).iter().any(is_click));
}

#[test]
fn a_slow_pointer_loses_no_movement() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.input.set_pointer_speed(25);
    for _ in 0..4 {
        desk.send(MOUSE, &[EventKind::Moved { x: 1, y: -1 }]);
    }
    assert_eq!(desk.windows.pointer_position(), at(961, 539));
    desk.input.set_pointer_speed(300);
    desk.send(MOUSE, &[EventKind::Moved { x: 10, y: 0 }]);
    assert_eq!(desk.windows.pointer_position(), at(991, 539));
}

#[test]
fn the_pointer_moves_on_the_screens_and_clicks() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    assert_eq!(desk.input.cursor(&desk.windows), None);
    desk.send(MOUSE, &[EventKind::Moved { x: 0, y: 0 }]);
    assert_eq!(desk.windows.pointer_position(), at(960, 540));
    assert_eq!(desk.input.cursor(&desk.windows), Some(Cursor::Arrow));

    // Lo schermo a destra è più basso: il puntatore resta dove c'è un'immagine.
    desk.send(MOUSE, &[EventKind::Moved { x: 1500, y: 500 }]);
    let position = desk.windows.pointer_position();
    assert_eq!(
        (position.x / Point::UNIT, position.y / Point::UNIT),
        (2460, 719)
    );
    desk.send(
        MOUSE,
        &[EventKind::Moved {
            x: i32::MAX,
            y: i32::MIN,
        }],
    );
    let position = desk.windows.pointer_position();
    assert_eq!(
        (position.x / Point::UNIT, position.y / Point::UNIT),
        (3199, 0)
    );

    let last = MAX_POSITION;
    desk.send(MOUSE, &[EventKind::Position { x: last, y: last }]);
    let position = desk.windows.pointer_position();
    assert_eq!(
        (position.x / Point::UNIT, position.y / Point::UNIT),
        (1919, 1079)
    );

    desk.point(960, 560);
    desk.events(WINDOW);
    desk.button(true);
    desk.button(false);
    let presses: Vec<_> = desk
        .events(WINDOW)
        .into_iter()
        .filter_map(|kind| match kind {
            WindowEvent::PointerButton {
                button, is_pressed, ..
            } => Some((button, is_pressed)),
            _ => None,
        })
        .collect();
    assert_eq!(presses, [(Button::Primary, true), (Button::Primary, false)]);

    desk.fingers(nova_input::Phase::Down, 1, 30_000);
    assert_eq!(desk.input.cursor(&desk.windows), None);
}

#[test]
fn the_wheel_scrolls_by_notches() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.point(960, 560);
    desk.events(WINDOW);
    desk.send(MOUSE, &[EventKind::Scrolled { x: 0, y: NOTCH }]);
    let amount = desk.events(WINDOW).into_iter().find_map(|kind| match kind {
        WindowEvent::Scrolled { amount, .. } => Some(amount),
        _ => None,
    });
    let amount = amount.unwrap();
    // Verso il basso mostra ciò che sta sotto.
    assert_eq!((amount.x, amount.y), (0, 48 * Point::UNIT));
}

#[test]
fn shortcuts_act_on_windows_and_stay_out_of_programs() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.open(WindowId(2));
    let key = |window| WindowKey {
        client: desk.client,
        window,
    };
    let (first, second) = (key(WINDOW), key(WindowId(2)));
    assert_eq!(desk.windows.focused(), Some(second));
    assert_eq!(desk.keys(&[code::ALT, TAB]), None);
    assert_eq!(desk.windows.focused(), Some(first));
    desk.events(WINDOW);

    desk.keys(&[code::SYSTEM[0], code::UP]);
    assert!(desk.windows.window(first).unwrap().is_maximized());
    // Ridotte a icona tutte e due, Alt+Tab richiama l'ultima usata.
    desk.keys(&[code::ALT, TAB]);
    desk.keys(&[code::SYSTEM[0], code::DOWN]);
    assert_eq!(desk.windows.focused(), Some(first));
    desk.keys(&[code::SYSTEM[0], code::DOWN]);
    assert_eq!(desk.windows.focused(), None);
    desk.keys(&[code::ALT, TAB]);
    assert_eq!(desk.windows.focused(), Some(first));
    desk.events(WINDOW);
    desk.keys(&[code::ALT, F4]);
    let events = desk.events(WINDOW);
    assert!(events.contains(&WindowEvent::CloseRequested), "{events:?}");
    let is_press = |kind: &WindowEvent| {
        matches!(
            kind,
            WindowEvent::Key {
                code: F4 | code::UP | TAB,
                is_pressed: true,
                ..
            }
        )
    };
    assert!(!events.iter().any(is_press), "{events:?}");

    // La panoramica è della Desktop Shell.
    let asked = desk.keys(&[code::SYSTEM[0], TAB]);
    assert_eq!(asked, Some(Operation::WindowOverview));
}

#[test]
fn arrows_move_and_resize_the_window() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    let start = desk.bounds();
    desk.keys(&[code::ALT, F7]);
    desk.keys(&[code::RIGHT]);
    desk.keys(&[code::SHIFT[0], code::DOWN]);
    // I tasti che non servono non finiscono nel programma.
    desk.keys(&[A]);
    assert_eq!(desk.text(), "");
    let moved = Bounds::new(start.x + 16, start.y + 1, start.width, start.height);
    assert_eq!(desk.bounds(), moved);
    desk.keys(&[code::ENTER]);
    desk.keys(&[A]);
    assert_eq!(desk.text(), "a");

    desk.keys(&[code::ALT, F8]);
    desk.keys(&[code::RIGHT]);
    desk.keys(&[code::DOWN]);
    assert_eq!(
        desk.bounds(),
        Bounds::new(moved.x, moved.y, moved.width + 16, moved.height + 16)
    );
    desk.keys(&[code::ESCAPE]);
    assert_eq!(desk.bounds(), moved);

    // Annullare riporta anche una finestra ingrandita com'era.
    desk.keys(&[code::SYSTEM[0], code::UP]);
    desk.keys(&[code::ALT, F7]);
    desk.keys(&[code::LEFT]);
    desk.keys(&[code::ESCAPE]);
    let window = desk
        .windows
        .window(desk.windows.focused().unwrap())
        .unwrap();
    assert!(window.is_maximized());
    assert_eq!(window.normal_bounds(), moved);
}

#[test]
fn reader_can_be_called_before_the_login() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    let shortcut = [code::CONTROL[0], code::SYSTEM[0], code::ENTER];
    desk.keys(&shortcut);
    assert!(desk.input.take_reader_request());
    assert!(!desk.input.take_reader_request());
    assert_eq!(desk.text(), "");
    desk.windows.lock();
    desk.keys(&shortcut);
    assert!(desk.input.take_reader_request());
    desk.keys(&[code::ENTER]);
    assert!(!desk.input.take_reader_request());
}

#[test]
fn one_finger_belongs_to_the_program() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.fingers(nova_input::Phase::Down, 1, 33_000);
    desk.fingers(nova_input::Phase::Up, 1, 33_000);
    let phases: Vec<_> = desk
        .events(WINDOW)
        .into_iter()
        .filter_map(|kind| match kind {
            WindowEvent::Touch { phase, .. } => Some(phase),
            _ => None,
        })
        .collect();
    assert_eq!(phases, [Phase::Down, Phase::Up]);
}

#[test]
fn a_gesture_belongs_to_the_window_where_it_starts() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    let gestures = Gestures::default().changed("gesto-in = prova swipe:3:su impostazioni");
    desk.gestures = Some(Recognizer::new(&gestures.unwrap()).unwrap());
    // La prima volta le dita partono dalla finestra, la seconda dallo sfondo e vi passano sopra.
    let mut asked = |start: u16| {
        desk.fingers(nova_input::Phase::Down, 3, start);
        for step in 1..=5 {
            desk.fingers(nova_input::Phase::Moved, 3, start - 2_000 * step);
        }
        desk.fingers(nova_input::Phase::Up, 3, start - 10_000)
    };
    assert_eq!(asked(36_000), Some(Operation::Settings));
    assert_eq!(asked(65_000), None);
    assert_eq!(asked(36_000), Some(Operation::Settings));
}

#[test]
fn four_fingers_belong_to_the_system() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.fingers(nova_input::Phase::Down, 4, 36_000);
    let mut asked = None;
    for y in [34_000, 32_000, 30_000, 28_000, 26_000] {
        asked = asked.or(desk.fingers(nova_input::Phase::Moved, 4, y));
    }
    // Il gesto si può ancora abbandonare: l'operazione parte quando finisce.
    assert_eq!(asked, None);
    let cancelled = desk.events(WINDOW);
    assert!(
        cancelled.iter().any(|kind| matches!(
            kind,
            WindowEvent::Touch {
                phase: Phase::Cancelled,
                ..
            }
        )),
        "{cancelled:?}"
    );
    let asked = desk.fingers(nova_input::Phase::Up, 4, 26_000);
    assert_eq!(asked, Some(Operation::WindowOverview));
    let after = desk.events(WINDOW);
    assert!(
        !after
            .iter()
            .any(|kind| matches!(kind, WindowEvent::Touch { .. })),
        "{after:?}"
    );
}

#[test]
fn without_gestures_everything_else_works() {
    let mut desk = Desk::new(KeyboardLayout::Italian);
    desk.gestures = None;
    desk.fingers(nova_input::Phase::Down, 4, 36_000);
    for y in [32_000, 26_000] {
        assert_eq!(desk.fingers(nova_input::Phase::Moved, 4, y), None);
    }
    assert_eq!(desk.fingers(nova_input::Phase::Up, 4, 26_000), None);
    // Le dita restano alla finestra, fino alla fine.
    let phases: Vec<_> = desk
        .events(WINDOW)
        .into_iter()
        .filter_map(|kind| match kind {
            WindowEvent::Touch { phase, .. } => Some(phase),
            _ => None,
        })
        .collect();
    assert_eq!(phases.first(), Some(&Phase::Down));
    assert_eq!(phases.last(), Some(&Phase::Up));
    assert!(!phases.contains(&Phase::Cancelled));
    desk.keys(&[A]);
    assert_eq!(desk.text(), "a");
}
