//! Server dell'ora con NTS, RFC 8915. Il nome con cui lo si cerca decide quale errore commette.
//!
//! È scritto senza guardare `nova-nts`, di cui è la controparte: le due parti non devono poter condividere uno sbaglio.

use std::time::Duration;

use aes_siv::Aes128SivAead;
use aes_siv::aead::{Aead, KeyInit, Payload};
use rustls::server::ServerConnection;

use crate::sites::{ADS, BANK, OLD, SHOP};

/// Porte dell'accordo sulle chiavi e dell'ora.
pub const KEYS: u16 = 4460;
pub const PORT: u16 = 123;
/// Protocollo dentro TLS.
pub const PROTOCOL: &str = "ntske/1";
/// Nome per cui l'ora cambia lungo il percorso.
pub const FORGED: &str = SHOP;
/// Nome di un server che dice un'ora avanti di un mese.
pub const ABSURD: &str = BANK;
/// Nome di un server che si accorda sulle chiavi e poi tace.
pub const MUTE: &str = ADS;
/// Nome di un server avanti di dieci minuti.
pub const WRONG: &str = OLD;

const LABEL: &str = "EXPORTER-network-time-security";
const COOKIE: usize = 64;
/// Secondi dal 1900 al 1970.
const EPOCH: u64 = 2_208_988_800;

struct Client {
    name: String,
    keys: [[u8; 32]; 2],
}

/// Un server vero non ricorda i client: mette le chiavi nel cookie, cifrate.
pub struct Server {
    clients: Vec<Client>,
    /// L'ora vera quando il router si è acceso, dal 1970.
    start: Duration,
    /// Un nome per ogni ora data.
    pub asked: Vec<String>,
}

fn record(kind: u16, body: &[u8]) -> Vec<u8> {
    [
        &kind.to_be_bytes()[..],
        &(body.len() as u16).to_be_bytes(),
        body,
    ]
    .concat()
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Server {
    #[must_use]
    pub fn new(start: Duration) -> Self {
        Self {
            clients: Vec::new(),
            start,
            asked: Vec::new(),
        }
    }

    /// Risponde alla domanda di un client già riconosciuto da TLS.
    pub fn agree(&mut self, connection: &ServerConnection, question: &[u8]) -> Vec<u8> {
        assert_eq!(connection.alpn_protocol(), Some(PROTOCOL.as_bytes()));
        let expected = [
            record(0x8001, &[0, 0]),
            record(0x8004, &[0, 15]),
            record(0x8000, &[]),
        ];
        assert_eq!(question, expected.concat());
        let keys = [0, 1].map(|direction| {
            let context = [0, 0, 0, 15, direction];
            let exported =
                connection.export_keying_material([0; 32], LABEL.as_bytes(), Some(&context));
            exported.unwrap()
        });
        let cookie = [self.clients.len() as u8; COOKIE];
        self.clients.push(Client {
            name: connection.server_name().unwrap().into(),
            keys,
        });
        let mut answer = vec![record(0x8001, &[0, 0]), record(0x8004, &[0, 15])];
        answer.resize(10, record(5, &cookie));
        answer.push(record(0x8000, &[]));
        answer.concat()
    }

    /// Risponde a una domanda sull'ora. `now` è il tempo dall'accensione del router.
    pub fn tell(&mut self, question: &[u8], now: Duration) -> Option<Vec<u8>> {
        // Intestazione, identificatore di 36 byte, cookie e firma.
        let signed = 48 + 36 + 4 + COOKIE;
        assert_eq!(question.len(), signed + 4 + 4 + 16 + 16);
        assert_eq!(question[0], 0x23);
        assert_eq!(question[48..52], [1, 4, 0, 36]);
        assert_eq!(question[84..88], [2, 4, 0, 4 + COOKIE as u8]);
        let client = self.clients.get(usize::from(question[88]))?;
        assert_eq!(question[signed..signed + 8], [4, 4, 0, 40, 0, 16, 0, 16]);
        let nonce: [u8; 16] = question[signed + 8..signed + 24].try_into().unwrap();
        let payload = Payload {
            msg: &question[signed + 24..],
            aad: &question[..signed],
        };
        let cipher = Aes128SivAead::new(&client.keys[0].into());
        assert!(cipher.decrypt(&nonce.into(), payload).unwrap().is_empty());
        self.asked.push(client.name.clone());

        let mut time = self.start + now;
        match &*client.name {
            MUTE => return None,
            ABSURD => time += Duration::from_hours(30 * 24),
            WRONG => time += Duration::from_mins(10),
            _ => {}
        }
        let seconds = (time.as_secs() + EPOCH) as u32;
        let fraction = (u64::from(time.subsec_nanos()) << 32) / 1_000_000_000;
        let stamp = [seconds.to_be_bytes(), (fraction as u32).to_be_bytes()].concat();
        let mut answer = vec![0; 48];
        answer[..2].copy_from_slice(&[0x24, 2]);
        answer[24..32].copy_from_slice(&question[40..48]);
        answer[32..40].copy_from_slice(&stamp);
        answer[40..].copy_from_slice(&stamp);
        answer.extend(&question[48..84]);
        let payload = Payload {
            msg: b"",
            aad: &answer,
        };
        let cipher = Aes128SivAead::new(&client.keys[1].into());
        let sealed = cipher.encrypt(&[7; 16].into(), payload).unwrap();
        if client.name == FORGED {
            // Un'ora avanti.
            for start in [32, 40] {
                let later = (seconds + 3600).to_be_bytes();
                answer[start..start + 4].copy_from_slice(&later);
            }
        }
        answer.extend([4, 4, 0, 40, 0, 16, 0, 16]);
        answer.extend([7; 16]);
        answer.extend(sealed);
        Some(answer)
    }
}
