extern crate std;

use core::convert::Infallible;
use core::time::Duration;
use std::collections::VecDeque;
use std::vec::Vec;

use nova_input::{Button, EventKind};

use crate::{Controller, Data, Failure, Keyboard, Model, Mouse, Port, Ports, Source};

/// Controller simulato, con una tastiera e forse un mouse.
#[derive(Default)]
struct Simulated {
    /// Byte in arrivo, con vero per quelli del mouse.
    output: VecDeque<(u8, bool)>,
    settings: u8,
    /// Comando che attende un byte.
    command: Option<u8>,
    mouse: Option<Model>,
    /// Il mouse chiede di ripetere il prossimo byte.
    repeats: bool,
    rates: Vec<u8>,
    expects_value: Option<u8>,
    is_moving: bool,
    has_keyboard: bool,
    is_silent: bool,
    /// Movimenti che il mouse consegna appena torna attivo, prima di ogni risposta.
    pending: VecDeque<(u8, bool)>,
    /// Arrivano appena la tastiera è attiva.
    later: VecDeque<(u8, bool)>,
}

impl Simulated {
    fn tell_mouse(&mut self, value: u8) {
        let Some(model) = self.mouse else {
            return;
        };
        if core::mem::take(&mut self.repeats) {
            self.output.push_back((0xfe, true));
            return;
        }
        self.output.push_back((0xfa, true));
        if let Some(command) = self.expects_value.take() {
            if command == 0xf3 {
                self.rates.push(value);
            }
            return;
        }
        match value {
            0xff => self.output.extend([(0xaa, true), (0, true)]),
            0xf3 | 0xe8 => self.expects_value = Some(value),
            0xf2 => {
                let found = match (&self.rates[self.rates.len() - 3..], model) {
                    ([200, 100, 80], Model::Wheel | Model::FiveButtons) => 3,
                    ([200, 200, 80], Model::FiveButtons) => 4,
                    _ => 0,
                };
                self.output.push_back((found, true));
            }
            0xf4 => self.is_moving = true,
            0xf5 => {}
            _ => panic!("comando {value:#x} sconosciuto"),
        }
    }
}

impl Ports for &mut Simulated {
    type Error = Infallible;

    fn read(&mut self, port: Port) -> Result<u8, Infallible> {
        if self.is_silent {
            return Ok(0);
        }
        Ok(match port {
            Port::Command => {
                let next = self.output.front();
                next.map_or(0, |(_, is_mouse)| 1 | u8::from(*is_mouse) << 5)
            }
            Port::Data => self.output.pop_front().expect("lettura senza dati").0,
        })
    }

