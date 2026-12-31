//! Ciò che la pagina comunica al browser.

use std::cell::{Cell, RefCell, RefMut};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use net::nova;
use nova_engine_protocol::{
    Answer, Cursor, Event, FIRST_TAB, MAX_ADDRESS, MAX_CLIPBOARD, MAX_HOST, MAX_TABS, MAX_TEXT,
    OWN_TABS, Point, Question,
};
use nova_web_shield::Rules;
use servo::{
    ClipboardDelegate, CreateNewWebViewRequest, Cursor as PageCursor, DeviceIntRect,
    EmbedderControl, EmbedderControlId, InputEventId, InputEventResult, InputMethodType,
    LoadStatus, NavigationRequest, Notification, PermissionFeature, PermissionRequest,
    ScreenGeometry, ServoDelegate, StringRequest, WebResourceLoad, WebView, WebViewDelegate,
};
use servo_url::ServoUrl;
use url::Url;

use crate::output::Output;
use crate::questions::Questions;
use crate::resources::{Resources, refuse};

/// Pausa tra una richiesta e l'altra della stessa pagina.
pub(crate) const PAUSE: Duration = Duration::from_millis(100);
/// Dopo, la pagina si perde: Servo ha un difetto o è occupato da troppo.
const ATTEMPTS: u32 = 600;

/// Dopo un'azione dell'utente, una pagina può aprire una scheda entro questo tempo. In altri momenti è pubblicità.
const ACTING: Duration = Duration::from_secs(5);

/// Sito inventato delle pagine contenute nel browser.
const OWN: &str = "https://prova.nova.invalid/";

/// Una scheda aperta da una pagina, da mostrare.
pub(crate) struct Opened {
    pub(crate) page: Rc<Page>,
    pub(crate) request: CreateNewWebViewRequest,
}

/// Ciò che le schede hanno in comune.
pub(crate) struct Shared {
    pub(crate) output: Output,
    /// A quale scheda si riferiscono gli ultimi eventi mandati.
    told: Cell<u32>,
    resources: RefCell<Resources>,
    questions: RefCell<Questions>,
    /// Schede che esistono, comprese quelle ancora da mostrare.
    pub(crate) count: Cell<usize>,
    last: Cell<u32>,
    pub(crate) opened: RefCell<Vec<Opened>>,
    /// Siti che possono mostrare notifiche.
    pub(crate) trusted: RefCell<BTreeSet<String>>,
    /// Che cosa non può partire dalle pagine.
    pub(crate) rules: RefCell<Rules>,
}

impl Shared {
    pub(crate) fn new(output: Output) -> Rc<Self> {
        Rc::new(Self {
            output,
            told: Cell::new(FIRST_TAB),
            resources: RefCell::default(),
            questions: RefCell::default(),
            count: Cell::new(0),
            last: Cell::new(OWN_TABS),
            opened: RefCell::default(),
            trusted: RefCell::default(),
            rules: RefCell::default(),
        })
    }

    /// Manda un evento che non riguarda una scheda.
    pub(crate) fn send(&self, event: &Event) {
        self.output.send(event);
    }

    pub(crate) fn resources(&self) -> RefMut<'_, Resources> {
        self.resources.borrow_mut()
    }

    pub(crate) fn answer(&self, number: u32, answer: Answer) {
        self.questions.borrow_mut().answer(number, answer);
    }
}

/// Una pagina chiesta dal browser, che Servo non ha ancora cominciato.
struct Wanted {
    address: Url,
    /// Quante volte si può ancora chiedere.
    attempts: u32,
    last: Instant,
}

