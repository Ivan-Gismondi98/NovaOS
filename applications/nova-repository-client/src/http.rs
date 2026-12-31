//! Quanto basta di HTTP per scaricare un file.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::thread;
use std::time::Duration;

use nova_tls::Client;
use nova_tls::revocation::Place;

use crate::Error;
use crate::revoked;

const TIMEOUT: Duration = Duration::from_secs(30);
/// Attesa per la connessione: chi la chiede guarda una finestra vuota.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Byte prima del contenuto.
const MAX_HEADER: usize = 16 << 10;
/// Indirizzi diversi da provare per lo stesso file.
const MAX_REDIRECTS: usize = 5;
const MAX_LOCATION: usize = 8 << 10;
/// Tentativi di riprendere un file interrotto, prima di rinunciare.
const MAX_ATTEMPTS: u32 = 4;
/// Attesa prima del primo tentativo. Raddoppia a ogni altro.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1000 });
/// Byte dopo i quali i tentativi si contano da capo. Un file più piccolo non si riprende.
const MIN_PROGRESS: u64 = 1 << 20;

/// Una connessione, cifrata o no.
trait Stream: Read + Write + Send {}

impl<S: Read + Write + Send> Stream for S {}

/// Un server, e come raggiungerlo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Server {
    /// Nome o indirizzo e, se indicata, porta.
    host: String,
    is_encrypted: bool,
}

impl Server {
    /// Legge `https://nome[:porta]`, o lo stesso con `http`. Restituisce anche il resto, che è vuoto o comincia
    /// con `/`.
    fn parse(text: &str) -> Option<(Self, &str)> {
        let encrypted = text.strip_prefix("https://");
        let rest = encrypted.or_else(|| text.strip_prefix("http://"))?;
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let is_valid = |byte: u8| byte.is_ascii_alphanumeric() || b"-._:[]".contains(&byte);
        if host.is_empty() || !host.bytes().all(is_valid) {
            return None;
        }
        let server = Self {
            host: host.into(),
            is_encrypted: encrypted.is_some(),
        };
        Some((server, path))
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
            result = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    /// Cifra la connessione, se l'indirizzo lo prevede. `trust` indica di chi fidarsi, e `dial` si collega a chi
    /// pubblica l'elenco dei certificati revocati.
    fn protect(
        &self,
        stream: TcpStream,
        trust: impl FnOnce() -> io::Result<Client>,
        dial: impl FnOnce(&Place) -> io::Result<TcpStream>,
    ) -> io::Result<Box<dyn Stream>> {
        if !self.is_encrypted {
            return Ok(Box::new(stream));
        }
        let client = trust()?;
        let stream = client.connect(self.name(), stream)?;
        if let Some(certificate) = stream.certificate() {
            revoked::check(&client, certificate, dial)?;
        }
        Ok(Box::new(stream))
    }

    /// Si fida delle autorità pubbliche e di `others`, in formato DER.
    fn open(&self, others: &[Vec<u8>]) -> io::Result<Box<dyn Stream>> {
        let stream = self.connect()?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let others: Vec<&[u8]> = others.iter().map(Vec::as_slice).collect();
        self.protect(stream, || Client::public_and(&others), revoked::dial)
    }
}

/// Indirizzo di una cartella pubblicata da un server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    server: Server,
    /// Con `/` all'inizio e alla fine.
    path: String,
    /// Autorità di cui fidarsi oltre a quelle pubbliche.
    authorities: Vec<Vec<u8>>,
}

impl Address {
    /// Legge `https://nome[:porta][/cartella]`, o lo stesso con `http`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (server, path) = Server::parse(text)?;
        let path = path.strip_prefix('/').unwrap_or(path).trim_end_matches('/');
        if !(path.is_empty() || nova_repository::is_valid_path(path)) {
            return None;
        }
        let path = if path.is_empty() {
            "/".into()
        } else {
            format!("/{path}/")
        };
        Some(Self {
            server,
            path,
            authorities: Vec::new(),
        })
    }

    /// Lo stesso indirizzo, di cui può garantire anche `authority`, un certificato in formato DER.
    #[must_use]
    pub fn trusting(mut self, authority: &[u8]) -> Self {
        self.authorities.push(authority.into());
        self
    }

    /// Falso se chi osserva la rete può vedere che cosa si scarica.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.server.is_encrypted
    }

    /// Chiede un file della cartella. Restituisce la lunghezza dichiarata e il contenuto.
    pub fn get(&self, file: &str) -> Result<(u64, Body), Error> {
        let source = Source {
            server: self.server.clone(),
            target: format!("{}{file}", self.path),
        };
        let authorities = self.authorities.clone();
        let (total, content) = source.request(0, |server| server.open(&authorities))?;
        let body = Body {
            source,
            authorities,
            content: Some(content),
            position: 0,
            total,
            resumed_at: 0,
            attempts: 0,
        };
        Ok((total, body))
    }
}

