//! Prove con il server simulato, che commette un errore diverso secondo il nome.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::time::Duration;

use nova_net_simulator::time::{ABSURD, FORGED, MUTE, Server};
use nova_net_simulator::tls::{self, AUTHORITY, REFUSED, Session, VALID};
use nova_nts::{Error, Query, Sample, TIME_PORT, agree};
use nova_tls::{Client, provider};

const NOW: Duration = Duration::from_secs(1_798_243_200);

struct Channel<'a> {
    server: &'a RefCell<Server>,
    session: Session,
    answers: VecDeque<u8>,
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
        let mut server = self.server.borrow_mut();
        let answer = self
            .session
            .respond_knowing(data, |connection, text| server.agree(connection, text));
        self.answers.extend(answer);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `None` se il server non risponde alla domanda sull'ora.
fn ask(name: &str, date: Duration) -> Result<Option<Sample>, Error> {
    let server = RefCell::new(Server::new(NOW));
    let channel = Channel {
        server: &server,
        session: tls::Server::new(provider()).accept(),
        answers: VecDeque::new(),
    };
    let client = Client::trusting(&[AUTHORITY]).unwrap();
    let agreement = agree(&client, name, channel)?;
    assert_eq!(agreement.port, TIME_PORT);
    let query = Query::new(agreement, &[5; 56])?;
    let trip = Duration::from_millis(50);
    let answer = server.borrow_mut().tell(query.packet(), trip / 2);
    let answer = answer.map(|answer| query.read(&answer, date, trip));
    answer.transpose()
}

#[test]
fn the_time_is_that_of_the_server() {
    let sample = ask(VALID, NOW - Duration::from_hours(2)).unwrap().unwrap();
    assert!((sample.offset - 7_200_000).abs() <= 1, "{sample:?}");
    // Autentica, anche se assurda: decide chi la usa.
    let sample = ask(ABSURD, NOW).unwrap().unwrap();
    assert!((sample.offset - 30 * 86_400_000).abs() <= 1);
}

#[test]
fn whoever_is_on_the_way_cannot_change_it() {
    assert_eq!(ask(FORGED, NOW), Err(Error::Forged));
    assert_eq!(ask(MUTE, NOW), Ok(None));
}

#[test]
fn only_the_chosen_server_is_believed() {
    for name in REFUSED {
        let expected = if name == "scaduto.prova" {
            Error::Date
        } else {
            Error::Certificate
        };
        assert_eq!(ask(name, NOW), Err(expected), "{name}");
    }
}
