extern crate std;

use std::vec::Vec;

use nova_input::{Button, EventKind, MAX_POSITION, NOTCH};

use crate::{Device, Error, Output};

/// Tastiera dell'appendice B.1 dello standard HID 1.11, con le spie.
const KEYBOARD: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x05, 0x75, 0x01,
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01, 0x95, 0x06,
    0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, 0xc0,
];
/// Mouse con cinque pulsanti e rotellina, movimenti da 8 bit.
const MOUSE: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x05,
    0x15, 0x00, 0x25, 0x01, 0x95, 0x05, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x03, 0x81, 0x01,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x75, 0x08, 0x95, 0x03,
    0x81, 0x06, 0xc0, 0xc0,
];
/// Tavoletta con posizioni da 0 a 0x7fff e tre pulsanti.
const TABLET: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x03,
    0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x05, 0x81, 0x01,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x02, 0x81,
    0x02, 0xc0, 0xc0,
];

fn key(code: u16, is_pressed: bool) -> EventKind {
    EventKind::Key { code, is_pressed }
}

fn button(button: Button, is_pressed: bool) -> EventKind {
    EventKind::Button { button, is_pressed }
}

/// Con i valori di un rapporto dopo l'altro, in un solo insieme numerato.
fn numbered() -> Vec<u8> {
    let mut data = Vec::new();
    for (number, description) in [(1, KEYBOARD), (2, MOUSE)] {
        // Il numero segue l'apertura della raccolta.
        data.extend_from_slice(&description[..6]);
        data.extend_from_slice(&[0x85, number]);
        data.extend_from_slice(&description[6..]);
    }
    data
}

#[test]
fn keys_are_pressed_and_released_once() {
    let mut device = Device::new(KEYBOARD).unwrap();
    assert!(device.has_keys() && !device.has_motion());
    // Maiusc sinistro e A insieme.
    let events = [key(0x04, true), key(0xe1, true)];
    let report = [2, 0, 4, 0, 0, 0, 0, 0];
    assert_eq!(device.add(&report), Output::Events(&events));
    assert_eq!(device.add(&report), Output::Nothing);
    // B si aggiunge, e i codici cambiano posto.
    let events = [key(0x05, true)];
    assert_eq!(
        device.add(&[2, 0, 5, 4, 0, 0, 0, 0]),
        Output::Events(&events)
    );
    let events = [key(0x04, false), key(0x05, false), key(0xe1, false)];
    assert_eq!(device.add(&[0; 8]), Output::Events(&events));
}

#[test]
fn too_many_keys_change_nothing() {
    let mut device = Device::new(KEYBOARD).unwrap();
    device.add(&[0, 0, 4, 5, 0, 0, 0, 0]);
    assert_eq!(device.add(&[2, 0, 1, 1, 1, 1, 1, 1]), Output::Nothing);
    let events = [key(0x05, false)];
    assert_eq!(
        device.add(&[0, 0, 4, 0, 0, 0, 0, 0]),
        Output::Events(&events)
    );
}

#[test]
fn a_new_receiver_does_not_learn_what_was_pressed() {
    let mut device = Device::new(KEYBOARD).unwrap();
    device.add(&[2, 0, 4, 0, 0, 0, 0, 0]);
    device.reset();
    let events = [key(0x05, true)];
    assert_eq!(
        device.add(&[2, 0, 4, 5, 0, 0, 0, 0]),
        Output::Events(&events)
    );
    // Il rilascio di A resta taciuto; poi A torna un tasto come gli altri.
    assert_eq!(device.add(&[2, 0, 5, 0, 0, 0, 0, 0]), Output::Nothing);
    let events = [key(0x04, true)];
    assert_eq!(
        device.add(&[2, 0, 5, 4, 0, 0, 0, 0]),
        Output::Events(&events)
    );
    let events = [key(0x04, false), key(0x05, false)];
    assert_eq!(device.release(), Output::Events(&events));
    assert_eq!(device.release(), Output::Nothing);
}

#[test]
fn a_click_follows_the_movement() {
    let mut device = Device::new(MOUSE).unwrap();
    assert!(!device.has_keys() && device.has_motion());
    assert_eq!(device.report_length(), 4);
    let events = [
        EventKind::Moved { x: 5, y: -7 },
        button(Button::Left, true),
        button(Button::Forward, true),
        EventKind::Scrolled { x: 0, y: -NOTCH },
    ];
    // I bit dopo i cinque pulsanti non hanno significato.
    assert_eq!(device.add(&[0xf1, 5, 0xf9, 1]), Output::Events(&events));
    let events = [button(Button::Left, false), button(Button::Forward, false)];
    assert_eq!(device.add(&[0; 4]), Output::Events(&events));
}

