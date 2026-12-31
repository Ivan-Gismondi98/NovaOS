//! Certificati che l'autorità ha revocato prima della scadenza, per esempio perché la chiave è stata rubata.
//!
//! Ogni autorità pubblica un elenco, e nel certificato c'è scritto dove. Questo modulo dice dove cercarlo e lo legge: a
//! scaricarlo pensa chi ha la rete. L'elenco viaggia in chiaro ed è firmato dall'autorità: chi lo altera ottiene lo stesso di
//! chi lo blocca.

use std::io::{Read, Write};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, ServerName, UnixTime};
use rustls::{CertificateError, Error};

use crate::Client;

/// Le autorità grandi dividono i propri elenchi in parti più piccole di così.
const MAX_LIST: usize = 4 << 20;
/// Byte prima dell'elenco.
const MAX_HEADER: usize = 16 << 10;
/// Un indirizzo più lungo non è di un'autorità.
const MAX_ADDRESS: usize = 512;

/// I certificati che un server ha presentato, già riconosciuti come suoi.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Certificate {
    own: CertificateDer<'static>,
    others: Vec<CertificateDer<'static>>,
    name: ServerName<'static>,
}

/// Dove un'autorità pubblica l'elenco dei certificati che ha revocato.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// Un nome o un indirizzo, senza parentesi.
    pub host: String,
    pub port: u16,
    /// Comincia con `/`.
    pub path: String,
}

impl Place {
    /// Solo `http`: con `https` servirebbe un altro certificato da controllare, e gli elenchi sono firmati.
    fn read(address: &str) -> Option<Self> {
        let is_valid =
            address.len() <= MAX_ADDRESS && address.bytes().all(|b| b.is_ascii_graphic());
        let rest = address.strip_prefix("http://").filter(|_| is_valid)?;
        let (server, path) = rest.split_at(rest.find('/')?);
        let (host, port) = match server.rsplit_once(':') {
            Some((host, port)) if !port.ends_with(']') => (host, port.parse().ok()?),
            _ => (server, 80),
        };
        let inner = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
        let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-._".contains(&byte);
        let host = match inner {
            Some(inner) => inner.parse::<IpAddr>().ok()?.to_string(),
            None if !host.is_empty() && host.bytes().all(is_name) => host.to_lowercase(),
            None => return None,
        };
        (port != 0).then(|| Self {
            host,
            port,
            path: path.into(),
        })
    }

    /// La richiesta da inviare a [`Self::host`]. La risposta si legge con [`read_list`].
    #[must_use]
    pub fn request(&self) -> String {
        let Self { host, port, path } = self;
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        let port = if *port == 80 {
            String::new()
        } else {
            format!(":{port}")
        };
        // Con HTTP/1.0 la risposta arriva intera, e il server chiude alla fine.
        format!("GET {path} HTTP/1.0\r\nHost: {host}{port}\r\n\r\n")
    }
}

