//! La finestra con un motore finto, che si comporta anche male.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

mod comune;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;

use comune::{Chosen, Window, safe};
use nova_browser::{
    ADDRESS, ANSWER, ASK_AGAIN, ASK_PASSWORD, BACK, Browser, CANCEL, CHOICE, CLEAR, CONFIRM,
    DISTRUST, FAVORITE, FIND, FIND_PREVIOUS, FORGET, FORGET_PASSWORD, FORGET_PERIOD, FORGET_SITE,
    FORGET_VISIT, FORGET_VISITS, FORWARD, HISTORY, HISTORY_LIST, KEEP_COOKIES, KEEP_HISTORY, KIND,
    LISTED, MODE, MUTE, Motor, NEW_TAB, NOTIFICATIONS, OPEN_ANYWAY, PAGE, PERIOD, PLACE, PROTECT,
    PROTECT_AGAIN, PUT_PASSWORD, PUT_USER, RELOAD, REOPEN, RETRY, RETURN, SAVE, SEARCH, SETTINGS,
    SETTINGS_LIST, SHIELD, SMALLER, STAR, STOP, TAB, TRACE, UNFAVORITE, VISIT, ZOOM,
};
use nova_browser_network::{Reason, Refusal, Report, Server};
use nova_display_protocol::{EventKind, Modifiers};
use nova_engine_client::{
    Answer, Area, Broken, Button, Choice, Command, Cursor, Event, FIRST_TAB, Key, MAX_CLIPBOARD,
    MAX_TABS, OWN_TABS, Point, Question, Site, Size, Step, Traces,
};
use nova_ui::{Application as _, ClipboardRequest};

const SITE: &str = "https://prova.nova.invalid/";
const CONTROL: Modifiers = Modifiers {
    shift: false,
    control: true,
    alt: false,
    system: false,
};
const PLAIN: Modifiers = Modifiers {
    control: false,
    ..CONTROL
};
const ALT: Modifiers = Modifiers { alt: true, ..PLAIN };
/// La barra dei comandi, in punti.
const BAR: f32 = 46.0;

#[derive(Default)]
struct World {
    started: Vec<(Size, Size)>,
    /// Il prossimo avvio non riesce.
    refusal: Option<io::ErrorKind>,
    commands: Vec<Command>,
    events: VecDeque<Result<Event, Broken>>,
    reports: VecDeque<Report>,
    /// Quante volte il browser ha interrotto le connessioni.
    stops: u32,
    /// Colore delle immagini.
    color: [u8; 4],
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<World>>);

impl Motor for Fake {
    fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.0.borrow_mut().commands.push(command);
        Ok(())
    }

    fn next(&mut self) -> Result<Option<Event>, Broken> {
        self.0.borrow_mut().events.pop_front().transpose()
    }

    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        target.clear();
        let color = self.0.borrow().color;
        target.resize(size.length(), 0);
        target.as_chunks_mut::<4>().0.fill(color);
        self.send(Command::Taken)
    }

    fn report(&mut self) -> Option<Report> {
        self.0.borrow_mut().reports.pop_front()
    }

    fn stop(&mut self) {
        self.0.borrow_mut().stops += 1;
    }
}

struct Test {
    fake: Fake,
    window: Window,
}

impl Test {
    /// Il motore è avviato ma non ancora pronto.
    fn new() -> Self {
        Self::with(|browser| browser)
    }

    fn with(prepare: impl FnOnce(Browser) -> Browser) -> Self {
        let fake = Fake::default();
        let other = fake.clone();
        let browser = Browser::new(Box::new(move |size, largest| {
            let mut world = other.0.borrow_mut();
            if let Some(refusal) = world.refusal.take() {
                return Err(refusal.into());
            }
            world.started.push((size, largest));
            Ok(Box::new(other.clone()))
        }));
        let window = Window::with(prepare(browser));
        Self { fake, window }
    }

    /// Mostra la pagina dei moduli.
    fn with_page() -> Self {
        let mut test = Self::new();
        test.tell([Event::Ready]);
        test.window.click(LISTED.item(1));
        test.arrive("moduli.html", "Moduli", false);
        test.commands();
        test
    }

    fn tell(&mut self, events: impl IntoIterator<Item = Event>) {
        let events = events.into_iter().map(Ok);
        self.fake.0.borrow_mut().events.extend(events);
        self.window.settle();
    }

    /// Una pagina di un sito vero.
    fn arrive_site(&mut self, address: &str, has_back: bool) {
        self.tell([
            visit(address.into()),
            Event::Address {
                address: address.into(),
                has_back,
                has_forward: false,
            },
            Event::Title("Esempio".into()),
            Event::Loaded,
        ]);
    }

    fn report(&mut self, report: Report) {
        self.fake.0.borrow_mut().reports.push_back(report);
    }

    fn arrive(&mut self, name: &str, title: &str, has_back: bool) {
        self.fake.0.borrow_mut().color = [200, 100, 50, 7];
        self.tell([
            Event::Address {
                address: format!("{SITE}{name}"),
                has_back,
                has_forward: false,
            },
            Event::Title(title.into()),
            Event::Loaded,
            Event::Image(Size::new(1000, 628).unwrap()),
        ]);
    }

    fn fail(&mut self, broken: Broken) {
        self.fake.0.borrow_mut().events.push_back(Err(broken));
        self.window.settle();
    }

    /// Comandi arrivati al motore dall'ultima volta, senza quelli che accompagnano ogni immagine.
    fn commands(&mut self) -> Vec<Command> {
        let mut commands = std::mem::take(&mut self.fake.0.borrow_mut().commands);
        commands.retain(|command| !matches!(command, Command::Taken | Command::Go(_)));
        commands
    }

    fn request(&mut self, request: u32, is_page: bool, method: &str, address: &str) {
        self.tell([Event::Request {
            request,
            is_page,
            method: method.into(),
            address: address.into(),
            headers: Vec::new(),
        }]);
    }

    fn title(&self) -> String {
        self.window.browser.title().unwrap().into()
    }

    fn started(&self) -> usize {
        self.fake.0.borrow().started.len()
    }
}

#[test]
fn the_start_page_does_not_wait_for_the_engine() {
    let mut test = Test::new();
    assert!(test.window.has("si sta preparando") && test.window.has("Testo e colori"));
    let (_, largest) = test.fake.0.borrow().started[0];
    // Lo spazio non segue lo schermo, che può crescere dopo.
    assert_eq!((largest.width, largest.height), (3840, 2160));
    assert!(test.window.find(BACK).unwrap().disabled);
    assert!(test.window.find(FORWARD).unwrap().disabled);
    assert!(test.window.find(RELOAD).unwrap().disabled);
    // La pagina si apre appena il motore è pronto.
    test.window.click(LISTED.item(0));
    assert!(test.window.has("Preparo il motore"));
    let address = format!("{SITE}testo.html");
    assert!(!test.commands().contains(&Command::Open(address.clone())));
    test.tell([Event::Ready]);
    assert!(test.commands().contains(&Command::Open(address)));
    assert_eq!(test.window.address(), "nova:prova/testo.html");
    test.arrive("testo.html", "Testo e colori", false);
    assert!(!test.window.has("Apro la pagina"));
    assert_eq!(test.title(), "Testo e colori - NOVA Browser");
}

#[test]
fn a_page_is_shown_opaque_and_below_the_bar() {
    let mut test = Test::with_page();
    let page = test.window.find(PAGE).unwrap().bounds;
    assert!(page.y >= BAR && page.x == 0.0 && page.width == 1000.0);
    test.window.view.invalidate();
    test.window.view.draw(&test.window.browser).unwrap();
    let frame = test.window.view.image().unwrap();
    let y = page.y as u32;
    assert_eq!(frame.row(0, y, 1), [200, 100, 50, 255]);
    assert_ne!(frame.row(0, y - 1, 1), [200, 100, 50, 255]);
}

#[test]
fn pointer_keys_and_text_reach_the_page() {
    let mut test = Test::with_page();
    let top = test.window.find(PAGE).unwrap().bounds.y;
    let at = Point { x: 100, y: 30 };
    test.window.click_at(100.0, top + 30.0);
    test.window.write("è");
    test.window.key(0x28, PLAIN);
    // Ctrl+A.
    test.window.key(0x04, CONTROL);
    let letter = Key::Character('è');
    let none = nova_engine_client::Modifiers::default();
    let control = nova_engine_client::Modifiers {
        control: true,
        ..none
    };
    let expected = [
        Command::Move(at),
        Command::Press(Button::Primary, at),
        Command::Release(Button::Primary, at),
        Command::KeyDown(letter, none),
        Command::KeyUp(letter, none),
        Command::KeyDown(Key::Enter, none),
        Command::KeyUp(Key::Enter, none),
        Command::KeyDown(Key::Character('a'), control),
        Command::KeyUp(Key::Character('a'), control),
    ];
    assert_eq!(test.commands(), expected);
    test.tell([Event::Cursor(Cursor::Text)]);
    assert_eq!(test.window.browser.page_cursor(), nova_ui::Cursor::Text);
    // Un tasto tenuto premuto si rilascia quando la finestra perde il focus.
    test.window.send(EventKind::Key {
        code: 0x4f,
        is_pressed: true,
        is_repeated: false,
        modifiers: PLAIN,
        time: std::time::Duration::ZERO,
    });
    test.window.send(EventKind::Focused(false));
    let released = Command::KeyUp(Key::Right, none);
    assert!(test.commands().contains(&released));
}

