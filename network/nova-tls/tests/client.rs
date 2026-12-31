//! Prove con il server simulato, che commette un errore diverso secondo il nome.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};

use nova_net_simulator::sites::{CHECKED, LISTS, REVOCATIONS, REVOKED};
use nova_net_simulator::tls::{ALTERED, AUTHORITY, CUT, PROTOCOL, REFUSED, Server, Session, VALID};
use nova_tls::{Client, Refusal, provider, provider_for_sites};
use rustls::ProtocolVersion;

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
            return Err(ErrorKind::WouldBlock.into());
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
fn recognizes_revoked_certificates() {
    let server = Server::new(provider());
    let certificate = |name| {
        let mut channel = Channel::new(&server);
        let session = agree(&client(), name, &mut channel).unwrap();
        session.certificate().unwrap()
    };
    let list = || REVOCATIONS.to_vec();
    let revoked = certificate(REVOKED);
    let place = revoked.list().unwrap();
    assert_eq!(
        (&*place.host, place.port, &*place.path),
        (LISTS, 80, "/revocati.crl")
    );
    assert_eq!(client().is_revoked(&revoked, list()), Some(true));
    assert_eq!(
        client().is_revoked(&certificate(CHECKED), list()),
        Some(false)
    );
    assert_eq!(certificate(VALID).list(), None);
    // Un elenco alterato, tagliato o di un altro tipo non dice nulla.
    let mut altered = list();
    *altered.last_mut().unwrap() ^= 1;
    for wrong in [
        altered,
        list()[..40].to_vec(),
        Vec::new(),
        b"<html>".to_vec(),
    ] {
        assert_eq!(client().is_revoked(&revoked, wrong), None);
    }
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

/// Porta a termine l'accordo senza mai attendere, e dice perché non riesce.
fn agree(client: &Client, name: &str, channel: &mut Channel) -> Result<nova_tls::Session, Refusal> {
    let mut session = client.session(name).unwrap();
    while !session.is_ready() {
        match session.exchange(channel) {
            Ok(has_moved) => assert!(has_moved, "{name} non risponde"),
            Err(error) => return Err(Refusal::of(&error).unwrap()),
        }
    }
    Ok(session)
}

/// Lo scambio con i siti, anche con quelli che conoscono solo TLS 1.2.
#[test]
fn talks_to_older_sites() {
    let client = Client::for_sites(&[AUTHORITY]).unwrap();
    let data: Vec<u8> = (0..200_000_u32).map(|index| index as u8).collect();
    let all = provider_for_sites();
    let mut count = 0;
    for suite in &all.cipher_suites {
        // Il certificato di prova è ECDSA: le cifrature che vogliono RSA si provano con i siti veri.
        let is_older = suite.version().version == ProtocolVersion::TLSv1_2;
        if !is_older || !format!("{:?}", suite.suite()).contains("ECDSA") {
            continue;
        }
        count += 1;
        let mut only = provider_for_sites();
        only.cipher_suites = vec![*suite];
        let mut channel = Channel::new(&Server::older(only));
        let mut session = agree(&client.with_protocols(&[PROTOCOL]), VALID, &mut channel).unwrap();
        assert_eq!(session.protocol(), Some(PROTOCOL));
        let mut sent = 0;
        let mut answer = Vec::new();
        let mut part = [0; 3000];
        while answer.len() < data.len() {
            if sent < data.len() {
                sent += session.write(&data[sent..]).unwrap();
            }
            session.exchange(&mut channel).unwrap();
            while let Some(count) = session.read(&mut part).unwrap() {
                answer.extend_from_slice(&part[..count]);
            }
        }
        assert!(answer == data);
        session.finish();
        session.exchange(&mut channel).unwrap();
        session.exchange(&mut channel).unwrap();
        assert_eq!(session.read(&mut part).unwrap(), Some(0));
    }
    assert_eq!(count, 3);
    // Chi non lo chiede non accetta TLS 1.2.
    let server = Server::older(provider_for_sites());
    let strict = Client::trusting(&[AUTHORITY]).unwrap();
    let refusal = agree(&strict, VALID, &mut Channel::new(&server)).err();
    assert_eq!(refusal, Some(Refusal::TooOld));
}

/// Un server può rispondere e chiudere mentre gli si scrive ancora.
#[test]
fn what_arrived_before_an_interruption_can_be_read() {
    struct Closing(Channel);
    impl Read for Closing {
        fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(target)
        }
    }
    impl Write for Closing {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.write_all(data)?;
            Err(ErrorKind::ConnectionReset.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut channel = Channel::new(&Server::new(provider()));
    let mut session = agree(&client(), VALID, &mut channel).unwrap();
    session.exchange(&mut channel).unwrap();
    session.write(b"prova").unwrap();
    let error = session.exchange(&mut Closing(channel)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ConnectionReset);
    let mut part = [0; 10];
    assert_eq!(session.read(&mut part).unwrap(), Some(5));
    assert_eq!(&part[..5], b"prova");
}

#[test]
fn tells_why_a_site_is_refused() {
    use Refusal::{Expired, Forged, OtherName, UnknownAuthority};
    let client = Client::for_sites(&[AUTHORITY]).unwrap();
    let servers = [Server::new(provider()), Server::older(provider_for_sites())];
    for server in &servers {
        let reasons = [
            Expired,
            UnknownAuthority,
            OtherName,
            Forged,
            Forged,
            Forged,
            Forged,
        ];
        for (name, reason) in REFUSED.into_iter().zip(reasons) {
            let refusal = agree(&client, name, &mut Channel::new(server)).err();
            assert_eq!(refusal, Some(reason), "{name}");
        }
        // Dati alterati, e una risposta interrotta.
        for (name, kind) in [
            (ALTERED, ErrorKind::InvalidData),
            (CUT, ErrorKind::UnexpectedEof),
        ] {
            let mut channel = Channel::new(server);
            let mut session = agree(&client, name, &mut channel).unwrap();
            session.write(b"prova").unwrap();
            let mut part = [0; 10];
            let error = loop {
                if let Err(error) = session.exchange(&mut channel) {
                    break error;
                }
                if let Err(error) = session.read(&mut part) {
                    break error;
                }
            };
            assert_eq!(error.kind(), kind, "{name}");
        }
    }
}

/// Un server che manda la propria risposta a pezzi, qualunque sia la domanda.
struct Lists {
    asked: Vec<u8>,
    answer: std::io::Cursor<Vec<u8>>,
}

impl Read for Lists {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let length = target.len().min(100);
        self.answer.read(&mut target[..length])
    }
}

impl Write for Lists {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.asked.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn whoever_can_wait_asks_the_list() {
    let server = Server::new(provider());
    let ask = |name, head: &str, most| {
        let certificate = client()
            .connect(name, Channel::new(&server))
            .unwrap()
            .certificate()
            .unwrap();
        let place = certificate.list().unwrap();
        let answer = [head.as_bytes(), REVOCATIONS].concat();
        let mut lists = Lists {
            asked: Vec::new(),
            answer: std::io::Cursor::new(answer),
        };
        let result = client().ask_list(&certificate, &place, &mut lists, most);
        let request = format!("GET /revocati.crl HTTP/1.0\r\nHost: {LISTS}\r\n\r\n");
        assert_eq!(lists.asked, request.as_bytes());
        result
    };
    let head = "HTTP/1.0 200 OK\r\n\r\n";
    assert_eq!(ask(REVOKED, head, 4096), Some(true));
    assert_eq!(ask(CHECKED, head, 4096), Some(false));
    assert_eq!(ask(REVOKED, head, REVOCATIONS.len()), None);
    assert_eq!(ask(REVOKED, "HTTP/1.0 404 Not Found\r\n\r\n", 4096), None);
    assert_eq!(ask(REVOKED, "", 4096), None);
}
