#![allow(clippy::unwrap_used, clippy::expect_used)]

use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{Phase, Point};
use nova_interaction::{Operation, Preset};
use nova_preferences::Gestures;

use crate::{Change, Frame, MAX_CHANGES, MAX_LENGTH, Outcome, REPLY, Recognizer, Request};

fn fingers(count: u16, phase: Phase, x: i32, time: u64) -> Request {
    let change = |finger| Change {
        finger,
        phase,
        position: Point {
            x: (x + 80 * i32::from(finger)) * Point::UNIT,
            y: 300 * Point::UNIT,
        },
    };
    Request::Frame(Frame {
        time: Duration::from_millis(time),
        changes: (0..count).map(change).collect(),
    })
}

/// Trascina le dita verso destra e restituisce ciò che ne risulta.
fn swipe(gestures: &mut Recognizer, count: u16, last: &Request) -> Vec<Outcome> {
    let mut requests = vec![fingers(count, Phase::Down, 100, 1000)];
    requests.extend((1_u16..6).map(|step| {
        let time = 1000 + 20 * u64::from(step);
        fingers(count, Phase::Moved, 100 + 50 * i32::from(step), time)
    }));
    requests.push(last.clone());
    let outcomes = requests.iter().map(|request| {
        // Come tra i due programmi.
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let received = Request::decode(kind, &data[..length]).unwrap();
        assert_eq!(received, *request);
        let outcome = gestures.handle(&received);
        let length = outcome.encode(&mut data);
        assert_eq!(Outcome::decode(REPLY, &data[..length]), Some(outcome));
        outcome
    });
    outcomes.collect()
}

#[test]
fn three_fingers_belong_to_the_system() {
    let mut gestures = Recognizer::new(&Gestures::default()).unwrap();
    let end = |count| fingers(count, Phase::Up, 350, 1120);
    // Con una o due dita il gesto è dell'applicazione.
    for count in 1..3 {
        let outcomes = swipe(&mut gestures, count, &end(count));
        assert!(
            outcomes
                .iter()
                .all(|outcome| *outcome == Outcome::default())
        );
    }
    // Il secondo gesto non risente del primo.
    for _ in 0..2 {
        let outcomes = swipe(&mut gestures, 3, &end(3));
        let claims = outcomes.iter().filter(|outcome| outcome.is_claimed).count();
        assert_eq!(claims, 1);
        let finished: Vec<_> = outcomes.iter().map(|outcome| outcome.finished).collect();
        assert_eq!(finished.last(), Some(&Some(Operation::PreviousDesktop)));
        assert!(finished[..finished.len() - 1].iter().all(Option::is_none));
    }
}

#[test]
fn an_interrupted_gesture_does_nothing() {
    let mut gestures = Recognizer::new(&Gestures::default()).unwrap();
    for last in [
        fingers(1, Phase::Cancelled, 350, 1120),
        Request::Reset,
        Request::Configure(Gestures::default()),
    ] {
        let outcomes = swipe(&mut gestures, 3, &last);
        assert!(outcomes.iter().any(|outcome| outcome.is_claimed));
        assert_eq!(outcomes.last(), Some(&Outcome::default()));
        let lifted = gestures.handle(&fingers(3, Phase::Up, 350, 1140));
        assert_eq!(lifted, Outcome::default());
        gestures.handle(&Request::Reset);
    }
}

#[test]
fn wrong_messages_are_refused() {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = fingers(MAX_CHANGES as u16, Phase::Moved, 0, 1).encode(&mut data);
    assert!(Request::decode(kind, &data[..length]).is_some());
    // Un cambiamento di troppo, uno incompleto, una fase inesistente, un tipo sconosciuto.
    assert_eq!(Request::decode(kind, &data[..length + 11]), None);
    assert_eq!(Request::decode(kind, &data[..length - 1]), None);
    assert_eq!(Request::decode(kind, &data[..7]), None);
    data[10] = 4;
    assert_eq!(Request::decode(kind, &data[..length]), None);
    assert_eq!(Request::decode(99, &[]), None);
    assert_eq!(Request::decode(2, &[0]), None);
    for reply in [&b""[..], b"\x02", b"\x01cancella-tutto", b"\x00\xff"] {
        assert_eq!(Outcome::decode(REPLY, reply), None);
    }
    assert_eq!(Outcome::decode(1, &[0]), None);
}

#[test]
fn an_application_can_have_its_own_gestures() {
    let gestures = Gestures::default().changed("gesto-in = editor swipe:3:destra cerca");
    let mut recognizer = Recognizer::new(&gestures.unwrap()).unwrap();
    for (application, expected) in [
        ("editor", Operation::Search),
        ("altra", Operation::PreviousDesktop),
        ("", Operation::PreviousDesktop),
    ] {
        let request = Request::Application(application.into());
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let received = Request::decode(kind, &data[..length]);
        assert_eq!(received.as_ref(), Some(&request));
        assert_eq!(recognizer.handle(&request), Outcome::default());
        let end = fingers(3, Phase::Up, 350, 1120);
        let last = swipe(&mut recognizer, 3, &end).last().unwrap().finished;
        assert_eq!(last, Some(expected), "{application}");
    }
    assert_eq!(Request::decode(4, b"\xff"), None);
}

#[test]
fn the_user_decides_what_a_gesture_does() {
    let mut recognizer = Recognizer::new(&Gestures::default()).unwrap();
    let mut configure = |gestures: Gestures| {
        let request = Request::Configure(gestures);
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let received = Request::decode(kind, &data[..length]);
        assert_eq!(received.as_ref(), Some(&request));
        recognizer.handle(&request);
        let end = fingers(3, Phase::Up, 350, 1120);
        swipe(&mut recognizer, 3, &end).last().unwrap().finished
    };
    let launcher = Gestures::default().changed("gesto = swipe:3:destra launcher");
    assert_eq!(configure(launcher.unwrap()), Some(Operation::Launcher));
    assert_eq!(configure(Gestures::new(Preset::Minimal)), None);
    let simple = Gestures::default().changed("solo-gesti-semplici = attivo");
    assert_eq!(configure(simple.unwrap()), None);
    let standard = configure(Gestures::default());
    assert_eq!(standard, Some(Operation::PreviousDesktop));
}
