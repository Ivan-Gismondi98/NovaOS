extern crate std;

use std::vec;
use std::vec::Vec;

use nova_input::Phase;

use super::*;

/// Dispositivo con questi codici e, per ogni posizione, questi valori.
fn device(codes: &[(u16, &[u16])], ranges: &[(u16, i32, i32)]) -> Translator {
    try_device(codes, ranges).unwrap()
}

fn try_device(
    codes: &[(u16, &[u16])],
    ranges: &[(u16, i32, i32)],
) -> Result<Translator, EmptyRange> {
    Translator::new(|question, argument, answer| {
        let argument = u16::from(argument);
        // Ciò che segue la risposta non conta.
        answer.fill(0xff);
        if question == CODES {
            let Some((_, codes)) = codes.iter().find(|(kind, _)| *kind == argument) else {
                return 0;
            };
            answer[..100].fill(0);
            for code in *codes {
                answer[usize::from(code / 8)] |= 1 << (code % 8);
            }
            return 100;
        }
        assert_eq!(question, RANGE);
        let range = ranges.iter().find(|(axis, ..)| *axis == argument);
        let Some((_, minimum, maximum)) = range else {
            return 0;
        };
        answer[..4].copy_from_slice(&minimum.to_le_bytes());
        answer[4..8].copy_from_slice(&maximum.to_le_bytes());
        20
    })
}

fn add(translator: &mut Translator, kind: u16, code: u16, value: i32) -> Output<'_> {
    let [a, b] = kind.to_le_bytes();
    let [c, d] = code.to_le_bytes();
    let [e, f, g, h] = value.to_le_bytes();
    translator.add([a, b, c, d, e, f, g, h])
}

/// Un gruppo completo.
fn group(translator: &mut Translator, changes: &[(u16, u16, i32)]) -> Vec<EventKind> {
    for (kind, code, value) in changes {
        assert_eq!(add(translator, *kind, *code, *value), Output::Nothing);
    }
    match add(translator, kind::END, REPORT, 0) {
        Output::Nothing => vec![],
        Output::Events(kinds) => kinds.to_vec(),
        Output::Lost => panic!("gruppo perso"),
    }
}

fn key(code: u16, is_pressed: bool) -> EventKind {
    EventKind::Key { code, is_pressed }
}

const SHIFT: u16 = 42;
const A: u16 = 30;
const LEFT: u16 = 0x110;

#[test]
fn keys_are_reported_once() {
    let mut keyboard = device(&[(kind::KEY, &[A, SHIFT, 0x1d0])], &[]);
    let expected = Description {
        has_keys: true,
        ..Description::default()
    };
    assert_eq!(keyboard.description(), expected);
    let press = [(kind::KEY, SHIFT, 1), (kind::KEY, A, 1)];
    let pressed = [key(0xe1, true), key(0x04, true)];
    assert_eq!(group(&mut keyboard, &press), pressed);
    // Ripetizioni, tasti già premuti, tasti e tipi sconosciuti.
    let useless = [
        (kind::KEY, A, 2),
        (kind::KEY, A, 1),
        (kind::KEY, 0x1d0, 1),
        (4, 4, 4),
    ];
    assert_eq!(group(&mut keyboard, &useless), []);
    let release = [(kind::KEY, A, 0)];
    assert_eq!(group(&mut keyboard, &release), [key(0x04, false)]);

    // Chi arriva dopo non sa che un tasto era premuto.
    keyboard.reset();
    assert_eq!(group(&mut keyboard, &[(kind::KEY, SHIFT, 0)]), []);
    assert_eq!(group(&mut keyboard, &press), pressed);
}

#[test]
fn a_click_follows_the_movement() {
    let codes: [(u16, &[u16]); 2] = [
        (kind::KEY, &[LEFT, 0x111]),
        (
            kind::RELATIVE,
            &[relative::X, relative::Y, relative::WHEEL_Y],
        ),
    ];
    let mut mouse = device(&codes, &[]);
    let expected = Description {
        has_motion: true,
        has_buttons: true,
        has_wheel: true,
        ..Description::default()
    };
    assert_eq!(mouse.description(), expected);
    let changes = [
        (kind::KEY, LEFT, 1),
        (kind::RELATIVE, relative::X, 5),
        (kind::RELATIVE, relative::Y, -7),
        (kind::RELATIVE, relative::X, 2),
        (kind::RELATIVE, relative::WHEEL_Y, -1),
    ];
    let expected = [
        EventKind::Moved { x: 7, y: -7 },
        EventKind::Button {
            button: Button::Left,
            is_pressed: true,
        },
        // Verso l'utente: si vede ciò che sta in basso.
        EventKind::Scrolled { x: 0, y: NOTCH },
    ];
    assert_eq!(group(&mut mouse, &changes), expected);
    assert_eq!(group(&mut mouse, &[]), []);
    let extreme = [(kind::RELATIVE, relative::WHEEL_Y, i32::MIN); 2];
    let scrolled = [EventKind::Scrolled { x: 0, y: i32::MAX }];
    assert_eq!(group(&mut mouse, &extreme), scrolled);
}

#[test]
fn a_fine_wheel_is_not_counted_twice() {
    let wheels = [
        relative::WHEEL_X,
        relative::WHEEL_Y,
        relative::FINE_WHEEL_X,
        relative::FINE_WHEEL_Y,
    ];
    let mut mouse = device(&[(kind::RELATIVE, &wheels)], &[]);
    let changes = [
        (kind::RELATIVE, relative::FINE_WHEEL_X, 30),
        (kind::RELATIVE, relative::WHEEL_X, 1),
        (kind::RELATIVE, relative::FINE_WHEEL_Y, 40),
        (kind::RELATIVE, relative::WHEEL_Y, 1),
    ];
    let expected = [EventKind::Scrolled { x: 30, y: -40 }];
    assert_eq!(group(&mut mouse, &changes), expected);
}

