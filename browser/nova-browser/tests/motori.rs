//! La finestra con un motore finto per ogni sito.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

mod comune;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use comune::Window;
use nova_browser::{
    BACK, Browser, CANCEL, FORWARD, Motor, NEW_TAB, PERMIT, PERMIT_AGAIN, PERMITS, REOPEN, RETURN,
    SETTINGS, SETTINGS_LIST, TAB, engines_for,
};
use nova_browser_network::Report;
use nova_display_protocol::Modifiers;
use nova_engine_client::{Broken, Command, Event, FIRST_TAB, OWN_TABS, Size};
use nova_ui::Application as _;

#[derive(Default)]
struct Engine {
    commands: Vec<Command>,
    events: VecDeque<Result<Event, Broken>>,
    is_silent: bool,
}

/// Motori avviati finora, compresi quelli chiusi.
#[derive(Clone, Default)]
struct World(Rc<RefCell<Vec<Rc<RefCell<Engine>>>>>);

struct Fake(Rc<RefCell<Engine>>);

impl Drop for Fake {
    fn drop(&mut self) {
        // Come se il motore lo dicesse finendo.
        self.0.borrow_mut().commands.push(Command::Finish);
    }
}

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
        target.resize(size.length(), 90);
        Ok(())
    }

    fn report(&mut self) -> Option<Report> {
        None
    }

    fn stop(&mut self) {}

    fn set_silent(&mut self, is_silent: bool) {
        self.0.borrow_mut().is_silent = is_silent;
    }
}

struct Test {
    world: World,
    window: Window,
}

impl Test {
    fn new(most: usize) -> Self {
        let world = World::default();
        let other = world.clone();
        let browser = Browser::new(Box::new(move |_, _| {
            let engine = Rc::<RefCell<Engine>>::default();
            engine.borrow_mut().events.push_back(Ok(Event::Ready));
            other.0.borrow_mut().push(engine.clone());
            Ok(Box::new(Fake(engine)))
        }));
        let window = Window::with(browser.with_engines(most));
        let mut test = Self { world, window };
        test.window.settle();
        test
    }

    fn count(&self) -> usize {
        self.world.0.borrow().len()
    }

    fn tell(&mut self, engine: usize, events: impl IntoIterator<Item = Event>) {
        let target = self.world.0.borrow()[engine].clone();
        target
            .borrow_mut()
            .events
            .extend(events.into_iter().map(Ok));
        self.window.settle();
    }

    /// Comandi arrivati a un motore dall'ultima volta.
    fn commands(&mut self, engine: usize) -> Vec<Command> {
        let target = self.world.0.borrow()[engine].clone();
        std::mem::take(&mut target.borrow_mut().commands)
    }

    /// La pagina di un sito parte e arriva.
    fn arrive(&mut self, engine: usize, address: &str, has_back: bool) {
        self.tell(
            engine,
            [
                visit(address, true),
                Event::Address {
                    address: address.into(),
                    has_back,
                    has_forward: false,
                },
                Event::Title(format!("Pagina {address}")),
                Event::Image(Size::new(1000, 628).unwrap()),
                Event::Loaded,
            ],
        );
    }

    fn has_opened(&mut self, engine: usize, address: &str) -> bool {
        self.commands(engine)
            .contains(&Command::Open(address.into()))
    }
}

fn visit(address: &str, can_move: bool) -> Event {
    Event::Visit {
        request: 5,
        address: address.into(),
        can_move,
    }
}

fn cookies(known: u32, lines: &[&str]) -> Event {
    Event::Cookies {
        known,
        lasting: lines.concat(),
        passing: String::new(),
    }
}

const SHOP: &str = "https://negozio.it/";
const BANK: &str = "https://banca.it/";
const SHOP_COOKIE: &str = "0 1 1 9 a=1; Path=/; Domain=negozio.it\n";
const BANK_COOKIE: &str = "0 1 1 9 b=2; Path=/; Domain=banca.it\n";