#[test]
fn the_page_follows_the_window() {
    let mut test = Test::with_page();
    test.window.resize(800, 500, 150);
    let commands = test.commands();
    assert!(commands.contains(&Command::Scale(150)), "{commands:?}");
    let size = commands.iter().rev().find_map(|command| match command {
        Command::Resize(size) => Some(*size),
        _ => None,
    });
    let page = test.window.find(PAGE).unwrap().bounds;
    let expected = Size::new((page.width * 1.5) as u16, (page.height * 1.5) as u16);
    assert_eq!(size, expected);
    // Mai più grande della memoria preparata per le immagini.
    test.window.resize(4096, 2400, 100);
    let largest = Command::Resize(Size::new(3840, 2160).unwrap());
    assert!(test.commands().contains(&largest));
}

#[test]
fn the_page_fills_a_screen_that_grows() {
    let mut test = Test::with_page();
    // In verticale è più alta di quella prevista, ma occupa la stessa memoria.
    for (width, height) in [(1908, 962), (2160, 3840)] {
        test.window.set_screen(width, height);
        test.window.resize(width, height, 100);
        let page = test.window.find(PAGE).unwrap().bounds;
        assert_eq!(page.width as u32, width);
        let size = Size::new(page.width as u16, page.height as u16).unwrap();
        assert!(test.commands().contains(&Command::Resize(size)));
    }
}

/// Una pagina vuole partire.
fn visit(address: String) -> Event {
    Event::Visit {
        request: 900,
        address,
        can_move: true,
    }
}

fn server(host: &str, port: u16) -> Server {
    Server {
        host: host.into(),
        port,
    }
}

#[test]
fn sites_open_and_say_how_they_are_reached() {
    let mut test = Test::with_page();
    test.window.visit("esempio.it");
    assert_eq!(
        test.commands(),
        [Command::Open("https://esempio.it".into())]
    );
    let address = "https://esempio.it/";
    test.tell([visit(address.into())]);
    // Prima che il server lo dimostri non si dice nulla.
    assert!(!test.window.has("Cifrata") && !test.window.has("Non sicura"));
    test.report(Report::Verified(server("esempio.it", 443)));
    test.arrive_site(address, true);
    assert_eq!(test.window.address(), address);
    assert!(test.window.has("Cifrata"));
    // Un altro sito cifrato con cui nessuna connessione è stata verificata.
    test.arrive_site("https://altro.it/", true);
    assert!(!test.window.has("Cifrata") && !test.window.has("Non sicura"));
    test.arrive_site("http://esempio.it/", true);
    assert!(test.window.has("Non sicura") && !test.window.has("Cifrata"));
    // Le parole si cercano, solo con Invio.
    test.commands();
    test.window.key(0x0f, CONTROL);
    test.window.write("che tempo");
    assert_eq!(test.commands(), []);
    test.window.visit("che tempo fa");
    let search = "https://duckduckgo.com/html/?q=che+tempo+fa";
    assert_eq!(test.commands(), [Command::Open(search.into())]);
}

#[test]
fn a_missing_site_says_why_and_can_be_tried_again() {
    let address = "https://banca.it/entra";
    for (reason, title) in [
        (Reason::Forbidden, "non può usare Internet"),
        (Reason::Offline, "non è collegato a Internet"),
        (Reason::Stopped, "La rete si è fermata"),
        (Reason::Unknown, "Questo sito non esiste"),
        (Reason::Silent, "Il sito non risponde"),
        (Reason::Closed, "non accetta la connessione"),
        (Reason::Local, "nella tua rete"),
        (Reason::Unsafe(Refusal::Expired), "è scaduto"),
        (Reason::Unsafe(Refusal::NotYetValid), "l'ora del computer"),
        (Reason::Unsafe(Refusal::OtherName), "di un altro sito"),
        (Reason::Unsafe(Refusal::UnknownAuthority), "Nessuno di cui"),
        (Reason::Unsafe(Refusal::Forged), "non è autentico"),
        (Reason::Unsafe(Refusal::Revoked), "ha revocato"),
        (Reason::Unsafe(Refusal::TooOld), "cifrature vecchie"),
        (Reason::Unsafe(Refusal::Protocol), "non è riuscita"),
    ] {
        let mut test = Test::with_page();
        test.tell([visit(address.into())]);
        // Riguarda un altro sito, da cui arriva solo un'immagine.
        test.report(Report::Failed(server("altro.it", 443), Reason::Unknown));
        test.report(Report::Failed(server("banca.it", 443), reason));
        test.tell([Event::Failed(address.into())]);
        assert!(test.window.has(title), "{reason:?}");
        assert!(test.window.has(&format!("«{address}» non è stato aperto")));
        assert_eq!(test.window.address(), address);
        assert!(!test.window.has("comunque"));
        // Il motore la considera arrivata, con una pagina di errore sua: l'avviso resta.
        test.tell([
            Event::Address {
                address: address.into(),
                has_back: true,
                has_forward: false,
            },
            Event::Title("Errore".into()),
            Event::Loaded,
        ]);
        assert!(test.window.has(title));
        assert_eq!(test.title(), "NOVA Browser");
        test.window.click(RETRY);
        assert_eq!(test.commands(), [Command::Open(address.into())]);
        test.tell([visit(address.into()), Event::Failed(address.into())]);
        assert!(test.window.has("La risposta si è interrotta"));
        test.window.click(RETURN);
        assert_eq!(test.commands(), [Command::Back]);
        // Quella di Servo per gli errori non si vede.
        assert!(test.window.has("Apro la pagina…"));
    }
}

/// Le due notizie vengono da thread diversi del motore.
#[test]
fn a_failure_told_after_the_address_is_explained() {
    let mut test = Test::with_page();
    let address = "https://banca.it/";
    let arrival = |address: &str| Event::Address {
        address: address.into(),
        has_back: true,
        has_forward: false,
    };
    test.tell([visit(address.into())]);
    test.report(Report::Failed(
        server("banca.it", 443),
        Reason::Unsafe(Refusal::Expired),
    ));
    test.tell([arrival(address), Event::Failed(address.into())]);
    assert!(test.window.has("è scaduto"));
    // Di una pagina già lasciata non si parla più.
    test.window.click(RETRY);
    test.tell([
        visit(address.into()),
        arrival(address),
        arrival("https://altro.it/"),
        Event::Failed(address.into()),
    ]);
    assert!(!test.window.has("interrotta"));
}

#[test]
fn a_slow_site_does_not_keep_the_window() {
    let mut test = Test::with_page();
    let address = "https://lento.it/";
    test.tell([visit(address.into())]);
    // Il pulsante che ricarica, durante l'arrivo interrompe.
    test.window.click(RELOAD);
    assert_eq!(test.fake.0.borrow().stops, 1);
    test.tell([Event::Failed(address.into())]);
    assert!(test.window.has("Hai interrotto la pagina"));
    test.window.click(RETRY);
    test.window
        .browser
        .set_longest_visit(std::time::Duration::ZERO);
    test.tell([visit(address.into())]);
    assert!(test.window.has("Il sito non risponde"));
    assert_eq!(test.fake.0.borrow().stops, 2);
    // Il motore è lo stesso: non ha colpa.
    assert_eq!(test.started(), 1);
}

/// Il motore dice da due thread quale pagina chiede e che non è arrivata.
#[test]
fn a_failure_can_arrive_before_its_page() {
    let mut test = Test::with_page();
    let address = "https://perso.it/";
    test.tell([Event::Failed(address.into())]);
    assert!(!test.window.has("La risposta si è interrotta"));
    test.tell([visit(address.into())]);
    assert!(test.window.has("La risposta si è interrotta"));
    // Vale una volta sola.
    test.window.click(RETRY);
    test.tell([visit(address.into())]);
    assert!(!test.window.has("La risposta si è interrotta"));
}

#[test]
fn a_page_arriving_does_not_mix_with_a_new_address() {
    let mut test = Test::with_page();
    // Ctrl+L, e prima delle lettere arriva la pagina.
    test.window.key(0x0f, CONTROL);
    test.arrive_site("https://esempio.it/", true);
    test.window.write("altro.it");
    assert_eq!(test.window.address(), "altro.it");
}

