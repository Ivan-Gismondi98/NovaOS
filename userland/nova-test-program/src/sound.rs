//! Prove del driver delle schede audio, avviato dal gestore dei dispositivi.
//!
//! La prima scheda sa solo riprodurre: al termine tools/nova-dev controlla ciò che ha suonato. La
//! seconda registra un suono preparato da tools/nova-dev.

use core::time::Duration;

use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Event, Message, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{Priority, Program};
use nova_sound::{
    Description, Direction, Frame, OPEN, PERIOD, PORT_LENGTH, PROTOCOL, Period, RATE, SLOTS, reply,
};
use nova_sound_driver::MANIFEST;
use nova_sound_port::{Card, CardError, Receiver, Sender};

use crate::drivers::Session;
use crate::ipc::{channel, ok};

mod service;
mod usb;

pub(crate) use usb::use_usb_sound;

const TIMEOUT: Duration = Duration::from_secs(10);
/// Tempo entro cui qualcosa accade di sicuro, se accade.
const SHORT: Duration = Duration::from_millis(200);

// Gli stessi valori sono in tools/nova-dev, `sound.rs`: vanno cambiati insieme.
/// Periodi di ogni brano riprodotto per intero.
const PIECES: [u32; 9] = [200, 7, 60, 100, 60, 60, 40, 20, 50];
/// Brani interrotti, di cui può suonare solo l'inizio.
const INTERRUPTED: u32 = 100;

/// Campione di un brano. Non è mai silenzio, e indica il proprio punto.
fn frame(piece: u32, index: u32) -> Frame {
    let value = (index * 73 + piece * 9001) as i16 | 1;
    [value, value.wrapping_neg()]
}

/// Campione del suono da registrare: 30 bit, divisi tra i canali.
fn recorded(frame: Frame) -> u32 {
    let [low, high] = frame.map(|sample| match u32::try_from(sample) {
        Ok(value) => value,
        Err(_) => panic!("suono registrato errato"),
    });
    high << 15 | low
}

fn period(piece: u32, number: u32) -> Period {
    core::array::from_fn(|index| frame(piece, number * PERIOD as u32 + index as u32))
}

fn done<T, E>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("scheda audio non utilizzabile"),
    }
}

/// Aggiunge tutti i periodi di un brano, attendendo quando non c'è posto.
fn send(port: &mut Sender, piece: u32, count: u32) {
    for number in 0..count {
        let period = period(piece, number);
        while !done(port.send(&period)) {
            ok(port.notify());
            ok(wait(&[port.event()], Some(TIMEOUT)));
        }
    }
    ok(port.notify());
}

/// Attende che tutto sia stato suonato.
fn drain(port: &Sender) {
    while done(port.waiting()) > 0 {
        ok(wait(&[port.event()], Some(TIMEOUT)));
    }
}

pub(crate) fn use_sound(handle: u64) {
    let owner = channel(handle);
    let received = ok(owner.receive(&mut [], None));
    let [Some(manager), Some(driver), Some(speaker), Some(microphone)] = received.handles else {
        panic!("risorse assenti");
    };
    let [Some(service), ..] = ok(owner.receive(&mut [], None)).handles else {
        panic!("servizio assente");
    };
    let service = Program(service);
    let (manager, driver) = (Program(manager), Program(driver));
    let speaker = Device(speaker);
    let start = || {
        let session = Session::start_with(&manager, &speaker, Priority::Supervisor);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };

    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    let expected = Description {
        playback: true,
        capture: false,
    };
    assert!(done(card.describe()) == expected, "descrizione errata");
    assert!(card.record().err() == Some(CardError::Refused));
    let port = play(&card);
    let _ = nova_rt::log("Suono riprodotto");
    replace(&session, &card, port);
    let _ = nova_rt::log("Porte sostituite");
    misbehave(&session, &card);
    let _ = nova_rt::log("Client difettosi provati");

    // Il driver termina mentre suona, e quello successivo ricomincia.
    let mut port = done(card.play());
    send(&mut port, INTERRUPTED + 1, SLOTS);
    session.close(&speaker);
    assert!(card.describe().is_err(), "driver ancora attivo");
    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    let mut port = done(card.play());
    send(&mut port, 2, PIECES[2]);
    drain(&port);
    // La scheda conserva ancora un po' di suono, che perderebbe se la macchina si spegnesse subito.
    ok(nova_rt::sleep(SHORT));
    drop((port, card));
    let _ = nova_rt::log("Driver sostituito durante il suono");
    service::check_playback(&session, &service);
    session.close(&speaker);

    let microphone = Device(microphone);
    let session = Session::start_with(&manager, &microphone, Priority::Supervisor);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    record(&session);
    service::check_recording(&session, &service);
    let sessions = [(start(), &speaker), (session, &microphone)];
    service::check_switch(sessions, start, &service);
}

