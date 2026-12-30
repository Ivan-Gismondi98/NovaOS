//! Prove del servizio audio.

use core::time::Duration;

use nova_audio_client::{
    Access, Audio, Error, Playback, Position, Recording, Refusal, Role, Tone, Volume, WHOLE,
};
use nova_audio_protocol::{PROTOCOL, reply};
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Message};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{Outcome, Priority, Program};
use nova_sound::{SILENCE, SLOTS};
use nova_sound_driver::MANIFEST;
use nova_sound_port::{Card, CardError};

use super::{INTERRUPTED, PIECES, SHORT, TIMEOUT, check_recorded, period};
use crate::drivers::Session;
use crate::ipc::ok;
use crate::serving::{Running, group};

/// Porte concesse a ogni programma e in tutto.
const PER_PROGRAM: usize = 4;
const TOTAL: usize = 12;
/// Silenzio dopo il quale il servizio ferma la scheda.
const IDLE: Duration = Duration::from_millis(1200);

// Gli stessi valori sono in tools/nova-dev, `sound.rs`: vanno cambiati insieme.
/// Primo dei brani riprodotti insieme: il numero 4 solo a sinistra, il 5 solo a destra.
const TOGETHER: u32 = 4;
/// Brano a cui è stato tolto il volume, con i canali scambiati: così non somiglia a parti degli altri.
const MUTED: u32 = 200;

/// Brano spostato a destra e con i toni cambiati, con i suoi periodi.
const ALTERED: (u32, u32) = (201, 40);

/// Brano che si abbassa mentre parla la voce, con i suoi periodi.
const LOWERED: (u32, u32) = (202, 40);

const PLAY: Access = Access {
    can_play: true,
    can_record: false,
    can_control: false,
};
const NOTHING: Access = Access {
    can_play: false,
    ..PLAY
};

fn done<T>(result: Result<T, Error>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            let _ = nova_rt::log_format(format_args!("Errore del servizio audio: {error:?}"));
            panic!("servizio audio non utilizzabile")
        }
    }
}

fn is_refused<T>(result: Result<T, Error>, refusal: Refusal) -> bool {
    result.err() == Some(Error::Refused(refusal))
}

fn volume(level: u8, is_muted: bool) -> Volume {
    match Volume::new(level, is_muted) {
        Some(volume) => volume,
        None => panic!("volume non valido"),
    }
}

/// Un brano da destra, con i toni cambiati. Poi tutto torna come prima.
fn play_altered(audio: &Audio, app: &Audio, number: u32) {
    let (Some(position), Some(tone)) = (Position::new(60), Tone::new(3, -12)) else {
        panic!("effetti non validi");
    };
    done(audio.set_tone(tone));
    done(audio.set_position(number, position));
    let mut port = done(app.play());
    let (piece, count) = ALTERED;
    for number in 0..count {
        let period = period(piece, number).map(|frame| frame.map(|sample| sample / 4));
        done(port.write(&period, Some(TIMEOUT)));
    }
    done(port.drain(Some(TIMEOUT)));
    done(audio.set_position(number, Position::CENTER));
    done(audio.set_tone(Tone::FLAT));
    // Il primo periodo dopo una modifica è ancora diverso.
    done(port.write(&SILENCE, Some(TIMEOUT)));
    done(port.drain(Some(TIMEOUT)));
}

/// Un brano mentre parla la voce, che qui tace per non mescolarsi: esce ridotto a un ottavo. Prima, 60 periodi per scendere.
fn play_lowered(audio: &Audio, app: &Audio) {
    assert!(is_refused(app.set_role(Role::Voice), Refusal::Denied));
    done(audio.set_role(Role::Voice));
    done(app.set_role(Role::Yielding));
    let [mut voice, mut port] = [audio, app].map(|program| done(program.play()));
    let (piece, count) = LOWERED;
    for number in 0..60 + count {
        done(voice.write(&SILENCE, Some(TIMEOUT)));
        let period = match number.checked_sub(60) {
            Some(number) => period(piece, number),
            None => SILENCE,
        };
        done(port.write(&period, Some(TIMEOUT)));
    }
    done(port.drain(Some(TIMEOUT)));
    done(voice.drain(Some(TIMEOUT)));
    done(audio.set_role(Role::Ordinary));
    done(app.set_role(Role::Ordinary));
}