#[test]
fn every_site_has_its_engine() {
    let mut test = Test::new(3);
    assert_eq!(test.count(), 1);
    test.window.visit(SHOP);
    assert!(test.has_opened(0, SHOP));
    test.arrive(0, SHOP, false);
    // Il prossimo sito trova un motore già pronto.
    assert_eq!(test.count(), 2);
    // Un altro server dello stesso sito resta dov'è.
    test.tell(0, [visit("https://www.negozio.it/a", true)]);
    assert_eq!(test.commands(0).last(), Some(&Command::Go(5)));
    test.arrive(0, "https://www.negozio.it/a", true);

    test.window.visit(BANK);
    assert!(test.has_opened(1, BANK));
    let commands = test.commands(0);
    assert!(commands.contains(&Command::Rest) && commands.contains(&Command::Show(u32::MAX)));
    assert!(!commands.contains(&Command::Open(BANK.into())));
    test.arrive(1, BANK, false);
    assert_eq!(test.window.address(), BANK);
    assert_eq!(
        test.window.browser.title(),
        Some("Pagina https://banca.it/ - NOVA Browser")
    );
    // Ciò che dice il motore di prima non cambia quella che si vede.
    test.arrive(0, SHOP, false);
    assert_eq!(test.window.address(), BANK);
    assert!(test.commands(0).contains(&Command::Refuse(5)));
}

#[test]
fn a_link_to_another_site_changes_engine_and_back_returns() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.commands(0);
    test.tell(0, [visit(BANK, true)]);
    assert!(test.commands(0).contains(&Command::Refuse(5)));
    // Per la banca è comunque un collegamento di un altro.
    assert!(test.commands(1).contains(&Command::Follow(BANK.into())));
    test.arrive(1, BANK, false);
    assert_eq!(test.window.address(), BANK);
    assert_eq!(test.count(), 3);

    test.window.click(BACK);
    assert_eq!(test.window.address(), SHOP);
    let commands = test.commands(0);
    assert!(commands.contains(&Command::Show(FIRST_TAB)), "{commands:?}");
    assert!(
        !commands
            .iter()
            .any(|one| matches!(one, Command::Open(_) | Command::Back))
    );
    test.window.click(FORWARD);
    assert_eq!(test.window.address(), BANK);
    assert!(test.window.find(FORWARD).unwrap().disabled);
    // Tornati al negozio da un collegamento, lì c'è ancora la stessa scheda.
    test.commands(0);
    test.tell(1, [visit("https://negozio.it/grazie", true)]);
    let commands = test.commands(0);
    assert!(commands.contains(&Command::Follow("https://negozio.it/grazie".into())));
    assert!(
        !commands
            .iter()
            .any(|one| matches!(one, Command::Tab(tab) if *tab != FIRST_TAB))
    );
    test.arrive(0, "https://negozio.it/grazie", true);
    assert_eq!(test.window.address(), "https://negozio.it/grazie");
}

#[test]
fn cookies_reach_only_the_engines_of_their_site() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    // Un motore ingannato non può scriverne per la banca.
    test.tell(0, [cookies(1, &[SHOP_COOKIE, BANK_COOKIE])]);
    test.commands(0);
    test.window.visit(BANK);
    let given = |commands: &[Command]| -> Vec<(String, String)> {
        let given = commands.iter().filter_map(|command| match command {
            Command::Cookies(site, text) => Some((site.clone(), text.clone())),
            _ => None,
        });
        given.collect()
    };
    let bank = ("banca.it".to_owned(), String::new());
    assert_eq!(given(&test.commands(1)), [bank]);
    test.arrive(1, BANK, false);
    test.tell(1, [cookies(1, &[BANK_COOKIE])]);

    // Un modulo inviato dal negozio alla banca non può cambiare motore: la banca riconosce comunque l'utente.
    test.window.click(BACK);
    test.commands(0);
    test.tell(0, [visit("https://banca.it/paga", false)]);
    let commands = test.commands(0);
    let expected = Command::Cookies("banca.it".into(), BANK_COOKIE.into());
    let place = commands.iter().position(|one| *one == expected).unwrap();
    assert!(commands[place..].contains(&Command::Go(5)));
    // Un elenco partito prima che gli arrivassero non li elimina.
    test.commands(1);
    test.tell(0, [cookies(1, &[SHOP_COOKIE])]);
    assert_eq!(given(&test.commands(1)), []);
    // Quelli cambiati lì arrivano anche al motore della banca, che è aperto.
    let new = BANK_COOKIE.replace("b=2", "b=3");
    test.tell(0, [cookies(2, &[SHOP_COOKIE, &new])]);
    assert_eq!(given(&test.commands(1)), [("banca.it".into(), new)]);
}