/// Due brani separati da una pausa. Il primo dura quanto deve.
fn play(card: &Card) -> Sender {
    let mut port = done(card.play());
    let start = nova_rt::now();
    send(&mut port, 0, PIECES[0]);
    drain(&port);
    let elapsed = nova_rt::now() - start;
    let expected = Duration::from_secs(1) * PIECES[0] * PERIOD as u32 / RATE;
    let _ = nova_rt::log_format(format_args!(
        "Brano di {} millisecondi suonato in {}",
        expected.as_millis(),
        elapsed.as_millis()
    ));
    // La scheda ne conserva una parte. Non può suonare molto più in fretta del dovuto.
    assert!(elapsed > expected * 3 / 4, "suono troppo veloce");
    ok(nova_rt::sleep(SHORT));
    assert!(done(port.waiting()) == 0, "contatore errato");
    send(&mut port, 1, PIECES[1]);
    drain(&port);
    port
}

/// Un solo client alla volta, che lascia il posto al successivo.
fn replace(session: &Session, card: &Card, port: Sender) {
    let other = Card::new(session.connect(MANIFEST.name));
    done(other.describe());
    assert!(other.play().err() == Some(CardError::Busy));
    // Una nuova porta dello stesso client toglie valore alla vecchia, e il suo suono si interrompe.
    let mut old = port;
    send(&mut old, INTERRUPTED, SLOTS);
    let port = done(card.play());
    let waiting = done(old.waiting());
    ok(old.notify());
    ok(nova_rt::sleep(SHORT));
    assert!(
        done(old.waiting()) == waiting,
        "porta sostituita ancora attiva"
    );
    drop((old, port));
    for _ in 0..20 {
        drop(done(card.play()));
    }
    assert!(other.play().err() == Some(CardError::Busy));
}

/// Richieste e porte errate non interrompono il driver.
fn misbehave(session: &Session, card: &Card) {
    let ask = |kind, data: &[u8]| {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        ok(card.channel().send(&mut message, None));
        ok(card.channel().receive(&mut [], Some(TIMEOUT)))
    };
    for (kind, data) in [
        (0, &[][..]),
        (1, &[0]),
        (2, &[]),
        (2, &[2]),
        (2, &[0, 0]),
        (99, &[1; 40]),
    ] {
        assert!(
            ask(kind, data).kind == reply::REFUSED,
            "richiesta errata accettata"
        );
    }
    // Contatori impossibili, scritti direttamente nella memoria.
    for value in [SLOTS + 1, u32::MAX] {
        let received = ask(OPEN, &Direction::Playback.encode());
        let [Some(memory), Some(wake), Some(_), None] = received.handles else {
            panic!("porta non concessa");
        };
        let memory = ok(SharedMemory(memory).map(true));
        assert!(memory.length() == PORT_LENGTH, "memoria errata");
        memory.store(0, value);
        ok(Event(wake).signal());
        done(card.describe());
    }
    // Una porta usata male si chiude: un altro client ne può aprire una.
    let other = Card::new(session.connect(MANIFEST.name));
    drop(done(other.play()));
    drop(other);
    // Il driver può accorgersi dopo questa richiesta che il client precedente non c'è più.
    while let Err(error) = card.play() {
        assert!(error == CardError::Busy, "porta rifiutata");
        ok(nova_rt::sleep(Duration::from_millis(1)));
    }
}

/// Controlla un periodo registrato e ne restituisce il punto di inizio.
fn check_recorded(period: &Period) -> u32 {
    let first = recorded(period[0]);
    for (frame, expected) in period.iter().zip(first..) {
        assert!(recorded(*frame) == expected, "suono registrato errato");
    }
    first
}

/// Riceve `count` periodi e restituisce quanti ne sono andati persi, oltre al punto successivo.
fn receive(port: &mut Receiver, count: u32, mut next: Option<u32>) -> (u32, u32) {
    let mut lost = 0;
    for _ in 0..count {
        let period = loop {
            match done(port.receive()) {
                Some(period) => break period,
                None => ok(wait(&[port.event()], Some(TIMEOUT))),
            };
        };
        let first = check_recorded(&period);
        // Si perdono solo periodi interi.
        let missing = first - next.unwrap_or(first);
        assert!(missing.is_multiple_of(PERIOD as u32), "periodo spezzato");
        lost += missing / PERIOD as u32;
        next = Some(first + PERIOD as u32);
    }
    ok(port.notify());
    (lost, next.unwrap_or(0))
}

fn record(session: &Session) {
    let card = Card::new(session.connect(MANIFEST.name));
    let expected = Description {
        playback: true,
        capture: true,
    };
    assert!(done(card.describe()) == expected, "descrizione errata");
    let mut port = done(card.record());
    let (lost, next) = receive(&mut port, 200, None);
    let _ = nova_rt::log_format(format_args!("Registrazione provata, periodi persi: {lost}"));
    // Chi non legge perde i periodi successivi, ma la registrazione continua.
    ok(nova_rt::sleep(4 * SHORT));
    let (lost, _) = receive(&mut port, 2 * SLOTS, Some(next));
    assert!(lost > 0, "periodi conservati senza limite");
    // Senza più il client la scheda smette di registrare.
    drop(port);
    let mut port = done(card.record());
    receive(&mut port, 1, None);
    match wait(&[port.event()], Some(TIMEOUT)) {
        Ok(_) => {}
        Err(CallError::TimedOut) => panic!("registrazione ferma"),
        Err(_) => panic!("attesa non riuscita"),
    }
    let _ = nova_rt::log("Registrazione ripresa");
}