impl Certificate {
    pub(crate) fn new(
        presented: Option<&[CertificateDer<'static>]>,
        name: &ServerName<'static>,
    ) -> Option<Self> {
        let (own, others) = presented?.split_first()?;
        Some(Self {
            own: own.clone(),
            others: others.to_vec(),
            name: name.clone(),
        })
    }

    /// Dove chiedere se è stato revocato. `None` se l'autorità non lo dice.
    #[must_use]
    pub fn list(&self) -> Option<Place> {
        find_list(&self.own)
    }
}

impl Client {
    /// Dice se `list`, l'elenco pubblicato in [`Certificate::list`], contiene il certificato. `None` se non serve a
    /// saperlo: è di un'altra autorità, è alterato o non è un elenco.
    ///
    /// Un elenco non più aggiornato vale ancora: ciò che era revocato lo resta.
    #[must_use]
    pub fn is_revoked(&self, certificate: &Certificate, list: Vec<u8>) -> Option<bool> {
        let provider = Arc::clone(self.config.crypto_provider());
        let verifier =
            WebPkiServerVerifier::builder_with_provider(Arc::clone(&self.roots), provider)
                .with_crls([CertificateRevocationListDer::from(list)])
                .only_check_end_entity_revocation()
                .build()
                .ok()?;
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let result = verifier.verify_server_cert(
            &certificate.own,
            &certificate.others,
            &certificate.name,
            &[],
            UnixTime::since_unix_epoch(now.unwrap_or(Duration::ZERO)),
        );
        match result {
            Ok(_) => Some(false),
            Err(Error::InvalidCertificate(CertificateError::Revoked)) => Some(true),
            Err(_) => None,
        }
    }
}

impl Client {
    /// Come [`Self::is_revoked`], per chi può attendere: chiede l'elenco su `stream`, già collegato a [`Place::host`]. Un
    /// elenco più lungo di `most` byte non si legge.
    pub fn ask_list(
        &self,
        certificate: &Certificate,
        place: &Place,
        stream: &mut (impl Read + Write),
        most: usize,
    ) -> Option<bool> {
        stream.write_all(place.request().as_bytes()).ok()?;
        stream.flush().ok()?;
        let mut received = Vec::new();
        let mut part = [0; 4 << 10];
        loop {
            let count = stream.read(&mut part).ok()?;
            received.extend_from_slice(&part[..count]);
            if received.len() > most {
                return None;
            }
            if let Some(list) = read_list(&received, count == 0)? {
                drop(received);
                return self.is_revoked(certificate, list);
            }
        }
    }
}

/// L'elenco contenuto nella risposta a [`Place::request`]: `Some(None)` se non è ancora arrivato tutto, `None` se non
/// arriverà. `has_ended` dice che il server ha chiuso.
#[must_use]
pub fn read_list(received: &[u8], has_ended: bool) -> Option<Option<Vec<u8>>> {
    let Some(end) = received
        .windows(4)
        .take(MAX_HEADER)
        .position(|part| part == b"\r\n\r\n")
    else {
        let is_wrong = has_ended || received.len() > MAX_HEADER;
        return (!is_wrong).then_some(None);
    };
    let header = std::str::from_utf8(&received[..end]).ok()?;
    let mut lines = header.split("\r\n");
    let status = lines.next().unwrap_or_default();
    if !(status.starts_with("HTTP/1.1 200") || status.starts_with("HTTP/1.0 200")) {
        return None;
    }
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-encoding")
        {
            return None;
        }
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse::<usize>().ok()?);
        }
    }
    let body = &received[end + 4..];
    if body.len() > MAX_LIST || length.is_some_and(|length| length > MAX_LIST) {
        return None;
    }
    match length {
        Some(length) if body.len() >= length => Some(Some(body[..length].to_vec())),
        None if has_ended => Some(Some(body.to_vec())),
        _ if has_ended => None,
        _ => Some(None),
    }
}

const SEQUENCE: u8 = 0x30;
const OBJECT: u8 = 0x06;
const OCTETS: u8 = 0x04;
/// Campi facoltativi, numerati: `[3]` contiene le estensioni, `[0]` un punto e il suo nome, `[6]` un indirizzo.
const EXTENSIONS: u8 = 0xa3;
const FIRST: u8 = 0xa0;
const ADDRESS: u8 = 0x86;
/// `cRLDistributionPoints`, 2.5.29.31.
const LISTS: &[u8] = &[0x55, 0x1d, 0x1f];

/// Il primo elemento DER: tipo, contenuto e ciò che segue.
fn element(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&[kind, length], rest) = data.split_first_chunk()?;
    let (length, rest) = if length < 0x80 {
        (usize::from(length), rest)
    } else {
        let (bytes, rest) = rest.split_at_checked(usize::from(length & 0x7f))?;
        if bytes.is_empty() || bytes.len() > 3 {
            return None;
        }
        let length = bytes
            .iter()
            .fold(0, |sum, byte| sum << 8 | usize::from(*byte));
        (length, rest)
    };
    let (content, rest) = rest.split_at_checked(length)?;
    Some((kind, content, rest))
}

/// Gli elementi uno dopo l'altro, fino al primo che non si legge.
fn elements(mut data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let (kind, content, rest) = element(data)?;
        data = rest;
        Some((kind, content))
    })
}

