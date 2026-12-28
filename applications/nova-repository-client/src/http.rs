//! Quanto basta di HTTP per scaricare un file.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use nova_tls::Client;

use crate::{Body, Error};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Byte prima del contenuto.
const MAX_HEADER: usize = 16 << 10;

/// Una connessione, cifrata o no.
pub trait Stream: Read + Write + Send {}

impl<S: Read + Write + Send> Stream for S {}

/// Indirizzo di una cartella pubblicata da un server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// Nome o indirizzo e, se indicata, porta.
    host: String,
    /// Con `/` all'inizio e alla fine.
    path: String,
    is_encrypted: bool,
}

impl Address {
    /// Legge `https://nome[:porta][/cartella]`, o lo stesso con `http`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let encrypted = text.strip_prefix("https://");
        let rest = encrypted.or_else(|| text.strip_prefix("http://"))?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let is_valid_host = |byte: u8| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte);
        let path = path.trim_end_matches('/');
        if host.is_empty()
            || !host.bytes().all(is_valid_host)
            || !(path.is_empty() || nova_repository::is_valid_path(path))
        {
            return None;
        }
        let path = if path.is_empty() {
            "/".into()
        } else {
            format!("/{path}/")
        };
        Some(Self {
            host: host.into(),
            path,
            is_encrypted: encrypted.is_some(),
        })
    }

    /// Falso se chi osserva la rete può vedere che cosa si scarica.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.is_encrypted
    }

    /// Il nome che il certificato del server deve contenere: senza porta, né parentesi intorno a un indirizzo IPv6.
    fn name(&self) -> &str {
        match self.host.strip_prefix('[') {
            Some(rest) => rest.split(']').next().unwrap_or(rest),
            None => self.host.split(':').next().unwrap_or(&self.host),
        }
    }

    fn connect(&self) -> io::Result<TcpStream> {
        let has_port = self
            .host
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.contains(']'));
        let target = if has_port {
            self.host.clone()
        } else {
            let port = if self.is_encrypted { 443 } else { 80 };
            format!("{}:{port}", self.host)
        };
        let mut result = Err(io::ErrorKind::NotFound.into());
        for address in target.to_socket_addrs()? {
            result = TcpStream::connect_timeout(&address, TIMEOUT);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    /// Chiede un file della cartella. Restituisce la lunghezza dichiarata e il contenuto.
    pub fn get(&self, file: &str) -> Result<(u64, Body), Error> {
        let stream = self.connect()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        self.request(self.protect(stream, Client::public)?, file)
    }

    /// Cifra la connessione, se l'indirizzo lo prevede. `trust` indica di chi fidarsi.
    fn protect(
        &self,
        stream: TcpStream,
        trust: impl FnOnce() -> io::Result<Client>,
    ) -> io::Result<Box<dyn Stream>> {
        Ok(if self.is_encrypted {
            Box::new(trust()?.connect(self.name(), stream)?)
        } else {
            Box::new(stream)
        })
    }

    fn request(&self, mut stream: Box<dyn Stream>, file: &str) -> Result<(u64, Body), Error> {
        let Self { host, path, .. } = self;
        let request = format!(
            "GET {path}{file} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes())?;

        let mut received = Vec::new();
        let mut buffer = [0; 4096];
        let end = loop {
            if let Some(at) = received.windows(4).position(|part| part == b"\r\n\r\n") {
                break at;
            }
            if received.len() > MAX_HEADER {
                return Err(Error::Response);
            }
            match stream.read(&mut buffer)? {
                0 => return Err(Error::Response),
                count => received.extend_from_slice(&buffer[..count]),
            }
        };
        let length = content_length(&received[..end])?;
        received.drain(..end + 4);
        Ok((length, io::Cursor::new(received).chain(stream)))
    }
}

/// Lunghezza del contenuto di una risposta riuscita. Quelle a pezzi non sono previste.
fn content_length(header: &[u8]) -> Result<u64, Error> {
    let header = str::from_utf8(header).map_err(|_| Error::Response)?;
    let mut lines = header.split("\r\n");
    let status = lines.next().unwrap_or_default();
    let status = status
        .strip_prefix("HTTP/1.1 ")
        .or_else(|| status.strip_prefix("HTTP/1.0 "))
        .and_then(|rest| rest.get(..3)?.parse().ok())
        .ok_or(Error::Response)?;
    if status != 200 {
        return Err(Error::Status(status));
    }
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(Error::Response)?;
        if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-encoding")
        {
            return Err(Error::Response);
        }
        if name.eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            let is_number = value.bytes().all(|byte| byte.is_ascii_digit());
            let value = value.parse().ok().filter(|_| is_number);
            if length.replace(value.ok_or(Error::Response)?).is_some() {
                return Err(Error::Response);
            }
        }
    }
    length.ok_or(Error::Response)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use nova_net_simulator::tls::{ALTERED, AUTHORITY, REFUSED, Server, VALID};

    use super::*;

    #[test]
    fn addresses_have_a_single_meaning() {
        let read = |text| Address::parse(text).map(|address| (address.host, address.path));
        let some = |host: &str, path: &str| Some((host.into(), path.into()));
        assert_eq!(read("https://nova.test/a"), some("nova.test", "/a/"));
        for (text, name, is_encrypted) in [
            ("https://nova.test", "nova.test", true),
            ("https://nova.test:81/a", "nova.test", true),
            ("https://[::1]:81", "::1", true),
            ("http://[::1]", "::1", false),
        ] {
            let address = Address::parse(text).unwrap();
            assert_eq!(
                (address.name(), address.is_encrypted()),
                (name, is_encrypted)
            );
        }
        assert_eq!(read("http://nova.test"), some("nova.test", "/"));
        assert_eq!(read("http://nova.test:81/"), some("nova.test:81", "/"));
        assert_eq!(read("http://[::1]/a/b/"), some("[::1]", "/a/b/"));
        for text in [
            "ftp://nova.test",
            "https://",
            "HTTPS://nova.test",
            "http://",
            "http:///a",
            "http://nova.test/../a",
            "http://nova.test/a b",
            "http://nova.test/a\r\nHost: altro",
            "http://utente@nova.test",
        ] {
            assert_eq!(Address::parse(text), None, "{text}");
        }
    }

    #[test]
    fn unexpected_responses_are_refused() {
        let read = |text: &str| content_length(text.as_bytes());
        assert_eq!(read("HTTP/1.1 200 OK\r\ncontent-length: 12").unwrap(), 12);
        assert!(matches!(
            read("HTTP/1.1 404 Not Found\r\nContent-Length: 1"),
            Err(Error::Status(404))
        ));
        for text in [
            "",
            "HTTP/2 200",
            "HTTP/1.1 200 OK",
            "HTTP/1.1 200 OK\r\nContent-Length: +1",
            "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2",
            "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked",
            "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nerrata",
        ] {
            assert!(matches!(read(text), Err(Error::Response)), "{text}");
        }
    }

    /// Scarica un file da un server che si presenta come `name`, e di cui si fida solo per la prova.
    fn download(name: &str) -> Result<Vec<u8>, Error> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut session = Server::new(nova_tls::provider()).accept();
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = stream.read(&mut buffer) {
                let answer = session.respond(&buffer[..count], |request| {
                    assert!(request.starts_with(b"GET /a/file HTTP/1.1\r\n"));
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nnova".into()
                });
                if stream.write_all(&answer).is_err() || session.has_ended() {
                    break;
                }
            }
        });
        // Il nome serve solo per il certificato: la connessione arriva a questo computer.
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        let address = Address::parse(&format!("https://{name}/a")).unwrap();
        let trust = || Client::trusting(&[AUTHORITY]);
        let (length, mut body) = address.request(address.protect(stream, trust)?, "file")?;
        let mut data = vec![0; length as usize];
        body.read_exact(&mut data)?;
        Ok(data)
    }

    #[test]
    fn encrypted_downloads_need_a_valid_certificate() {
        assert_eq!(download(VALID).unwrap(), b"nova");
        for name in REFUSED {
            let result = download(name);
            assert!(
                matches!(&result, Err(Error::Network(error)) if error.kind() == io::ErrorKind::InvalidData),
                "{name}: {result:?}"
            );
        }
        assert!(download(ALTERED).is_err());
    }
}
