//! Accordo sulle chiavi, RFC 8915, cap. 4.

use std::io::{Read, Write};

use nova_tls::revocation::Certificate;
use nova_tls::{Client, Stream};
use zeroize::Zeroizing;

use crate::Error;

/// Porta TCP dell'accordo.
pub const KEY_PORT: u16 = 4460;
/// Porta UDP dell'ora, se il server non ne indica un'altra.
pub const TIME_PORT: u16 = 123;
/// Nome del protocollo dentro TLS.
pub const PROTOCOL: &str = "ntske/1";

/// NTPv4 e `AEAD_AES_SIV_CMAC_256`, gli unici che si usano: ogni server deve conoscerli.
const NTP: [u8; 2] = [0, 0];
const AEAD: [u8; 2] = [0, 15];
/// Il bit con cui chi scrive vieta di ignorare una voce.
const CRITICAL: u16 = 0x8000;
const END: u16 = 0;
const NEXT_PROTOCOL: u16 = 1;
const ERROR: u16 = 2;
const WARNING: u16 = 3;
const ALGORITHM: u16 = 4;
const COOKIE: u16 = 5;
const SERVER: u16 = 6;
const PORT: u16 = 7;
/// Un server vero risponde con meno di 2 KiB.
const MAX_ANSWER: u64 = 16 << 10;
/// Un messaggio con un cookie più lungo non entrerebbe in un pacchetto.
pub(crate) const MAX_COOKIE: usize = 512;
const LABEL: &[u8] = b"EXPORTER-network-time-security";

pub(crate) type Key = Zeroizing<[u8; 32]>;

/// Ciò che serve per una sola domanda.
pub struct Agreement {
    pub(crate) outgoing: Key,
    pub(crate) incoming: Key,
    /// Con questo il server ritrova le chiavi, che non conserva.
    pub(crate) cookie: Vec<u8>,
    /// Il server a cui chiedere l'ora, se è un altro.
    pub server: Option<String>,
    pub port: u16,
    /// Chi chiede l'ora deve prima sapere se è stato revocato.
    pub certificate: Option<Certificate>,
}

fn record(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut record = kind.to_be_bytes().to_vec();
    record.extend((body.len() as u16).to_be_bytes());
    record.extend(body);
    record
}

fn request() -> Vec<u8> {
    [
        record(CRITICAL | NEXT_PROTOCOL, &NTP),
        record(CRITICAL | ALGORITHM, &AEAD),
        record(CRITICAL | END, &[]),
    ]
    .concat()
}

/// Si accorda con `name` su `stream`, già collegato alla sua porta [`KEY_PORT`].
///
/// # Errors
///
/// Il server non risponde, non dimostra di essere `name` o non segue il protocollo.
pub fn agree<S: Read + Write>(client: &Client, name: &str, stream: S) -> Result<Agreement, Error> {
    let mut stream = client.with_protocols(&[PROTOCOL]).connect(name, stream)?;
    if stream.protocol() != Some(PROTOCOL) {
        return Err(Error::Server);
    }
    stream.write_all(&request())?;
    stream.flush()?;
    let mut answer = Answer::default();
    let mut left = MAX_ANSWER;
    // La fine è una voce: dopo, il server può anche tagliare la connessione.
    while !answer.read(&mut stream, &mut left)? {}
    let cookie = answer.cookie.ok_or(Error::Server)?;
    if !answer.has_protocol || !answer.has_algorithm {
        return Err(Error::Server);
    }
    Ok(Agreement {
        outgoing: key(&stream, 0)?,
        incoming: key(&stream, 1)?,
        cookie,
        server: answer.server,
        port: answer.port.unwrap_or(TIME_PORT),
        certificate: stream.certificate(),
    })
}

/// Le due chiavi derivano da quelle di TLS: nessuno le trasmette.
fn key<S: Read + Write>(stream: &Stream<S>, direction: u8) -> Result<Key, Error> {
    let mut key = Zeroizing::new([0; 32]);
    let context = [NTP[0], NTP[1], AEAD[0], AEAD[1], direction];
    stream.export(LABEL, &context, &mut *key)?;
    Ok(key)
}

