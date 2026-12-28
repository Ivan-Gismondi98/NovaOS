//! Ciò che la pagina comunica al browser.

use std::cell::{Cell, RefCell, RefMut};
use std::time::Duration;

use nova_engine_protocol::{
    Answer, Cursor, Event, MAX_ADDRESS, MAX_CLIPBOARD, MAX_TEXT, Point,
};
use servo::{
    ClipboardDelegate, Cursor as PageCursor, EmbedderControl, EmbedderControlId, InputEventId,
    InputEventResult, LoadStatus, NavigationRequest, ServoDelegate, StringRequest, WebResourceLoad,
    WebView, WebViewDelegate,
};
use net::nova;
use servo_url::ServoUrl;
use url::Url;

use crate::output::Output;
use crate::questions::Questions;
use crate::resources::Resources;

/// Pausa tra una richiesta e l'altra della stessa pagina.
pub(crate) const PAUSE: Duration = Duration::from_millis(100);
/// Dopo, la pagina si perde: Servo ha un difetto o è occupato da troppo.
const ATTEMPTS: u32 = 600;

/// Sito inventato delle pagine contenute nel browser.
const OWN: &str = "https://prova.nova.invalid/";

pub(crate) struct Page {
    output: Output,
    /// C'è un'immagine nuova da disegnare.
    has_changed: Cell<bool>,
    resources: RefCell<Resources>,
    /// Pagina chiesta dal browser, finché Servo non la comincia, e quante volte si può ancora chiedere. Vedere [`Page::open`].
    wanted: RefCell<Option<(Url, u32)>>,
    questions: RefCell<Questions>,
    /// Testo da incollare, finché la pagina non ha gestito l'azione. In altri momenti non lo può leggere.
    pasted: RefCell<Option<(InputEventId, String)>>,
    /// Ultimo punto premuto, finché vale la pena di premerlo ancora. Vedere [`Page::take_repeat`].
    pressed: Cell<Option<Point>>,
    repeat: Cell<Option<Point>>,
}

/// Il motore apre solo pagine che gli dà il browser: i file del suo processo non sono pagine.
fn is_allowed(address: &Url) -> bool {
    matches!(
        address.scheme(),
        "http" | "https" | "data" | "about" | "blob"
    )
}

fn cursor(cursor: PageCursor) -> Cursor {
    match cursor {
        PageCursor::None => Cursor::Hidden,
        PageCursor::Pointer => Cursor::Hand,
        PageCursor::Wait | PageCursor::Progress => Cursor::Wait,
        PageCursor::Text | PageCursor::VerticalText => Cursor::Text,
        PageCursor::NoDrop | PageCursor::NotAllowed => Cursor::Forbidden,
        PageCursor::EResize
        | PageCursor::WResize
        | PageCursor::EwResize
        | PageCursor::ColResize => Cursor::ResizeHorizontal,
        PageCursor::NResize
        | PageCursor::SResize
        | PageCursor::NsResize
        | PageCursor::RowResize => Cursor::ResizeVertical,
        PageCursor::NwResize | PageCursor::SeResize | PageCursor::NwseResize => {
            Cursor::ResizeFalling
        }
        PageCursor::NeResize | PageCursor::SwResize | PageCursor::NeswResize => {
            Cursor::ResizeRising
        }
        _ => Cursor::Arrow,
    }
}

pub(crate) fn shorten(mut text: String, most: usize) -> String {
    text.truncate(text.floor_char_boundary(most));
    text
}

impl Page {
    pub(crate) fn new(output: Output) -> Self {
        Self {
            output,
            has_changed: Cell::new(false),
            resources: RefCell::default(),
            wanted: RefCell::default(),
            questions: RefCell::default(),
            pasted: RefCell::default(),
            pressed: Cell::new(None),
            repeat: Cell::new(None),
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
        self.output.send(event);
    }

    pub(crate) fn resources(&self) -> RefMut<'_, Resources> {
        self.resources.borrow_mut()
    }