/// Un file di un server.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    server: Server,
    /// Percorso ed eventuali parametri.
    target: String,
}

/// I byte già arrivati, seguiti da quelli della connessione.
type Content = io::Chain<io::Cursor<Vec<u8>>, Box<dyn Stream>>;

impl Source {
    /// Chiede il file dal byte `start` in poi, dove lo indica il server. Restituisce la lunghezza dell'intero file
    /// e il contenuto da quel byte.
    fn request(
        &self,
        start: u64,
        open: impl Fn(&Server) -> io::Result<Box<dyn Stream>>,
    ) -> Result<(u64, Content), Error> {
        let mut source = self.clone();
        for _ in 0..=MAX_REDIRECTS {
            let mut stream = open(&source.server)?;
            let received = source.exchange(&mut stream, start)?;
            match received {
                (Answer::Content(total), rest) => {
                    return Ok((total, io::Cursor::new(rest).chain(stream)));
                }
                (Answer::Elsewhere(status, location), _) => {
                    source = source.follow(&location).ok_or(Error::Status(status))?;
                }
            }
        }
        Err(Error::Response)
    }

    /// Un altro indirizzo si accetta solo se entrambi sono cifrati: così chi osserva la rete non può mandare altrove.
    fn follow(&self, location: &str) -> Option<Self> {
        let location = location.split('#').next().unwrap_or_default();
        let is_valid =
            location.len() <= MAX_LOCATION && location.bytes().all(|b| b.is_ascii_graphic());
        let (server, target) = if location.starts_with('/') && !location.starts_with("//") {
            (self.server.clone(), location)
        } else {
            Server::parse(location)?
        };
        if !is_valid || !self.server.is_encrypted || !server.is_encrypted {
            return None;
        }
        let target = if target.is_empty() { "/" } else { target };
        Some(Self {
            server,
            target: target.into(),
        })
    }

    /// Invia la richiesta e legge l'intestazione della risposta. Restituisce anche i byte arrivati dopo di essa.
    fn exchange(&self, stream: &mut dyn Stream, start: u64) -> Result<(Answer, Vec<u8>), Error> {
        let Self { server, target } = self;
        let range = if start == 0 {
            String::new()
        } else {
            format!("Range: bytes={start}-\r\n")
        };
        let request = format!(
            "GET {target} HTTP/1.1\r\nHost: {}\r\nAccept-Encoding: identity\r\n{range}Connection: close\r\n\r\n",
            server.host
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
        let answer = Answer::parse(&received[..end], start)?;
        received.drain(..end + 4);
        Ok((answer, received))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// Segue il contenuto, dal byte richiesto. Contiene la lunghezza dell'intero file.
    Content(u64),
    /// Il file è a un altro indirizzo. Contiene anche il codice HTTP.
    Elsewhere(u16, String),
}

impl Answer {
    /// Legge l'intestazione di una risposta. Quelle a pezzi non sono previste.
    fn parse(header: &[u8], start: u64) -> Result<Self, Error> {
        let header = str::from_utf8(header).map_err(|_| Error::Response)?;
        let mut lines = header.split("\r\n");
        let status = lines.next().unwrap_or_default();
        let status = status
            .strip_prefix("HTTP/1.1 ")
            .or_else(|| status.strip_prefix("HTTP/1.0 "))
            .and_then(|rest| rest.get(..3)?.parse().ok())
            .ok_or(Error::Response)?;
        let mut fields = Vec::new();
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(Error::Response)?;
            fields.push((name, value.trim()));
        }
        // Un campo ripetuto può avere più significati: si rifiuta.
        let field = |wanted: &str| {
            let mut values = fields
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(wanted))
                .map(|(_, value)| *value);
            match (values.next(), values.next()) {
                (value, None) => Ok(value),
                _ => Err(Error::Response),
            }
        };
        match (status, start) {
            (301 | 302 | 303 | 307 | 308, _) => {
                let location = field("location")?.ok_or(Error::Status(status))?;
                return Ok(Self::Elsewhere(status, location.into()));
            }
            (200, 0) | (206, 1..) => {}
            // Il server non sa inviare solo una parte.
            (200 | 206, _) => return Err(Error::Response),
            _ => return Err(Error::Status(status)),
        }
        if field("transfer-encoding")?.is_some() || field("content-encoding")?.is_some() {
            return Err(Error::Response);
        }
        let length = field("content-length")?
            .and_then(number)
            .ok_or(Error::Response)?;
        if start == 0 {
            return Ok(Self::Content(length));
        }
        let total = start.checked_add(length).ok_or(Error::Response)?;
        let expected = format!("bytes {start}-{}/{total}", total - 1);
        if length == 0 || field("content-range")? != Some(expected.as_str()) {
            return Err(Error::Response);
        }
        Ok(Self::Content(total))
    }
}

