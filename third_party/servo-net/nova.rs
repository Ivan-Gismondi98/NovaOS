/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Aggiunta di NOVA OS: vedere `third_party/README.md`, `servo-net-0001`.
//!
//! Le connessioni le apre chi usa Servo, già cifrate, e i cookie valgono solo per il sito mostrato.

use std::error::Error as _;
use std::{io, mem};
use std::pin::Pin;
use std::sync::{Arc, OnceLock, Weak};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures::Future;
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::{HeaderValue, Method};
use http::uri::Uri;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper_util::client::legacy::Error;
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::TokioIo;
use log::debug;
use net_traits::NetworkError;
use net_traits::pub_domains::is_same_site;
use net_traits::request::{Destination, Origin, Request};
use net_traits::response::Response;
use parking_lot::Mutex;
use servo_base::id::WebViewId;
use servo_url::{ImmutableOrigin, ServoUrl};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tower::Service;

use crate::async_runtime::spawn_task;
use crate::connector::{BoxedBody, ServoClient};
use crate::cookie::ServoCookie;
use crate::http_loader::HttpState;

/// Con chi collegarsi.
#[derive(Clone, Debug)]
pub struct Target {
    /// Un nome o un indirizzo, senza parentesi.
    pub host: String,
    pub port: u16,
    /// La connessione va cifrata, e il server deve dimostrare di essere `host`.
    pub is_encrypted: bool,
    /// Si può scegliere HTTP/2.
    pub can_multiplex: bool,
}

pub trait Channel: AsyncRead + AsyncWrite + Send + Unpin {}

impl<C: AsyncRead + AsyncWrite + Send + Unpin> Channel for C {}

/// Una connessione pronta: ciò che vi passa è in chiaro.
pub struct Stream {
    pub channel: Box<dyn Channel>,
    /// Il server ha scelto HTTP/2.
    pub is_multiplexed: bool,
}

pub type Opening = Pin<Box<dyn Future<Output = io::Result<Stream>> + Send>>;

pub type Open = Box<dyn Fn(Target) -> Opening + Send + Sync>;

static OPEN: OnceLock<Open> = OnceLock::new();

/// Indica chi apre le connessioni, una volta sola e prima di avviare Servo. Senza, nessuna si apre.
pub fn set_open(open: Open) -> bool {
    OPEN.set(open).is_ok()
}

pub(crate) fn open(target: Target) -> Opening {
    match OPEN.get() {
        Some(open) => open(target),
        None => Box::pin(async { Err(io::ErrorKind::Unsupported.into()) }),
    }
}

pub type Failed = Box<dyn Fn(&ServoUrl) + Send + Sync>;

static FAILED: OnceLock<Failed> = OnceLock::new();

/// Indica chi vuole sapere che una pagina intera non è arrivata, una volta sola e prima di avviare Servo.
pub fn set_failed(failed: Failed) -> bool {
    FAILED.set(failed).is_ok()
}

/// Avvisa se una pagina intera non è arrivata, anche dopo un reindirizzamento.
pub(crate) fn check(request: &Request, response: &Response) {
    if request.destination == Destination::Document &&
        matches!(response.get_network_error(), Some(error) if *error != NetworkError::LoadCancelled) &&
        let Some(failed) = FAILED.get()
    {
        failed(&request.current_url());
    }
}

/// Un file che un sito dà da salvare.
pub struct Offer {
    pub view: Option<WebViewId>,
    pub address: ServoUrl,
    /// Intestazione `Content-Disposition`, che può contenere il nome.
    pub disposition: Option<Vec<u8>>,
    /// Byte del file, se il sito lo dice.
    pub length: Option<u64>,
    /// Il contenuto, che si legge solo quando lo si chiede. Lasciarlo cadere chiude la connessione.
    pub parts: Pin<Box<dyn futures::Stream<Item = io::Result<Bytes>> + Send>>,
}

pub type Offered = Box<dyn Fn(Offer) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

static OFFERED: OnceLock<Offered> = OnceLock::new();

