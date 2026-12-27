//! Prove di cuffie e casse USB, usate prima dal loro driver e poi dal servizio audio insieme a una scheda del computer.
//!
//! Dopo ogni messaggio tools/nova-dev, `usb.rs`, collega o toglie un dispositivo e poi preme un tasto. Alla fine controlla
//! che cosa ha suonato ciascuno: i due file vanno cambiati insieme.

use nova_audio_client::{
    AUTOMATIC, Access, Audio, Device as Output, Direction, Error, Playback, Refusal, Use,
};
use nova_input_client::Input;
use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Message, wait};
use nova_rt::process::{Priority, Program};
use nova_sound::{Description, removable};
use nova_sound_driver::MANIFEST as CARD;
use nova_sound_port::{Card, CardError};
use nova_usb_driver::MANIFEST as USB;

use super::service::group;
use super::{INTERRUPTED, PIECES, SHORT, TIMEOUT, done, drain, period, play, send};
use crate::drivers::Session;
use crate::input::{A, B, Reader, key};
use crate::ipc::{channel, ok};
use crate::serving::Running;

/// Periodi dopo i quali il servizio ha di certo cambiato scheda.
const SETTLED: u32 = 200;

/// Driver che consegna le schede USB.
struct Source {
    channel: Channel,
    event: Event,
}

impl Source {
    fn new(channel: Channel) -> Self {
        let (removable::WATCHING, Some(event)) = ask(&channel, removable::WATCH) else {
            panic!("avvisi negati");
        };
        let event = Event(event.0);
        Self { channel, event }
    }

    fn take(&self) -> Option<Card> {
        match ask(&self.channel, removable::TAKE) {
            (removable::CARD, Some(card)) => Some(Card::new(card)),
            (removable::NONE, None) => None,
            _ => panic!("risposta errata"),
        }
    }

    fn wait(&self) -> Card {
        loop {
            if let Some(card) = self.take() {
                return card;
            }
            ok(wait(&[&self.event.0], Some(TIMEOUT)));
        }
    }
}

fn ask(source: &Channel, kind: u32) -> (u32, Option<Channel>) {
    let mut message = Message {
        protocol: removable::PROTOCOL,
        kind,
        ..Message::default()
    };
    ok(source.send(&mut message, None));
    let received = ok(source.receive(&mut [], Some(TIMEOUT)));
    let [handle, ..] = received.handles;
    (received.kind, handle.map(Channel))
}

pub(crate) fn use_usb_sound(handle: u64) {
    let owner = channel(handle);
    let first = ok(owner.receive(&mut [], None)).handles;
    let second = ok(owner.receive(&mut [], None)).handles;
    let [
        Some(manager),
        Some(card_driver),
        Some(usb_driver),
        Some(service),
    ] = first
    else {
        panic!("programmi assenti");
    };
    let [Some(speaker), Some(controller), ..] = second else {
        panic!("dispositivi assenti");
    };
    let [manager, card_driver, usb_driver, service] =
        [manager, card_driver, usb_driver, service].map(Program);
    let [speaker, controller] = [speaker, controller].map(Device);

    let usb = Session::start_with(&manager, &controller, Priority::Supervisor);
    usb.add_driver(&USB, &usb_driver, [0; 2]);
    let mut reader = Reader::open(Input::new(usb.connect(USB.name)));
    use_driver(&usb);

    let computer = Session::start_with(&manager, &speaker, Priority::Supervisor);
    computer.add_driver(&CARD, &card_driver, [0; 2]);
    let card = Some(computer.connect(CARD.name));
    let service = Running::start(
        [Some(group(Some(usb.connect(USB.name)))), card],
        &service,
        Priority::Realtime,
    );
    use_service(&Audio(service.connect()), &mut reader);
    ok(service.process.stop());
    service.end();
    computer.close(&speaker);
    usb.close(&controller);
}

/// Cuffie già collegate all'avvio, senza il servizio audio.
fn use_driver(usb: &Session) {
    let source = Source::new(usb.connect(USB.name));
    let card = source.wait();
    let expected = Description {
        playback: true,
        capture: false,
    };
    assert!(done(card.describe()) == expected, "descrizione errata");
    assert!(card.record().err() == Some(CardError::Refused));
    assert!(source.take().is_none(), "cuffie consegnate due volte");
    drop(play(&card));
    let _ = nova_rt::log("Cuffie USB provate");

    // Senza client tornano disponibili, e il suono riparte dopo essere stato spento.
    drop(card);
    ok(nova_rt::sleep(SHORT));
    let card = source.wait();
    let mut port = done(card.play());
    send(&mut port, 2, PIECES[2]);
    drain(&port);
    let _ = nova_rt::log("Cuffie USB da togliere");
    send(&mut port, INTERRUPTED, 1);
    let closed = card.channel().receive(&mut [], Some(TIMEOUT));
    assert!(closed.err() == Some(CallError::Closed), "cuffie mai tolte");
    assert!(source.take().is_none(), "cuffie tolte ancora disponibili");
    drop((source, port, card));
    // Il driver deve accorgersi che nessuno aspetta più le cuffie.
    ok(nova_rt::sleep(SHORT));
    let _ = nova_rt::log("Cuffie USB tolte");
}