/// Dopo «Torna indietro» il motore può parlare ancora della pagina di prima, mentre l'utente ne chiede un'altra.
#[test]
fn late_news_of_the_old_page_do_not_cancel_the_new_one() {
    let mut test = Test::with_page();
    test.window.visit("esempio.it");
    test.commands();
    test.tell([
        Event::Address {
            address: format!("{SITE}moduli.html"),
            has_back: true,
            has_forward: false,
        },
        Event::Title("Moduli".into()),
        Event::Loaded,
    ]);
    assert_eq!(test.window.address(), "https://esempio.it");
    assert!(test.window.has("Interrompi"));
    // Il motore riparte se la pagina non comincia mai.
    test.window
        .browser
        .set_longest_load(std::time::Duration::ZERO);
    test.window.settle();
    assert!(test.window.has("La pagina si è chiusa"));
}

#[test]
fn a_page_can_be_stopped_before_it_starts() {
    let mut test = Test::with_page();
    let address = "https://lento.it/";
    test.tell([visit(address.into()), Event::Failed(address.into())]);
    test.window.click(RETRY);
    test.window.click(RELOAD);
    assert_eq!(test.fake.0.borrow().stops, 1);
    // Il motore la chiede solo ora, e può aprire altre connessioni.
    test.tell([visit(address.into())]);
    assert_eq!(test.fake.0.borrow().stops, 2);
    test.report(Report::Verified(server("lento.it", 443)));
    test.tell([Event::Loading]);
    assert_eq!(test.fake.0.borrow().stops, 3);
    test.tell([Event::Failed(address.into())]);
    assert!(test.window.has("Hai interrotto la pagina"));
    // La volta dopo si apre.
    test.window.click(RETRY);
    test.tell([visit(address.into()), Event::Failed(address.into())]);
    assert!(test.window.has("La risposta si è interrotta"));
    assert_eq!(test.fake.0.borrow().stops, 3);
}

#[test]
fn the_data_of_the_sites_can_be_forgotten() {
    let mut test = Test::with_page();
    test.report(Report::Verified(server("esempio.it", 443)));
    test.arrive_site("https://esempio.it/", false);
    test.window.click(BACK);
    test.window.click(CLEAR);
    assert!(test.window.has("sono stati cancellati"));
    test.window.click(CONFIRM);
    assert_eq!(test.started(), 2);
    assert!(test.window.find(FORWARD).unwrap().disabled);
    // Il nuovo motore non ha ancora verificato nessuno.
    test.tell([Event::Ready]);
    test.window.visit("esempio.it");
    test.arrive_site("https://esempio.it/", false);
    assert!(!test.window.has("Cifrata"));
}

#[test]
fn own_pages_come_from_the_program() {
    let mut test = Test::with_page();
    test.request(1, false, "GET", &format!("{SITE}stile.css"));
    let commands = test.commands();
    let [
        Command::Respond { status: 200, .. },
        Command::Part(1, part),
        Command::Complete(1),
    ] = &commands[..]
    else {
        panic!("{commands:?}");
    };
    assert!(part.starts_with(b":root"));
    test.request(2, true, "GET", &format!("{SITE}assente.html"));
    assert_eq!(test.commands(), [Command::Refuse(2)]);
    assert!(test.window.has("«nova:prova/assente.html» non è tra"));
}

#[test]
fn history_continues_to_the_start_page() {
    let mut test = Test::with_page();
    test.arrive("testo.html", "Testo e colori", true);
    test.window.key(0x50, ALT);
    assert_eq!(test.commands(), [Command::Back]);
    test.arrive("moduli.html", "Moduli", false);
    test.window.click(BACK);
    assert!(test.window.has("Scrivi in alto l'indirizzo"));
    assert_eq!(test.commands(), []);
    assert_eq!(test.window.address(), "");
    test.window.click(FORWARD);
    assert_eq!(test.window.address(), "nova:prova/moduli.html");
    test.window.key(0x3e, PLAIN);
    assert_eq!(test.commands(), [Command::Reload]);
    // Durante l'arrivo lo stesso pulsante interrompe.
    assert!(
        test.window
            .find(RELOAD)
            .unwrap()
            .name
            .contains("Interrompi")
    );
    test.tell([Event::Loaded]);
    assert!(test.window.find(RELOAD).unwrap().name.contains("Ricarica"));
}

#[test]
fn the_address_bar_belongs_to_the_user() {
    let mut test = Test::with_page();
    test.window.key(0x3f, PLAIN);
    assert!(test.window.find(ADDRESS).unwrap().focused);
    test.window.write("esem");
    test.arrive("testo.html", "Testo e colori", true);
    assert_eq!(test.window.address(), "esem");
    // Esc rinuncia.
    test.window.key(0x29, PLAIN);
    assert_eq!(test.window.address(), "nova:prova/testo.html");
    // Un titolo non può imitare altre righe del browser, né cambiare verso al testo.
    test.tell([Event::Title("Banca\u{202e}\n\n sicura".into())]);
    assert_eq!(test.title(), "Banca sicura - NOVA Browser");
}

/// Con un indirizzo più lungo della barra, il nome del sito resta visibile.
#[test]
fn a_long_address_starts_with_its_site() {
    let mut test = Test::with_page();
    let mut look = |site: &str| {
        let address = format!("https://{site}.test/{}", "a".repeat(400));
        test.arrive_site(&address, false);
        let field = test.window.find(ADDRESS).unwrap().bounds;
        test.window.view.invalidate();
        test.window.view.draw(&test.window.browser).unwrap();
        let frame = test.window.view.image().unwrap().frame().to_vec();
        let row = test.window.size.0 as usize * 4;
        let rows = field.y as usize * row..(field.y + field.height) as usize * row;
        frame[rows].to_vec()
    };
    let first = look("uno");
    assert!(first == look("uno"));
    assert!(first != look("due"));
}

#[test]
fn the_clipboard_opens_only_with_the_keyboard() {
    let mut test = Test::with_page();
    test.window.click(PAGE);
    test.commands();
    test.tell([Event::Copied("rubato".into())]);
    assert_eq!(test.window.browser.take_copied_text(), None);
    test.window.key(0x06, CONTROL);
    assert_eq!(test.commands(), [Command::Copy]);
    test.tell([
        Event::Copied("scelto".into()),
        Event::Copied("altro".into()),
    ]);
    let copied = test.window.browser.take_copied_text();
    assert_eq!(copied.as_deref(), Some("scelto"));
    test.window.key(0x19, CONTROL);
    let request = test.window.view.take_clipboard_request();
    let request = request.or_else(|| test.window.browser.take_clipboard_request());
    assert!(matches!(request, Some(ClipboardRequest::Paste)));
    test.window
        .view
        .paste(&mut test.window.browser, "prima\nseconda");
    assert_eq!(test.commands(), [Command::Paste("prima\nseconda".into())]);
    test.window.key(0x19, CONTROL);
    test.window.view.take_clipboard_request();
    let long = "a".repeat(MAX_CLIPBOARD + 1);
    test.window.view.paste(&mut test.window.browser, &long);
    test.window.settle();
    assert_eq!(test.commands(), []);
    assert!(test.window.has("troppo lungo"));
    test.window.click(CONFIRM);
    assert!(!test.window.has("troppo lungo"));
}

#[test]
fn questions_say_who_asks_and_can_be_stopped() {
    let mut test = Test::with_page();
    let text = |value: &str| Question::Text {
        message: "Nome?".into(),
        value: value.into(),
    };
    test.tell([Event::Ask(1, text("An"))]);
    assert!(test.window.has("La pagina dice:") && test.window.has("«Nome?»"));
    test.window.click(ANSWER);
    test.window.key(0x4d, PLAIN);
    test.window.write("na");
    test.window.click(CONFIRM);
    assert_eq!(
        test.commands(),
        [Command::Answer(1, Answer::Text("Anna".into()))]
    );
    test.tell([Event::Ask(2, Question::Confirm("Sicuro?".into()))]);
    assert!(test.window.find(MUTE).is_none());
    test.window.click(CANCEL);
    assert_eq!(test.commands(), [Command::Answer(2, Answer::Dismiss)]);
    test.tell([Event::Ask(3, Question::Alert("Ancora".into()))]);
    test.window.click(MUTE);
    assert_eq!(test.commands(), [Command::Answer(3, Answer::Dismiss)]);
    test.tell([Event::Ask(4, Question::Alert("Ancora".into()))]);
    assert_eq!(test.commands(), [Command::Answer(4, Answer::Dismiss)]);
    assert!(!test.window.has("La pagina dice:"));
    // Una pagina nuova può chiedere di nuovo.
    test.arrive("testo.html", "Testo e colori", true);
    test.tell([Event::Ask(5, Question::Alert("Ciao".into()))]);
    assert!(test.window.has("«Ciao»"));
    test.tell([Event::Withdraw(5)]);
    assert!(!test.window.has("«Ciao»") && test.commands().is_empty());
}

