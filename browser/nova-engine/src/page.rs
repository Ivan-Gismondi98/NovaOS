//! Ciò che la pagina comunica al browser.

use std::cell::{Cell, RefCell, RefMut};
use std::fs::File;
use std::time::Duration;

use nova_engine_protocol::{Event, MAX_ADDRESS, MAX_TEXT, send};
use servo::{
    LoadStatus, NavigationRequest, ServoDelegate, WebResourceLoad, WebView, WebViewDelegate,
};
use url::Url;

use crate::leave;
use crate::resources::Resources;

/// Pausa tra una richiesta e l'altra della stessa pagina.
pub(crate) const PAUSE: Duration = Duration::from_millis(100);
/// Dopo, la pagina si perde: Servo ha un difetto o è occupato da troppo.
const ATTEMPTS: u32 = 600;

pub(crate) struct Page {
    output: RefCell<File>,
    /// C'è un'immagine nuova da disegnare.
    has_changed: Cell<bool>,
    resources: RefCell<Resources>,
    /// Pagina chiesta dal browser, finché Servo non la comincia, e quante volte si può ancora chiedere. Vedere [`Page::open`].
    wanted: RefCell<Option<(Url, u32)>>,
}

/// Il motore apre solo pagine che gli dà il browser: i file del suo processo non sono pagine.
fn is_allowed(address: &Url) -> bool {
    matches!(
        address.scheme(),
        "http" | "https" | "data" | "about" | "blob"
    )
}

fn shorten(mut text: String, most: usize) -> String {
    text.truncate(text.floor_char_boundary(most));
    text
}

impl Page {
    pub(crate) fn new(output: File) -> Self {
        Self {
            output: RefCell::new(output),
            has_changed: Cell::new(false),
            resources: RefCell::default(),
            wanted: RefCell::default(),
        }
    }

    /// Legge un indirizzo del browser. Se non si può aprire, lo dice.
    pub(crate) fn parse(&self, address: &str) -> Option<Url> {
        let address = Url::parse(address).ok().filter(is_allowed);
        if address.is_none() {
            self.send(&Event::Crashed("indirizzo non valido".into()));
        }
        address
    }

    /// Servo tralascia in silenzio una pagina chiesta mentre ne sta aprendo un'altra, e non dice quando ha rinunciato alla
    /// precedente. Per questo si chiede di nuovo con [`Page::insist`], finché non comincia.
    pub(crate) fn open(&self, view: &WebView, address: Url) {
        *self.wanted.borrow_mut() = Some((address.clone(), ATTEMPTS));
        let abandoned = self.resources().abandon_page();
        if let Some(request) = abandoned {
            self.send(&Event::Cancel(request));
        }
        view.load(address);
    }

    /// Una pagina chiesta non è ancora cominciata.
    pub(crate) fn is_waiting(&self) -> bool {
        self.wanted.borrow().is_some()
    }

    /// Da chiamare ogni [`PAUSE`] mentre [`Page::is_waiting`]. Se la pagina è già cominciata, Servo tralascia la richiesta.
    pub(crate) fn insist(&self, view: &WebView) {
        let mut wanted = self.wanted.borrow_mut();
        if let Some((address, attempts)) = &mut *wanted {
            view.load(address.clone());
            *attempts -= 1;
        }
        wanted.take_if(|(_, attempts)| *attempts == 0);
    }

    fn is_wanted(&self, address: &Url) -> bool {
        let wanted = self.wanted.borrow();
        wanted.as_ref().is_some_and(|(wanted, _)| wanted == address)
    }

    pub(crate) fn send(&self, event: &Event) {
        if let Err(fault) = send(event, &mut *self.output.borrow_mut()) {
            eprintln!("messaggio non inviato: {fault:?}");
            leave(1);
        }
    }

    pub(crate) fn resources(&self) -> RefMut<'_, Resources> {
        self.resources.borrow_mut()
    }

    pub(crate) fn take_change(&self) -> bool {
        self.has_changed.take()
    }

    fn ask(&self, load: WebResourceLoad) {
        if load.request.is_for_main_frame && self.is_wanted(load.request.url.as_url()) {
            self.wanted.take();
        }
        let request = self.resources().add(load);
        if let Some(request) = request {
            self.send(&request);
        }
    }
}

impl ServoDelegate for Page {
    fn load_web_resource(&self, load: WebResourceLoad) {
        self.ask(load);
    }
}

impl WebViewDelegate for Page {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.has_changed.set(true);
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        self.send(&Event::Title(shorten(title.unwrap_or_default(), MAX_TEXT)));
    }

    fn notify_history_changed(&self, _: WebView, entries: Vec<Url>, current: usize) {
        if let Some(address) = entries.get(current) {
            self.send(&Event::Address {
                address: shorten(address.to_string(), MAX_ADDRESS),
                has_back: current > 0,
                has_forward: current + 1 < entries.len(),
            });
        }
    }

    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        if view.url().is_some_and(|address| self.is_wanted(&address)) {
            self.wanted.take();
        }
        if matches!(status, LoadStatus::Complete | LoadStatus::Stopped) {
            self.send(&Event::Loaded);
        }
    }

    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.send(&Event::Crashed(shorten(reason, MAX_TEXT)));
    }

    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        if is_allowed(&request.url) {
            request.allow();
        } else {
            request.deny();
        }
    }

    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        self.ask(load);
    }
}