/// Indica chi riceve i file da salvare, una volta sola e prima di avviare Servo. Senza, si mostrano come pagine.
pub fn set_offered(offered: Offered) -> bool {
    OFFERED.set(offered).is_ok()
}

/// La risposta a una pagina è un file da salvare: lo dice il sito, o non si saprebbe mostrare.
pub(crate) fn is_download(request: &Request, response: &Response) -> bool {
    let is_page = matches!(
        request.destination,
        Destination::Document | Destination::Frame | Destination::IFrame
    );
    if !is_page || OFFERED.get().is_none() || !response.status.in_range(200..=299) {
        return false;
    }
    let text = |name| {
        let value = response.headers.get(name).map(|value: &HeaderValue| value.as_bytes());
        let first = value.and_then(|value| value.split(|byte| *byte == b';').next());
        first.map(|first| String::from_utf8_lossy(first).trim().to_ascii_lowercase())
    };
    if text(CONTENT_DISPOSITION).is_some_and(|kind| !kind.is_empty() && kind != "inline") {
        return true;
    }
    // Senza un tipo, o con uno che non lo è, Servo guarda il contenuto.
    let Some(kind) = text(CONTENT_TYPE).filter(|kind| kind.contains('/')) else {
        return false;
    };
    let is_shown = ["text/", "image/", "audio/", "video/", "multipart/", "*/", "unknown/"]
        .iter()
        .any(|start| kind.starts_with(start)) ||
        ["xml", "json", "javascript", "ecmascript", "/ogg", "/x-unknown-content-type"]
            .iter()
            .any(|end| kind.ends_with(end));
    !is_shown || kind == "text/calendar" || kind == "text/csv" || kind == "text/vcard"
}

/// Audio e video, che possono essere più grandi della memoria.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Media {
    No,
    /// Una pagina con dentro solo il file: chi lo mostra lo chiede di nuovo, a pezzi. Qui il contenuto non serve.
    Page,
    /// Il file di un lettore: passa a mano a mano, senza conservarlo.
    File,
}

pub(crate) fn media(request: &Request, response: &Response) -> Media {
    match request.destination {
        Destination::Audio | Destination::Video => Media::File,
        Destination::Document | Destination::Frame | Destination::IFrame
            if response.status.in_range(200..=299) =>
        {
            let kind = response.headers.get(CONTENT_TYPE).map(|kind| kind.as_bytes().to_ascii_lowercase());
            let is_media = kind.is_some_and(|kind| {
                [&b"audio/"[..], b"video/", b"application/ogg"].iter().any(|start| kind.starts_with(start))
            });
            if is_media { Media::Page } else { Media::No }
        },
        _ => Media::No,
    }
}

/// Consegna il file a chi lo salva.
pub(crate) fn offer(
    request: &Request,
    response: &Response,
    length: Option<u64>,
    parts: impl futures::Stream<Item = io::Result<Bytes>> + Send + 'static,
) {
    if let Some(offered) = OFFERED.get() {
        let disposition = response.headers.get(CONTENT_DISPOSITION);
        spawn_task(offered(Offer {
            view: request.target_webview_id,
            address: request.current_url(),
            disposition: disposition.map(|value| value.as_bytes().to_vec()),
            length,
            parts: Box::pin(parts),
        }));
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        target: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_read(context, target)
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.channel).poll_write(context, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.channel).poll_shutdown(context)
    }
}

impl Connection for Stream {
    fn connected(&self) -> Connected {
        if self.is_multiplexed {
            Connected::new().negotiated_h2()
        } else {
            Connected::new()
        }
    }
}

/// Ciò che `hyper` usa al posto della rete.
#[derive(Clone)]
pub struct Connector;

impl Service<Uri> for Connector {
    type Response = TokioIo<Stream>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<TokioIo<Stream>>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, address: Uri) -> Self::Future {
        let is_encrypted = match address.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return Box::pin(async { Err(io::ErrorKind::InvalidInput.into()) }),
        };
        let host = address.host().unwrap_or_default();
        let target = Target {
            host: host.trim_start_matches('[').trim_end_matches(']').into(),
            port: address
                .port_u16()
                .unwrap_or(if is_encrypted { 443 } else { 80 }),
            is_encrypted,
            can_multiplex: is_encrypted,
        };
        Box::pin(async move { open(target).await.map(TokioIo::new) })
    }
}

