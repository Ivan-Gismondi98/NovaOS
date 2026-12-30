//! Nomi nascosti, con il server simulato.

#![expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};

use nova_net_simulator::hidden::{self, PUBLIC};
use nova_net_simulator::sites::{BANK, SHOP};
use nova_net_simulator::tls::{AUTHORITY, REFUSED};
use nova_tls::{Client, HiddenName, Refusal, Rejection};
use rustls::server::ServerConnection;

/// Il server, e tutto ciò che un estraneo vede passare.
struct Channel {
    server: Option<ServerConnection>,
    seen: Vec<u8>,
    answers: VecDeque<u8>,
}

impl Channel {
    fn new() -> Self {
        Self {
            server: None,
            seen: Vec::new(),
            answers: VecDeque::new(),
        }
    }
}

impl Read for Channel {
    fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
        self.answers.read(target)
    }
}

impl Write for Channel {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.seen.extend_from_slice(data);
        let mut data_left = data;
        if self.server.is_none() {
            self.server = hidden::accept(data, &[b"eco".to_vec()]);
            if self.server.is_some() {
                data_left = &[];
            }
        }
        let server = self.server.get_or_insert_with(|| {
            let mut config = rustls::ServerConfig::clone(&hidden::visible_config());
            config.alpn_protocols = vec![b"eco".to_vec()];
            ServerConnection::new(config.into()).unwrap()
        });
        while !data_left.is_empty() {
            server.read_tls(&mut data_left).unwrap();
            let _ = server.process_new_packets();
        }
        let mut text = Vec::new();
        let _ = server.reader().read_to_end(&mut text);
        server.writer().write_all(&text).unwrap();
        let mut answers = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut answers).unwrap();
        }
        self.seen.extend_from_slice(&answers);
        self.answers.extend(answers);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn contains(data: &[u8], text: &str) -> bool {
    data.windows(text.len()).any(|part| part == text.as_bytes())
}

fn clients() -> [Client; 2] {
    [
        Client::trusting(&[AUTHORITY]).unwrap(),
        Client::for_sites(&[AUTHORITY]).unwrap(),
    ]
}

#[test]
fn the_name_does_not_leave_the_computer() {
    let name = HiddenName::read(&hidden::published()).unwrap();
    for client in clients() {
        let client = client.with_protocols(&["eco"]);
        for site in [SHOP, BANK] {
            let hiding = client.hiding(&name).unwrap();
            let mut stream = hiding.connect(site, Channel::new()).unwrap();
            assert_eq!(stream.protocol(), Some("eco"));
            stream.write_all(b"prova").unwrap();
            let mut answer = [0; 5];
            stream.read_exact(&mut answer).unwrap();
            assert_eq!(&answer, b"prova");
            let channel = stream.channel();
            let server = channel.server.as_ref().unwrap();
            assert_eq!(server.server_name(), Some(site));
            assert!(!contains(&channel.seen, site));
            assert!(contains(&channel.seen, PUBLIC));
            // Senza nasconderlo lo legge chiunque.
            let stream = client.connect(site, Channel::new()).unwrap();
            assert!(contains(&stream.channel().seen, site));
        }
    }
}

#[test]
fn a_hidden_name_needs_a_valid_certificate() {
    let name = HiddenName::read(&hidden::published()).unwrap();
    for client in clients() {
        let client = client.hiding(&name).unwrap();
        for site in REFUSED {
            let mut channel = Channel::new();
            let error = client.connect(site, &mut channel).err().unwrap();
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{site}");
            assert!(Refusal::of(&error).is_some());
            assert!(Rejection::of(&error).is_none(), "{site}");
            assert!(!contains(&channel.seen, site));
        }
    }
}

/// Le chiavi vecchie non fanno uscire il nome, e solo chi ospita il sito può dire che lo sono.
#[test]
fn old_keys_are_noticed() {
    let name = HiddenName::read(&hidden::forgotten()).unwrap();
    let mut channel = Channel::new();
    let [client, _] = clients();
    let hiding = client.hiding(&name).unwrap();
    let error = hiding.connect(SHOP, &mut channel).err().unwrap();
    assert!(matches!(
        Rejection::of(&error),
        Some(Rejection::Unsupported)
    ));
    assert!(!contains(&channel.seen, SHOP));
    // Chi non ha il certificato del nome visibile non può convincere a rinunciare.
    let other = Client::trusting(&[]).unwrap().hiding(&name).unwrap();
    let error = other.connect(SHOP, Channel::new()).err().unwrap();
    assert!(Rejection::of(&error).is_none());
    assert_eq!(Refusal::of(&error), Some(Refusal::UnknownAuthority));
}

#[test]
fn wrong_keys_are_ignored() {
    let list = hidden::published();
    for length in 0..list.len() {
        assert!(HiddenName::read(&list[..length]).is_none(), "{length}");
    }
    // Una versione che non si conosce, da sola e prima di quella giusta.
    let unknown = [0xfe, 0x0c, 0, 2, 1, 2];
    assert!(HiddenName::read(&[&[0, 6][..], &unknown].concat()).is_none());
    let length = (list.len() - 2 + unknown.len()) as u16;
    let both = [&length.to_be_bytes()[..], &unknown, &list[2..]].concat();
    assert!(HiddenName::read(&both).is_some());
}