fn menu(is_multiple: bool, count: usize, y: i16) -> Question {
    let mut choices = vec![Choice {
        label: "Nord".into(),
        is_title: true,
        ..Choice::default()
    }];
    choices.extend((1..count).map(|index| Choice {
        label: format!("Voce {index}"),
        is_selected: index == 2,
        is_disabled: index == 3,
        ..Choice::default()
    }));
    Question::Choice {
        area: Area {
            start: Point { x: 40, y },
            width: 300,
            height: 40,
        },
        is_multiple,
        choices,
    }
}

#[test]
fn menus_open_beside_their_field() {
    let mut test = Test::with_page();
    let top = test.window.find(PAGE).unwrap().bounds.y;
    test.tell([Event::Ask(1, menu(false, 6, 60))]);
    let first = test.window.find(CHOICE.item(1)).unwrap().bounds;
    assert!(first.y > top + 100.0 && first.x >= 40.0 && first.x < 340.0);
    assert!(test.window.find(CHOICE.item(0)).is_none());
    assert!(test.window.find(CHOICE.item(3)).unwrap().disabled);
    test.window.click(CHOICE.item(4));
    assert_eq!(
        test.commands(),
        [Command::Answer(1, Answer::Choices(vec![4]))]
    );
    // In fondo alla pagina si apre verso l'alto, senza mai coprire la barra.
    for (count, y) in [(6, 560), (400, 560), (400, -20), (400, 300)] {
        test.tell([Event::Ask(2, menu(false, count, y))]);
        let nodes = test.window.nodes();
        let menu = nodes.iter().find(|node| node.name == "Scelte della pagina");
        let area = menu.unwrap().bounds;
        assert!(area.y >= top && area.y + area.height <= 680.0, "{area:?}");
        test.window.key(0x29, PLAIN);
        assert_eq!(test.commands(), [Command::Answer(2, Answer::Dismiss)]);
    }
    test.tell([Event::Ask(3, menu(true, 6, 60))]);
    test.window.click(CHOICE.item(1));
    test.window.click(CHOICE.item(2));
    test.window.click(CHOICE.item(5));
    test.window.click(CONFIRM);
    let answer = Command::Answer(3, Answer::Choices(vec![1, 5]));
    assert_eq!(test.commands(), [answer]);
}

#[test]
fn another_engine_replaces_a_broken_one() {
    let mut test = Test::with_page();
    test.tell([Event::Ask(1, Question::Alert("Ciao".into()))]);
    test.fail(Broken::Ended);
    assert!(test.window.has("La pagina si è chiusa") && test.window.has("si è interrotto"));
    assert_eq!(test.started(), 1);
    test.window.click(REOPEN);
    assert_eq!(test.started(), 2);
    test.commands();
    test.tell([Event::Ready]);
    assert_eq!(
        test.commands(),
        [
            shield(0b11, &[]),
            Command::Open(format!("{SITE}moduli.html"))
        ]
    );
    test.arrive("moduli.html", "Moduli", false);
    // Un motore che dice di essere in un posto che non esiste.
    test.tell([Event::Address {
        address: "nova:inizio".into(),
        has_back: false,
        has_forward: false,
    }]);
    assert!(test.window.has("in modo inatteso"));
    // Senza memoria non riparte, ma la pagina iniziale funziona.
    test.fake.0.borrow_mut().refusal = Some(io::ErrorKind::OutOfMemory);
    test.window.click(REOPEN);
    assert!(test.window.has("Non c'è abbastanza memoria"));
    test.window.click(RETURN);
    assert!(test.window.has("Scrivi in alto l'indirizzo"));
    test.window.click(LISTED.item(2));
    assert_eq!(test.started(), 3);
}

#[test]
fn an_engine_lost_at_the_start_does_not_disturb() {
    let mut test = Test::new();
    test.fail(Broken::Silent);
    assert!(test.window.has("Scrivi in alto l'indirizzo"));
    assert_eq!(test.started(), 1);
    test.window.click(LISTED.item(0));
    assert_eq!(test.started(), 2);
}

#[test]
fn a_crashed_page_can_be_opened_again() {
    let mut test = Test::with_page();
    test.tell([Event::Crashed("motivo".into())]);
    assert!(test.window.has("La pagina si è interrotta"));
    test.window.click(REOPEN);
    assert_eq!(test.started(), 1);
    assert_eq!(
        test.commands(),
        [Command::Open(format!("{SITE}moduli.html"))]
    );
}

const T: u16 = 0x17;
const W: u16 = 0x1a;
const TAB_KEY: u16 = 0x2b;
const FIRST_DIGIT: u16 = 0x1e;

fn image() -> Event {
    Event::Image(Size::new(1000, 592).unwrap())
}

#[test]
fn every_tab_has_its_own_page() {
    let mut test = Test::with_page();
    let first = TAB.item(FIRST_TAB);
    assert_eq!(test.window.find(first).unwrap().name, "Moduli");
    test.window.click(NEW_TAB);
    assert_eq!(
        test.commands(),
        [Command::Leave, Command::Show(FIRST_TAB + 1)]
    );
    assert!(test.window.has("Scrivi in alto") && test.title() == "NOVA Browser");
    // Un comando dice prima di quale scheda parla, e solo quando cambia.
    test.window.visit("altro.it");
    assert_eq!(
        test.commands(),
        [
            Command::Tab(FIRST_TAB + 1),
            Command::Open("https://altro.it".into())
        ]
    );
    // Intanto la prima continua a lavorare, senza farsi vedere.
    let (address, title) = (test.window.address(), test.title());
    test.tell([
        Event::Tab(FIRST_TAB),
        Event::Address {
            address: format!("{SITE}testo.html"),
            has_back: true,
            has_forward: false,
        },
        Event::Title("Testo".into()),
        image(),
    ]);
    assert_eq!((test.window.address(), test.title()), (address, title));
    assert!(test.window.has("Apro la pagina"));
    assert_eq!(test.window.find(first).unwrap().name, "Testo");
    test.tell([Event::Tab(FIRST_TAB + 1)]);
    test.arrive_site("https://altro.it/", false);
    test.tell([image()]);
    assert!(!test.window.has("Apro la pagina"));
    test.commands();

    test.window.click(first);
    assert_eq!(test.commands(), [Command::Leave, Command::Show(FIRST_TAB)]);
    assert_eq!(test.title(), "Testo - NOVA Browser");
    assert!(!test.window.has("Apro la pagina"));
    test.window.click(BACK);
    assert_eq!(test.commands(), [Command::Tab(FIRST_TAB), Command::Back]);
}

#[test]
fn tabs_answer_to_the_keyboard() {
    let mut test = Test::with_page();
    test.window.key(T, CONTROL);
    test.window.key(T, CONTROL);
    let shown = |test: &mut Test| {
        let commands = test.commands();
        commands
            .into_iter()
            .rev()
            .find_map(|command| match command {
                Command::Show(tab) => Some(tab - FIRST_TAB),
                _ => None,
            })
    };
    assert_eq!(shown(&mut test), Some(2));
    test.window.key(TAB_KEY, CONTROL);
    assert_eq!(shown(&mut test), Some(0));
    let back = Modifiers {
        shift: true,
        ..CONTROL
    };
    test.window.key(TAB_KEY, back);
    assert_eq!(shown(&mut test), Some(2));
    test.window.key(FIRST_DIGIT + 1, CONTROL);
    assert_eq!(shown(&mut test), Some(1));
    // La nona è l'ultima, e una che non c'è non cambia niente.
    test.window.key(FIRST_DIGIT + 8, CONTROL);
    assert_eq!(shown(&mut test), Some(2));
    test.window.key(FIRST_DIGIT + 5, CONTROL);
    assert_eq!(shown(&mut test), None);
    // Chiusa l'ultima si vede quella accanto; chiuse tutte, una nuova.
    test.window.key(W, CONTROL);
    assert_eq!(
        test.commands(),
        [
            Command::Tab(FIRST_TAB + 2),
            Command::Leave,
            Command::Show(FIRST_TAB + 1),
            Command::Close(FIRST_TAB + 2)
        ]
    );
    test.window.key(W, CONTROL);
    test.window.key(W, CONTROL);
    assert_eq!(test.commands().last(), Some(&Command::Close(FIRST_TAB)));
    assert!(test.window.has("Scrivi in alto") && test.window.has("Nuova scheda"));
    assert_eq!(test.started(), 1);
}