/// Solo cifre: `parse` accetterebbe anche un segno.
fn number(text: &str) -> Option<u64> {
    let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| is_number)
}

/// Contenuto di un file. Se la connessione si interrompe, ne apre un'altra e prosegue da dove era arrivato.
///
/// Prima di ogni nuovo tentativo la lettura restituisce [`io::ErrorKind::Interrupted`], così chi legge può
/// fermarsi. Le funzioni di [`Read`] che leggono fino in fondo lo ignorano, e quindi proseguono.
///
/// Il file potrebbe essere cambiato nel frattempo: chi lo usa ne controlla comunque le impronte.
pub struct Body {
    source: Source,
    /// Come in [`Address`].
    authorities: Vec<Vec<u8>>,
    /// Assente dopo un'interruzione.
    content: Option<Content>,
    position: u64,
    total: u64,
    /// Byte già arrivati all'ultima interruzione.
    resumed_at: u64,
    /// Tentativi da allora.
    attempts: u32,
}

impl Body {
    /// Dopo un'interruzione decide se riprovare. Altrimenti restituisce l'errore.
    fn retry(&mut self, error: io::Error) -> io::Error {
        self.content = None;
        if self.position - self.resumed_at >= MIN_PROGRESS {
            self.attempts = 0;
        }
        self.resumed_at = self.position;
        // Un file piccolo si fa prima a scaricarlo di nuovo.
        if self.total < MIN_PROGRESS || self.attempts == MAX_ATTEMPTS {
            return error;
        }
        self.attempts += 1;
        io::ErrorKind::Interrupted.into()
    }

    fn resume(&mut self) -> Result<(), Error> {
        thread::sleep(PAUSE * 2_u32.pow(self.attempts.saturating_sub(1)));
        let (total, content) = self
            .source
            .request(self.position, |server| server.open(&self.authorities))?;
        if total != self.total {
            return Err(Error::Response);
        }
        self.content = Some(content);
        Ok(())
    }
}

