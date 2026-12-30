use std::io::{self, Read};

use super::*;

const SIZE: Size = Size {
    width: 1000,
    height: 600,
};
const POINT: Point = Point { x: -3, y: 500 };

fn commands() -> Vec<Command> {
    let mut commands = vec![
        Command::Open("https://nova.test/così".into()),
        Command::Back,
        Command::Forward,
        Command::Resize(SIZE),
        Command::Move(POINT),
        Command::Scroll(POINT, Point { x: 0, y: -120 }),
        Command::Taken,
        Command::Ping(3),
        Command::Respond {
            request: 7,
            status: 200,
            headers: vec![("content-type".into(), b"text/html".to_vec())],
        },
        Command::Part(7, vec![1; MAX_PART]),
        Command::Complete(7),
        Command::Refuse(8),
        Command::Go(9),
        Command::Follow("https://nova.test/".into()),
        Command::Rest,
        Command::Cookies("nova.test".into(), "è\n".repeat(MAX_COOKIES / 3)),
        Command::Reload,
        Command::Scale(150),
        Command::Zoom(300),
        Command::Find("perché".into(), Step::Here),
        Command::Find("a".repeat(MAX_FOUND), Step::Previous),
        Command::Find(String::new(), Step::Next),
        Command::Leave,
        Command::Tab(u32::MAX),
        Command::Show(1),
        Command::Close(2),
        Command::Sites,
        Command::Forget(None, Traces::default()),
        Command::Forget(
            Some("nova.test".into()),
            Traces {
                cookies: true,
                ..Traces::default()
            },
        ),
        Command::Trust(vec!["a".repeat(MAX_HOST); MAX_SITES]),
        Command::Shield {
            kinds: MAX_KINDS,
            allowed: vec!["nova.test".into()],
        },
        Command::Programs(vec![1; MAX_PART]),
        Command::Programs(Vec::new()),
        Command::Restore("è\n".repeat(MAX_COOKIES / 3)),
        Command::Finish,
        Command::Heard(3, u64::MAX),
        Command::Download(7, true),
        Command::Copy,
        Command::Cut,
        Command::Paste("è\n".repeat(MAX_CLIPBOARD / 3)),
        Command::Answer(1, Answer::Dismiss),
        Command::Answer(2, Answer::Confirm),
        Command::Answer(3, Answer::Text("sì".into())),
        Command::Answer(4, Answer::Choices(vec![0, 1023])),
        Command::Link(
            5,
            Reply::Connected {
                is_multiplexed: true,
            },
        ),
        Command::Link(5, Reply::Data(vec![2; MAX_PART])),
        Command::Link(5, Reply::Sent(WINDOW)),
        Command::Link(5, Reply::Ended),
        Command::Link(5, Reply::Broken),
        Command::Link(6, Reply::Stopped),
        Command::Link(6, Reply::Useless),
    ];
    for button in [Button::Primary, Button::Secondary, Button::Middle] {
        commands.push(Command::Press(button, POINT));
        commands.push(Command::Release(button, POINT));
    }
    for key in [
        Key::Character('è'),
        Key::Enter,
        Key::Tab,
        Key::Backspace,
        Key::Delete,
        Key::Escape,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
    ] {
        let held = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        commands.push(Command::KeyDown(key, held));
        commands.push(Command::KeyUp(key, Modifiers::default()));
    }
    commands
}