#[test]
fn the_oldest_engine_leaves_room_and_its_page_comes_back() {
    let mut test = Test::new(2);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.window.click(NEW_TAB);
    test.window.visit(BANK);
    test.arrive(1, BANK, false);
    test.window.click(NEW_TAB);
    test.commands(0);
    test.window.visit("https://posta.it/");
    // Si chiude quello del negozio, usato meno di recente.
    assert!(test.commands(0).contains(&Command::Finish));
    assert_eq!(test.count(), 3);
    assert!(test.has_opened(2, "https://posta.it/"));
    test.arrive(2, "https://posta.it/", false);
    // La sua scheda ricorda che cosa mostrava, e lo ricarica.
    assert!(test.window.has("Pagina https://negozio.it/"));
    test.window.click(TAB.item(FIRST_TAB));
    assert_eq!(test.count(), 4);
    assert!(test.has_opened(3, SHOP));
    test.arrive(3, SHOP, false);
    assert_eq!(test.window.address(), SHOP);
    // Non è una pagina precedente a sé stessa.
    test.window.click(BACK);
    assert!(test.window.has("Testo e colori"));
}

#[test]
fn a_page_lost_with_its_engine_opens_again_going_back() {
    let mut test = Test::new(2);
    for (engine, address) in [(0, SHOP), (1, BANK), (2, "https://posta.it/")] {
        test.window.visit(address);
        test.arrive(engine, address, false);
    }
    test.window.click(BACK);
    assert_eq!(test.window.address(), BANK);
    test.window.click(BACK);
    assert_eq!(test.window.address(), SHOP);
    assert_eq!(test.count(), 4);
    assert!(test.has_opened(3, SHOP));
    test.arrive(3, SHOP, false);
    assert!(!test.window.find(FORWARD).unwrap().disabled);
}

#[test]
fn only_its_tabs_suffer_when_an_engine_breaks() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.window.click(NEW_TAB);
    test.window.visit(BANK);
    test.arrive(1, BANK, false);
    let broken = test.world.0.borrow()[0].clone();
    broken.borrow_mut().events.push_back(Err(Broken::Ended));
    test.window.settle();
    assert_eq!(test.window.address(), BANK);
    assert!(!test.window.has("si è interrotto"));
    test.window.click(TAB.item(FIRST_TAB));
    assert!(test.window.has("si è interrotto"));
    let count = test.count();
    test.window.click(REOPEN);
    let last = test.count() - 1;
    assert!(last >= count - 1 && test.has_opened(last, SHOP));
}