    fn write(&mut self, port: Port, value: u8) -> Result<(), Infallible> {
        match (port, self.command.take()) {
            (Port::Command, _) => match value {
                0x20 => self.output.push_back((self.settings, false)),
                0x60 | 0xd4 => self.command = Some(value),
                0xa8 => self.output.append(&mut self.pending),
                0xa7 | 0xad | 0xae => {}
                _ => panic!("comando {value:#x} sconosciuto"),
            },
            (Port::Data, Some(0x60)) => self.settings = value,
            (Port::Data, Some(0xd4)) => self.tell_mouse(value),
            (Port::Data, _) if self.has_keyboard => {
                self.output.push_back((0xfa, false));
                self.output.append(&mut self.later);
            }
            (Port::Data, _) => {}
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), Infallible> {
        Ok(())
    }
}

#[test]
fn every_mouse_is_recognized() {
    for mouse in [
        None,
        Some(Model::Plain),
        Some(Model::Wheel),
        Some(Model::FiveButtons),
    ] {
        for repeats in [false, true] {
            let mut simulated = Simulated {
                // Interrupt attivi e dispositivi fermi, più un bit da conservare.
                settings: 0b0011_0111,
                output: [(0x1e, false), (9, true)].into(),
                mouse,
                repeats,
                has_keyboard: !repeats,
                ..Simulated::default()
            };
            let (mut controller, found) = Controller::start(&mut simulated).ok().unwrap();
            assert_eq!(found, mouse);
            assert_eq!(controller.read(), Ok(None));
            assert_eq!(simulated.settings, 0b0100_0100);
            assert_eq!(simulated.is_moving, mouse.is_some());
        }
    }
}

#[test]
fn a_moving_mouse_is_recognized() {
    for repeats in [false, true] {
        let mut simulated = Simulated {
            pending: [(8, true), (1, true), (0xff, true), (0, true)].into(),
            mouse: Some(Model::Wheel),
            repeats,
            has_keyboard: true,
            ..Simulated::default()
        };
        let (mut controller, found) = Controller::start(&mut simulated).ok().unwrap();
        assert_eq!(found, Some(Model::Wheel));
        assert_eq!(controller.read(), Ok(None));
    }
}

#[test]
fn a_missing_controller_is_not_awaited_forever() {
    let mut silent = Simulated {
        is_silent: true,
        ..Simulated::default()
    };
    assert_eq!(Controller::start(&mut silent).err(), Some(Failure::Silent));

    /// Porte senza nulla dietro: ogni bit vale uno.
    struct Absent;
    impl Ports for Absent {
        type Error = Infallible;
        fn read(&mut self, _: Port) -> Result<u8, Infallible> {
            Ok(0xff)
        }
        fn write(&mut self, _: Port, _: u8) -> Result<(), Infallible> {
            Ok(())
        }
        fn pause(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
    }
    assert_eq!(Controller::start(Absent).err(), Some(Failure::Silent));
}

#[test]
fn data_tells_where_it_comes_from() {
    let mut simulated = Simulated {
        has_keyboard: true,
        // Ciò che precede l'avvio non conta.
        output: [(6, false)].into(),
        later: [(7, true), (8, false)].into(),
        ..Simulated::default()
    };
    let mut controller = Controller::start(&mut simulated).ok().unwrap().0;
    for (source, value) in [(Source::Mouse, 7), (Source::Keyboard, 8)] {
        let value = Some(value);
        assert_eq!(controller.read(), Ok(Some(Data { source, value })));
    }
    assert_eq!(controller.read(), Ok(None));
}

fn keys(keyboard: &mut Keyboard, bytes: &[u8]) -> Vec<(u16, bool)> {
    let events = bytes.iter().filter_map(|byte| keyboard.add(*byte));
    events
        .map(|event| match event {
            EventKind::Key { code, is_pressed } => (code, is_pressed),
            other => panic!("evento {other:?}"),
        })
        .collect()
}

#[test]
fn keys_are_pressed_once_and_released() {
    let mut keyboard = Keyboard::default();
    assert_eq!(
        keys(&mut keyboard, &[0x1e, 0x1e, 0x1e, 0x9e, 0x9e]),
        [(4, true), (4, false)]
    );
    // Freccia in alto, con i finti Maiusc, poi 8 del tastierino.
    let bytes = [0xe0, 0x2a, 0xe0, 0x48, 0xe0, 0xc8, 0xe0, 0xaa, 0x48, 0xc8];
    assert_eq!(
        keys(&mut keyboard, &bytes),
        [(0x52, true), (0x52, false), (0x60, true), (0x60, false)]
    );
    // Pausa invia subito anche il rilascio.
    let bytes = [0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5, 0x45, 0xc5];
    assert_eq!(
        keys(&mut keyboard, &bytes),
        [(0x48, true), (0x48, false), (0x53, true), (0x53, false)]
    );
}

#[test]
fn every_key_has_its_own_code() {
    let mut found = [0_u8; 256];
    for extended in [false, true] {
        for code in 1..0x7f {
            let mut keyboard = Keyboard::default();
            let prefix = extended.then_some(0xe0);
            for byte in prefix.into_iter().chain([code]) {
                if let Some(EventKind::Key { code, .. }) = keyboard.add(byte) {
                    found[usize::from(code)] += 1;
                }
            }
        }
    }
    // Stamp ha due codici, secondo gli altri tasti premuti. Pausa ne ha uno tutto suo, oltre a quello con Ctrl.
    for (code, count) in found.iter().enumerate() {
        assert!(*count <= if code == 0x46 { 2 } else { 1 }, "{code:#x}");
    }
    let is_found = |code: usize| code == 0x32 || found[code] > 0;
    assert!((0x04..=0x73).all(is_found));
    assert!((0xe0..=0xe7).all(is_found));
}

#[test]
fn held_keys_are_unknown_to_a_new_client() {
    let mut keyboard = Keyboard::default();
    keys(&mut keyboard, &[0x1e]);
    keyboard.reset();
    // Né la ripetizione né il rilascio.
    assert_eq!(keys(&mut keyboard, &[0x1e, 0x30, 0x9e]), [(5, true)]);
    assert_eq!(keys(&mut keyboard, &[0x1e]), [(4, true)]);
    // Dopo una perdita la prossima pressione arriva comunque.
    assert_eq!(keyboard.add(0xff), Some(EventKind::Lost));
    assert_eq!(keys(&mut keyboard, &[0x1e]), [(4, true)]);
}

const LEFT: EventKind = EventKind::Button {
    button: Button::Left,
    is_pressed: true,
};

fn moves(mouse: &mut Mouse, bytes: &[u8]) -> Vec<EventKind> {
    let mut found = Vec::new();
    for byte in bytes {
        found.extend_from_slice(mouse.add(*byte, Duration::ZERO));
    }
    found
}

#[test]
fn mouse_groups_are_translated() {
    let mut mouse = Mouse::new(Model::Plain);
    // Il primo byte non può iniziare un gruppo.
    assert_eq!(
        moves(&mut mouse, &[0, 0b0000_1001, 5, 7]),
        [EventKind::Moved { x: 5, y: -7 }, LEFT]
    );
    assert_eq!(
        moves(&mut mouse, &[0b0011_1001, 0, 0xff]),
        [EventKind::Moved { x: -256, y: 1 }]
    );
    // Valore troppo grande, e pulsante rilasciato.
    let released = EventKind::Button {
        button: Button::Left,
        is_pressed: false,
    };
    assert_eq!(moves(&mut mouse, &[0b1100_1000, 9, 9]), [released]);

    let mut mouse = Mouse::new(Model::Wheel);
    assert_eq!(
        moves(&mut mouse, &[8, 0, 0, 0xff]),
        [EventKind::Scrolled { x: 0, y: -120 }]
    );
    let mut mouse = Mouse::new(Model::FiveButtons);
    let pressed = |button| EventKind::Button {
        button,
        is_pressed: true,
    };
    assert_eq!(
        moves(&mut mouse, &[8, 0, 0, 0b0011_0001]),
        [
            EventKind::Scrolled { x: 0, y: 120 },
            pressed(Button::Back),
            pressed(Button::Forward)
        ]
    );
}

#[test]
fn incomplete_groups_are_forgotten() {
    let mut mouse = Mouse::new(Model::Plain);
    assert!(mouse.add(9, Duration::ZERO).is_empty());
    let later = Duration::from_secs(1);
    assert!(mouse.add(9, later).is_empty());
    assert!(mouse.add(1, later).is_empty());
    assert_eq!(mouse.add(0, later), [EventKind::Moved { x: 1, y: 0 }, LEFT]);
    // Chi arriva dopo non sa del pulsante premuto.
    mouse.reset();
    assert!(moves(&mut mouse, &[8, 0, 0]).is_empty());
    assert_eq!(moves(&mut mouse, &[9, 0, 0]), [LEFT]);
}

#[test]
fn random_bytes_are_harmless() {
    let mut keyboard = Keyboard::default();
    let mut mouse = Mouse::new(Model::FiveButtons);
    let mut value = 1_u32;
    for _ in 0..100_000 {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let byte = (value >> 24) as u8;
        keyboard.add(byte);
        mouse.add(byte, Duration::ZERO);
    }
}