fn events() -> Vec<Event> {
    vec![
        Event::Ready,
        Event::Image(SIZE),
        Event::Title("Perché no".into()),
        Event::Address {
            address: "https://nova.test/".into(),
            has_back: true,
            has_forward: false,
        },
        Event::Loaded,
        Event::Tab(1),
        Event::Opened(1 << 31),
        Event::Closed,
        Event::Alive(3),
        Event::Request {
            request: u32::MAX,
            is_page: true,
            method: "GET".into(),
            address: "https://nova.test/a.css".into(),
            headers: vec![("accept".into(), b"text/css".to_vec()); 3],
        },
        Event::Cancel(9),
        Event::Crashed("memoria finita".into()),
        Event::Loading,
        Event::Cursor(Cursor::Hidden),
        Event::Copied("testo".into()),
        Event::Ask(1, Question::Alert("Ciao".into())),
        Event::Ask(2, Question::Confirm("Continuare?".into())),
        Event::Ask(
            3,
            Question::Text {
                message: "Nome?".into(),
                value: "Anna".into(),
            },
        ),
        Event::Ask(
            4,
            Question::Choice {
                area: Area {
                    start: POINT,
                    width: 80,
                    height: 20,
                },
                is_multiple: true,
                choices: vec![Choice {
                    label: "Roma".into(),
                    is_selected: true,
                    ..Choice::default()
                }],
            },
        ),
        Event::Ask(5, Question::Notifications),
        Event::Withdraw(4),
        Event::Download {
            number: 1,
            tab: OWN_TABS,
            host: "nova.test".into(),
            name: "è.pdf".into(),
            length: Some(5 << 32 | 7),
        },
        Event::Download {
            number: 2,
            tab: 1,
            host: String::new(),
            name: String::new(),
            length: None,
        },
        Event::Piece(1, vec![7; MAX_PART]),
        Event::Downloaded(1, true),
        Event::Found(0, 0),
        Event::Found(2, 3),
        Event::Programs(vec![1; MAX_PART]),
        Event::Programs(Vec::new()),
        Event::Sound(3, vec![1; MAX_PART]),
        Event::Hush(3),
        Event::Blocked("a".repeat(MAX_HOST)),
        Event::Password,
        Event::Cookies {
            known: 7,
            lasting: "a".repeat(MAX_COOKIES),
            passing: "b".repeat(MAX_COOKIES),
        },
        Event::Notify {
            title: "Ciao".into(),
            text: String::new(),
        },
        Event::Sites(vec![Site {
            name: "nova.test".into(),
            has_cookies: true,
            has_data: false,
        }]),
        Event::Visit {
            request: 3,
            address: "https://nova.test/entra".into(),
            can_move: true,
        },
        Event::Failed("https://nova.test/".into()),
        Event::Link(
            5,
            Request::Connect {
                host: "a".repeat(MAX_HOST),
                port: 443,
                is_encrypted: true,
                can_multiplex: false,
            },
        ),
        Event::Link(5, Request::Data(vec![3; MAX_PART])),
        Event::Link(5, Request::Read(1)),
        Event::Link(5, Request::Finish),
        Event::Link(5, Request::Close),
    ]
}

fn encode(message: &impl Message) -> Vec<u8> {
    let mut data = Vec::new();
    send(message, &mut data).unwrap();
    data
}

/// Ogni messaggio torna uguale, e ogni suo inizio è un errore.
fn check<M: Message + PartialEq + std::fmt::Debug>(messages: &[M]) {
    let mut all = Vec::new();
    for message in messages {
        let data = encode(message);
        for length in (1..data.len()).step_by(data.len() / 50 + 1) {
            let result = receive::<M>(&mut &data[..length]);
            assert!(matches!(result, Err(Fault::Stream(_))), "{length}");
        }
        // Un byte in meno, o in più, dentro a un messaggio completo.
        for change in [-1, 1] {
            let length = (data.len() - 5).saturating_add_signed(change);
            if length + 5 == data.len() {
                continue;
            }
            let mut wrong = data.clone();
            wrong[1..5].copy_from_slice(&(length as u32).to_le_bytes());
            wrong.resize(length + 5, 0);
            let result = receive::<M>(&mut &wrong[..]);
            assert!(matches!(result, Err(Fault::Format)), "{message:?}");
        }
        all.extend(data);
    }
    let mut source = &all[..];
    for message in messages {
        assert_eq!(receive::<M>(&mut source).unwrap(), *message);
    }
    assert!(matches!(receive::<M>(&mut source), Err(Fault::Closed)));
}

#[test]
fn messages_survive_the_trip() {
    check(&commands());
    check(&events());
}

