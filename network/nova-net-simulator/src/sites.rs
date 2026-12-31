//! Siti inventati, su questo computer: gli stessi per le prove del browser su Linux e per quelle in QEMU, dove
//! [`crate::Router::with_internet`] li fa trovare con il loro nome.

use std::fmt::Write as _;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rustls::server::Acceptor;
use rustls::version::{TLS12, TLS13};
use rustls::{ServerConfig, StreamOwned};

use crate::hidden;
use crate::tls::{Certificates, REFUSED};

/// Dove si compra e si entra.
pub const SHOP: &str = "negozio.prova";
/// Un altro sito, con dati che il primo non deve poter leggere.
pub const BANK: &str = "banca.prova";
/// Chi mette le proprie immagini nelle pagine degli altri.
pub const ADS: &str = "annunci.prova";
/// Conta chi visita i siti degli altri. È nell'elenco di Web Shield, `browser/nova-web-shield`. Non ha un certificato: si usa
/// in chiaro.
pub const TRACKER: &str = "tracce.prova";
/// Un nome quasi uguale a [`SHOP`], di qualcun altro.
pub const FAKE: &str = "neg0zio.prova";
/// Conosce solo TLS 1.2.
pub const OLD: &str = "vecchio.prova";
/// Conosce solo cifrature che nessuno dovrebbe più usare.
pub const ANCIENT: &str = "antico.prova";
/// Chi garantiva per il suo certificato lo ha revocato: lo dice l'elenco pubblicato da [`LISTS`].
pub const REVOKED: &str = "revocato.prova";
/// Il suo certificato non è nell'elenco.
pub const CHECKED: &str = "garantito.prova";
/// L'elenco indicato nel suo certificato non si può avere.
pub const UNCERTAIN: &str = "muto.prova";
/// Dove l'autorità di prova pubblica l'elenco dei certificati revocati. Si usa in chiaro.
pub const LISTS: &str = "elenchi.prova";
/// Il contenuto dell'elenco.
pub const REVOCATIONS: &[u8] = include_bytes!("../certificates/revocati.crl");
/// Un nome qualsiasi, che però indica il router di casa.
pub const HOME: &str = "casa.prova";
/// I nomi con un certificato valido. Vedere anche [`crate::tls::REFUSED`].
pub const NAMES: [&str; 4] = [SHOP, BANK, ADS, OLD];

/// Le chiavi che un sito pubblica per far nascondere il proprio nome. Quelle di [`BANK`] non valgono più.
#[must_use]
pub fn keys(name: &str) -> Option<Vec<u8>> {
    match name {
        SHOP => Some(hidden::published()),
        BANK => Some(hidden::forgotten()),
        _ => None,
    }
}

/// Una richiesta più lunga viene interrotta.
const MAX_REQUEST: usize = 64 << 10;
/// Una connessione inattiva si chiude.
const IDLE: Duration = Duration::from_secs(60);

/// Ciò che i siti hanno visto finora, una riga per richiesta: metodo, indirizzo, cookie e contenuto. Una riga
/// `rifiutato <nome>` indica una cifratura che il client non ha accettato.
#[derive(Clone, Default)]
pub struct Seen(Arc<Mutex<Vec<String>>>);

impl Seen {
    fn lines(&self) -> MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn all(&self) -> Vec<String> {
        self.lines().clone()
    }

    /// Le righe che contengono questo testo.
    #[must_use]
    pub fn with(&self, text: &str) -> Vec<String> {
        let mut lines = self.all();
        lines.retain(|line| line.contains(text));
        lines
    }
}

/// I siti in funzione, finché il programma non finisce.
#[derive(Clone)]
pub struct Sites {
    pub seen: Seen,
    /// Come si è presentato chi si è collegato con la cifratura: `visibile <nome>` se chiunque poteva leggere quel nome,
    /// `nascosto <nome>` se lo ha letto solo il server.
    pub names: Seen,
    /// Dove rispondono senza cifratura, e con.
    pub plain: SocketAddr,
    pub encrypted: SocketAddr,
}

#[expect(clippy::unwrap_used, reason = "le prove devono fermarsi sui difetti")]
impl Sites {
    /// # Errors
    ///
    /// Non c'è una porta libera.
    pub fn start() -> io::Result<Self> {
        Self::with_protocol(b"http/1.1")
    }

