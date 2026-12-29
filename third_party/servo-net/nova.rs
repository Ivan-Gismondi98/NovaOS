/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Aggiunta di NOVA OS: vedere `third_party/README.md`, `servo-net-0001`.
//!
//! Le connessioni le apre chi usa Servo, già cifrate, e i cookie valgono solo per il sito mostrato.

use std::io;
use std::pin::Pin;
use std::sync::OnceLock;
use std::task::{Context, Poll};

use futures::Future;
use http::uri::Uri;
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::TokioIo;
use net_traits::NetworkError;
use net_traits::pub_domains::is_same_site;
use net_traits::request::{Destination, Origin, Request};
use net_traits::response::Response;
use parking_lot::Mutex;
use servo_base::id::WebViewId;
use servo_url::{ImmutableOrigin, ServoUrl};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tower::Service;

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
}

static SHOWN: Mutex<Vec<Shown>> = Mutex::new(Vec::new());

fn set_page(view: WebViewId, place: usize, address: ServoUrl) {
    let mut shown = SHOWN.lock();
    let index = shown.iter().position(|shown| shown.view == view);
    let index = index.unwrap_or_else(|| {
        shown.push(Shown {
            view,
            pages: [None, None],
        });
        shown.len() - 1
    });
    shown[index].pages[place] = Some(address);
}

/// Indica la pagina mostrata da una scheda.
pub fn set_shown(view: WebViewId, address: ServoUrl) {
    set_page(view, 0, address);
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
            set_page(view, 1, address.clone());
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
            _ if is_safe => Allowed::All,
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
