//! Prove con il server simulato, che presenta un certificato diverso secondo il nome.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr};

use nova_encrypted_names::{Connection, Error, Kind};
use nova_net_simulator::names::answer_encrypted;
use nova_net_simulator::tls::{self, AUTHORITY, REFUSED, Session, VALID};
use nova_net_simulator::{ADDRESSES, ADDRESSES_V6, ALIAS, MANY, MISSING, SILENT};
use nova_tls::{Client, provider};

const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);

struct Channel<'a> {
    session: Session,
    answers: VecDeque<u8>,
    /// Domande che il server ha letto.
    questions: &'a mut usize,
    /// Cambia un byte di ciò che arriva dopo l'accordo.
    is_altered: bool,
}

impl Read for Channel<'_> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        if self.answers.is_empty() && !self.session.has_ended() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.answers.read(target)
    }
}

impl Write for Channel<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let before = *self.questions;
        let mut answer = self.session.respond(data, |text| {
            *self.questions += 1;
            answer_encrypted(text, ROUTER)
        });
        if self.is_altered && *self.questions > before {
            *answer.last_mut().unwrap() ^= 1;
        }
        self.answers.extend(answer);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn channel(questions: &mut usize) -> Channel<'_> {
    Channel {
        session: tls::Server::new(provider()).accept(),
        answers: VecDeque::new(),
        questions,
        is_altered: false,
    }
}

#[test]
fn names_are_translated_on_one_connection() {
    let client = Client::trusting(&[AUTHORITY]).unwrap();
    let mut questions = 0;
    let mut server = Connection::open(&client, VALID, channel(&mut questions)).unwrap();
    let v4 = ADDRESSES.map(IpAddr::V4).to_vec();
    let v6 = ADDRESSES_V6.map(IpAddr::V6).to_vec();
    assert_eq!(server.ask(1, MANY, Kind::V4), Ok(v4));
    assert_eq!(server.ask(2, MANY, Kind::V6), Ok(v6));
    assert_eq!(server.ask(3, ALIAS, Kind::V4), Ok(vec![ROUTER.into()]));
    assert_eq!(server.ask(4, MISSING, Kind::V4), Ok(Vec::new()));
    assert_eq!(server.ask(5, "a..b", Kind::V4), Err(Error::Name));
    assert_eq!(server.ask(6, SILENT, Kind::V4), Err(Error::Network));
    drop(server);
    assert_eq!(questions, 5);
}

#[test]
fn whoever_is_not_the_chosen_server_gets_no_question() {
    let client = Client::trusting(&[AUTHORITY]).unwrap();
    for name in REFUSED {
        let expected = if name == "scaduto.prova" {
            Error::Date
        } else {
            Error::Certificate
        };
        let mut questions = 0;
        let result = Connection::open(&client, name, channel(&mut questions));
        assert_eq!(result.err(), Some(expected), "{name}");
        assert_eq!(questions, 0, "{name}");
    }
    // Un'autorità sconosciuta al computer.
    let mut questions = 0;
    let result = Connection::open(&Client::public().unwrap(), VALID, channel(&mut questions));
    assert_eq!(result.err(), Some(Error::Certificate));
    assert_eq!(questions, 0);
}

#[test]
fn an_altered_answer_is_refused() {
    let client = Client::trusting(&[AUTHORITY]).unwrap();
    let mut questions = 0;
    let mut channel = channel(&mut questions);
    channel.is_altered = true;
    let mut server = Connection::open(&client, VALID, channel).unwrap();
    assert!(server.ask(1, MANY, Kind::V4).is_err());
}
