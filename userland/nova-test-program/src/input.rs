//! Prove del driver di tastiere, mouse e schermi tattili, avviato dal gestore dei dispositivi.
//!
//! Dopo ogni messaggio tools/nova-dev, `input.rs`, aziona un dispositivo: tasti, movimenti e dita sono anche
//! in quel file e vanno cambiati insieme.

use core::time::Duration;

use nova_input::{Button, Description, Event, EventKind, MAX_POSITION, NOTCH, Phase};
use nova_input_client::{Events, Input, InputError};
use nova_input_driver::MANIFEST;
use nova_rt::CallError;
use nova_rt::device::{Device, DevicePort};
use nova_rt::ipc::{self, wait};
use nova_rt::process::{Priority, Program};

use crate::drivers::Session;
use crate::ipc::{channel, ok};

const TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) const A: u16 = 0x04;
pub(crate) const B: u16 = 0x05;
const F24: u16 = 0x73;
const SHIFT: u16 = 0xe1;
/// Tasti provati, in quest'ordine. 0x32 si trova solo su alcune tastiere, al posto di 0x31.
const KEYS: [(u16, u16); 3] = [(0x04, 0x31), (0x33, 0x65), (0xe0, 0xe7)];
/// Dopo questi tasti tools/nova-dev attende: il dispositivo ne può conservare pochi.
const BATCH: usize = 3;

pub(crate) fn done<T>(result: Result<T, InputError>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("dispositivo di input non utilizzabile"),
    }
}

/// Riceve gli eventi uno alla volta.
pub(crate) struct Reader {
    pub(crate) input: Input,
    changes: ipc::Event,
    events: Option<Events>,
}

impl Reader {
    pub(crate) fn open(input: Input) -> Self {
        // Il driver può accorgersi della chiusura del client precedente poco dopo.
        let changes = loop {
            match input.open() {
                Err(InputError::Busy) => ok(nova_rt::sleep(Duration::from_millis(10))),
                result => break done(result),
            }
        };
        Self {
            input,
            changes,
            events: None,
        }
    }

    fn next(&mut self) -> Event {
        loop {
            if let Some(event) = self.events.as_mut().and_then(Iterator::next) {
                return event;
            }
            // Prima si legge: l'avviso arriva solo quando non c'era nulla in attesa.
            let mut events = done(self.input.read());
            let first = events.next();
            self.events = Some(events);
            match first {
                Some(event) => return event,
                None => self.wait(),
            }
        }
    }

    /// Toglie l'avviso di eventi già letti, così il prossimo indica un evento nuovo.
    fn clear(&self) {
        while wait(&[&self.changes.0], Some(Duration::ZERO)).is_ok() {}
    }

    /// Legge ciò che è arrivato, senza attendere. Vero se comprende questo evento.
    pub(crate) fn has_received(&self, kind: EventKind) -> bool {
        done(self.input.read()).any(|event| event.kind == kind)
    }

    fn wait(&self) {
        ok(wait(&[&self.changes.0], Some(TIMEOUT)));
    }

    /// Eventi avvenuti insieme: solo l'ultimo lo indica, e l'istante è lo stesso.
    pub(crate) fn expect(&mut self, kinds: &[EventKind]) {
        let mut time = None;
        for (index, kind) in kinds.iter().enumerate() {
            let event = self.next();
            if event.kind != *kind {
                panic!("evento {:?} invece di {kind:?}", event.kind);
            }
            assert!(
                event.is_last == (index + 1 == kinds.len())
                    && *time.get_or_insert(event.time) == event.time,
                "gruppo errato"
            );
        }
    }
}

pub(crate) fn key(code: u16, is_pressed: bool) -> EventKind {
    EventKind::Key { code, is_pressed }
}

pub(crate) fn button(button: Button, is_pressed: bool) -> EventKind {
    EventKind::Button { button, is_pressed }
}

