//! Prove del driver dei controller USB, avviato dal gestore dei dispositivi.
//!
//! Dopo ogni messaggio tools/nova-dev, `usb.rs`, aziona, collega o toglie un dispositivo: i due file vanno
//! cambiati insieme.

use nova_input::{Button, EventKind, MAX_POSITION, NOTCH};
use nova_input_client::{Input, InputError};
use nova_rt::device::Device;
use nova_rt::ipc::Handle;
use nova_rt::process::Program;
use nova_usb_driver::MANIFEST;

use crate::drivers::Session;
use crate::input::{A, B, Reader, button, check_keys, done, key};
use crate::ipc::{channel, ok};

pub(crate) fn use_usb(handle: u64) {
    let kernel = channel(handle);
    let mut handles = ok(kernel.receive(&mut [], None)).handles.into_iter();
    let mut next = || -> Handle {
        match handles.next().flatten() {
            Some(handle) => handle,
            None => panic!("risorsa assente"),
        }
    };
    let (manager, driver) = (Program(next()), Program(next()));
    let controller = Device(next());
    let start = || {
        let session = Session::start(&manager, &controller);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };

    let session = start();
    let mut reader = Reader::open(Input::new(session.connect(MANIFEST.name)));
    let description = done(reader.input.describe());
    assert!(description.has_keys && description.has_motion && description.has_position);
    let _ = nova_rt::log("Tastiera e mouse USB da provare");
    check_keys(&mut reader);
    let _ = nova_rt::log("Tastiera USB provata");
    use_mouse(&mut reader);
    use_tablet(&mut reader);

    reader.expect(&[key(A, true)]);
    reader.expect(&[key(A, false)]);
    let _ = nova_rt::log("Tastiera USB ricollegata");

    // Un driver nuovo ritrova gli stessi dispositivi.
    session.close(&controller);
    assert!(
        reader.input.read().err() == Some(InputError::Closed),
        "driver ancora attivo"
    );
    let session = start();
    let mut reader = Reader::open(Input::new(session.connect(MANIFEST.name)));
    let _ = nova_rt::log("Driver USB da provare di nuovo");
    reader.expect(&[key(B, true)]);
    reader.expect(&[key(B, false)]);
    session.close(&controller);
    let _ = nova_rt::log("Driver USB sostituito");
}

fn use_mouse(reader: &mut Reader) {
    // Il clic vale nella nuova posizione.
    reader.expect(&[EventKind::Moved { x: 5, y: -7 }, button(Button::Left, true)]);
    reader.expect(&[button(Button::Left, false)]);
    for (name, y) in [("wheel-up", -NOTCH), ("wheel-down", NOTCH)] {
        let _ = nova_rt::log_format(format_args!("Pronto per {name}"));
        reader.expect(&[EventKind::Scrolled { x: 0, y }]);
    }
    let _ = nova_rt::log("Mouse USB provato");
    reader.expect(&[button(Button::Right, true)]);
    let _ = nova_rt::log("Mouse USB da togliere");
    // Senza il mouse nulla resta premuto.
    reader.expect(&[button(Button::Right, false)]);
    let _ = nova_rt::log("Mouse USB tolto");
}

fn use_tablet(reader: &mut Reader) {
    let position = |x, y| EventKind::Position { x, y };
    reader.expect(&[position(MAX_POSITION, 0)]);
    reader.expect(&[position(32769, 16384), button(Button::Left, true)]);
    reader.expect(&[button(Button::Left, false)]);
    let _ = nova_rt::log("Tavoletta USB provata");
}