#[test]
fn a_page_can_open_and_close_a_tab() {
    let mut test = Test::with_page();
    test.tell([Event::Opened(OWN_TABS)]);
    assert_eq!(test.commands(), [Command::Leave, Command::Show(OWN_TABS)]);
    assert!(test.window.has("Apro la pagina"));
    test.tell([Event::Tab(OWN_TABS)]);
    test.arrive_site("https://altro.it/", false);
    // Una scheda che non si vede può aprirne un'altra, senza prendere il posto di quella che si guarda.
    test.tell([Event::Tab(FIRST_TAB), Event::Opened(OWN_TABS + 1)]);
    assert_eq!(test.commands(), []);
    test.tell([Event::Tab(OWN_TABS), Event::Closed]);
    assert!(test.window.find(TAB.item(OWN_TABS)).is_none());
    assert_eq!(
        test.commands(),
        [
            Command::Tab(OWN_TABS),
            Command::Leave,
            // Si torna alla pagina che l'aveva aperta.
            Command::Show(FIRST_TAB),
            Command::Close(OWN_TABS)
        ]
    );
    // Ciò che il motore aveva già detto della scheda chiusa non conta, ma le risposte sono attese.
    test.tell([
        Event::Title("Tardi".into()),
        image(),
        Event::Ask(7, Question::Alert("Ci sei?".into())),
    ]);
    test.request(8, false, "GET", "https://altro.it/");
    assert_eq!(
        test.commands(),
        [Command::Answer(7, Answer::Dismiss), Command::Refuse(8)]
    );
    assert_eq!(test.title(), "Moduli - NOVA Browser");
}

#[test]
fn tabs_are_limited() {
    let mut test = Test::with_page();
    for _ in 1..MAX_TABS {
        test.window.key(T, CONTROL);
    }
    // Non ci stanno tutte: si vedono quelle vicine alla scelta, e scegliendo la prima si arriva alle altre.
    assert!(test.window.find(TAB.item(FIRST_TAB)).is_none());
    let last = FIRST_TAB + MAX_TABS as u32 - 1;
    let last = test.window.find(TAB.item(last)).unwrap().bounds;
    let button = test.window.find(NEW_TAB).unwrap().bounds;
    assert!(last.right() <= button.x && button.right() <= 1000.0);
    test.commands();
    test.tell([Event::Tab(FIRST_TAB), Event::Opened(OWN_TABS)]);
    assert_eq!(test.commands(), [Command::Close(OWN_TABS)]);
    test.window.key(FIRST_DIGIT, CONTROL);
    assert!(test.window.find(TAB.item(FIRST_TAB)).is_some());
    test.commands();
    test.window.key(T, CONTROL);
    assert!(test.window.has("troppe schede"));
    assert_eq!(test.commands(), []);
}

#[test]
fn every_tab_survives_a_broken_engine() {
    let mut test = Test::with_page();
    test.tell([Event::Opened(OWN_TABS), Event::Tab(OWN_TABS)]);
    test.arrive_site("https://altro.it/", false);
    test.fail(Broken::Ended);
    assert!(test.window.has("si è interrotto"));
    test.commands();
    test.window.click(REOPEN);
    test.tell([Event::Ready]);
    // Il nuovo motore darà di nuovo gli stessi numeri alle schede aperte dalle pagine.
    assert!(test.window.find(TAB.item(OWN_TABS)).is_none());
    let commands = test.commands();
    let Some(Command::Tab(tab)) = commands.get(commands.len() - 2) else {
        panic!("{commands:?}");
    };
    assert!(*tab < OWN_TABS && commands.contains(&Command::Show(*tab)));
    assert_eq!(
        commands.last(),
        Some(&Command::Open("https://altro.it/".into()))
    );
    // L'altra si riapre quando lo vuole l'utente.
    test.window.click(TAB.item(FIRST_TAB));
    assert!(test.window.has("si è interrotto"));
    test.commands();
    test.window.click(REOPEN);
    assert_eq!(
        test.commands(),
        [
            Command::Tab(FIRST_TAB),
            Command::Open(format!("{SITE}moduli.html"))
        ]
    );
}