pub(crate) fn use_inputs(handle: u64) {
    let kernel = channel(handle);
    let [Some(manager), Some(driver), None, None] = ok(kernel.receive(&mut [], None)).handles
    else {
        panic!("programmi assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let devices = ok(kernel.receive(&mut [], None)).handles;
    let tests = [use_keyboard, use_mouse, use_tablet, use_touch];
    for (device, test) in devices.into_iter().flatten().zip(tests) {
        let device = Device(device);
        let session = Session::start_with(&manager, &device, Priority::Supervisor);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        let input = test(&session);
        session.close(&device);
        assert!(
            input.describe() == Err(InputError::Closed),
            "driver ancora attivo"
        );
    }
}

/// Tastiera e mouse sono un solo dispositivo.
pub(crate) fn use_ps2(handle: u64) {
    let kernel = channel(handle);
    let [Some(manager), Some(driver), Some(device), None] =
        ok(kernel.receive(&mut [], None)).handles
    else {
        panic!("programmi assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let device = Device(device);
    check_ports(&device);
    let description = Description {
        has_keys: true,
        has_motion: true,
        has_buttons: true,
        has_wheel: true,
        ..Description::default()
    };

    let session = Session::start_with(&manager, &device, Priority::Supervisor);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    let mut reader = Reader::open(connect(&session, description));
    let other = connect(&session, description);
    let _ = nova_rt::log("Tastiera pronta");
    check_keys(&mut reader);
    check_times(&mut reader);
    check_held_keys(reader, other);

    let mut reader = Reader::open(connect(&session, description));
    let _ = nova_rt::log("Mouse pronto");
    let mut count = 0;
    let mut received = || {
        count += 1;
        let _ = nova_rt::log_format(format_args!("Azioni ricevute: {count}"));
    };
    reader.expect(&[EventKind::Moved { x: 5, y: -7 }, button(Button::Left, true)]);
    received();
    // Il dispositivo divide un movimento lungo.
    let mut rest = -300;
    while rest != 0 {
        match reader.next().kind {
            EventKind::Moved { x: x @ ..0, y: 0 } if x >= rest => rest -= x,
            other => panic!("evento {other:?} invece del movimento"),
        }
    }
    received();
    reader.expect(&[button(Button::Left, false)]);
    received();
    for other in &Button::ALL[1..] {
        for is_pressed in [true, false] {
            reader.expect(&[button(*other, is_pressed)]);
            received();
        }
    }
    for y in [-NOTCH, NOTCH] {
        reader.expect(&[EventKind::Scrolled { x: 0, y }]);
        received();
    }
    let _ = nova_rt::log("Mouse provato");
    session.close(&device);
    drop(reader);

    // Un altro driver riparte da un controller già usato.
    let session = Session::start_with(&manager, &device, Priority::Supervisor);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    let mut reader = Reader::open(connect(&session, description));
    let _ = nova_rt::log("Secondo driver pronto");
    reader.expect(&[key(A, true)]);
    reader.expect(&[key(A, false)]);
    let _ = nova_rt::log("Secondo driver provato");
    session.close(&device);
}

/// Il controller non può riavviare il computer né raggiungere la memoria, qualunque cosa chieda il driver.
fn check_ports(device: &Device) {
    let control = ok(device.open());
    for command in [0xfe, 0xf0, 0xd1, 0xd0, 0xc0] {
        let result = control.write_port(DevicePort::Command, command);
        assert!(
            result == Err(CallError::Rights),
            "comando {command:#x} accettato"
        );
    }
    assert!(control.map_registers(0).is_err() && control.map_memory(4096).is_err());
    let _ = nova_rt::log("Comandi pericolosi rifiutati");
}

fn connect(session: &Session, expected: Description) -> Input {
    let input = Input::new(session.connect(MANIFEST.name));
    let found = done(input.describe());
    assert!(found == expected, "descrizione errata: {found:?}");
    input
}

fn use_keyboard(session: &Session) -> Input {
    let description = Description {
        has_keys: true,
        ..Description::default()
    };
    let input = connect(session, description);
    // Gli eventi spettano a un solo client, che deve chiederli.
    assert!(input.read().err() == Some(InputError::Refused));
    let mut reader = Reader::open(input);
    let other = connect(session, description);
    assert!(other.open().err() == Some(InputError::Busy));
    assert!(other.read().err() == Some(InputError::Busy));
    assert!(done(reader.input.read()).next().is_none());

    let _ = nova_rt::log("Tastiera pronta");
    check_keys(&mut reader);
    check_times(&mut reader);
    check_loss(&mut reader);

    check_held_keys(reader, other)
}

/// Un nuovo client non sa nulla dei tasti premuti per il precedente.
fn check_held_keys(mut reader: Reader, other: Input) -> Input {
    let _ = nova_rt::log("Tasti da tenere premuti");
    reader.expect(&[key(SHIFT, true)]);
    reader.expect(&[key(A, true)]);
    drop(reader);
    let mut reader = Reader::open(other);
    let _ = nova_rt::log("Nuovo client pronto");
    reader.expect(&[key(B, true)]);
    reader.expect(&[key(SHIFT, true)]);
    let _ = nova_rt::log("Tastiera provata");
    reader.input
}

/// Ogni tasto, premuto e rilasciato, nell'ordine e con istanti che non tornano indietro.
pub(crate) fn check_keys(reader: &mut Reader) {
    let mut count = 0;
    let mut last = nova_rt::now();
    for (first, end) in KEYS {
        for code in first..=end {
            for is_pressed in [true, false] {
                let event = reader.next();
                if event.kind != key(code, is_pressed) {
                    panic!("evento {:?} invece del tasto {code:#x}", event.kind);
                }
                assert!(event.is_last && event.time >= last, "istante errato");
                last = event.time;
            }
            count += 1;
            if count % BATCH == 0 {
                let _ = nova_rt::log_format(format_args!("Tasti ricevuti: {count}"));
            }
        }
    }
}

/// L'istante è quello dell'evento, non della lettura.
fn check_times(reader: &mut Reader) {
    reader.clear();
    let _ = nova_rt::log("Istanti da provare");
    reader.wait();
    ok(nova_rt::sleep(Duration::from_secs(1)));
    let now = nova_rt::now();
    let [first, second] = [reader.next(), reader.next()];
    assert!(
        first.kind == key(A, true) && second.kind == key(A, false),
        "tasti errati"
    );
    assert!(
        now >= first.time + Duration::from_secs(1),
        "istante di lettura"
    );
    // tools/nova-dev lascia passare 400 ms.
    let interval = second.time.saturating_sub(first.time);
    assert!(interval >= Duration::from_millis(200), "intervallo errato");
    let _ = nova_rt::log("Istanti provati");
}

/// Un client troppo lento viene a sapere di aver perso eventi, e poi riceve i successivi.
fn check_loss(reader: &mut Reader) {
    reader.clear();
    let _ = nova_rt::log("Client lento");
    reader.wait();
    let mut is_pressed = true;
    'reading: loop {
        ok(nova_rt::sleep(Duration::from_millis(200)));
        for event in done(reader.input.read()) {
            if event.kind == EventKind::Lost {
                break 'reading;
            }
            // Fino alla perdita non manca nulla.
            assert!(event.kind == key(A, is_pressed), "perdita non segnalata");
            is_pressed = !is_pressed;
        }
    }
    while done(reader.input.read()).next().is_some() {}
    let _ = nova_rt::log("Perdita segnalata");
    while reader.next().kind != key(F24, true) {}
    reader.expect(&[key(F24, false)]);
}

fn use_mouse(session: &Session) -> Input {
    let description = Description {
        has_motion: true,
        has_buttons: true,
        has_wheel: true,
        ..Description::default()
    };
    let mut reader = Reader::open(connect(session, description));
    let _ = nova_rt::log("Mouse pronto");
    // Il clic vale nella nuova posizione.
    reader.expect(&[EventKind::Moved { x: 5, y: -7 }, button(Button::Left, true)]);
    reader.expect(&[EventKind::Moved { x: -300, y: 0 }]);
    reader.expect(&[button(Button::Left, false)]);
    for other in &Button::ALL[1..] {
        reader.expect(&[button(*other, true)]);
        reader.expect(&[button(*other, false)]);
    }
    reader.expect(&[EventKind::Scrolled { x: 0, y: -NOTCH }]);
    reader.expect(&[EventKind::Scrolled { x: 0, y: NOTCH }]);
    let _ = nova_rt::log("Mouse provato");
    reader.input
}

fn use_tablet(session: &Session) -> Input {
    let description = Description {
        has_position: true,
        has_buttons: true,
        has_wheel: true,
        ..Description::default()
    };
    let mut reader = Reader::open(connect(session, description));
    let _ = nova_rt::log("Tavoletta pronta");
    let position = |x, y| EventKind::Position { x, y };
    reader.expect(&[position(MAX_POSITION, MAX_POSITION)]);
    reader.expect(&[position(0, MAX_POSITION), button(Button::Left, true)]);
    reader.expect(&[button(Button::Left, false)]);
    reader.expect(&[position(0, 0)]);
    reader.expect(&[position(32769, 16384)]);
    let _ = nova_rt::log("Tavoletta provata");
    reader.input
}

fn use_touch(session: &Session) -> Input {
    let description = Description {
        fingers: 11,
        ..Description::default()
    };
    let mut reader = Reader::open(connect(session, description));
    let _ = nova_rt::log("Schermo tattile pronto");
    let touch = |finger, phase, x, y| EventKind::Touch {
        finger,
        phase,
        x,
        y,
    };
    reader.expect(&[touch(0, Phase::Down, 0, MAX_POSITION)]);
    // Due dita insieme.
    reader.expect(&[
        touch(0, Phase::Moved, 32769, MAX_POSITION),
        touch(9, Phase::Down, 16384, 32769),
    ]);
    reader.expect(&[touch(0, Phase::Up, 32769, MAX_POSITION)]);
    reader.expect(&[touch(9, Phase::Moved, 16384, 0)]);
    reader.expect(&[touch(9, Phase::Up, 16384, 0)]);
    let _ = nova_rt::log("Schermo tattile provato");
    reader.input
}