/// Le pagine di una scheda.
pub(crate) struct Page {
    pub(crate) tab: u32,
    /// L'ha aperta un'altra pagina.
    is_opened: bool,
    shared: Rc<Shared>,
    /// C'è un'immagine nuova da disegnare.
    has_changed: Cell<bool>,
    /// Ultima richiesta di una pagina intera.
    request: Cell<Option<u32>>,
    /// Ultima azione dell'utente sulla pagina.
    acted: Cell<Option<Instant>>,
    /// Pagina chiesta dal browser, finché Servo non la comincia. Vedere [`Page::open`].
    wanted: RefCell<Option<Wanted>>,
    /// La pagina mostrata, mentre se ne attende un'altra.
    leaving: RefCell<Option<Url>>,
    /// L'utente torna a un'altra pagina della cronologia, che forse è ancora in memoria.
    pub(crate) returning: Cell<bool>,
    /// Server dell'ultima pagina intera chiesta: le sue parti possono partire prima che il suo indirizzo cambi.
    coming: RefCell<Option<String>>,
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
    pub(crate) fn new(tab: u32, is_opened: bool, shared: Rc<Shared>) -> Self {
        Self {
            tab,
            is_opened,
            shared,
            has_changed: Cell::new(false),
            request: Cell::new(None),
            acted: Cell::new(None),
            wanted: RefCell::default(),
            leaving: RefCell::default(),
            returning: Cell::new(false),
            coming: RefCell::default(),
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
        *self.wanted.borrow_mut() = Some(Wanted {
            address: address.clone(),
            attempts: ATTEMPTS,
            last: Instant::now(),
        });
        if let Some(request) = self.request.take()
            && self.shared.resources().abandon(request)
        {
            self.send(&Event::Cancel(request));
        }
        view.load(address);
    }

    /// Una pagina chiesta non è ancora cominciata.
    pub(crate) fn is_waiting(&self) -> bool {
        self.wanted.borrow().is_some()
    }

    /// Da chiamare spesso mentre [`Page::is_waiting`]: ripete la richiesta ogni [`PAUSE`]. Se la pagina è già cominciata,
    /// Servo la tralascia.
    pub(crate) fn insist(&self, view: &WebView) {
        let mut wanted = self.wanted.borrow_mut();
        if let Some(wanted) = &mut *wanted
            && wanted.last.elapsed() >= PAUSE
        {
            view.load(wanted.address.clone());
            wanted.attempts -= 1;
            wanted.last = Instant::now();
        }
        wanted.take_if(|wanted| wanted.attempts == 0);
    }

    fn is_leaving(&self, address: &Url) -> bool {
        self.leaving.borrow().as_ref() == Some(address)
    }

    fn is_wanted(&self, address: &Url) -> bool {
        let wanted = self.wanted.borrow();
        wanted.as_ref().is_some_and(|wanted| wanted.address == *address)
    }

    /// Manda un evento di questa scheda.
    pub(crate) fn send(&self, event: &Event) {
        if self.shared.told.replace(self.tab) != self.tab {
            self.shared.send(&Event::Tab(self.tab));
        }
        self.shared.send(event);
    }

    /// L'utente ha appena premuto un tasto o un pulsante sulla pagina.
    pub(crate) fn act(&self) {
        self.acted.set(Some(Instant::now()));
    }

    /// La scheda è tornata visibile: va disegnata anche se non è cambiata.
    pub(crate) fn renew(&self) {
        self.has_changed.set(true);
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

    /// Una parte della pagina che [`Rules`] non lascia partire: la richiesta finisce qui.
    fn block(&self, view: &WebView, load: WebResourceLoad) -> Option<WebResourceLoad> {
        let shown = view.url();
        let shown = shown.as_ref().and_then(Url::host_str);
        let coming = self.coming.borrow();
        let mut pages = shown.into_iter().chain(coming.as_deref()).peekable();
        let host = load.request.url.host_str().unwrap_or_default().to_owned();
        let rules = self.shared.rules.borrow();
        let is_blocked = !load.request.is_for_main_frame
            && pages.peek().is_some()
            && pages.all(|page| rules.judge(page, &host).is_some());
        if !is_blocked {
            return Some(load);
        }
        refuse(load);
        self.send(&Event::Blocked(shorten(host, MAX_HOST)));
        None
    }

    /// Chiede al browser se questa pagina di un sito può partire da qui.
    fn visit(&self, view: Option<&WebView>, load: WebResourceLoad) {
        // Con una pagina che l'ha aperta può scambiare messaggi, che non passano da un motore all'altro.
        let is_free = !self.is_opened || view.is_some_and(|view| script::nova::is_free(view.id()));
        let can_move = is_free && load.request.method == http::Method::GET;
        let address = shorten(load.request.url.to_string(), MAX_ADDRESS);
        let request = self.shared.resources().hold(load);
        if let Some(request) = request {
            self.request.set(Some(request));
            self.send(&Event::Visit {
                request,
                address,
                can_move,
            });
        }
    }

    fn ask(&self, view: Option<&WebView>, load: WebResourceLoad) {
        if load.request.is_for_main_frame && self.is_wanted(load.request.url.as_url()) {
            self.wanted.take();
        }
        // Le pagine del browser le dà lui. Per i siti Servo chiede da sé, con le connessioni del browser, e il resto lo
        // contiene già.
        if !load.request.url.as_str().starts_with(OWN) {
            let is_site = matches!(load.request.url.scheme(), "http" | "https");
            if load.request.is_for_main_frame && is_site {
                self.visit(view, load);
            }
            return;
        }
        let is_page = load.request.is_for_main_frame;
        let request = self.shared.resources().add(load);
        if let Some((number, request)) = request {
            if is_page {
                self.request.set(Some(number));
            }
            self.send(&request);
        }
    }
}

impl ServoDelegate for Page {
    fn load_web_resource(&self, load: WebResourceLoad) {
        self.ask(None, load);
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
    /// Lo schermo di una pagina è grande quanto lei: senza risposta sarebbe di 0 punti, e molti siti si adattano a quello.
    /// Quello vero direbbe ai siti qualcosa in più sul computer.
    fn screen_geometry(&self, view: WebView) -> Option<ScreenGeometry> {
        let size = view.size().to_i32();
        Some(ScreenGeometry {
            size,
            available_size: size,
            window_rect: DeviceIntRect::from_size(size),
        })
    }

    fn notify_cursor_changed(&self, _: WebView, new: PageCursor) {
        self.send(&Event::Cursor(cursor(new)));
    }

    fn notify_input_event_handled(&self, _: WebView, event: InputEventId, _: InputEventResult) {
        self.pasted.borrow_mut().take_if(|(id, _)| *id == event);
    }

    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        if let EmbedderControl::InputMethod(method) = &control
            && method.input_method_type() == InputMethodType::Password
        {
            self.send(&Event::Password);
        }
        let question = self.shared.questions.borrow_mut().add(control);
        if let Some((number, question)) = question {
            self.send(&Event::Ask(number, question));
        }
    }

    fn hide_embedder_control(&self, _: WebView, id: EmbedderControlId) {
        let number = self.shared.questions.borrow_mut().withdraw(id);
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
            nova::set_shown(view.id(), ServoUrl::from_url(address.clone()));
            self.coming.take();
            self.send(&Event::Address {
                address: shorten(address.to_string(), MAX_ADDRESS),
                has_back: current > 0,
                has_forward: current + 1 < entries.len(),
            });
            // Il titolo può essere arrivato prima dell'indirizzo a cui appartiene, e se è uguale al precedente Servo non lo
            // annuncia.
            self.notify_page_title_changed(view.clone(), view.page_title());
            // Una pagina rimasta in memoria è già intera, e Servo non lo dice.
            if self.returning.take() {
                self.send(&Event::Loaded);
            }
        }
    }

    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        if view.url().is_some_and(|address| self.is_wanted(&address)) {
            self.wanted.take();
        }
        match status {
            LoadStatus::Started => {
                // Le azioni sulla pagina di prima non valgono per questa.
                self.acted.take();
                self.returning.take();
                self.send(&Event::Loading);
            }
            LoadStatus::HeadParsed => {}
            // È finita la pagina di prima, non quella che si attende.
            LoadStatus::Complete if view.url().is_some_and(|url| self.is_leaving(&url)) => {}
            LoadStatus::Complete | LoadStatus::Stopped => self.send(&Event::Loaded),
        }
    }

    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.send(&Event::Crashed(shorten(reason, MAX_TEXT)));
    }

    /// Un collegamento o un programma della pagina vuole un'altra scheda.
    fn request_create_new(&self, _: WebView, request: CreateNewWebViewRequest) {
        // Una sola per ogni azione dell'utente. Lasciare cadere la richiesta la rifiuta.
        let acted = self.acted.take();
        if acted.is_none_or(|acted| acted.elapsed() > ACTING) || self.shared.count.get() >= MAX_TABS
        {
            return;
        }
        let tab = self.shared.last.get();
        self.shared.last.set(tab.checked_add(1).unwrap_or(OWN_TABS));
        self.shared.count.set(self.shared.count.get() + 1);
        self.send(&Event::Opened(tab));
        self.shared.opened.borrow_mut().push(Opened {
            page: Rc::new(Self::new(tab, true, self.shared.clone())),
            request,
        });
    }

    /// Solo le notifiche, solo per una pagina cifrata, e solo dopo un'azione dell'utente se il sito non le può già mostrare.
    fn request_permission(&self, view: WebView, request: PermissionRequest) {
        let site = view.url().filter(|address| address.scheme() == "https");
        let site = site.and_then(|address| Some(address.host_str()?.to_owned()));
        let Some(site) =
            site.filter(|_| matches!(request.feature(), PermissionFeature::Notifications))
        else {
            return request.deny();
        };
        if self.shared.trusted.borrow().contains(&site) {
            return request.allow();
        }
        if self
            .acted
            .take()
            .is_none_or(|acted| acted.elapsed() > ACTING)
        {
            return request.deny();
        }
        let number = self.shared.questions.borrow_mut().add_permission(request);
        if let Some(number) = number {
            self.send(&Event::Ask(number, Question::Notifications));
        }
    }

    fn show_notification(&self, _: WebView, notification: Notification) {
        self.send(&Event::Notify {
            title: shorten(notification.title, MAX_TEXT),
            text: shorten(notification.body, MAX_TEXT),
        });
    }

    fn notify_closed(&self, _: WebView) {
        self.send(&Event::Closed);
    }

    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        if is_allowed(&request.url) {
            request.allow();
        } else {
            request.deny();
        }
    }

    fn load_web_resource(&self, view: WebView, load: WebResourceLoad) {
        if load.request.is_for_main_frame {
            let shown = view.url();
            *self.leaving.borrow_mut() = shown.filter(|url| url != load.request.url.as_url());
            *self.coming.borrow_mut() = load.request.url.host_str().map(str::to_owned);
        }
        if let Some(load) = self.block(&view, load) {
            self.ask(Some(&view), load);
        }
    }
}