/// Un file soltanto di questa prova.
fn own_file(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("nova-browser-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder.join(name)
}

#[test]
fn the_search_engine_can_be_chosen() {
    let file = own_file("ricerca.txt");
    let _ = std::fs::remove_file(&file);
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    test.window.click(SETTINGS);
    assert_eq!(test.window.address(), "nova:impostazioni");
    test.window.click(SEARCH.item(2));
    test.window.visit("che tempo fa");
    assert!(test.commands().contains(&Command::Open(
        "https://www.bing.com/search?q=che+tempo+fa".into()
    )));
    // La scelta resta anche per la prossima volta.
    let mut test = Test::new();
    test.window.keep_choices(&file);
    assert!(test.window.has("cercare con Bing"));
}

#[test]
fn a_page_can_be_kept_among_the_favorites() {
    let file = own_file("preferiti.txt");
    let _ = std::fs::remove_file(&file);
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    // La pagina iniziale non si conserva.
    test.window.key(0x07, CONTROL);
    assert!(!test.window.has("Preferiti"));
    test.window.visit("esempio.test");
    test.arrive_site("https://io:segreta@esempio.test/", false);
    test.window.click(STAR);
    test.window.click(NEW_TAB);
    assert!(test.window.has("Preferiti"));
    test.commands();
    test.window.click(FAVORITE.item(0));
    assert!(
        test.commands()
            .contains(&Command::Open("https://esempio.test/".into()))
    );

    // Resta per la prossima volta, e si toglie dalla pagina iniziale.
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    assert!(test.window.has("Esempio"));
    test.window.click(UNFAVORITE.item(0));
    assert!(!test.window.has("Preferiti"));
    let mut test = Test::new();
    test.window.keep_choices(&file);
    assert!(!test.window.has("Preferiti"));
}

fn offer(number: u32, tab: u32, length: Option<u64>) -> Event {
    Event::Download {
        number,
        tab,
        host: "esempio.test".into(),
        name: "../conto\n.pdf".into(),
        length,
    }
}

#[test]
fn enter_does_not_accept_a_file_that_appears_while_typing() {
    let mut test = Test::with_page();
    test.window.keep_files();
    test.arrive_site("https://esempio.test/", false);
    test.tell([offer(1, FIRST_TAB, None)]);
    test.window.key(0x28, PLAIN);
    assert!(test.commands().contains(&Command::Download(1, false)));
}

#[test]
fn a_file_is_saved_where_the_user_wants() {
    let mut test = Test::with_page();
    let kept = test.window.keep_files();
    test.arrive_site("https://esempio.test/", false);
    test.window.visit("esempio.test/conto");
    test.tell([
        visit("https://esempio.test/conto".into()),
        offer(1, FIRST_TAB, Some(5000)),
    ]);
    // La pagina di prima resta, e il file non si legge ancora.
    assert_eq!(test.window.address(), "https://esempio.test/");
    assert!(test.window.has("Ricarica"));
    assert!(test.window.has("esempio.test vuole darti") && test.window.has("conto .pdf, 5,0 kB"));
    test.window.click(SAVE);
    assert!(test.commands().contains(&Command::Download(1, true)));
    test.tell([Event::Piece(1, vec![1; 2000]), Event::Piece(9, vec![3])]);
    assert!(test.window.has("2,0 kB di 5,0 kB"));
    // Uno alla volta.
    test.tell([offer(2, FIRST_TAB, None)]);
    assert!(test.commands().contains(&Command::Download(2, false)));
    test.window.click(CONFIRM);
    kept.0.borrow_mut().refusal = Some("Rispondi prima a lei.");
    test.tell([Event::Piece(1, vec![2; 3000]), Event::Downloaded(1, true)]);
    assert!(test.window.has("Rispondi prima a lei."));
    test.window.click(PLACE);
    assert!(test.window.has("Scegli dove salvarlo"));
    let content = [vec![1; 2000], vec![2; 3000]].concat();
    let asked = std::mem::take(&mut kept.0.borrow_mut().asked);
    assert_eq!(asked, vec![("conto .pdf".to_owned(), content); 2]);
    kept.0.borrow_mut().answer = Some(Some("mio.pdf".into()));
    test.window.settle();
    assert!(test.window.has("Salvato come «mio.pdf»"));
    test.window.click(STOP);
    assert!(!test.window.has("Salvato"));
    assert!(
        test.commands()
            .iter()
            .all(|command| *command != Command::Download(1, false))
    );
}

/// Il motore può proporre il file mentre parla di un'altra scheda.
#[test]
fn a_file_closes_its_tab_whoever_is_speaking() {
    let mut test = Test::with_page();
    let _kept = test.window.keep_files();
    test.arrive_site("https://esempio.test/", false);
    test.window.click(NEW_TAB);
    let other = FIRST_TAB + 1;
    test.window.click(TAB.item(FIRST_TAB));
    test.tell([
        Event::Tab(FIRST_TAB),
        Event::Opened(OWN_TABS),
        Event::Tab(other),
        offer(1, OWN_TABS, None),
    ]);
    assert!(test.window.find(TAB.item(OWN_TABS)).is_none());
    assert_eq!(test.window.address(), "https://esempio.test/");
    assert!(test.window.has("vuole darti"));
}

#[test]
fn unwanted_files_go_away() {
    let mut test = Test::with_page();
    // Senza chi salva i file, si rifiutano.
    test.tell([offer(1, FIRST_TAB, None)]);
    assert!(test.commands().contains(&Command::Download(1, false)));
    let kept = test.window.keep_files();
    test.tell([offer(2, FIRST_TAB, Some(65 << 20))]);
    assert!(test.commands().contains(&Command::Download(2, false)));
    assert!(test.window.has("supera i 64 MB"));
    test.window.click(CONFIRM);
    // Chi rifiuta non riceve subito la stessa domanda.
    test.tell([offer(3, FIRST_TAB, None)]);
    test.window.click(CANCEL);
    assert!(test.commands().contains(&Command::Download(3, false)));
    test.tell([offer(4, FIRST_TAB, None)]);
    assert!(test.commands().contains(&Command::Download(4, false)));
    assert!(!test.window.has("Scaricare il file?"));

    // Una scheda aperta solo per il file si chiude da sola.
    let kept_again = test.window.keep_files();
    let other = |number| Event::Download {
        number,
        tab: OWN_TABS,
        host: "altro.test".into(),
        name: String::new(),
        length: None,
    };
    test.tell([Event::Opened(OWN_TABS), other(5)]);
    assert!(test.commands().contains(&Command::Close(OWN_TABS)));
    test.window.click(SAVE);
    // Il sito può non dire quanto è lungo, e non smettere mai.
    let piece = vec![0; 64 << 10];
    for _ in 0..=1024 {
        test.tell([Event::Piece(5, piece.clone())]);
    }
    assert!(test.commands().contains(&Command::Download(5, false)));
    assert!(test.window.has("supera i 64 MB"));
    test.window.click(CONFIRM);
    test.tell([other(6)]);
    test.window.click(SAVE);
    test.tell([Event::Downloaded(6, false)]);
    assert!(test.window.has("si è interrotto"));
    test.tell([other(7)]);
    test.window.click(SAVE);
    test.fail(Broken::Ended);
    assert!(test.window.has("Lo scaricamento si è interrotto"));
    assert!(kept.0.borrow().asked.is_empty() && kept_again.0.borrow().asked.is_empty());
}

#[test]
fn the_traces_of_the_sites_can_be_erased() {
    let mut test = Test::with_page();
    test.window.click(SETTINGS);
    // La pagina di prima resta nella sua scheda.
    assert!(test.window.find(TAB.item(FIRST_TAB)).is_some());
    assert!(test.commands().contains(&Command::Sites));
    let site = |name: &str| Site {
        name: name.into(),
        has_cookies: true,
        has_data: false,
    };
    test.tell([Event::Sites(vec![site("uno.it"), site("due.it")])]);
    test.window.reach(SETTINGS_LIST, FORGET);
    test.window.click(TRACE.item(1));
    test.window.click(FORGET);
    let mut traces = Traces {
        cookies: true,
        data: false,
        copies: true,
    };
    assert_eq!(
        test.commands(),
        [Command::Forget(None, traces), Command::Sites]
    );
    assert!(test.window.has("Eliminati"));
    traces = Traces {
        cookies: true,
        data: true,
        copies: false,
    };
    test.window.reach(SETTINGS_LIST, FORGET_SITE.item(1));
    test.window.click(FORGET_SITE.item(1));
    assert_eq!(
        test.commands(),
        [
            Command::Forget(Some("due.it".into()), traces),
            Command::Sites
        ]
    );
    // Le impostazioni si aprono una volta sola.
    test.window.click(TAB.item(FIRST_TAB));
    test.window.visit("nova:impostazioni");
    test.window.key(W, CONTROL);
    assert_eq!(test.title(), "Moduli - NOVA Browser");
}

#[test]
fn cookies_return_after_closing_if_the_user_wants() {
    let folder = std::env::temp_dir().join(format!("nova-finestra-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("cookie");
    let open = || {
        let choices = folder.join("scelte.txt");
        let mut test =
            Test::with(|browser| browser.with_choices(choices).with_cookies(safe(&folder)));
        test.tell([Event::Ready]);
        test
    };
    let cookies = |lasting: &str, passing: &str| Event::Cookies {
        known: 0,
        lasting: lasting.into(),
        passing: passing.into(),
    };
    let restored = |test: &mut Test| -> Vec<_> {
        let commands = test.commands().into_iter();
        commands
            .filter(|command| matches!(command, Command::Restore(_)))
            .collect()
    };
    let mut test = open();
    assert!(test.window.has("Resti nei siti"));
    assert!(restored(&mut test).is_empty());
    test.tell([cookies("a", "b")]);
    // Un altro motore nella stessa finestra li riceve tutti.
    test.window.click(LISTED.item(1));
    test.arrive("moduli.html", "Moduli", false);
    test.fail(Broken::Ended);
    test.window.click(REOPEN);
    test.tell([Event::Ready]);
    let both = ["a", "b"].map(|group| Command::Restore(group.into()));
    assert_eq!(restored(&mut test), both);
    // Un'altra finestra solo quelli con una scadenza.
    let mut test = open();
    assert_eq!(restored(&mut test), both[..1]);
    // Ciò che cambia proprio mentre si chiude.
    let last = [Event::Title("Fine".into()), cookies("ultimi", "")];
    let events = last.map(Ok).into_iter().chain([Err(Broken::Ended)]);
    test.fake.0.borrow_mut().events.extend(events);
    test.window.browser.finish();
    assert!(test.commands().contains(&Command::Finish));
    assert_eq!(restored(&mut open()), [Command::Restore("ultimi".into())]);

    test.window.click(SETTINGS);
    test.window.click(KEEP_COOKIES);
    assert!(!file.exists());
    test.tell([cookies("c", "")]);
    assert!(!file.exists());
    assert!(restored(&mut open()).is_empty());
    test.window.click(KEEP_COOKIES);
    assert!(file.exists());
    test.window.reach(SETTINGS_LIST, FORGET);
    test.window.click(FORGET);
    assert!(!file.exists());
    std::fs::remove_dir_all(folder).unwrap();
    // Senza i segreti dell'utente non si promette niente.
    let mut test = Test::with_page();
    test.window.click(SETTINGS);
    assert!(test.window.has("i tuoi segreti"));
    assert!(test.window.find(KEEP_COOKIES).unwrap().disabled);
}

#[test]
fn visited_pages_can_be_found_and_forgotten() {
    const H: u16 = 0x0b;
    let folder = std::env::temp_dir().join(format!("nova-visite-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("cronologia");
    let open = || {
        let choices = folder.join("scelte.txt");
        let mut test =
            Test::with(|browser| browser.with_choices(choices).with_cookies(safe(&folder)));
        test.tell([Event::Ready]);
        test
    };
    let rows = |test: &mut Test| {
        let rows = (0..).take_while(|index| test.window.find(VISIT.item(*index)).is_some());
        rows.count()
    };
    let mut test = open();
    test.window.click(HISTORY);
    assert_eq!(test.window.address(), "nova:cronologia");
    assert!(test.window.has("Nessuna pagina visitata."));
    for (address, has_back) in [
        ("https://a.test/uno?utm_source=x", false),
        ("https://a.test/due", true),
        ("https://b.test/", true),
    ] {
        test.window.visit(address);
        test.arrive_site(address, has_back);
    }
    // Una pagina che non arriva non è una visita, nemmeno se il motore ne ha già detto l'indirizzo.
    let missing = "https://assente.test/";
    test.window.visit(missing);
    test.arrive_site(missing, true);
    test.report(Report::Failed(server("assente.test", 443), Reason::Unknown));
    test.tell([Event::Failed(missing.into())]);
    test.window.key(H, CONTROL);
    assert_eq!(rows(&mut test), 3);
    assert!(test.window.has("Oggi") && !test.window.has("utm_source"));
    test.window.write("DUE");
    assert_eq!(rows(&mut test), 1);
    test.commands();
    test.window.click(VISIT.item(0));
    assert!(
        test.commands()
            .contains(&Command::Open("https://a.test/due".into()))
    );
    // La chiusura scrive ciò che manca.
    assert!(!file.exists());
    test.fake
        .0
        .borrow_mut()
        .events
        .push_back(Err(Broken::Ended));
    test.window.browser.finish();
    assert!(file.exists());

    let mut test = open();
    test.window.key(H, CONTROL);
    assert_eq!(rows(&mut test), 3);
    test.window.click(FORGET_VISIT.item(0));
    assert_eq!(rows(&mut test), 2);
    test.window.click(FORGET_VISITS.item(1));
    assert_eq!(rows(&mut test), 0);
    // Eliminare vale subito anche sul disco.
    let mut test = open();
    test.window.click(HISTORY);
    assert_eq!(rows(&mut test), 0);
    test.window.visit("https://c.test/");
    test.arrive_site("https://c.test/", false);
    test.window.key(H, CONTROL);
    test.window.reach(HISTORY_LIST, FORGET_PERIOD);
    test.window.click(PERIOD.item(3));
    test.window.click(FORGET_PERIOD);
    assert_eq!(rows(&mut test), 0);
    assert!(!file.exists());

    // Chi non la vuole non ne lascia, e la scelta resta.
    test.window.reach(HISTORY_LIST, KEEP_HISTORY);
    test.window.click(KEEP_HISTORY);
    test.window.visit("https://d.test/");
    test.arrive_site("https://d.test/", false);
    test.window.browser.finish();
    assert!(!file.exists());
    let mut test = open();
    test.window.click(HISTORY);
    assert!(test.window.has("non ricorda le pagine"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_new_engine_receives_what_a_clean_one_prepared() {
    let folder = std::env::temp_dir().join(format!("nova-programmi-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let open = || {
        let mut test = Test::with(|browser| browser.with_cookies(safe(&folder)));
        test.tell([Event::Ready]);
        test
    };
    let received = |test: &mut Test| -> Vec<_> {
        let commands = test.commands().into_iter();
        commands
            .filter(|command| matches!(command, Command::Programs(_)))
            .collect()
    };
    let parts = |text: &str| [Event::Programs(text.into()), Event::Programs(Vec::new())];
    let mut test = open();
    assert!(received(&mut test).is_empty());
    test.tell(parts("primi"));
    // Dopo una pagina il motore può essere stato ingannato: ciò che dà non si conserva.
    test.window.click(LISTED.item(1));
    test.tell(parts("altri"));
    let first = ["primi", ""].map(|text| Command::Programs(text.into()));
    assert_eq!(received(&mut open()), first);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_text_is_found_in_the_page() {
    const F: u16 = 0x09;
    const F3: u16 = 0x3c;
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..PLAIN
    };
    let mut test = Test::with_page();
    test.window.key(F, CONTROL);
    test.commands();
    test.window.write("casa");
    let find = |text: &str, step| Command::Find(text.into(), step);
    assert_eq!(test.commands().last(), Some(&find("casa", Step::Here)));
    test.tell([Event::Found(1, 12)]);
    assert!(test.window.has("1 di 12"));
    // Invio e F3 vanno avanti, con le maiuscole si torna indietro.
    test.window.key(0x28, PLAIN);
    test.window.key(F3, PLAIN);
    test.window.key(F3, SHIFT);
    test.window.click(FIND_PREVIOUS);
    assert_eq!(
        test.commands(),
        [
            find("casa", Step::Next),
            find("casa", Step::Next),
            find("casa", Step::Previous),
            find("casa", Step::Previous),
        ]
    );
    test.tell([Event::Found(0, 0)]);
    assert!(test.window.has("Nessuno"));
    // I risultati di un'altra pagina non valgono più.
    test.arrive("testo.html", "Testo", true);
    assert!(!test.window.has("Nessuno") && test.window.find(FIND).is_some());
    // Il motore non riceve più di quanto accetta.
    test.window.write(&"è".repeat(200));
    let is_short = |command: &Command| match command {
        Command::Find(text, _) => text.len() <= 256,
        _ => true,
    };
    assert!(test.commands().iter().all(is_short));
    test.window.key(0x29, PLAIN);
    assert!(test.window.find(FIND).is_none());
    // Dove non c'è una pagina non si cerca.
    test.window.click(NEW_TAB);
    test.window.key(F, CONTROL);
    assert!(test.window.find(FIND).is_none());
}

#[test]
fn pages_grow_and_shrink() {
    const PLUS: u16 = 0x30;
    const ZERO: u16 = 0x27;
    let mut test = Test::with_page();
    test.window.key(PLUS, CONTROL);
    test.window.key(PLUS, CONTROL);
    assert_eq!(test.commands(), [Command::Zoom(110), Command::Zoom(125)]);
    assert!(test.window.has("125%"));
    // Resta nella scheda, anche con un'altra pagina.
    test.arrive("testo.html", "Testo", true);
    assert!(test.window.has("125%") && test.commands().is_empty());
    test.window.key(ZERO, CONTROL);
    assert_eq!(test.commands(), [Command::Zoom(100)]);
    assert!(test.window.find(ZOOM).is_none());

    // Quello di tutte vale anche per le prossime, quando il motore le ha aperte.
    test.window.key(PLUS, CONTROL);
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, SMALLER);
    test.commands();
    test.window.click(SMALLER);
    assert_eq!(test.commands(), [Command::Zoom(90)]);
    test.window.click(NEW_TAB);
    test.window.visit("esempio.test");
    let is_zoom = |command: &Command| matches!(command, Command::Zoom(_));
    assert!(!test.commands().iter().any(is_zoom));
    test.tell([Event::Tab(FIRST_TAB + 1)]);
    test.arrive_site("https://esempio.test/", false);
    let commands = test.commands();
    assert!(commands.contains(&Command::Zoom(90)), "{commands:?}");
    assert!(test.window.find(ZOOM).is_none());
}

/// Il motore nuovo comincia da una scheda che non c'è più.
#[test]
fn another_engine_works_without_the_first_tab() {
    let mut test = Test::with_page();
    test.window.click(NEW_TAB);
    test.window.click(CLEAR);
    test.window.click(CONFIRM);
    assert!(test.window.find(TAB.item(FIRST_TAB)).is_none());
    test.window.visit("esempio.test");
    let is_preparing = |window: &mut Window| window.has("Preparo il motore delle pagine…");
    assert!(is_preparing(&mut test.window));
    test.tell([Event::Ready]);
    assert!(!is_preparing(&mut test.window));
}

#[test]
fn only_allowed_sites_can_notify() {
    let notify = || Event::Notify {
        title: "Ciao\nda qui".into(),
        text: "Testo".into(),
    };
    let ask = |number| Event::Ask(number, Question::Notifications);
    let mut test = Test::with_page();
    test.window.visit("posta.it");
    test.arrive_site("https://posta.it/", false);
    test.commands();
    test.tell([notify()]);
    assert!(test.window.browser.take_notification().is_none());
    // Chiudere la domanda non è una risposta: il sito la può ripetere.
    test.tell([ask(1)]);
    assert!(test.window.has("«posta.it» le mostrerà"));
    test.window.key(0x29, PLAIN);
    assert_eq!(test.commands(), [Command::Answer(1, Answer::Dismiss)]);
    test.tell([ask(2)]);
    test.window.click(CONFIRM);
    assert_eq!(
        test.commands(),
        [
            Command::Trust(vec!["posta.it".into()]),
            Command::Answer(2, Answer::Confirm)
        ]
    );
    test.tell([notify()]);
    let message = test.window.browser.take_notification().unwrap();
    assert_eq!(message.title.as_str(), "posta.it: Ciao da qui");
    // Un altro sito, a cui l'utente dice di no una volta per tutte, e uno che chiunque può imitare.
    test.window.visit("altro.it");
    test.arrive_site("https://altro.it/", false);
    // Invio, di chi stava scrivendo, non dà un permesso.
    test.tell([ask(3)]);
    test.window.key(0x28, PLAIN);
    test.commands();
    test.tell([ask(4), notify()]);
    assert_eq!(test.commands(), [Command::Answer(4, Answer::Dismiss)]);
    test.window.visit("http://posta.it");
    test.arrive_site("http://posta.it/", false);
    test.commands();
    test.tell([ask(5), notify()]);
    assert_eq!(test.commands(), [Command::Answer(5, Answer::Dismiss)]);
    assert!(test.window.browser.take_notification().is_none());
    // Dalle impostazioni si cambia idea.
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, NOTIFICATIONS.item(1));
    test.window.click(NOTIFICATIONS.item(1));
    test.window.click(ASK_AGAIN.item(0));
    assert_eq!(test.commands().last(), Some(&Command::Trust(Vec::new())));
}

fn shield(kinds: u8, allowed: &[&str]) -> Command {
    Command::Shield {
        kinds,
        allowed: allowed.iter().map(|site| (*site).into()).collect(),
    }
}

#[test]
fn the_shield_tells_what_it_stopped_and_can_be_changed() {
    let file = own_file("scudo.txt");
    let _ = std::fs::remove_file(&file);
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    assert_eq!(test.commands().last(), Some(&shield(0b11, &[])));
    // Sulle pagine del browser non serve.
    test.window.click(LISTED.item(1));
    test.arrive("moduli.html", "Moduli", false);
    assert!(test.window.find(SHIELD).is_none());

    test.window.visit("www.giornale.it");
    test.arrive_site("https://www.giornale.it/", false);
    assert!(test.window.has("Web Shield: Nessuna richiesta fermata"));
    let blocked = |host: &str| Event::Blocked(host.into());
    test.tell([blocked("a.test"), blocked("b.test\n"), blocked("a.test")]);
    assert!(test.window.has("Web Shield: 3 richieste fermate"));
    test.window.click(SHIELD);
    assert!(test.window.has("a.test") && test.window.has("b.test"));
    test.commands();
    test.window.click(PROTECT);
    assert_eq!(
        test.commands(),
        [shield(0b11, &["giornale.it"]), Command::Reload]
    );
    assert!(test.window.has("spento su questo sito"));
    // Un'altra pagina ricomincia da capo, e Esc chiude il riquadro.
    test.window.visit("https://altro.it");
    test.arrive_site("https://altro.it/", false);
    test.tell([blocked("a.test")]);
    assert!(test.window.has("1 richiesta fermata"));
    test.window.click(SHIELD);
    test.window.key(0x29, PLAIN);
    assert!(test.window.find(PROTECT).is_none());

    // Le scelte restano, e valgono da subito.
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    assert_eq!(
        test.commands().last(),
        Some(&shield(0b11, &["giornale.it"]))
    );
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, MODE.item(1));
    test.window.click(MODE.item(1));
    assert_eq!(
        test.commands().last(),
        Some(&shield(0b1111, &["giornale.it"]))
    );
    assert!(test.window.find(KIND.item(0)).is_none());
    test.window.reach(SETTINGS_LIST, MODE.item(2));
    test.window.click(MODE.item(2));
    test.window.reach(SETTINGS_LIST, KIND.item(0));
    test.window.click(KIND.item(0));
    test.window.reach(SETTINGS_LIST, PROTECT_AGAIN.item(0));
    test.window.click(PROTECT_AGAIN.item(0));
    assert_eq!(test.commands().last(), Some(&shield(0b10, &[])));
}

#[test]
fn a_site_that_imitates_another_waits_for_the_user() {
    let file = own_file("nomi.txt");
    let _ = std::fs::remove_file(&file);
    let mut test = Test::with_page();
    test.window.keep_choices(&file);
    test.window.visit("miabanca.it");
    test.arrive_site("https://miabanca.it/", true);
    test.commands();
    // Scritto nella barra: il motore non lo sa nemmeno.
    test.window.visit("rniabanca.it");
    assert!(test.window.has("non è «miabanca.it»"));
    assert_eq!(test.window.address(), "https://rniabanca.it");
    assert_eq!(test.commands(), []);
    test.window.click(RETURN);
    assert_eq!(test.title(), "Esempio - NOVA Browser");
    // Da un collegamento: la richiesta non parte, e la pagina resta.
    let address = "https://paypa1.com/accedi";
    test.tell([visit(address.into())]);
    assert!(test.window.has("non è «paypal.com»"));
    assert_eq!(test.commands(), [Command::Refuse(900)]);
    test.window.click(RETURN);
    assert_eq!(test.commands(), []);
    assert_eq!(test.title(), "Esempio - NOVA Browser");
    // Fermarlo una volta non lo rende conosciuto.
    test.commands();
    test.window.visit(address);
    assert!(test.window.has("non è «paypal.com»"));
    test.window.click(OPEN_ANYWAY);
    assert_eq!(test.commands(), [Command::Open(address.into())]);
    test.arrive_site(address, true);
    assert_eq!(test.title(), "Esempio - NOVA Browser");
    // La scelta resta, finché l'utente non cambia idea.
    let mut test = Test::new();
    test.window.keep_choices(&file);
    test.tell([Event::Ready]);
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, DISTRUST.item(0));
    test.window.click(DISTRUST.item(0));
    test.commands();
    test.window.visit(address);
    assert!(test.window.has("non è «paypal.com»"));
    assert_eq!(test.commands(), []);
}

#[test]
fn a_password_in_the_open_gets_one_warning() {
    let mut test = Test::with_page();
    test.tell([Event::Password]);
    test.window.visit("https://posta.it");
    test.arrive_site("https://posta.it/", true);
    test.tell([Event::Password]);
    assert!(!test.window.has("non è cifrata"));
    test.window.visit("http://posta.it");
    test.arrive_site("http://posta.it/", true);
    test.tell([Event::Password]);
    assert!(test.window.has("non è cifrata"));
    test.window.click(CONFIRM);
    test.tell([Event::Password]);
    assert!(!test.window.has("non è cifrata"));
}

#[test]
fn a_program_that_pretends_to_be_a_document_is_announced() {
    for (name, text) in [
        ("fattura.pdf.exe", Some("finge che sia un documento")),
        ("installa.sh", Some("È un programma")),
        ("fattura.pdf", None),
    ] {
        let mut test = Test::with_page();
        test.window.keep_files();
        test.arrive_site("https://esempio.test/", false);
        test.tell([Event::Download {
            number: 1,
            tab: FIRST_TAB,
            host: "esempio.test".into(),
            name: name.into(),
            length: None,
        }]);
        assert!(test.window.has("vuole darti"));
        for other in ["finge che sia un documento", "È un programma"] {
            assert_eq!(test.window.has(other), text == Some(other), "{name}");
        }
    }
}

/// Un browser che può chiedere una password, sulla pagina di questo sito.
fn asking(address: &str) -> (Test, Chosen) {
    let chosen = Chosen::default();
    let vault = Box::new(chosen.clone());
    let mut test = Test::with(|browser| browser.with_vault(vault));
    test.tell([Event::Ready]);
    test.window.visit(address);
    test.arrive_site(address, false);
    test.commands();
    (test, chosen)
}

#[test]
fn a_password_is_put_only_where_the_user_wants() {
    let (mut test, chosen) = asking("https://utente@posta.example/entra?da=qui");
    test.window.click(ASK_PASSWORD);
    assert_eq!(chosen.0.borrow().asked, ["https://posta.example"]);
    // Una finestra alla volta, e intanto non si mostra nulla.
    assert!(test.window.find(ASK_PASSWORD).unwrap().disabled);
    assert!(test.window.find(PUT_PASSWORD).is_none());
    chosen.answer("mario", "zattera");
    test.window.settle();
    assert!(!test.window.has("zattera") && !test.window.has("mario"));
    assert!(
        test.commands().is_empty(),
        "nulla arriva alla pagina da solo"
    );
    test.window.click(PUT_USER);
    test.window.click(PUT_PASSWORD);
    let expected = ["mario", "zattera"].map(|text| Command::Paste(text.into()));
    assert_eq!(test.commands(), expected);
    // Con la ricerca aperta, e nella finestra più piccola, resta usabile.
    test.window.key(0x09, CONTROL);
    test.window.resize(480, 360, 100);
    test.window.click(FORGET_PASSWORD);
    assert!(test.window.find(PUT_PASSWORD).is_none());
}

#[test]
fn a_password_never_follows_the_page_to_another_site() {
    let address = "https://posta.example/";
    for other in [
        "http://posta.example/",
        "https://posta.example:8443/",
        "https://www.posta.example/",
        "https://truffa.example/posta.example",
    ] {
        let (mut test, chosen) = asking(address);
        test.window.click(ASK_PASSWORD);
        chosen.answer("mario", "zattera");
        test.window.settle();
        assert!(test.window.find(PUT_PASSWORD).is_some());
        test.arrive_site("https://posta.example/altra", true);
        assert!(test.window.find(PUT_PASSWORD).is_some(), "stesso sito");
        test.arrive_site(other, true);
        assert!(test.window.find(PUT_PASSWORD).is_none(), "{other}");
        // Nemmeno se torna indietro.
        test.arrive_site(address, true);
        assert!(test.window.find(PUT_PASSWORD).is_none(), "{other}");

        // Lo stesso se la pagina cambia mentre l'utente sceglie.
        test.window.click(ASK_PASSWORD);
        test.arrive_site(other, true);
        chosen.answer("mario", "zattera");
        test.window.settle();
        test.arrive_site(address, true);
        assert!(test.window.find(PUT_PASSWORD).is_none(), "{other}");
    }
}

#[test]
fn a_password_stays_with_its_tab() {
    let (mut test, chosen) = asking("https://posta.example/");
    test.window.click(ASK_PASSWORD);
    chosen.answer("mario", "");
    test.window.settle();
    assert!(test.window.find(PUT_PASSWORD).unwrap().disabled);
    test.window.click(NEW_TAB);
    assert!(test.window.find(PUT_USER).is_none());
    assert!(test.window.find(ASK_PASSWORD).unwrap().disabled);
    test.window.click(TAB.item(FIRST_TAB));
    assert!(test.window.find(PUT_USER).is_some());
}

#[test]
fn giving_up_on_a_password_leaves_the_page_as_it_was() {
    let (mut test, chosen) = asking("https://posta.example/");
    test.window.click(ASK_PASSWORD);
    chosen.0.borrow_mut().answer = Some(None);
    test.window.settle();
    assert!(test.window.find(PUT_PASSWORD).is_none());
    assert!(!test.window.find(ASK_PASSWORD).unwrap().disabled);
    chosen.0.borrow_mut().refusal = Some("La finestra non si è aperta.");
    test.window.click(ASK_PASSWORD);
    assert!(test.window.has("La finestra non si è aperta."));
    test.window.click(CONFIRM);
    assert!(!test.window.find(ASK_PASSWORD).unwrap().disabled);
    // Le pagine del browser non sono un sito.
    let (mut test, _) = asking("https://posta.example/");
    test.arrive("moduli.html", "Moduli", false);
    assert!(test.window.find(ASK_PASSWORD).unwrap().disabled);
    assert!(Test::with_page().window.find(ASK_PASSWORD).is_none());
}