/// Un programma suona sempre con la stessa porta, mentre le cuffie si collegano e si tolgono.
fn use_service(audio: &Audio, reader: &mut Reader) {
    let mut port = heard(audio.play());
    play_piece(&mut port, 3);
    let _ = nova_rt::log("Cuffie USB da collegare");
    fill_until(&mut port, || reader.has_received(key(A, true)));
    play_piece(&mut port, 4);
    choose_output(audio, &mut port);
    let _ = nova_rt::log("Suono passato alle cuffie USB");
    fill_until(&mut port, || reader.has_received(key(B, true)));
    play_piece(&mut port, 5);
    let no_microphone = Some(Error::Refused(Refusal::NoDevice));
    assert!(audio.record().err() == no_microphone);
    // La scheda conserva ancora un po' di suono.
    ok(nova_rt::sleep(SHORT));
    let _ = nova_rt::log("Suono tornato al computer");
}

/// Con le cuffie collegate si sceglie la scheda del computer, poi si torna alla scelta automatica.
fn choose_output(audio: &Audio, port: &mut Playback) {
    let list = || {
        let mut devices = audio.devices().map(heard);
        let list = [devices.next(), devices.next()].map(|device| match device {
            Some(device) => device,
            None => panic!("dispositivo audio assente"),
        });
        assert!(devices.next().is_none(), "dispositivi audio in più");
        list
    };
    let uses = |[first, second]: [Output; 2]| [first.playback, second.playback];
    let devices = list();
    let [headphones, computer] = devices;
    assert!(uses(devices) == [Use::Automatic, Use::Available]);
    assert!(headphones.capture == Use::Absent);
    assert!(headphones.is_removable && !computer.is_removable);
    assert!(headphones.name.as_str() == "QEMU USB Audio", "nome errato");
    assert!(computer.name.as_str().is_empty(), "nome inatteso");

    let not_found = Err(Error::Refused(Refusal::NotFound));
    let playback = Direction::Playback;
    assert!(audio.choose(playback, u32::MAX) == not_found);
    assert!(audio.choose(Direction::Capture, headphones.number) == not_found);
    let limited = Access {
        can_control: false,
        ..Access::ALL
    };
    let (other, _) = heard(audio.share(limited));
    let denied = Error::Refused(Refusal::Denied);
    assert!(other.choose(playback, computer.number) == Err(denied));
    assert!(other.devices().next() == Some(Err(denied)));

    for (device, piece, expected) in [
        (computer.number, 8, [Use::Available, Use::Chosen]),
        (AUTOMATIC, 4, [Use::Automatic, Use::Available]),
    ] {
        // Il dispositivo che si lascia conserva ancora un po' di suono.
        ok(nova_rt::sleep(SHORT));
        heard(audio.choose(playback, device));
        assert!(uses(list()) == expected, "scelta ignorata");
        play_piece(port, piece);
    }
    // Una scelta finisce quando il dispositivo viene tolto.
    heard(audio.choose(playback, headphones.number));
    assert!(uses(list()) == [Use::Chosen, Use::Available]);
    let _ = nova_rt::log("Dispositivo audio scelto");
}

fn heard<T>(result: Result<T, Error>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("servizio audio non utilizzabile: {error:?}"),
    }
}

/// Un brano che deve uscire per intero dalla scheda in uso.
fn play_piece(port: &mut Playback, piece: u32) {
    for number in 0..PIECES[piece as usize] {
        heard(port.write(&period(piece, number), Some(TIMEOUT)));
    }
    heard(port.drain(Some(TIMEOUT)));
}

/// Suona senza pause finché non accade qualcosa, e poi finché il servizio non ne ha tenuto conto.
fn fill_until(port: &mut Playback, mut is_done: impl FnMut() -> bool) {
    let mut write = |number| {
        // I canali scambiati lo distinguono dai brani, che altrimenti prima o poi comparirebbero anche qui.
        let period = period(INTERRUPTED + 1, number).map(|[left, right]| [right, left]);
        heard(port.write(&period, Some(TIMEOUT)));
    };
    let mut number = 0;
    while !is_done() {
        assert!(number < 10_000, "tasto mai premuto");
        write(number);
        number += 1;
    }
    (0..SETTLED).for_each(write);
}