impl Read for Body {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.total - self.position).unwrap_or(usize::MAX);
        let length = buffer.len().min(left);
        if length == 0 {
            return Ok(0);
        }
        if self.content.is_none() {
            match self.resume() {
                Ok(()) => {}
                Err(Error::Network(error)) => return Err(self.retry(error)),
                Err(Error::Status(500..)) => {
                    return Err(self.retry(io::ErrorKind::ConnectionAborted.into()));
                }
                // Il server risponde, ma non con il resto del file.
                Err(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        }
        let Some(content) = &mut self.content else {
            return Err(io::ErrorKind::UnexpectedEof.into());
        };
        match content.read(&mut buffer[..length]) {
            Ok(0) => Err(self.retry(io::ErrorKind::UnexpectedEof.into())),
            Ok(count) => {
                self.position += count as u64;
                Ok(count)
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Err(error),
            Err(error) => Err(self.retry(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use nova_net_simulator::sites::{CHECKED, LISTS, REVOCATIONS, REVOKED, UNCERTAIN};
    use nova_net_simulator::tls::{ALTERED, AUTHORITY, REFUSED, Server as TlsServer, VALID};

    use super::*;

    #[test]
    fn addresses_have_a_single_meaning() {
        let read = |text| Address::parse(text).map(|address| (address.server.host, address.path));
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
                (address.server.name(), address.is_encrypted()),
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
        let read = |text: &str, start| Answer::parse(text.as_bytes(), start);
        assert_eq!(
            read("HTTP/1.1 200 OK\r\ncontent-length: 12", 0).unwrap(),
            Answer::Content(12)
        );
        assert_eq!(
            read(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 3-4/5",
                3
            )
            .unwrap(),
            Answer::Content(5)
        );
        assert_eq!(
            read("HTTP/1.1 302 Found\r\nLocation: /b", 0).unwrap(),
            Answer::Elsewhere(302, "/b".into())
        );
        assert!(matches!(
            read("HTTP/1.1 404 Not Found\r\nContent-Length: 1", 0),
            Err(Error::Status(404))
        ));
        assert!(matches!(
            read("HTTP/1.1 302 Found", 0),
            Err(Error::Status(302))
        ));
        for (text, start) in [
            ("", 0),
            ("HTTP/2 200", 0),
            ("HTTP/1.1 200 OK", 0),
            ("HTTP/1.1 200 OK\r\nContent-Length: +1", 0),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2",
                0,
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked",
                0,
            ),
            ("HTTP/1.1 200 OK\r\nContent-Length: 1\r\nerrata", 0),
            ("HTTP/1.1 302 Found\r\nLocation: /b\r\nLocation: /c", 0),
            // Il file intero al posto del resto, e un resto diverso da quello chiesto.
            ("HTTP/1.1 200 OK\r\nContent-Length: 5", 3),
            ("HTTP/1.1 206 OK\r\nContent-Length: 2", 3),
            (
                "HTTP/1.1 206 OK\r\nContent-Length: 2\r\nContent-Range: bytes 2-3/5",
                3,
            ),
            (
                "HTTP/1.1 206 OK\r\nContent-Length: 0\r\nContent-Range: bytes 3-2/3",
                3,
            ),
            (
                "HTTP/1.1 206 OK\r\nContent-Length: 1\r\nContent-Range: bytes 0-0/1",
                0,
            ),
        ] {
            assert!(matches!(read(text, start), Err(Error::Response)), "{text}");
        }
    }

    #[test]
    fn redirects_stay_encrypted() {
        let source = |text| {
            let (server, target) = Server::parse(text).unwrap();
            Source {
                server,
                target: target.into(),
            }
        };
        let secure = source("https://nova.test/a/file");
        for (location, expected) in [
            (
                "https://altro.test/b?c=1%3B&d",
                "https://altro.test/b?c=1%3B&d",
            ),
            ("https://altro.test:81/b#parte", "https://altro.test:81/b"),
            ("https://altro.test", "https://altro.test/"),
            ("/b?c", "https://nova.test/b?c"),
        ] {
            assert_eq!(
                secure.follow(location),
                Some(source(expected)),
                "{location}"
            );
        }
        let long = format!("https://altro.test/{}", "a".repeat(MAX_LOCATION));
        for location in [
            "http://altro.test/b",
            "//altro.test/b",
            "b",
            "",
            "file:///b",
            "https://utente@altro.test/b",
            "https://altro.test?b",
            "https://altro.test/a b",
            "https://altro.test/a\nHost: b",
            "https://altro.test/è",
            &long,
        ] {
            assert_eq!(secure.follow(location), None, "{location}");
        }
        let open = source("http://nova.test/a");
        assert_eq!(open.follow("https://altro.test/b"), None);
        assert_eq!(open.follow("/b"), None);
    }

    /// Chiede `https://{name}/a/file` a un server, di cui si fida solo per la prova, che risponde con `answer` a ogni
    /// connessione.
    fn download(name: &str, answer: fn(&[u8]) -> Vec<u8>) -> Result<Vec<u8>, Error> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut session = TlsServer::new(nova_tls::provider()).accept();
                let mut buffer = [0; 4096];
                while let Ok(count @ 1..) = stream.read(&mut buffer) {
                    let answer = session.respond(&buffer[..count], answer);
                    if stream.write_all(&answer).is_err() || session.has_ended() {
                        break;
                    }
                }
            }
        });
        let (server, _) = Server::parse(&format!("https://{name}")).unwrap();
        let source = Source {
            server,
            target: "/a/file".into(),
        };
        // Il nome serve solo per il certificato: la connessione arriva a questo computer.
        let open = |server: &Server| {
            let stream = TcpStream::connect(("127.0.0.1", port))?;
            server.protect(stream, || Client::trusting(&[AUTHORITY]), publish)
        };
        let (length, mut content) = source.request(0, open)?;
        let mut data = vec![0; length as usize];
        content.read_exact(&mut data)?;
        Ok(data)
    }

    /// L'elenco di prova, pubblicato da questo computer. Quello di un'altra autorità non si può avere.
    fn publish(place: &Place) -> io::Result<TcpStream> {
        if place.host != LISTS {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            stream.write_all(b"HTTP/1.0 200 OK\r\n\r\n").unwrap();
            stream.write_all(REVOCATIONS).unwrap();
        });
        TcpStream::connect(address)
    }

    #[test]
    fn revoked_certificates_are_refused() {
        // Una volta controllati, quelli validi non si controllano di nuovo: il secondo giro usa ciò che si sa.
        for _ in 0..2 {
            for name in [CHECKED, UNCERTAIN] {
                assert_eq!(download(name, content).unwrap(), b"nova", "{name}");
            }
            let result = download(REVOKED, content);
            assert!(
                matches!(&result, Err(Error::Network(error)) if error.kind() == io::ErrorKind::InvalidData),
                "{result:?}"
            );
        }
    }

    fn content(_: &[u8]) -> Vec<u8> {
        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nnova".into()
    }

    #[test]
    fn encrypted_downloads_need_a_valid_certificate() {
        assert_eq!(download(VALID, content).unwrap(), b"nova");
        for name in REFUSED {
            let result = download(name, content);
            assert!(
                matches!(&result, Err(Error::Network(error)) if error.kind() == io::ErrorKind::InvalidData),
                "{name}: {result:?}"
            );
        }
        assert!(download(ALTERED, content).is_err());
    }

    #[test]
    fn redirects_are_followed() {
        // Come GitHub: prima un altro percorso, poi un indirizzo con parametri.
        let valid = download(VALID, |request| {
            let redirect = |location: &str| {
                format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
                    .into()
            };
            match request.split(|byte| *byte == b' ').nth(1) {
                Some(b"/a/file") => redirect("/b"),
                Some(b"/b") => redirect("https://tls.prova/c?sig=a%3D&n=1"),
                Some(b"/c?sig=a%3D&n=1") => content(request),
                other => panic!("{other:?}"),
            }
        });
        assert_eq!(valid.unwrap(), b"nova");

        let endless = download(VALID, |_| {
            b"HTTP/1.1 302 Found\r\nLocation: /b\r\n\r\n".into()
        });
        assert!(matches!(endless, Err(Error::Response)));
        let plain = download(VALID, |_| {
            b"HTTP/1.1 302 Found\r\nLocation: http://tls.prova/b\r\n\r\n".into()
        });
        assert!(matches!(plain, Err(Error::Status(302))));
        // Anche il secondo server deve avere un certificato valido.
        let stranger = download(VALID, |_| {
            b"HTTP/1.1 302 Found\r\nLocation: https://scaduto.prova/b\r\n\r\n".into()
        });
        assert!(matches!(stranger, Err(Error::Network(_))));
    }

    /// Un file di 3 MiB. Per ogni connessione, `parts` indica quanti byte arrivano prima che si interrompa.
    fn interrupted(parts: Vec<usize>, has_ranges: bool) -> (Vec<u8>, Body) {
        let data: Vec<u8> = (0..3_u32 << 20).map(|n| (n % 251) as u8).collect();
        let content = data.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for part in parts {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let count = stream.read(&mut request).unwrap();
                let request = str::from_utf8(&request[..count]).unwrap();
                let start = request.split_once("bytes=").filter(|_| has_ranges);
                let start = start.map_or(0, |(_, rest)| {
                    rest.split('-').next().unwrap().parse().unwrap()
                });
                let total = content.len();
                let status = if start == 0 {
                    "200 OK".into()
                } else {
                    format!(
                        "206 OK\r\nContent-Range: bytes {start}-{}/{total}",
                        total - 1
                    )
                };
                let length = total - start;
                let header = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n");
                stream.write_all(header.as_bytes()).unwrap();
                let end = total.min(start.saturating_add(part));
                // Il client può chiudere prima della fine.
                let _ = stream.write_all(&content[start..end]);
            }
        });
        let (length, body) = Address::parse(&address).unwrap().get("file").unwrap();
        assert_eq!(length, data.len() as u64);
        (data, body)
    }

    #[test]
    fn interrupted_downloads_resume() {
        let (data, mut body) = interrupted(vec![1 << 20, 1, usize::MAX], true);
        let mut interruptions = 0;
        let mut received: Vec<u8> = Vec::new();
        let mut buffer = vec![0; 1 << 16];
        loop {
            match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => received.extend(&buffer[..count]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => interruptions += 1,
                Err(error) => panic!("{error}"),
            }
        }
        assert!(received == data);
        assert_eq!(interruptions, 2);

        // Un server che ricomincia da capo non fa mescolare due parti.
        let (_, mut body) = interrupted(vec![1 << 20, usize::MAX], false);
        let error = body.read_to_end(&mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_missing_server_is_not_awaited_forever() {
        let (_, mut body) = interrupted(vec![1 << 20], true);
        let mut buffer = vec![0; 1 << 16];
        let mut interruptions = 0;
        let error = loop {
            match body.read(&mut buffer) {
                Ok(count) => assert_ne!(count, 0),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => interruptions += 1,
                Err(error) => break error,
            }
        };
        assert_eq!(interruptions, MAX_ATTEMPTS);
        assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
    }
}
