//! Quanto basta di HTTP per scaricare un file.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::{Body, Error};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Byte prima del contenuto.
const MAX_HEADER: usize = 16 << 10;

/// Indirizzo di una cartella pubblicata da un server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// Nome o indirizzo e, se indicata, porta.
    host: String,
    /// Con `/` all'inizio e alla fine.
    path: String,
}

impl Address {
    /// Legge `http://nome[:porta][/cartella]`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("http://")?;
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
        })
    }

    fn connect(&self) -> std::io::Result<TcpStream> {
        let has_port = self
            .host
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.contains(']'));
        let target = if has_port {
            self.host.clone()
        } else {
            format!("{}:80", self.host)
        };
        let mut result = Err(std::io::ErrorKind::NotFound.into());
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
        let mut stream = self.connect()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let Self { host, path } = self;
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
        Ok((length, std::io::Cursor::new(received).chain(stream)))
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
    use super::*;

    #[test]
    fn addresses_have_a_single_meaning() {
        let read = |text| Address::parse(text).map(|address| (address.host, address.path));
        let some = |host: &str, path: &str| Some((host.into(), path.into()));
        assert_eq!(read("http://nova.test"), some("nova.test", "/"));
        assert_eq!(read("http://nova.test:81/"), some("nova.test:81", "/"));
        assert_eq!(read("http://[::1]/a/b/"), some("[::1]", "/a/b/"));
        for text in [
            "https://nova.test",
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
}