#[test]
fn a_tab_opened_by_a_page_moves_only_if_it_is_free() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.commands(0);
    // Parla con chi l'ha aperta, come fanno le finestre per entrare con un altro sito.
    test.tell(
        0,
        [
            Event::Opened(OWN_TABS),
            Event::Tab(OWN_TABS),
            visit("https://entra.banca.it/", false),
        ],
    );
    let commands = test.commands(0);
    assert!(commands.contains(&Command::Go(5)) && commands.contains(&Command::Show(OWN_TABS)));
    let address = "https://entra.banca.it/".to_owned();
    test.tell(
        0,
        [Event::Address {
            address,
            has_back: false,
            has_forward: false,
        }],
    );
    assert_eq!(test.window.address(), "https://entra.banca.it/");
    test.tell(0, [Event::Closed]);
    assert_eq!(test.window.address(), SHOP);
    // Un collegamento comune in una scheda nuova.
    test.tell(
        0,
        [
            Event::Tab(FIRST_TAB),
            Event::Opened(OWN_TABS + 1),
            Event::Tab(OWN_TABS + 1),
            visit(BANK, true),
        ],
    );
    assert!(test.commands(0).contains(&Command::Close(OWN_TABS + 1)));
    assert!(test.commands(1).contains(&Command::Follow(BANK.into())));
    test.arrive(1, BANK, false);
    assert_eq!(test.window.address(), BANK);
}

#[test]
fn a_missing_site_leads_back_to_the_other_engine() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.tell(0, [visit(BANK, true)]);
    test.tell(1, [visit(BANK, true), Event::Failed(BANK.into())]);
    assert!(test.window.has("La risposta si è interrotta"));
    test.window.click(RETURN);
    assert_eq!(test.window.address(), SHOP);
    assert!(test.window.find(FORWARD).unwrap().disabled);
}

#[test]
fn a_file_of_another_site_leaves_the_page_with_the_link() {
    let mut test = Test::new(3);
    let kept = test.window.keep_files();
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.tell(0, [visit("https://magazzino.net/a.zip", true)]);
    let tab = FIRST_TAB;
    test.tell(
        1,
        [
            visit("https://magazzino.net/a.zip", true),
            Event::Download {
                number: 1,
                tab,
                host: "magazzino.net".into(),
                name: "a.zip".into(),
                length: Some(3),
            },
        ],
    );
    assert_eq!(test.window.address(), SHOP);
    test.commands(1);
    test.window.click(nova_browser::SAVE);
    assert_eq!(test.commands(1), [Command::Download(1, true)]);
    // Un altro motore non può aggiungervi nulla.
    test.tell(0, [Event::Piece(1, vec![9; 3]), Event::Downloaded(1, true)]);
    test.tell(1, [Event::Piece(1, vec![1; 3]), Event::Downloaded(1, true)]);
    assert_eq!(kept.0.borrow().asked[0].1, [1; 3]);
}

#[test]
fn the_user_can_keep_sites_together() {
    assert_eq!(engines_for(700 << 20), 1);
    assert_eq!(engines_for(5 << 30), 5);
    assert_eq!(engines_for(64 << 30), 5);
    let test = Test::new(1);
    assert_eq!(test.count(), 1);
    let mut test = Test::new(3);
    test.window.click(SETTINGS);
    let list = nova_browser::SETTINGS_LIST;
    test.window.reach(list, nova_browser::ISOLATE);
    test.window.click(nova_browser::ISOLATE);
    assert!(test.window.has("vale dalla prossima apertura"));
    // Un tasto qualsiasi non deve fermarsi in una scheda senza motore.
    test.window.key(0x04, Modifiers::default());
}

#[test]
fn a_tab_opened_only_for_a_file_closes() {
    let mut test = Test::new(3);
    test.window.keep_files();
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    let count = test.window.nodes().len();
    let tab = OWN_TABS;
    test.tell(0, [Event::Opened(tab), Event::Tab(tab), visit(SHOP, true)]);
    let host = "negozio.it".into();
    test.tell(
        0,
        [Event::Download {
            number: 1,
            tab,
            host,
            name: "a.zip".into(),
            length: None,
        }],
    );
    assert!(test.commands(0).contains(&Command::Close(tab)));
    assert_eq!(test.window.address(), SHOP);
    test.window.click(nova_browser::CANCEL);
    assert_eq!(test.window.nodes().len(), count);
}

