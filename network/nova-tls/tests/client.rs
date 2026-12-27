//! Prove con il server simulato, che commette un errore diverso secondo il nome.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};

use nova_net_simulator::tls::{ALTERED, AUTHORITY, CUT, PROTOCOL, REFUSED, Server, Session, VALID};
use nova_tls::{Client, provider};

/// Canale verso il server, senza rete.
struct Channel {
    session: Session,
    answers: VecDeque<u8>,
    sent: usize,
}

impl Channel {
    fn new(server: &Server) -> Self {
        Self {
            session: server.accept(),
            answers: VecDeque::new(),
            sent: 0,
        }
    }
}

impl Read for Channel {
    fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
        if self.answers.is_empty() && !self.session.has_ended() {
            return Err(ErrorKind::TimedOut.into());
        }
        // Pochi byte per volta, come può fare la rete.
        let length = target.len().min(500);
        self.answers.read(&mut target[..length])
    }
}

impl Write for Channel {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.sent += data.len();
        self.answers.extend(self.session.receive(data));
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn client() -> Client {
    Client::trusting(&[AUTHORITY]).unwrap()
}

#[test]
fn exchanges_data_with_every_algorithm() {
    let all = provider();
    let data: Vec<u8> = (0..40_000_u32).map(|index| index as u8).collect();
    for suite in &all.cipher_suites {
        for group in &all.kx_groups {
            let mut only = provider();
            only.cipher_suites = vec![*suite];
            only.kx_groups = vec![*group];
            let server = Server::new(only);
            for name in [VALID, "10.0.2.2"] {
                let client = client().with_protocols(&["altro", PROTOCOL]);
                let mut stream = client.connect(name, Channel::new(&server)).unwrap();
                assert_eq!(stream.protocol(), Some(PROTOCOL));
                let mut answer = vec![0; data.len()];
                stream.write_all(&data).unwrap();
                stream.read_exact(&mut answer).unwrap();
                assert!(answer == data);
                stream.finish().unwrap();
                assert_eq!(stream.read(&mut answer).unwrap(), 0);
            }
        }
    }
}

#[test]
fn refuses_wrong_certificates() {
    let server = Server::new(provider());
    for name in REFUSED {
        let error = client().connect(name, Channel::new(&server)).err();
        let error = error.unwrap_or_else(|| panic!("{name} accettato"));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{name}: {error}");
        println!("{name}: {error}");
    }
    // Le autorità pubbliche non comprendono quella di prova, che non basta nemmeno da sola con un altro nome.
    for client in [Client::public().unwrap(), Client::trusting(&[]).unwrap()] {
        let error = client.connect(VALID, Channel::new(&server)).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }
    let error = client().connect("10.0.2.3", Channel::new(&server));
    assert_eq!(error.err().unwrap().kind(), ErrorKind::InvalidData);
    for name in ["", "nome non valido", "-"] {
        let error = client().connect(name, Channel::new(&server)).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }
    assert!(Client::trusting(&[b"non un certificato"]).is_err());
}

#[test]
fn notices_altered_and_missing_data() {
    let server = Server::new(provider());
    let mut data = [0; 5];
    let mut stream = client().connect(ALTERED, Channel::new(&server)).unwrap();
    stream.write_all(b"prova").unwrap();
    let error = stream.read(&mut data).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    // Non si riprende.
    assert!(stream.read(&mut data).is_err());

    let mut stream = client().connect(CUT, Channel::new(&server)).unwrap();
    stream.write_all(b"prova").unwrap();
    stream.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"prova");
    let error = stream.read(&mut data).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
}

/// I dati del programma non devono comparire sul canale.
#[test]
fn hides_data() {
    struct Spy(Channel, Vec<u8>);
    impl Read for Spy {
        fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(target)
        }
    }
    impl Write for Spy {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.1.extend_from_slice(data);
            self.0.write(data)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let server = Server::new(provider());
    let spy = Spy(Channel::new(&server), Vec::new());
    let mut stream = client().connect(VALID, spy).unwrap();
    stream.write_all(b"testo riservato").unwrap();
    let Spy(channel, seen) = stream.channel();
    assert_eq!(channel.sent, seen.len());
    assert!(seen.len() > 15);
    assert!(!seen.windows(9).any(|part| part == b"riservato"));
}