    /// Come [`Self::start`], ma con la cifratura scelgono HTTP/2. Non sanno usarlo: basta per provare chi apre le
    /// connessioni.
    ///
    /// # Errors
    ///
    /// Non c'è una porta libera.
    pub fn start_multiplexed() -> io::Result<Self> {
        Self::with_protocol(b"h2")
    }

    fn with_protocol(protocol: &[u8]) -> io::Result<Self> {
        let config = |version| {
            let provider = Arc::new(nova_tls::provider_for_sites());
            let mut config = ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(&[version])
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(Certificates));
            config.alpn_protocols = vec![protocol.into()];
            Arc::new(config)
        };
        let configs = [config(&TLS13), config(&TLS12)];
        let (seen, names) = (Seen::default(), Seen::default());
        let (plain, encrypted) = (listen()?, listen()?);
        let sites = Self {
            seen: seen.clone(),
            names: names.clone(),
            plain: plain.local_addr()?,
            encrypted: encrypted.local_addr()?,
        };
        let other = seen.clone();
        serve(plain, move |stream| talk(stream, "http", &other));
        serve(encrypted, move |stream| {
            secure(stream, &configs, &seen, &names)
        });
        Ok(sites)
    }

    /// Il nome è di un sito, anche se il suo certificato non va accettato.
    #[must_use]
    pub fn has(name: &str) -> bool {
        NAMES.contains(&name)
            || REFUSED.contains(&name)
            || [ANCIENT, TRACKER, FAKE].contains(&name)
            || [REVOKED, CHECKED, UNCERTAIN, LISTS].contains(&name)
    }

    /// Si collega al server di un nome, qualunque sia, come vuole [`crate::Router::with_internet`].
    ///
    /// # Errors
    ///
    /// La porta non è quella di un sito.
    pub fn dial(&self, port: u16) -> io::Result<TcpStream> {
        TcpStream::connect(match port {
            80 => self.plain,
            443 => self.encrypted,
            _ => return Err(ErrorKind::ConnectionRefused.into()),
        })
    }
}

fn listen() -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
}

fn serve(
    listener: TcpListener,
    talk: impl Fn(TcpStream) -> io::Result<()> + Send + Sync + 'static,
) {
    let talk = Arc::new(talk);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let talk = Arc::clone(&talk);
            thread::spawn(move || {
                // Un browser chiude quando vuole.
                let _ = stream.set_read_timeout(Some(IDLE));
                let _ = talk(stream);
            });
        }
    });
}

/// Il primo messaggio di chi si collega, con i cinque byte che ne dicono la lunghezza.
fn read_start(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut start = vec![0; 5];
    stream.read_exact(&mut start)?;
    let length = u16::from_be_bytes([start[3], start[4]]);
    start.resize(5 + usize::from(length), 0);
    stream.read_exact(&mut start[5..])?;
    Ok(start)
}

fn secure(
    mut stream: TcpStream,
    configs: &[Arc<ServerConfig>; 2],
    seen: &Seen,
    names: &Seen,
) -> io::Result<()> {
    let start = read_start(&mut stream)?;
    if let Some(name) = hidden::visible_name(&start) {
        names.lines().push(format!("visibile {name}"));
    }
    if let Some(mut connection) = hidden::accept(&start, &configs[0].alpn_protocols) {
        let name = connection.server_name().unwrap_or_default();
        names.lines().push(format!("nascosto {name}"));
        connection.complete_io(&mut stream)?;
        return talk(StreamOwned::new(connection, stream), "https", seen);
    }
    let mut acceptor = Acceptor::default();
    let mut start = &*start;
    let accepted = loop {
        let count = if start.is_empty() {
            acceptor.read_tls(&mut stream)?
        } else {
            acceptor.read_tls(&mut start)?
        };
        if count == 0 {
            return Ok(());
        }
        match acceptor.accept() {
            Ok(Some(accepted)) => break accepted,
            Ok(None) => {}
            Err((error, _)) => return Err(io::Error::other(error)),
        }
    };
    let name = accepted
        .client_hello()
        .server_name()
        .unwrap_or_default()
        .to_owned();
    if name == ANCIENT {
        // Un avviso: nessun algoritmo in comune.
        return stream.write_all(&[21, 3, 3, 0, 2, 2, 40]);
    }
    let config = &configs[usize::from(name == OLD)];
    let refuse = || seen.lines().push(format!("rifiutato {name}"));
    let mut connection = match accepted.into_connection(Arc::clone(config)) {
        Ok(connection) => connection,
        Err((error, mut alert)) => {
            refuse();
            alert.write_all(&mut stream)?;
            return Err(io::Error::other(error));
        }
    };
    if let Err(error) = connection.complete_io(&mut stream) {
        refuse();
        return Err(error);
    }
    let result = talk(StreamOwned::new(connection, stream), "https", seen);
    if result
        .as_ref()
        .is_err_and(|error| error.kind() == ErrorKind::InvalidData)
    {
        refuse();
    }
    result
}

