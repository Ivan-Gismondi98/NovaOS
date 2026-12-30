use std::io::{PipeReader, PipeWriter, pipe};

use super::*;

const LIMIT: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_secs(10);

/// Collegamento e capi del motore: da dove legge e dove scrive.
fn connect() -> (Link, PipeReader, PipeWriter) {
    let (source, engine_output) = pipe().unwrap();
    let (engine_input, target) = pipe().unwrap();
    let link = Link::new(
        source,
        target,
        LIMIT,
        || {},
        |replies| Ok(no_network(replies)),
    )
    .unwrap();
    (link, engine_input, engine_output)
}

fn request(request: u32) -> Event {
    Event::Request {
        is_page: false,
        request,
        method: "GET".into(),
        address: "https://nova.test/".into(),
        headers: Vec::new(),
    }
}

#[test]
fn messages_go_both_ways() {
    let (mut link, mut input, mut output) = connect();
    send(&Event::Ready, &mut output).unwrap();
    assert_eq!(link.next(LONG).unwrap(), Some(Event::Ready));
    link.send(Command::Back).unwrap();
    assert_eq!(receive::<Command>(&mut input).unwrap(), Command::Back);
    let short = Duration::from_millis(1);
    assert_eq!(link.next(short).unwrap(), None);
    drop(output);
    assert!(matches!(link.next(LONG), Err(Broken::Ended)));
}

#[test]
fn sounds_go_to_who_plays_them() {
    struct Horn(Replies);

    impl Outside for Horn {
        fn link(&mut self, _: u32, _: Request) {}

        fn sound(&mut self, sound: u32, part: Vec<u8>) {
            assert!(self.0.heard(sound, part.len() as u64 / 4));
        }

        fn hush(&mut self, sound: u32) {
            assert!(self.0.heard(sound, 0));
        }
    }

    let (source, mut output) = pipe().unwrap();
    let (mut input, target) = pipe().unwrap();
    let mut link = Link::new(source, target, LONG, || {}, |replies| Ok(Horn(replies))).unwrap();
    send(&Event::Sound(5, vec![1; 40]), &mut output).unwrap();
    send(&Event::Hush(5), &mut output).unwrap();
    send(&Event::Ready, &mut output).unwrap();
    // Al browser non arrivano.
    assert_eq!(link.next(LONG).unwrap(), Some(Event::Ready));
    for count in [10, 0] {
        assert_eq!(
            receive::<Command>(&mut input).unwrap(),
            Command::Heard(5, count)
        );
    }
}

#[test]
fn a_silent_engine_is_noticed() {
    let (mut link, mut input, mut output) = connect();
    // Finché risponde non succede nulla.
    let engine = thread::spawn(move || {
        for _ in 0..5 {
            let Ok(Command::Ping(number)) = receive(&mut input) else {
                panic!("comando inatteso");
            };
            send(&Event::Alive(number), &mut output).unwrap();
        }
        (input, output)
    });
    let start = Instant::now();
    let result = link.next(LONG);
    assert!(matches!(result, Err(Broken::Silent)), "{result:?}");
    assert!(start.elapsed() > LIMIT + 5 * LIMIT / 4);
    engine.join().unwrap();
}

#[test]
fn a_stuck_engine_does_not_stop_the_browser() {
    let (mut link, _input, _output) = connect();
    let part = || Command::Open("a".repeat(60_000));
    let result = (0..=2 * MAX_COMMANDS).find_map(|_| link.send(part()).err());
    assert!(matches!(result, Some(Broken::Silent)));
}

#[test]
fn wrong_messages_break_the_link() {
    for wrong in [
        // Risposta senza domanda, e la stessa risorsa due volte.
        vec![Event::Alive(1)],
        vec![request(1), request(1)],
        (0..=MAX_REQUESTS as u32).map(request).collect(),
    ] {
        let (mut link, _input, mut output) = connect();
        thread::spawn(move || {
            for event in wrong {
                let _ = send(&event, &mut output);
            }
            thread::sleep(LONG);
        });
        let broken = loop {
            match link.next(LONG) {
                Ok(_) => {}
                Err(broken) => break broken,
            }
        };
        assert!(matches!(broken, Broken::Format), "{broken:?}");
    }
    let (mut link, _input, mut output) = connect();
    output.write_all(&[200; 100]).unwrap();
    assert!(matches!(link.next(LONG), Err(Broken::Format)));
}

#[test]
fn only_wanted_answers_leave() {
    let (mut link, mut input, mut output) = connect();
    send(&request(5), &mut output).unwrap();
    assert_eq!(link.next(LONG).unwrap(), Some(request(5)));
    for command in [
        Command::Part(4, vec![1]),
        Command::Complete(4),
        Command::Part(5, vec![2]),
        Command::Complete(5),
        Command::Part(5, vec![3]),
        Command::Refuse(5),
        Command::Forward,
    ] {
        link.send(command).unwrap();
    }
    for expected in [
        Command::Part(5, vec![2]),
        Command::Complete(5),
        Command::Forward,
    ] {
        assert_eq!(receive::<Command>(&mut input).unwrap(), expected);
    }
    // Finita la risposta, lo stesso numero è di nuovo libero.
    send(&request(5), &mut output).unwrap();
    assert_eq!(link.next(LONG).unwrap(), Some(request(5)));
}

/// Le richieste di rete non arrivano alla finestra, e quelle a caso non interrompono nulla.
#[test]
fn connections_go_to_the_network() {
    let (mut link, mut input, mut output) = connect();
    for request in [
        Request::Data(vec![1]),
        Request::Finish,
        Request::Connect {
            host: "a.prova".into(),
            port: 443,
            is_encrypted: true,
            can_multiplex: true,
        },
    ] {
        send(&Event::Link(4, request), &mut output).unwrap();
    }
    send(&Event::Ready, &mut output).unwrap();
    assert_eq!(link.next(LONG).unwrap(), Some(Event::Ready));
    let refused = Command::Link(4, Reply::Broken);
    assert_eq!(receive::<Command>(&mut input).unwrap(), refused);
}