#[test]
fn excessive_messages_do_not_leave() {
    let long = "a".repeat(MAX_ADDRESS + 1);
    let headers = |count| vec![(String::new(), vec![0; MAX_HEADER]); count];
    let respond = |headers| Command::Respond {
        request: 1,
        status: 200,
        headers,
    };
    for command in [
        Command::Open(long),
        Command::Part(1, vec![0; MAX_PART + 1]),
        Command::Paste("a".repeat(MAX_CLIPBOARD + 1)),
        Command::Answer(1, Answer::Choices(vec![0; MAX_CHOICES + 1])),
        respond(vec![(String::new(), Vec::new()); MAX_HEADERS + 1]),
        respond(vec![(String::new(), vec![0; MAX_HEADER + 1])]),
        // Ogni intestazione è valida, tutte insieme no.
        respond(headers(20)),
    ] {
        let mut data = Vec::new();
        assert!(matches!(send(&command, &mut data), Err(Fault::Format)));
        assert!(data.is_empty());
    }
}

#[test]
fn sizes_have_limits() {
    for (width, height) in [(0, 1), (1, 0), (MAX_SIDE + 1, 1), (1, u16::MAX)] {
        assert_eq!(Size::new(width, height), None);
        let data = encode(&Event::Image(Size { width, height }));
        assert!(matches!(
            receive::<Event>(&mut &data[..]),
            Err(Fault::Format)
        ));
    }
    assert_eq!(SIZE.length(), 2_400_000);
}

#[test]
fn a_page_cannot_be_infinitely_large_or_small() {
    for percent in [0, SCALES.start() - 1, SCALES.end() + 1, u16::MAX] {
        let data = encode(&Command::Scale(percent));
        assert!(matches!(
            receive::<Command>(&mut &data[..]),
            Err(Fault::Format)
        ));
    }
    for percent in [0, ZOOMS.start() - 1, ZOOMS.end() + 1] {
        let data = encode(&Command::Zoom(percent));
        assert!(matches!(
            receive::<Command>(&mut &data[..]),
            Err(Fault::Format)
        ));
    }
}

#[test]
fn a_found_text_has_a_place() {
    for (place, count) in [(1, 0), (0, 1), (3, 2)] {
        let data = encode(&Event::Found(place, count));
        assert!(matches!(
            receive::<Event>(&mut &data[..]),
            Err(Fault::Format)
        ));
    }
}

/// Chi riceve non deve conservare più di quanto ha promesso.
#[test]
fn credits_have_limits() {
    for count in [0, WINDOW + 1, u32::MAX] {
        let data = encode(&Event::Link(1, Request::Read(count)));
        assert!(matches!(
            receive::<Event>(&mut &data[..]),
            Err(Fault::Format)
        ));
        let data = encode(&Command::Link(1, Reply::Sent(count)));
        assert!(matches!(
            receive::<Command>(&mut &data[..]),
            Err(Fault::Format)
        ));
    }
}

/// Contenuto dichiarato enorme: non si riserva memoria e non si attende.
#[test]
fn declared_lengths_are_not_trusted() {
    for (kind, length) in [(3, u32::MAX), (3, MAX_LENGTH as u32 + 1)] {
        let [a, b, c, d] = length.to_le_bytes();
        let result = receive::<Event>(&mut &[kind, a, b, c, d][..]);
        assert!(matches!(result, Err(Fault::Format)));
    }
    // Il titolo dichiara più byte del messaggio.
    let data = [3, 8, 0, 0, 0, 255, 255, 255, 255, b'a', b'b', b'c', b'd'];
    assert!(matches!(
        receive::<Event>(&mut &data[..]),
        Err(Fault::Format)
    ));
}

/// Dati a caso: nessun panic, e mai più byte di quelli dichiarati.
#[test]
fn random_bytes_are_harmless() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let samples: Vec<_> = events().iter().map(encode).collect();
    for round in 0..200_000 {
        let mut data = samples[round % samples.len()].clone();
        for _ in 0..=random() % 4 {
            let index = random() as usize % data.len();
            data[index] = random() as u8;
        }
        let _ = receive::<Event>(&mut &data[..]);
        let _ = receive::<Command>(&mut &data[..]);
    }
}

/// Un flusso può consegnare un byte alla volta, e interrompersi per un segnale.
#[test]
fn slow_streams_are_read() {
    struct Slow<'a>(&'a [u8], bool);
    impl Read for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.1 = !self.1;
            if self.1 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let length = buffer.len().min(1);
            self.0.read(&mut buffer[..length])
        }
    }
    let event = Event::Title("Lento".into());
    let data = encode(&event);
    let mut slow = Slow(&data, false);
    assert_eq!(receive::<Event>(&mut slow).unwrap(), event);
}