struct Request {
    method: String,
    host: String,
    path: String,
    cookie: String,
    /// Da quale byte vuole il file, se lo dice.
    from: Option<usize>,
    body: String,
    is_encrypted: bool,
}

fn read_request<S: Read>(
    stream: &mut S,
    data: &mut Vec<u8>,
    is_encrypted: bool,
) -> io::Result<Option<Request>> {
    let end = loop {
        if let Some(end) = data.windows(4).position(|part| part == b"\r\n\r\n") {
            break end + 4;
        }
        if !read_more(stream, data)? {
            return Ok(None);
        }
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let header = |name: &str| {
        head.lines().find_map(|line| {
            let (other, value) = line.split_once(':')?;
            other
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };
    let length: usize = header("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    while data.len() < end + length {
        if !read_more(stream, data)? {
            return Ok(None);
        }
    }
    let body = String::from_utf8_lossy(&data[end..end + length]).into_owned();
    data.drain(..end + length);
    let mut words = head.split(' ');
    let (method, path) = (words.next(), words.next());
    Ok(Some(Request {
        method: method.unwrap_or_default().into(),
        path: path.unwrap_or_default().into(),
        host: header("host").unwrap_or_default(),
        cookie: header("cookie").unwrap_or_default(),
        from: header("range").and_then(|value| {
            let from = value.strip_prefix("bytes=")?.strip_suffix('-')?;
            from.parse().ok()
        }),
        body,
        is_encrypted,
    }))
}

fn read_more<S: Read>(stream: &mut S, data: &mut Vec<u8>) -> io::Result<bool> {
    let mut buffer = [0; 4096];
    let count = stream.read(&mut buffer)?;
    data.extend_from_slice(&buffer[..count]);
    if data.len() > MAX_REQUEST {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(count > 0)
}

/// Come il server si comporta dopo l'inizio della risposta.
enum Ending {
    Complete,
    /// Chiude prima di aver mandato tutto.
    Cut,
    /// Non finisce mai: tante righe dieci volte al secondo.
    Endless(usize),
    /// Non risponde affatto.
    Silent,
}

struct Response {
    status: &'static str,
    kind: &'static str,
    headers: String,
    body: Vec<u8>,
    ending: Ending,
}

fn page(title: &str, body: &str) -> Response {
    let html = format!(
        "<!DOCTYPE html><html lang=it><meta charset=utf-8><title>{title}</title>\
         <link rel=stylesheet href=/stile.css><h1>{title}</h1>{body}"
    );
    Response {
        status: "200 OK",
        kind: "text/html; charset=utf-8",
        headers: String::new(),
        body: html.into(),
        ending: Ending::Complete,
    }
}

fn file(kind: &'static str, body: &[u8]) -> Response {
    Response {
        kind,
        body: body.into(),
        ..page("", "")
    }
}

/// Un file di cui si può chiedere solo la parte da un punto in poi.
fn film(kind: &'static str, body: &[u8], request: &Request) -> Response {
    let Some(from) = request.from.filter(|from| *from < body.len()) else {
        return file(kind, body);
    };
    let (last, length) = (body.len() - 1, body.len());
    let mut response = file(kind, &body[from..]);
    response.status = "206 Partial Content";
    response.header(&format!("Content-Range: bytes {from}-{last}/{length}"))
}

/// Silenzio senza compressione: 17 MB sono un minuto e mezzo.
fn silence(seconds: u32) -> Vec<u8> {
    const RATE: u32 = 48_000;
    let length = RATE * 4 * seconds;
    let mut wave = b"RIFF".to_vec();
    wave.extend((length + 36).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    // Senza compressione, due canali, 16 bit.
    wave.extend(16_u32.to_le_bytes());
    wave.extend([1, 0, 2, 0]);
    wave.extend(RATE.to_le_bytes());
    wave.extend((RATE * 4).to_le_bytes());
    wave.extend([4, 0, 16, 0]);
    wave.extend(b"data");
    wave.extend(length.to_le_bytes());
    wave.resize(wave.len() + length as usize, 0);
    wave
}

fn go(status: &'static str, address: &str) -> Response {
    let mut response = page("Altrove", "");
    response.status = status;
    response.headers = format!("Location: {address}\r\n");
    response
}

impl Response {
    fn cookie(mut self, cookie: &str) -> Self {
        // Non può fallire: scrive in memoria.
        let _ = write!(self.headers, "Set-Cookie: {cookie}\r\n");
        self
    }

    /// Accetta solo i fogli di stile annunciati con questa parola.
    fn strict(mut self, word: &str) -> Self {
        let _ = write!(
            self.headers,
            "Content-Security-Policy: style-src 'nonce-{word}'\r\n"
        );
        self
    }

    fn header(mut self, line: &str) -> Self {
        let _ = write!(self.headers, "{line}\r\n");
        self
    }

    fn ending(mut self, ending: Ending) -> Self {
        self.ending = ending;
        self
    }
}

fn talk<S: Read + Write>(mut stream: S, scheme: &str, seen: &Seen) -> io::Result<()> {
    let mut data = Vec::new();
    while let Some(request) = read_request(&mut stream, &mut data, scheme == "https")? {
        let Request {
            method,
            host,
            path,
            cookie,
            body,
            ..
        } = &request;
        let line = format!("{method} {scheme}://{host}{path} [{cookie}] {body}");
        seen.lines().push(line.trim_end().into());
        // Accetta la richiesta e se ne va senza rispondere, ma solo la prima volta.
        if path.starts_with("/distratto") && seen.with(path).len() == 1 {
            return Ok(());
        }
        let response = respond(&request);
        if let Ending::Silent = response.ending {
            thread::sleep(IDLE * 10);
            return Ok(());
        }
        let length = match response.ending {
            Ending::Complete => format!("Content-Length: {}\r\n", response.body.len()),
            Ending::Cut => format!("Content-Length: {}\r\n", response.body.len() + 100_000),
            _ => "Connection: close\r\n".into(),
        };
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\n{length}{}\r\n",
            response.status, response.kind, response.headers
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(&response.body)?;
        stream.flush()?;
        match response.ending {
            Ending::Complete => {}
            Ending::Endless(lines) => {
                // Prima riempie la finestra.
                stream.write_all(&b"<p>ancora</p>\n".repeat(64))?;
                loop {
                    stream.write_all(&b"<p>ancora</p>\n".repeat(lines))?;
                    thread::sleep(Duration::from_millis(100));
                }
            }
            _ => return Ok(()),
        }
    }
    Ok(())
}

/// Risposta di [`LISTS`] per chi non usa [`Sites`].
pub(crate) fn answer_list(request: &[u8]) -> Vec<u8> {
    let (status, content) = if request.starts_with(b"GET /revocati.crl ") {
        ("200 OK", REVOCATIONS)
    } else {
        ("404 Not Found", &[][..])
    };
    let head = format!("HTTP/1.0 {status}\r\nConnection: close\r\n\r\n");
    [head.as_bytes(), content].concat()
}

/// Contenuto del file da scaricare.
pub const RECEIPT: &[u8] = "<title>Pagina</title>\nGrazie. Hai speso 12 €.\n".as_bytes();

/// Ogni secondo cambiano insieme colore e nota: rosso, verde, blu e bianco; 400, 800, 1600 e 3200 oscillazioni al secondo.
const COLORS: &[u8] = include_bytes!("../../../browser/nova-media/tests/file/colori.webm");
/// Le stesse immagini da sole, in due misure, e il loro suono: per un sito che consegna il film a tratti.
const SMALL: &[u8] = include_bytes!("../../../browser/nova-media/tests/file/pezzi-piccolo.webm");
const LARGE: &[u8] = include_bytes!("../../../browser/nova-media/tests/file/pezzi-grande.webm");
const TUNE: &[u8] = include_bytes!("../../../browser/nova-media/tests/file/pezzi-suono.webm");
/// Come [`COLORS`], in 720p e per 64 secondi.
const FILM: &[u8] = include_bytes!("../siti/minuto.webm");

/// Un programma WebAssembly con una funzione, `somma`, che somma due numeri interi.
const SUM: &[u8] = b"\0asm\x01\0\0\0\x01\x07\x01\x60\x02\x7f\x7f\x01\x7f\x03\x02\x01\0\x07\x09\x01\x05somma\0\0\x0a\x09\x01\x07\0\x20\0\x20\x01\x6a\x0b";

fn respond(request: &Request) -> Response {
    let path = request.path.split('?').next().unwrap_or_default();
    let method = request.method.as_str();
    match (request.host.as_str(), method, path) {
        (_, _, "/stile.css") => file("text/css", include_bytes!("../siti/stile.css")),
        (SHOP | OLD, _, "/programma.js") => {
            file("text/javascript", include_bytes!("../siti/programma.js"))
        }
        (SHOP | OLD, _, "/logo.png") => file("image/png", include_bytes!("../siti/logo.png")),
        (SHOP, _, "/") if !request.is_encrypted => page(
            "Negozio in chiaro",
            "<p>Chiunque può leggere questa pagina.</p>",
        ),
        (SHOP | OLD, _, "/") => page("Negozio", include_str!("../siti/negozio.html")),
        // Tre passaggi.
        (SHOP, _, "/sposta") => go("302 Found", "/sposta-ancora"),
        (SHOP, _, "/sposta-ancora") => go("301 Moved Permanently", "https://negozio.prova/qui"),
        // Verso un sito che non c'è.
        (SHOP, _, "/perso") => go("302 Found", "https://inventato.prova/"),
        (SHOP, _, "/qui") => page("Arrivato", "<p>Dopo due spostamenti.</p>"),
        (SHOP, "POST", "/entra") => {
            let name = field(&request.body, "nome");
            go("303 See Other", "/conto")
                .cookie(&format!("utente={name}; Path=/; Secure; HttpOnly"))
                .cookie("visto=si; Path=/; Max-Age=86400")
        }
        (SHOP, _, "/entra") => page("Entra", include_str!("../siti/entra.html")),
        (SHOP | BANK, _, "/conto") => match field(&request.cookie, "utente") {
            "" => page("Non sei entrato", ""),
            name => page(&format!("Ciao {name}"), ""),
        },
        (SHOP, _, "/curioso") => page("Curioso", include_str!("../siti/curioso.html")),
        (SHOP, _, "/annunci") => page("Annunci", include_str!("../siti/annunci.html")),
        (SHOP, _, "/seguito") => page("Seguito", include_str!("../siti/seguito.html")),
        (SHOP, _, "/inganno") => page(
            "Inganno",
            "<p><a href=http://neg0zio.prova/>Vai al negozio</a></p>",
        ),
        (FAKE, _, "/") => page("Falso", "<p>Scrivi qui la tua password.</p>"),
        (LISTS, "GET", "/revocati.crl") => file("application/pkix-crl", REVOCATIONS),
        (REVOKED | CHECKED | UNCERTAIN, _, "/") => page("Sito", "<p>Il certificato è valido.</p>"),
        (TRACKER, _, "/conta.js") => file("text/javascript", b""),
        (TRACKER, _, "/punto.png") => file("image/png", include_bytes!("../siti/logo.png")),
        (SHOP, _, "/router") => page("Router", include_str!("../siti/router.html")),
        (SHOP, _, "/icone") => page("Icone", include_str!("../siti/icone.html")),
        (SHOP, _, "/affollata") => page("Affollata", include_str!("../siti/affollata.html")),
        (SHOP, _, "/funzioni") => page("Funzioni", include_str!("../siti/funzioni.html")),
        (SHOP, _, "/video" | "/breve") => page("Video", include_str!("../siti/video.html")),
        (SHOP, _, "/comandi") => page("Comandi", include_str!("../siti/comandi.html")),
        (SHOP, _, "/minuto.webm") => film("video/webm", FILM, request),
        (SHOP, _, "/calcolo") => page("Calcola", include_str!("../siti/calcolo.html")),
        (SHOP, _, "/calcolo-vietato") => {
            let page = page("Vietato", include_str!("../siti/calcolo-vietato.html"));
            page.header("Content-Security-Policy: script-src 'unsafe-inline'")
        }
        (SHOP, _, "/calcolo.js") => {
            file("text/javascript", include_bytes!("../siti/calcolo.js"))
        }
        (SHOP, _, "/calcolo.wasm") => file("application/wasm", SUM),
        (SHOP, _, "/lingua") => page("", include_str!("../siti/lingua.html")),
        (SHOP, _, "/fuso") => page("", include_str!("../siti/fuso.html")),
        (SHOP, _, "/pezzi") => page("", include_str!("../siti/pezzi.html")),
        (SHOP, _, "/pezzi-piccolo.webm") => film("video/webm", SMALL, request),
        (SHOP, _, "/pezzi-grande.webm") => film("video/webm", LARGE, request),
        (SHOP, _, "/pezzi-suono.webm") => film("audio/webm", TUNE, request),
        (SHOP, _, "/colori.webm") => film("video/webm", COLORS, request),
        (SHOP, _, "/rovinato.webm") => film("video/webm", &[7; 5000], request),
        (SHOP, _, "/lungo.wav") => film("audio/wav", &silence(90), request),
        (SHOP, _, "/enorme.wav") => film("audio/wav", &silence(1000), request),
        // Anche da un altro sito, da cui la pagina non può prenderli.
        (_, _, "/disegni.svg") => file("image/svg+xml", include_bytes!("../siti/disegni.svg")),
        (SHOP, _, "/cerca") => page("Cerca", include_str!("../siti/cerca.html")),
        (SHOP, _, "/notifiche") => page("", include_str!("../siti/notifiche.html")),
        (SHOP, _, "/schede") => page("", include_str!("../siti/schede.html")),
        (SHOP, _, "/aperta") => page("Aperta", include_str!("../siti/aperta.html")),
        (SHOP, _, "/furbo") => page("Furbo", include_str!("../siti/furbo.html")),
        (SHOP, _, "/severo") => {
            page("Severo", include_str!("../siti/severo.html")).strict("permesso")
        }
        (SHOP, _, "/severo.css") => file("text/css", b"p { color: rgb(1, 2, 3); }"),
        (SHOP, _, "/film") => page("Film", include_str!("../siti/film.html")),
        (SHOP, _, "/film.webm") => file("video/webm", include_bytes!("../siti/film.webm")),
        (SHOP, _, "/scarica") => page("Scarica", include_str!("../siti/scarica.html")),
        // Il nome vero è il secondo, e il contenuto è una pagina che non va mostrata.
        (SHOP, _, "/ricevuta") => file("text/html", RECEIPT).header(
            "Content-Disposition: attachment; filename=\"ricevuta.txt\"; filename*=UTF-8''Ricevuta%20perch%C3%A9.txt",
        ),
        (SHOP, _, "/archivio%20nuovo.zip") => file("application/zip", b"PK"),
        (SHOP, _, "/tagliato.zip") => file("application/zip", b"PK").ending(Ending::Cut),
        (SHOP, _, "/lungo.zip") => file("application/zip", b"PK").ending(Ending::Endless(4096)),
        (SHOP, _, "/distratto") => page("Distratto", "<p>Alla seconda richiesta risponde.</p>"),
        (SHOP, _, "/muto") => page("", "").ending(Ending::Silent),
        (SHOP, _, "/tagliato") => page("Tagliato", "").ending(Ending::Cut),
        // Va piano: chi l'apre attende, senza finire la memoria.
        (SHOP, _, "/infinito") => page("Infinito", "").ending(Ending::Endless(1)),
        (SHOP, _, "/enorme") => page("Enorme", "").ending(Ending::Endless(4096)),
        (BANK, _, "/") => page("Banca", "<p>Sei entrato.</p>")
            .cookie("utente=Anna; Path=/; Secure; HttpOnly")
            .cookie("stretto=si; Path=/; SameSite=Strict")
            .cookie("largo=si; Path=/; Secure; SameSite=None"),
        (BANK, _, "/saldo") => file("text/plain", b"mille"),
        (BANK, _, "/paga") => page("Pagamento", ""),
        (ADS, _, "/punto.png") => file("image/png", include_bytes!("../siti/logo.png"))
            .cookie("seguito=si; Path=/; Secure; SameSite=None"),
        _ => {
            let mut response = page("Non c'è", "");
            response.status = "404 Not Found";
            response
        }
    }
}

/// Un valore di un modulo o dei cookie. Vuoto se manca.
fn field<'a>(text: &'a str, name: &str) -> &'a str {
    let mut parts = text.split(['&', ';']).map(str::trim);
    parts
        .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_default()
}