#[test]
fn a_site_does_only_what_the_user_allows() {
    let mut test = Test::new(3);
    test.window.keep_files();
    let is_silent = |test: &Test, engine: usize| test.world.0.borrow()[engine].borrow().is_silent;
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.window.click(PERMITS);
    for permit in 0..3 {
        test.window.click(PERMIT.item(permit));
    }
    // Senza i segreti dell'utente nessun accesso si ricorda.
    assert!(test.window.find(PERMIT.item(3)).unwrap().disabled);
    test.window.click(CANCEL);
    assert!(is_silent(&test, 0));
    // Una scheda in più e un file: il motore riceve un no, e la pagina resta.
    test.commands(0);
    let offer = Event::Download {
        number: 7,
        tab: FIRST_TAB,
        host: "altrove.it".into(),
        name: "a.zip".into(),
        length: None,
    };
    test.tell(0, [Event::Opened(OWN_TABS), offer.clone()]);
    let commands = test.commands(0);
    assert!(commands.contains(&Command::Close(OWN_TABS)));
    assert!(commands.contains(&Command::Download(7, false)));
    assert!(!test.window.has("vuole darti"));
    assert!(test.window.has("non ammessi 1 scheda e 1 file"));
    assert_eq!(test.window.address(), SHOP);
    // Un altro sito non ha quei limiti.
    test.window.visit(BANK);
    test.arrive(1, BANK, false);
    assert!(!is_silent(&test, 1));
    test.tell(1, [offer]);
    assert!(test.window.has("vuole darti"));
    test.window.click(CANCEL);
    // Un altro server dello stesso sito sì. Dalle impostazioni tornano tutti i permessi.
    test.window.visit("https://www.negozio.it/");
    assert!(is_silent(&test, 0));
    test.window.click(SETTINGS);
    test.window.reach(SETTINGS_LIST, PERMIT_AGAIN.item(0));
    test.window.click(PERMIT_AGAIN.item(0));
    assert!(!is_silent(&test, 0));
}

#[test]
fn a_full_computer_closes_only_the_engines_nobody_uses() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    test.window.visit(BANK);
    test.arrive(1, BANK, false);
    test.window.browser.free_memory();
    assert!(test.commands(0).contains(&Command::Finish));
    assert!(!test.commands(1).contains(&Command::Finish));
    // La pagina di prima si ricarica.
    let count = test.count();
    test.window.click(BACK);
    assert_eq!(test.count(), count + 1);
    test.arrive(count, SHOP, false);
    assert_eq!(test.window.address(), SHOP);
}

#[test]
fn an_engine_is_always_ready_for_the_next_site() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    assert_eq!(test.count(), 2);
    test.window.visit(BANK);
    test.arrive(1, BANK, false);
    assert_eq!(test.count(), 3);
    // I posti sono finiti: si chiude quello che nessuna scheda sta usando, e se ne avvia un altro.
    let third = "https://terzo.it/";
    test.window.visit(third);
    assert_eq!(test.count(), 3);
    test.arrive(2, third, false);
    test.window.settle();
    assert_eq!(test.count(), 4);
    assert!(test.commands(0).contains(&Command::Finish));
    assert!(!test.commands(1).contains(&Command::Finish));
}

#[test]
fn a_site_that_never_arrived_is_not_a_page_to_go_back_to() {
    let mut test = Test::new(3);
    test.window.visit(SHOP);
    test.arrive(0, SHOP, false);
    let lose = |test: &mut Test| {
        test.window.visit(BANK);
        let address = Event::Address {
            address: BANK.into(),
            has_back: false,
            has_forward: false,
        };
        test.tell(1, [visit(BANK, true), Event::Failed(BANK.into()), address]);
        assert!(test.window.has("La risposta si è interrotta"));
    };
    lose(&mut test);
    test.commands(1);
    test.window.visit(SHOP);
    // Il motore ne aveva solo un avviso suo.
    assert!(test.commands(1).contains(&Command::Close(FIRST_TAB)));
    test.arrive(0, SHOP, true);
    lose(&mut test);
    test.window.click(RETURN);
    assert_eq!(test.window.address(), SHOP);
    assert!(!test.window.has("La risposta si è interrotta"));
}