/// Pagine intere di una scheda.
struct Shown {
    view: WebViewId,
    /// Quella mostrata, e quella che si sta aprendo, le cui risorse partono prima che chi usa Servo lo sappia.
    pages: [Option<ServoUrl>; 2],
    /// Quella che si sta aprendo viene da un collegamento di un altro sito, la cui pagina è in un altro motore.
    is_linked: bool,
}

static SHOWN: Mutex<Vec<Shown>> = Mutex::new(Vec::new());

fn change_shown(view: WebViewId, change: impl FnOnce(&mut Shown)) {
    let mut shown = SHOWN.lock();
    let index = shown.iter().position(|shown| shown.view == view);
    let index = index.unwrap_or_else(|| {
        shown.push(Shown {
            view,
            pages: [None, None],
            is_linked: false,
        });
        shown.len() - 1
    });
    change(&mut shown[index]);
}

/// Indica da dove viene la prossima pagina di una scheda. Vale finché non è mostrata.
pub fn set_linked(view: WebViewId, is_linked: bool) {
    change_shown(view, |shown| shown.is_linked = is_linked);
}

fn is_linked(view: Option<WebViewId>) -> bool {
    SHOWN.lock().iter().any(|shown| Some(shown.view) == view && shown.is_linked)
}

/// Indica la pagina mostrata da una scheda.
pub fn set_shown(view: WebViewId, address: ServoUrl) {
    change_shown(view, |shown| {
        shown.pages[0] = Some(address);
        shown.is_linked = false;
    });
}

/// La scheda non c'è più.
pub fn forget(view: WebViewId) {
    SHOWN.lock().retain(|shown| shown.view != view);
}

/// Il sito è quello di una scheda: di `view`, se si sa quale.
fn is_shown_site(view: Option<WebViewId>, address: &ServoUrl) -> bool {
    let origin = address.origin();
    let shown = SHOWN.lock();
    shown
        .iter()
        .filter(|shown| view.is_none_or(|view| view == shown.view))
        .flat_map(|shown| shown.pages.iter().flatten())
        .any(|shown| is_same_site(&shown.origin(), &origin))
}

/// Quali cookie di un sito può usare una richiesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    /// Nessuno: il sito non è quello che si sta guardando.
    Nothing,
    /// Un altro sito apre una pagina di questo: solo quelli che lo permettono con `SameSite`, che se manca vale `Lax`.
    FromElsewhere { is_safe: bool },
    All,
}

/// Cookie che `request` può mandare e ricevere.
pub(crate) fn allowed(request: &Request) -> Allowed {
    let address = request.current_url();
    if request.destination == Destination::Document {
        if let Some(view) = request.target_webview_id {
            change_shown(view, |shown| shown.pages[1] = Some(address.clone()));
        }
        let is_safe = request.method.is_safe();
        return match &request.origin {
            Origin::Origin(origin @ ImmutableOrigin::Tuple(..)) => {
                if is_same_site(origin, &address.origin()) {
                    Allowed::All
                } else {
                    Allowed::FromElsewhere { is_safe }
                }
            },
            // Un indirizzo scelto da chi usa il browser, che non invia nulla, oppure una pagina senza un sito.
            _ if is_safe && !is_linked(request.target_webview_id) => Allowed::All,
            _ => Allowed::FromElsewhere { is_safe },
        };
    }
    from_page(request.target_webview_id, &request.origin, &address)
}

/// Lo stesso, per una parte di una pagina con questa origine. Senza una scheda basta che una qualsiasi mostri quel sito.
pub(crate) fn from_page(view: Option<WebViewId>, origin: &Origin, address: &ServoUrl) -> Allowed {
    let is_own = matches!(origin, Origin::Origin(origin) if is_same_site(origin, &address.origin()));
    if is_own && is_shown_site(view, address) {
        Allowed::All
    } else {
        Allowed::Nothing
    }
}