/// Riproduce un brano fino alla fine.
fn play(audio: &Audio, piece: u32, count: u32) {
    let mut port = done(audio.play());
    for number in 0..count {
        done(port.write(&period(piece, number), Some(TIMEOUT)));
    }
    done(port.drain(Some(TIMEOUT)));
}

/// Risorse del servizio con una sola scheda, senza driver USB.
fn card(session: &Session) -> [Option<Channel>; 2] {
    [Some(group(None)), Some(session.connect(MANIFEST.name))]
}

/// Prove con la scheda che sa solo riprodurre.
pub(super) fn check_playback(session: &Session, program: &Program) {
    let service = Running::start(card(session), program, Priority::Realtime);
    let audio = Audio(service.connect());
    let (app, number) = done(audio.share(PLAY));
    play(&app, 3, PIECES[3]);
    play_together(&audio);
    let _ = nova_rt::log("Suoni uniti");
    count_interruptions(&audio);

    // Il volume scelto vale anche per i programmi creati dall'applicazione.
    let (helper, _) = done(app.share(Access::ALL));
    done(audio.set_volume(number, volume(100, true)));
    let mut port = done(helper.play());
    for number in 0..20 {
        let period = period(MUTED, number).map(|[left, right]| [right, left]);
        done(port.write(&period, Some(TIMEOUT)));
    }
    done(port.drain(Some(TIMEOUT)));
    drop(port);
    done(audio.set_volume(number, volume(50, false)));
    // Intanto la scheda si è fermata, e riparte.
    ok(nova_rt::sleep(IDLE));
    play(&helper, 6, PIECES[6]);
    let _ = nova_rt::log("Volumi provati");
    done(audio.set_volume(number, Volume::FULL));
    play_altered(&audio, &helper, number);
    let _ = nova_rt::log("Effetti provati");
    play_lowered(&audio, &app);
    let _ = nova_rt::log("Suoni abbassati per la voce");

    check_limits(&audio, &app, number);
    misbehave(&app);
    let _ = nova_rt::log("Permessi e limiti dell'audio provati");

    // La scheda conserva ancora un po' di suono, che perderebbe se il servizio si fermasse subito.
    ok(nova_rt::sleep(SHORT));
    // Il servizio si interrompe: chi lo usa lo viene a sapere, e un altro ne prende il posto.
    let mut port = done(audio.play());
    done(port.write(&SILENCE, Some(TIMEOUT)));
    ok(service.process.stop());
    assert!(service.end().is_some(), "servizio ancora attivo");
    assert!(end_of(&mut port) == Error::Closed, "fine non segnalata");
    assert!(audio.status(WHOLE) == Err(Error::Unavailable));
    let service = Running::start(card(session), program, Priority::Realtime);
    let audio = Audio(service.connect());
    play(&audio, 7, PIECES[7]);
    ok(nova_rt::sleep(SHORT));
    drop(audio);
    ok(service.process.stop());
    service.end();
    let _ = nova_rt::log("Servizio audio sostituito");
}

/// Suona due secondi e riferisce quante volte la scheda è rimasta senza suono. Dipende dal computer che
/// esegue la prova, quindi si controlla solo che un ritardo voluto venga contato.
fn count_interruptions(audio: &Audio) {
    let count = || done(audio.status(WHOLE)).interruptions;
    ok(nova_rt::sleep(IDLE));
    let before = count();
    let start = nova_rt::now();
    play(audio, INTERRUPTED + 6, 400);
    let elapsed = (nova_rt::now() - start).as_millis();
    let _ = nova_rt::log_format(format_args!(
        "Due secondi suonati in {elapsed} millisecondi, interruzioni: {}",
        count() - before
    ));
    let before = count();
    let mut port = done(audio.play());
    // Su un computer lento una pausa può durare molto di più, e allora non conta.
    let is_counted = (0..20).any(|_| {
        done(port.write(&SILENCE, Some(TIMEOUT)));
        done(port.drain(Some(TIMEOUT)));
        ok(nova_rt::sleep(Duration::from_millis(40)));
        count() > before
    });
    assert!(is_counted, "interruzione non contata");
}