#[derive(Default)]
struct Answer {
    has_protocol: bool,
    has_algorithm: bool,
    cookie: Option<Vec<u8>>,
    server: Option<String>,
    port: Option<u16>,
}

impl Answer {
    /// Legge una voce. Vero se è l'ultima.
    fn read(&mut self, source: &mut impl Read, left: &mut u64) -> Result<bool, Error> {
        let mut header = [0; 4];
        source.read_exact(&mut header)?;
        let [kind @ .., high, low] = header;
        let length = u16::from_be_bytes([high, low]);
        *left = left
            .checked_sub(4 + u64::from(length))
            .ok_or(Error::Server)?;
        let mut body = vec![0; usize::from(length)];
        source.read_exact(&mut body)?;
        let kind = u16::from_be_bytes(kind);
        match kind & !CRITICAL {
            END => return body.is_empty().then_some(true).ok_or(Error::Server),
            NEXT_PROTOCOL if body == NTP => self.has_protocol = true,
            ALGORITHM if body == AEAD => self.has_algorithm = true,
            // Ne arrivano di solito otto. Ne basta uno, perché ogni volta ci si accorda da capo.
            COOKIE if !body.is_empty() && body.len() <= MAX_COOKIE => {
                self.cookie.get_or_insert(body);
            }
            SERVER => {
                let name = String::from_utf8(body).ok();
                let is_valid = |name: &String| {
                    let is_known =
                        |byte: u8| byte.is_ascii_alphanumeric() || b".-:".contains(&byte);
                    !name.is_empty() && name.len() <= 253 && name.bytes().all(is_known)
                };
                self.server = Some(name.filter(is_valid).ok_or(Error::Server)?);
            }
            PORT => {
                let port = body.try_into().map(u16::from_be_bytes);
                let port = port.ok().filter(|port| *port != 0);
                self.port = Some(port.ok_or(Error::Server)?);
            }
            ERROR | WARNING | NEXT_PROTOCOL | ALGORITHM | COOKIE => return Err(Error::Server),
            _ if kind & CRITICAL != 0 => return Err(Error::Server),
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(records: &[Vec<u8>]) -> Result<Answer, Error> {
        let data = records.concat();
        let (mut source, mut left) = (&data[..], MAX_ANSWER);
        let mut answer = Answer::default();
        while !answer.read(&mut source, &mut left)? {}
        Ok(answer)
    }

    #[test]
    fn a_complete_answer_is_understood() {
        let answer = read(&[
            record(CRITICAL | NEXT_PROTOCOL, &NTP),
            record(ALGORITHM, &AEAD),
            record(COOKIE, &[1; 100]),
            record(COOKIE, &[2; 100]),
            // Una voce sconosciuta che si può ignorare.
            record(0x4000, b"altro"),
            record(CRITICAL | SERVER, b"ora.prova"),
            record(CRITICAL | PORT, &[0x12, 0x34]),
            record(CRITICAL | END, &[]),
        ])
        .ok()
        .unwrap();
        assert!(answer.has_protocol && answer.has_algorithm);
        assert_eq!(answer.cookie, Some(vec![1; 100]));
        assert_eq!(answer.server.as_deref(), Some("ora.prova"));
        assert_eq!(answer.port, Some(0x1234));
    }

    #[test]
    fn wrong_answers_are_refused() {
        for (wrong, expected) in [
            (record(CRITICAL | ERROR, &[0, 1]), Error::Server),
            (record(CRITICAL | 0x4000, &[]), Error::Server),
            (record(ALGORITHM, &[0, 30]), Error::Server),
            (record(NEXT_PROTOCOL, &[]), Error::Server),
            (record(COOKIE, &[1; MAX_COOKIE + 1]), Error::Server),
            (record(SERVER, b"due nomi"), Error::Server),
            (record(PORT, &[0, 0]), Error::Server),
            (record(CRITICAL | END, &[1]), Error::Server),
            (record(0x4000, &[0; 20_000]), Error::Server),
            // Interrotta a metà.
            (vec![0, 5, 0, 9, 1], Error::Network),
        ] {
            assert_eq!(read(std::slice::from_ref(&wrong)).err(), Some(expected));
        }
    }
}