/// Un documento può usare i propri cookie con JavaScript: non se è dentro alla pagina di un altro sito.
pub(crate) fn can_script(document: &ServoUrl) -> bool {
    is_shown_site(None, document)
}

/// Come ripetere una richiesta non riuscita.
enum Repeat {
    /// L'utente ha fermato la pagina: chi apre le connessioni lo dice con `ConnectionAborted`.
    Never,
    /// Non è mai arrivata a chi doveva rispondere: ce n'era già un'altra connessione, che va bene (`Interrupted`), oppure
    /// il server ha detto di mandarla di nuovo altrove.
    Always,
    /// Può essere arrivata.
    Rarely,
}

fn repeat(error: &Error) -> Repeat {
    let mut next = error.source();
    while let Some(error) = next {
        let multiplexed = error.downcast_ref::<h2::Error>();
        if multiplexed.is_some_and(|error| {
            error.is_remote() &&
                (error.is_go_away() && error.reason() == Some(h2::Reason::NO_ERROR) ||
                    error.reason() == Some(h2::Reason::REFUSED_STREAM))
        }) {
            return Repeat::Always;
        }
        let inner = multiplexed.map_or_else(|| error.downcast_ref::<io::Error>(), |error| error.get_io());
        match inner.map(io::Error::kind) {
            Some(io::ErrorKind::ConnectionAborted) => return Repeat::Never,
            Some(io::ErrorKind::Interrupted) => return Repeat::Always,
            _ => {},
        }
        next = error.source();
    }
    // Se la connessione non si è aperta, il motivo è già noto.
    if error.is_connect() { Repeat::Never } else { Repeat::Rarely }
}

/// Tentativi per una richiesta rimasta senza risposta, e in tutto.
const ATTEMPTS: usize = 3;
const MAX_ATTEMPTS: usize = 40;