/// Scrive finché la porta non si chiude.
fn end_of(port: &mut Playback) -> Error {
    loop {
        if let Err(error) = port.write(&SILENCE, Some(TIMEOUT)) {
            return error;
        }
    }
}

/// Due programmi suonano insieme, ciascuno su un canale.
fn play_together(audio: &Audio) {
    let [(left, _), (right, _)] = [(); 2].map(|()| done(audio.share(PLAY)));
    let mut ports = [&left, &right].map(|app| done(app.play()));
    for number in 0..PIECES[TOGETHER as usize] {
        for (side, port) in ports.iter_mut().enumerate() {
            let mut period = period(TOGETHER + side as u32, number);
            for frame in &mut period {
                frame[1 - side] = 0;
            }
            done(port.write(&period, Some(TIMEOUT)));
        }
    }
    for port in &ports {
        done(port.drain(Some(TIMEOUT)));
    }
    let status = done(audio.status(WHOLE));
    assert!(status.is_playing && !status.is_recording, "stato errato");
}

/// Ogni programma fa solo ciò che gli è permesso, e controlla solo quelli che ha creato.
fn check_limits(audio: &Audio, app: &Audio, number: u32) {
    let status = done(audio.status(WHOLE));
    assert!(
        status.access.can_play && !status.access.can_record && !status.is_playing,
        "stato errato"
    );
    assert!(is_refused(audio.record(), Refusal::NoDevice));
    assert!(is_refused(app.record(), Refusal::Denied));
    assert!(is_refused(
        app.set_volume(WHOLE, Volume::FULL),
        Refusal::Denied
    ));
    assert!(is_refused(app.status(WHOLE), Refusal::Denied));
    assert!(is_refused(app.set_tone(Tone::FLAT), Refusal::Denied));
    // Sé stesso, chi lo ha creato e chi non esiste.
    for target in [number, 1, u32::MAX] {
        for result in [
            app.set_volume(target, Volume::FULL),
            app.set_access(target, Access::ALL),
            app.set_position(target, Position::CENTER),
            app.status(target).map(drop),
        ] {
            assert!(is_refused(result, Refusal::NotFound), "controllo abusivo");
        }
    }
    done(audio.set_volume(WHOLE, volume(30, false)));
    assert!(done(audio.status(WHOLE)).volume.level() == 30);
    done(audio.set_volume(WHOLE, Volume::FULL));

    let own: [_; PER_PROGRAM] = core::array::from_fn(|_| done(app.play()));
    assert!(is_refused(app.play(), Refusal::Full));
    let others: [_; TOTAL / PER_PROGRAM - 1] = core::array::from_fn(|_| {
        let (other, _) = done(audio.share(PLAY));
        let ports: [_; PER_PROGRAM] = core::array::from_fn(|_| done(other.play()));
        (other, ports)
    });
    assert!(is_refused(audio.play(), Refusal::Full));
    drop((own, others));

    // Il permesso tolto vale subito, anche per chi l'applicazione ha creato.
    let (helper, _) = done(app.share(PLAY));
    let mut port = done(helper.play());
    done(audio.set_access(number, NOTHING));
    assert!(end_of(&mut port) == Error::Closed, "permesso ancora valido");
    assert!(is_refused(helper.play(), Refusal::Denied));
    done(audio.set_access(number, PLAY));
    drop(done(helper.play()));
}

/// Richieste e porte errate non interrompono il servizio.
fn misbehave(app: &Audio) {
    let ask = |kind, data: &[u8]| {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        ok(app.0.send(&mut message, None));
        ok(app.0.receive(&mut [0; 8], Some(TIMEOUT)))
    };
    for (kind, data) in [
        (0, &[][..]),
        (1, &[0]),
        (3, &[8]),
        (4, &[1; 900]),
        (99, &[]),
    ] {
        assert!(
            ask(kind, data).kind == reply::REFUSED,
            "richiesta errata accettata"
        );
    }
    // Un contatore impossibile chiude quella porta.
    let received = ask(1, &[]);
    let [Some(memory), Some(wake), Some(_), Some(channel)] = received.handles else {
        panic!("porta non concessa");
    };
    let memory = ok(SharedMemory(memory).map(true));
    memory.store(0, SLOTS + 1);
    ok(Event(wake).signal());
    let closed = Channel(channel).receive(&mut [], Some(TIMEOUT));
    assert!(
        closed.err() == Some(nova_rt::CallError::Closed),
        "porta ancora aperta"
    );
    play(app, INTERRUPTED + 2, 1);
}