/// Il contenuto del primo elemento di questo tipo.
fn inside(data: &[u8], wanted: u8) -> Option<&[u8]> {
    elements(data).find_map(|(kind, content)| (kind == wanted).then_some(content))
}

/// Il primo indirizzo che si può usare, tra quelli scritti in un certificato (RFC 5280, cap. 4.2.1.13).
#[must_use]
pub fn find_list(certificate: &[u8]) -> Option<Place> {
    let signed = inside(inside(certificate, SEQUENCE)?, SEQUENCE)?;
    let extensions = inside(inside(signed, EXTENSIONS)?, SEQUENCE)?;
    let points = elements(extensions).find_map(|(_, extension)| {
        (inside(extension, OBJECT)? == LISTS).then(|| inside(extension, OCTETS))?
    })?;
    elements(inside(points, SEQUENCE)?)
        .filter_map(|(_, point)| inside(inside(point, FIRST)?, FIRST))
        .flat_map(elements)
        .filter(|(kind, _)| *kind == ADDRESS)
        .find_map(|(_, address)| Place::read(std::str::from_utf8(address).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_web_addresses_are_used() {
        let place = |host: &str, port, path: &str| {
            Some(Place {
                host: host.into(),
                port,
                path: path.into(),
            })
        };
        for (address, expected) in [
            (
                "http://r12.c.lencr.org/98.crl",
                place("r12.c.lencr.org", 80, "/98.crl"),
            ),
            (
                "http://CRL.prova:81/a/b?c=d",
                place("crl.prova", 81, "/a/b?c=d"),
            ),
            ("http://[2001:db8::1]:81/", place("2001:db8::1", 81, "/")),
            ("http://[2001:db8::1]/a", place("2001:db8::1", 80, "/a")),
            ("https://crl.prova/a", None),
            ("ldap://crl.prova/a", None),
            ("http://crl.prova", None),
            ("http:///a", None),
            ("http://crl.prova:0/a", None),
            ("http://crl.prova:/a", None),
            ("http://utente@crl.prova/a", None),
            ("http://crl.prova/a\r\nHost: b", None),
            ("http://[crl.prova]/a", None),
        ] {
            assert_eq!(Place::read(address), expected, "{address}");
        }
        let long = format!("http://crl.prova/{}", "a".repeat(MAX_ADDRESS));
        assert_eq!(Place::read(&long), None);
    }

    #[test]
    fn broken_certificates_have_no_list() {
        for data in [
            &[][..],
            &[0x30],
            &[0x30, 0x84, 1, 1, 1, 1],
            &[0x30, 0x80],
            &[0x30, 5, 0],
        ] {
            assert_eq!(find_list(data), None);
        }
    }

    #[test]
    fn answers_are_read_only_when_complete() {
        let read = |text: &str, has_ended| read_list(text.as_bytes(), has_ended);
        let whole = || Some(Some(b"nova".to_vec()));
        let known = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n";
        assert_eq!(read(&format!("{known}no"), false), Some(None));
        assert_eq!(read(&format!("{known}no"), true), None);
        assert_eq!(read(&format!("{known}nova"), false), whole());
        assert_eq!(read(&format!("{known}nova e altro"), false), whole());
        // Senza una lunghezza dichiarata finisce quando il server chiude.
        let open = "HTTP/1.0 200 OK\r\nServer: a\r\n\r\nnova";
        assert_eq!(read(open, false), Some(None));
        assert_eq!(read(open, true), whole());
        assert_eq!(read("HTTP/1.1 2", false), Some(None));
        for text in [
            "",
            "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnova",
            "HTTP/1.1 302 Found\r\nLocation: /b\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nnova",
            "HTTP/1.1 200 OK\r\nContent-Length: 9999999\r\n\r\nnova",
            "HTTP/1.1 200 OK\r\nerrata\r\n\r\nnova",
        ] {
            assert_eq!(read(text, true), None, "{text}");
        }
        assert_eq!(read(&"a".repeat(MAX_HEADER + 1), false), None);
        let long = format!(
            "HTTP/1.0 200 OK\r\nA: b\r\n\r\n{}",
            "a".repeat(MAX_LIST + 1)
        );
        assert_eq!(read(&long, false), None);
    }
}
