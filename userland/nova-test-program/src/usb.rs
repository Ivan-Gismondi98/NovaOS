//! Prove del driver dei controller USB, avviato dal gestore dei dispositivi.
//!
//! Dopo ogni messaggio tools/nova-dev, `usb.rs`, aziona, collega o toglie un dispositivo: i due file vanno
//! cambiati insieme.

use core::time::Duration;

use nova_block::{Request, SECTOR, removable, reply};
use nova_input::{Button, EventKind, MAX_POSITION, NOTCH};
use nova_input_client::{Input, InputError};
use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_rt::process::Program;
use nova_usb_driver::MANIFEST;

use crate::disks::{Disk, ORIGINAL, REWRITTEN, WRITTEN, provoke_errors, transfer, write_and_read};
use crate::drivers::Session;
use crate::input::{A, B, Reader, button, check_keys, done, key};
use crate::ipc::{channel, ok};

/// Risorse consegnate dal kernel: gestore, driver e controller.
fn receive(handle: u64) -> (Program, Program, Device) {
    let kernel = channel(handle);
    let mut handles = ok(kernel.receive(&mut [], None)).handles.into_iter();
    let mut next = || -> Handle {
        match handles.next().flatten() {
            Some(handle) => handle,
            None => panic!("risorsa assente"),
        }
    };
    (Program(next()), Program(next()), Device(next()))
}

pub(crate) fn use_usb(handle: u64) {
    let (manager, driver, controller) = receive(handle);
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

/// Byte per richiesta di un disco USB.
const LARGEST: usize = 1 << 16;
const NOW: Option<Duration> = Some(Duration::ZERO);
const LIMIT: Option<Duration> = Some(Duration::from_secs(20));

/// Canale con cui si ottengono i dischi, e avviso di quelli nuovi.
struct Finder {
    channel: Channel,
    event: Event,
}

/// Restituisce il tipo della risposta e il suo handle.
fn ask(channel: &Channel, kind: u32) -> Result<(u32, Option<Handle>), CallError> {
    let mut message = Message {
        protocol: removable::PROTOCOL,
        kind,
        ..Message::default()
    };
    channel.send(&mut message, None)?;
    let received = channel.receive(&mut [], LIMIT)?;
    let [handle, ..] = received.handles;
    Ok((received.kind, handle))
}

impl Finder {
    fn new(channel: Channel) -> Self {
        let (removable::WATCHING, Some(event)) = ok(ask(&channel, removable::WATCH)) else {
            panic!("avvisi negati");
        };
        let event = Event(event);
        Self { channel, event }
    }

    fn take(&self) -> Option<Channel> {
        match ok(ask(&self.channel, removable::TAKE)) {
            (removable::DISK, Some(disk)) => Some(Channel(disk)),
            (removable::NONE, None) => None,
            _ => panic!("risposta errata"),
        }
    }

    /// Attende un disco nuovo.
    fn wait(&self) -> Disk {
        ok(wait(&[&self.event.0], LIMIT));
        match self.take() {
            Some(disk) => Disk::new(disk),
            None => panic!("disco nuovo assente"),
        }
    }
}

pub(crate) fn use_usb_disks(handle: u64) {
    let (manager, driver, controller) = receive(handle);
    let session = Session::start(&manager, &controller);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    let mut reader = Reader::open(Input::new(session.connect(MANIFEST.name)));
    let finder = Finder::new(session.connect(MANIFEST.name));
    let disk = finder.wait();
    assert!(finder.take().is_none(), "disco consegnato due volte");
    write_and_read(&disk, LARGEST);
    let _ = nova_rt::log("Chiavetta letta e scritta");
    provoke_errors(&disk);
    let _ = nova_rt::log("Errori della chiavetta provati");
    keep_apart(&session, &disk);
    let _ = nova_rt::log("Chiavetta da rallentare");
    use_keyboard_meanwhile(&mut reader, &disk);

    disk.expect(Request::Flush, reply::DONE);
    // Senza client il disco torna disponibile.
    drop(disk);
    let disk = loop {
        if let Some(disk) = finder.take() {
            break Disk::new(disk);
        }
        nova_rt::yield_now();
    };
    disk.expect_content(WRITTEN, REWRITTEN);
    let _ = nova_rt::log("Chiavetta da togliere");
    // Qualunque richiesta sia in corso, il canale si chiude.
    loop {
        disk.begin(Request::Read(transfer(&(0..64), 0)));
        match disk.channel.receive(&mut [], LIMIT) {
            Ok(received) if matches!(received.kind, reply::DONE | reply::FAILED) => {}
            Err(CallError::Closed) => break,
            _ => panic!("risposta errata"),
        }
        let closed = disk.channel.receive(&mut [], NOW).err();
        if closed == Some(CallError::Closed) {
            break;
        }
    }
    let _ = nova_rt::log("Chiavetta tolta");
    assert!(finder.take().is_none(), "disco ancora presente");

    let disk = finder.wait();
    assert!(disk.describe().read_only, "disco scrivibile");
    disk.fill(WRITTEN, REWRITTEN);
    let write = Request::Write(transfer(&WRITTEN, SECTOR));
    disk.expect(write, reply::REFUSED);
    disk.expect_content(WRITTEN, ORIGINAL);
    let _ = nova_rt::log("Seconda chiavetta provata");
    session.close(&controller);
}

/// Chi riceve i tasti non raggiunge i dischi, e viceversa.
fn keep_apart(session: &Session, disk: &Disk) {
    let input = session.connect(MANIFEST.name);
    let mut message = Message {
        protocol: nova_input::PROTOCOL,
        kind: nova_input::DESCRIBE,
        ..Message::default()
    };
    ok(input.send(&mut message, None));
    ok(input.receive(&mut [0; 64], LIMIT));
    let is_refused = ask(&input, removable::TAKE).err() == Some(CallError::Closed);
    assert!(is_refused, "disco consegnato a chi riceve i tasti");

    let finder = session.connect(MANIFEST.name);
    assert!(ok(ask(&finder, removable::WATCH)).0 == removable::BUSY);
    for channel in [
        finder,
        ok(disk.try_share(0..8).map_err(|_| CallError::Closed)),
    ] {
        ok(channel.send(&mut message, None));
        let answer = channel.receive(&mut [0; 64], LIMIT).err();
        assert!(
            answer == Some(CallError::Closed),
            "tasti a chi usa i dischi"
        );
    }
}

/// Mentre il disco è fermo la tastiera funziona, e la richiesta poi riesce.
fn use_keyboard_meanwhile(reader: &mut Reader, disk: &Disk) {
    reader.expect(&[key(B, true)]);
    reader.expect(&[key(B, false)]);
    let read = Request::Read(transfer(&(0..64), 0));
    loop {
        disk.begin(read);
        // Le prime richieste possono precedere il rallentamento.
        match disk.channel.receive(&mut [], Some(Duration::from_secs(1))) {
            Ok(received) => assert!(received.kind == reply::DONE, "lettura non riuscita"),
            Err(CallError::TimedOut) => break,
            Err(_) => panic!("disco perso"),
        }
    }
    let _ = nova_rt::log("Chiavetta ferma");
    reader.expect(&[key(A, true)]);
    reader.expect(&[key(A, false)]);
    let answer = disk.channel.receive(&mut [], NOW).err();
    assert!(answer == Some(CallError::TimedOut), "disco non fermo");
    let _ = nova_rt::log("Tastiera provata con la chiavetta ferma");
    let received = ok(disk.channel.receive(&mut [], LIMIT));
    assert!(received.kind == reply::DONE, "lettura non riuscita");
}