/// Prove con la scheda che ha un microfono.
pub(super) fn check_recording(session: &Session, program: &Program) {
    let service = Running::start(card(session), program, Priority::Realtime);
    let audio = Audio(service.connect());
    let ears = Access {
        can_record: true,
        ..NOTHING
    };
    let [(first, one), (second, two)] = [(); 2].map(|()| done(audio.share(ears)));
    assert!(is_refused(first.play(), Refusal::Denied));
    let is_recording = |target| done(audio.status(target)).is_recording;
    assert!(!is_recording(WHOLE), "microfono acceso senza motivo");

    // Due programmi ricevono lo stesso suono.
    let mut ports = [&first, &second].map(|app| done(app.record()));
    for _ in 0..50 {
        for port in &mut ports {
            read(port);
        }
    }
    let [mut port, other] = ports;
    drop(other);
    assert!(!is_recording(two), "indicatore ancora acceso");
    assert!(
        is_recording(one) && is_recording(WHOLE),
        "indicatore spento"
    );

    // Tolto il permesso, il microfono si spegne subito e un altro può usare la scheda.
    let card = Card::new(session.connect(MANIFEST.name));
    assert!(card.record().err() == Some(CardError::Busy));
    done(audio.set_access(one, NOTHING));
    assert!(!is_recording(WHOLE), "indicatore ancora acceso");
    let end = loop {
        if let Err(error) = port.read(Some(TIMEOUT)) {
            break error;
        }
    };
    assert!(end == Error::Closed, "permesso ancora valido");
    assert!(is_refused(first.record(), Refusal::Denied));
    if card.record().is_err() {
        panic!("microfono ancora acceso");
    }
    drop(card);
    let _ = nova_rt::log("Microfono provato");

    ok(service.process.stop());
    assert!(service.end() == Some(Outcome::Stopped));
}

/// Una scheda si ferma mentre un programma suona. Il programma continua sempre con la stessa porta: prima
/// in silenzio, poi con un'altra scheda, infine con quella tornata.
pub(super) fn check_switch(
    [(speaker, first), (microphone, second)]: [(Session, &Device); 2],
    start: impl Fn() -> Session,
    program: &Program,
) {
    let service = Running::start(card(&speaker), program, Priority::Realtime);
    let audio = Audio(service.connect());
    let mut port = done(audio.play());
    let mut play = |piece, count| {
        for number in 0..count {
            done(port.write(&period(piece, number), Some(TIMEOUT)));
        }
        done(port.drain(Some(TIMEOUT)));
    };
    play(INTERRUPTED + 3, 4);
    speaker.close(first);

    // Nessuna scheda: il suono si perde, ma nel tempo che avrebbe richiesto.
    service.wait_request();
    service.give([]);
    let begin = nova_rt::now();
    play(INTERRUPTED + 4, 100);
    let elapsed = nova_rt::now() - begin;
    assert!(elapsed > Duration::from_millis(250), "tempo non rispettato");
    let mut recording = done(audio.record());

    service.wait_request();
    service.give(card(&microphone));
    for _ in 0..20 {
        read(&mut recording);
    }
    play(INTERRUPTED + 5, 20);
    microphone.close(second);

    let speaker = start();
    service.wait_request();
    service.give(card(&speaker));
    play(8, PIECES[8]);
    ok(nova_rt::sleep(SHORT));
    // Con la sola scheda che non registra il microfono non c'è più.
    assert!(is_refused(audio.record(), Refusal::NoDevice));
    drop((port, recording, audio));
    ok(service.process.stop());
    service.end();
    speaker.close(first);
    let _ = nova_rt::log("Cambio di scheda provato");
}

fn read(port: &mut Recording) {
    check_recorded(&done(port.read(Some(TIMEOUT))));
}