/// Invia una richiesta. Un server può chiudere una connessione mentre gliene arriva una nuova, e con HTTP/2 lo fa
/// normalmente dopo un certo numero: chi legge soltanto e non ha un contenuto si ripete su un'altra connessione, come
/// negli altri browser.
pub(crate) async fn request(
    client: &ServoClient,
    mut request: http::Request<BoxedBody>,
    has_body: bool,
) -> Result<http::Response<Incoming>, Error> {
    if has_body || !matches!(*request.method(), Method::GET | Method::HEAD) {
        return client.request(request).await;
    }
    let mut lost = 0;
    for _ in 1..MAX_ATTEMPTS {
        let mut copy = http::Request::new(Empty::new().map_err(|error| match error {}).boxed());
        *copy.method_mut() = request.method().clone();
        *copy.uri_mut() = request.uri().clone();
        *copy.headers_mut() = request.headers().clone();
        let error = match client.request(mem::replace(&mut request, copy)).await {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        match repeat(&error) {
            Repeat::Never => return Err(error),
            Repeat::Always => {},
            Repeat::Rarely => {
                lost += 1;
                if lost >= ATTEMPTS {
                    return Err(error);
                }
            },
        }
        debug!("richiesta da ripetere: {error:?}");
    }
    client.request(request).await
}

pub type CookiesChanged = Box<dyn Fn() + Send + Sync>;

static COOKIES_CHANGED: OnceLock<CookiesChanged> = OnceLock::new();

/// Indica chi vuole sapere che i cookie possono essere cambiati, una volta sola e prima di avviare Servo. Non può
/// chiamare [`cookies`], che aspetterebbe chi lo ha avvisato.
pub fn set_cookies_changed(changed: CookiesChanged) -> bool {
    COOKIES_CHANGED.set(changed).is_ok()
}

pub(crate) fn cookies_changed() {
    if let Some(changed) = COOKIES_CHANGED.get() {
        changed();
    }
}

/// Dove Servo tiene i cookie, appena c'è.
struct Jar {
    state: Weak<HttpState>,
    /// Arrivati prima.
    early: Vec<ServoCookie>,
}

static JAR: Mutex<Jar> = Mutex::new(Jar {
    state: Weak::new(),
    early: Vec::new(),
});

pub(crate) fn set_state(state: &Arc<HttpState>) {
    let mut jar = JAR.lock();
    jar.state = Arc::downgrade(state);
    let early = mem::take(&mut jar.early);
    let mut cookies = state.cookie_jar.write();
    early.into_iter().for_each(|cookie| cookies.restore(cookie));
}

/// I cookie da rimettere con [`restore_cookies`], uno per riga: quelli con una scadenza e quelli che finiscono con il
/// browser. Di ciascun gruppo mancano, oltre `most` byte, quelli non usati da più tempo.
pub fn cookies(most: usize) -> (String, String) {
    let state = JAR.lock().state.upgrade();
    let (mut lasting, mut passing) = (String::new(), String::new());
    if let Some(state) = state {
        for cookie in state.cookie_jar.read().valid() {
            let line = write_cookie(cookie);
            let group = if cookie.persistent { &mut lasting } else { &mut passing };
            if group.len() + line.len() <= most && !line.trim_end().contains(['\n', '\r']) {
                group.push_str(&line);
            }
        }
    }
    (lasting, passing)
}

/// Ciò che non si capisce si ignora.
pub fn restore_cookies(text: &str) {
    let cookies = text.lines().filter_map(read_cookie);
    let mut jar = JAR.lock();
    if let Some(state) = jar.state.upgrade() {
        let mut own = state.cookie_jar.write();
        cookies.for_each(|cookie| own.restore(cookie));
    } else {
        jar.early.extend(cookies);
    }
}

/// Sostituisce quelli di un sito, che è il nome registrato: comprende i server che finiscono così.
pub fn replace_cookies(site: &str, text: &str) {
    let mut jar = JAR.lock();
    if let Some(state) = jar.state.upgrade() {
        let mut own = state.cookie_jar.write();
        own.take_away(|cookie| is_within(cookie, site));
        text.lines().filter_map(read_cookie).for_each(|cookie| own.restore(cookie));
    } else {
        jar.early.retain(|cookie| !is_within(cookie, site));
        jar.early.extend(text.lines().filter_map(read_cookie));
    }
}

fn is_within(cookie: &ServoCookie, site: &str) -> bool {
    let domain = cookie.cookie.domain().unwrap_or_default().trim_start_matches('.');
    domain.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Se vale solo per il server che lo ha dato, nascita, ultimo uso, scadenza (0 se finisce con il browser) e il cookie
/// come lo scriverebbe un sito. La nascita ha anche i nanosecondi: decide l'ordine in cui si mandano, e una risposta ne
/// crea molti nello stesso secondo.
fn write_cookie(cookie: &ServoCookie) -> String {
    let since = |time: SystemTime| time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = |time| since(time).as_secs();
    let creation = since(cookie.creation_time);
    format!(
        "{} {}.{:09} {} {} {}\n",
        u8::from(cookie.host_only),
        creation.as_secs(),
        creation.subsec_nanos(),
        seconds(cookie.last_access),
        cookie.expiry_time.map_or(0, seconds),
        cookie.cookie,
    )
}

fn read_cookie(line: &str) -> Option<ServoCookie> {
    let mut parts = line.splitn(5, ' ');
    let host_only = parts.next()?.parse::<u64>().ok()?;
    // Senza i nanosecondi se lo ha conservato una versione precedente.
    let creation = parts.next()?;
    let (creation, nanos) = creation.split_once('.').unwrap_or((creation, "0"));
    let creation = creation.parse().ok()?;
    let nanos = nanos.parse().ok().filter(|nanos| *nanos < 1_000_000_000)?;
    let mut number = || parts.next()?.parse::<u64>().ok();
    let (access, expiry) = (number()?, number()?);
    let time = |seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds));
    let cookie = cookie::Cookie::parse(parts.next()?.to_owned()).ok()?;
    if cookie.domain().is_none_or(str::is_empty) || cookie.path().is_none() {
        return None;
    }
    Some(ServoCookie {
        cookie,
        host_only: host_only != 0,
        persistent: expiry != 0,
        creation_time: UNIX_EPOCH.checked_add(Duration::new(creation, nanos))?,
        last_access: time(access)?,
        expiry_time: if expiry == 0 { None } else { Some(time(expiry)?) },
    })
}