    pub(crate) fn answer(&self, number: u32, answer: Answer) {
        self.questions.borrow_mut().answer(number, answer);
    }

    /// La pagina può leggere questo testo finché non ha gestito l'evento.
    pub(crate) fn offer(&self, event: InputEventId, text: String) {
        *self.pasted.borrow_mut() = Some((event, text));
    }

    /// È appena stato premuto questo punto con il pulsante principale.
    pub(crate) fn press(&self, point: Point) {
        self.pressed.set(Some(point));
    }

    /// Punto da premere un'altra volta. Servo apre un menu a scelta e subito dopo lo chiude, perché il menu riceve la
    /// tastiera: con la seconda pressione l'ha già, e resta aperto.
    pub(crate) fn take_repeat(&self) -> Option<Point> {
        self.repeat.take()
    }

    pub(crate) fn take_change(&self) -> bool {
        self.has_changed.take()
    }

    fn ask(&self, load: WebResourceLoad) {
        if load.request.is_for_main_frame && self.is_wanted(load.request.url.as_url()) {
            self.wanted.take();
        }
        // Le pagine del browser le dà lui. Per i siti Servo chiede da sé, con le connessioni del browser, e il resto lo
        // contiene già.
        if !load.request.url.as_str().starts_with(OWN) {
            let is_site = matches!(load.request.url.scheme(), "http" | "https");
            if load.request.is_for_main_frame && is_site {
                let address = shorten(load.request.url.to_string(), MAX_ADDRESS);
                self.send(&Event::Visit(address));
            }
            return;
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

impl ClipboardDelegate for Page {
    fn get_text(&self, _: WebView, request: StringRequest) {
        match self.pasted.take() {
            Some((_, text)) => request.success(text),
            None => request.failure("nulla da incollare".into()),
        }
    }

    fn set_text(&self, _: WebView, text: String) {
        // Tagliarlo darebbe un testo diverso da quello scelto.
        if text.len() <= MAX_CLIPBOARD {
            self.send(&Event::Copied(text));
        }
    }
}

impl WebViewDelegate for Page {
    fn notify_cursor_changed(&self, _: WebView, new: PageCursor) {
        self.send(&Event::Cursor(cursor(new)));
    }

    fn notify_input_event_handled(&self, _: WebView, event: InputEventId, _: InputEventResult) {
        self.pasted.borrow_mut().take_if(|(id, _)| *id == event);
    }

    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        let question = self.questions.borrow_mut().add(control);
        if let Some((number, question)) = question {
            self.send(&Event::Ask(number, question));
        }
    }

    fn hide_embedder_control(&self, _: WebView, id: EmbedderControlId) {
        let number = self.questions.borrow_mut().withdraw(id);
        if let Some((number, is_choice)) = number {
            self.send(&Event::Withdraw(number));
            if is_choice {
                self.repeat.set(self.pressed.take());
            }
        }
    }

    fn notify_new_frame_ready(&self, _: WebView) {
        self.has_changed.set(true);
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        self.send(&Event::Title(shorten(title.unwrap_or_default(), MAX_TEXT)));
    }

    fn notify_history_changed(&self, view: WebView, entries: Vec<Url>, current: usize) {
        if let Some(address) = entries.get(current) {
            nova::set_shown(ServoUrl::from_url(address.clone()));
            self.send(&Event::Address {
                address: shorten(address.to_string(), MAX_ADDRESS),
                has_back: current > 0,
                has_forward: current + 1 < entries.len(),
            });
            // Il titolo può essere arrivato prima dell'indirizzo a cui appartiene, e se è uguale al precedente Servo non lo
            // annuncia.
            self.notify_page_title_changed(view.clone(), view.page_title());
        }
    }

    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        if view.url().is_some_and(|address| self.is_wanted(&address)) {
            self.wanted.take();
        }
        match status {
            LoadStatus::Started => self.send(&Event::Loading),
            LoadStatus::HeadParsed => {}
            LoadStatus::Complete | LoadStatus::Stopped => self.send(&Event::Loaded),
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