#[test]
fn positions_cover_the_whole_surface() {
    let mut device = Device::new(TABLET).unwrap();
    assert!(device.has_position() && !device.has_motion());
    let position = |x, y| [EventKind::Position { x, y }];
    let events = position(MAX_POSITION, 0);
    assert_eq!(device.add(&[0, 0xff, 0x7f, 0, 0]), Output::Events(&events));
    assert_eq!(device.add(&[0, 0xff, 0x7f, 0, 0]), Output::Nothing);
    // Un valore oltre il massimo resta sul bordo.
    assert_eq!(device.add(&[0, 0xff, 0xff, 0, 0]), Output::Nothing);
    let events = position(32769, 16384);
    assert_eq!(device.add(&[0, 0, 0x40, 0, 0x20]), Output::Events(&events));
}

#[test]
fn each_numbered_report_keeps_its_own_state() {
    let mut device = Device::new(&numbered()).unwrap();
    assert!(device.has_keys() && device.has_motion());
    assert_eq!(device.report_length(), 9);
    let events = [key(0x04, true)];
    assert_eq!(
        device.add(&[1, 0, 0, 4, 0, 0, 0, 0, 0]),
        Output::Events(&events)
    );
    let events = [EventKind::Moved { x: 1, y: 1 }];
    assert_eq!(device.add(&[2, 0, 1, 1, 0]), Output::Events(&events));
    assert_eq!(device.add(&[3, 1, 1, 1, 1]), Output::Nothing);
    assert_eq!(device.add(&[]), Output::Nothing);
    let events = [key(0x04, false)];
    assert_eq!(
        device.add(&[1, 0, 0, 0, 0, 0, 0, 0, 0]),
        Output::Events(&events)
    );
}

#[test]
fn a_keyboard_with_one_bit_per_key_works() {
    // 104 bit dal codice 4, senza riempimento.
    let mut device = Device::new(&[
        0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0x04, 0x29, 0x6b, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x68, 0x81, 0x02, 0xc0,
    ])
    .unwrap();
    let mut report = [0; 13];
    (report[0], report[12]) = (1, 0x80);
    let events = [key(0x04, true), key(0x6b, true)];
    assert_eq!(device.add(&report), Output::Events(&events));
    // Più cambiamenti di quanti ne contenga un gruppo.
    assert_eq!(device.add(&[0xff; 13]), Output::Lost);
}

#[test]
fn short_reports_have_no_effect() {
    let mut device = Device::new(MOUSE).unwrap();
    for length in 0..4 {
        assert_eq!(device.add(&[0xff; 4][..length]), Output::Nothing);
    }
}

#[test]
fn other_devices_are_not_mistaken_for_a_mouse() {
    let mut joystick = MOUSE.to_vec();
    joystick[3] = 0x04;
    assert_eq!(Device::new(&joystick).err(), Some(Error::Unsupported));
    assert_eq!(Device::new(&[]).err(), Some(Error::Unsupported));
}

#[test]
fn wrong_descriptions_are_refused() {
    let wrong: [&[u8]; 7] = [
        // Elemento interrotto, raccolta non chiusa, chiusura in più, ripristino senza salvataggio.
        &[0x26, 0xff],
        &KEYBOARD[..KEYBOARD.len() - 1],
        &[0xc0],
        &[0xb4],
        // Numero di rapporto riservato, fine di un intervallo senza inizio, elemento lungo interrotto.
        &[0x85, 0],
        &[0x29, 1],
        &[0xfe, 9, 0, 1],
    ];
    for data in wrong {
        assert_eq!(Device::new(data).err(), Some(Error::Malformed), "{data:?}");
    }
    // Rapporto oltre il massimo, anche quando il prodotto non è rappresentabile.
    for size in [[0x77, 0xff, 0xff, 0xff, 0xff], [0x77, 0, 1, 0, 0]] {
        let mut data = size.to_vec();
        data.extend_from_slice(&[0x97, 0xff, 0xff, 0xff, 0xff, 0x81, 0x02]);
        assert_eq!(Device::new(&data).err(), Some(Error::TooLarge));
    }
}

/// Ogni byte cambiato, uno alla volta, e ogni rapporto pieno: nessun valore deve provocare un panic.
#[test]
fn altered_descriptions_are_harmless() {
    for description in [KEYBOARD, MOUSE, TABLET, &numbered()] {
        for index in 0..description.len() {
            for value in 0..=u8::MAX {
                let mut data = description.to_vec();
                data[index] = value;
                let Ok(mut device) = Device::new(&data) else {
                    continue;
                };
                for report in [[0xff; 256], [0x80; 256], [1; 256], [2; 256]] {
                    for length in [0, 1, 4, 9, 256] {
                        device.add(&report[..length]);
                    }
                }
                device.reset();
                device.release();
            }
        }
    }
}