#[test]
fn positions_cover_the_whole_surface() {
    let codes: [(u16, &[u16]); 2] = [
        (kind::KEY, &[SINGLE_TOUCH]),
        (kind::ABSOLUTE, &[absolute::X, absolute::Y]),
    ];
    let ranges = [(absolute::X, 0, 0x7fff), (absolute::Y, -100, 100)];
    let mut tablet = device(&codes, &ranges);
    assert!(tablet.description().has_position && tablet.description().has_buttons);
    let mut place = |x, y| {
        let changes = [
            (kind::ABSOLUTE, absolute::X, x),
            (kind::ABSOLUTE, absolute::Y, y),
        ];
        group(&mut tablet, &changes)
    };
    let position = |x, y| vec![EventKind::Position { x, y }];
    assert_eq!(place(0x7fff, 100), position(MAX_POSITION, MAX_POSITION));
    assert_eq!(place(0x7fff, 100), []);
    assert_eq!(place(0, -100), position(0, 0));
    assert_eq!(place(0x4000, 0), position(32769, 32768));
    // Valori impossibili.
    assert_eq!(place(i32::MIN, i32::MAX), position(0, MAX_POSITION));

    for range in [(absolute::X, 5, 5), (absolute::X, 5, 4)] {
        assert!(try_device(&codes, &[range, ranges[1]]).is_err());
    }
}

fn touch(finger: u8, phase: Phase, x: u16, y: u16) -> EventKind {
    EventKind::Touch {
        finger,
        phase,
        x,
        y,
    }
}

#[test]
fn fingers_start_move_and_end() {
    const AXES: [u16; 6] = [
        absolute::X,
        absolute::Y,
        absolute::FINGER,
        absolute::CONTACT,
        absolute::TOUCH_X,
        absolute::TOUCH_Y,
    ];
    let maximum = i32::from(MAX_POSITION);
    let ranges = [
        (absolute::FINGER, 0, 9),
        (absolute::TOUCH_X, 0, maximum),
        (absolute::TOUCH_Y, 0, maximum),
    ];
    let codes: [(u16, &[u16]); 2] = [(kind::KEY, &[SINGLE_TOUCH]), (kind::ABSOLUTE, &AXES)];
    let mut screen = device(&codes, &ranges);
    let expected = Description {
        fingers: 10,
        ..Description::default()
    };
    assert_eq!(screen.description(), expected);
    let set = |code, value| (kind::ABSOLUTE, code, value);

    // Senza indicare il dito vale il primo.
    let first = [
        (kind::KEY, SINGLE_TOUCH, 1),
        set(absolute::CONTACT, 7),
        set(absolute::TOUCH_X, 10),
        set(absolute::TOUCH_Y, 20),
        set(absolute::X, 10),
    ];
    let down = touch(0, Phase::Down, 10, 20);
    assert_eq!(group(&mut screen, &first), [down]);
    let second = [
        set(absolute::TOUCH_X, 11),
        set(absolute::FINGER, 3),
        set(absolute::CONTACT, 8),
        set(absolute::TOUCH_X, 30),
        set(absolute::TOUCH_Y, 40),
    ];
    let expected = [
        touch(0, Phase::Moved, 11, 20),
        touch(3, Phase::Down, 30, 40),
    ];
    assert_eq!(group(&mut screen, &second), expected);
    // Un dito alzato e subito riabbassato.
    let replaced = [set(absolute::CONTACT, 9), set(absolute::TOUCH_X, 31)];
    let expected = [touch(3, Phase::Up, 30, 40), touch(3, Phase::Down, 31, 40)];
    assert_eq!(group(&mut screen, &replaced), expected);
    // Dita oltre il limite.
    for finger in [16, -1, i32::MAX] {
        let outside = [set(absolute::FINGER, finger), set(absolute::CONTACT, 1)];
        assert_eq!(group(&mut screen, &outside), []);
    }

    // Dopo una perdita le dita già appoggiate non producono nulla fino alla loro fine.
    screen.reset();
    let moved = [set(absolute::FINGER, 0), set(absolute::TOUCH_Y, 21)];
    assert_eq!(group(&mut screen, &moved), []);
    assert_eq!(group(&mut screen, &[set(absolute::CONTACT, -1)]), []);
    let again = [set(absolute::CONTACT, 10)];
    let down = touch(0, Phase::Down, 11, 21);
    assert_eq!(group(&mut screen, &again), [down]);
    let end = [set(absolute::CONTACT, -1)];
    assert_eq!(group(&mut screen, &end), [touch(0, Phase::Up, 11, 21)]);
}

#[test]
fn losses_are_reported() {
    let mut keyboard = device(&[(kind::KEY, &[A])], &[]);
    add(&mut keyboard, kind::KEY, A, 1);
    assert_eq!(add(&mut keyboard, kind::END, DROPPED, 0), Output::Lost);
    assert_eq!(group(&mut keyboard, &[]), []);
    keyboard.reset();
    // Più cambiamenti di quanti ne contenga un gruppo.
    for index in 0..=MAX_KINDS {
        add(&mut keyboard, kind::KEY, A, i32::from(index % 2 == 0));
    }
    assert_eq!(add(&mut keyboard, kind::END, REPORT, 0), Output::Lost);
    keyboard.reset();
    let press = [(kind::KEY, A, 1)];
    assert_eq!(group(&mut keyboard, &press), [key(0x04, true)]);
}
