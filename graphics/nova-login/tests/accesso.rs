//! Usa la schermata come una persona, con un servizio delle identità finto.

#![allow(clippy::unwrap_used, reason = "un errore deve interrompere la prova")]

use std::cell::RefCell;
use std::rc::Rc;
use std::thread::sleep;
use std::time::Duration;

use nova_display_protocol::{Configuration, EventKind, KeyboardLayout, Scale, Size};
use nova_login::{
    AGAIN, Accounts, BACK, CHANGE, ENTER, End, GUEST, KEYBOARD, Login, NAME, NEW, PASSWORD,
    Purpose, Refusal, Request,
};
use nova_ui::core::{Action, EditCommand, WidgetId};
use nova_ui::{Application, View};

#[derive(Default)]
struct World {
    asked: Vec<String>,
    answer: Option<Result<(), Refusal>>,
    end: Option<End>,
}

struct Fake(Rc<RefCell<World>>);

impl Accounts for Fake {
    fn ask(&mut self, request: Request<'_>) {
        self.0.borrow_mut().asked.push(match request {
            Request::SetUp { name, password } => format!("crea {name} {password}"),
            Request::LogIn { name, password } => format!("entra {name} {password}"),
            Request::Guest => "ospite".into(),
            Request::OpenData { phrase } => format!("apri {phrase}"),
            Request::ChangePhrase { current, new } => format!("cambia {current} in {new}"),
        });
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.0.borrow_mut().answer.take()
    }

    fn end(&mut self, end: End) {
        self.0.borrow_mut().end = Some(end);
    }
}

fn start(purpose: Purpose) -> (Login, Rc<RefCell<World>>) {
    let world = Rc::new(RefCell::new(World::default()));
    let login = Login::new(Box::new(Fake(Rc::clone(&world))), purpose);
    (login, world)
}

fn write(login: &mut Login, field: WidgetId, text: &str) {
    for letter in text.chars() {
        login.act(Action::Edit(field, EditCommand::Insert(letter)));
    }
}

fn answer(login: &mut Login, world: &RefCell<World>, answer: Result<(), Refusal>) {
    world.borrow_mut().answer = Some(answer);
    assert!(login.work());
}

fn focus(login: &Login) -> WidgetId {
    login.wanted_focus().unwrap().1
}

/// Nome e contenuto di ogni componente, come li riceve un lettore dello schermo.
fn read(login: &mut Login) -> String {
    let mut view = View::clear(true).unwrap();
    let window = Configuration {
        number: 1,
        size: Size::new(600, 600).unwrap(),
        scale: Scale::NORMAL,
    };
    view.handle(login, EventKind::Configured(window));
    let nodes = view.semantics(login);
    nodes.iter().map(|node| format!("{node:?}\n")).collect()
}

#[test]
fn the_first_user_repeats_the_password() {
    let (mut login, world) = start(Purpose::SetUp);
    write(&mut login, NAME, "mario");
    login.act(Action::Submit(NAME));
    assert_eq!(focus(&login), PASSWORD);
    write(&mut login, PASSWORD, "graffetta");
    login.act(Action::Submit(PASSWORD));
    assert_eq!(focus(&login), AGAIN);
    write(&mut login, AGAIN, "graffett");
    login.act(Action::Submit(AGAIN));
    assert!(read(&mut login).contains("Le due password sono diverse"));
    assert!(world.borrow().asked.is_empty());
    write(&mut login, AGAIN, "a");
    login.act(Action::Submit(AGAIN));
    assert_eq!(world.borrow().asked, ["crea mario graffetta"]);
    answer(&mut login, &world, Ok(()));
    assert!(login.is_done());
}

#[test]
fn a_password_is_never_shown_or_read_aloud() {
    let (mut login, _) = start(Purpose::Unlock("anna".into()));
    write(&mut login, PASSWORD, "pioggia");
    let text = read(&mut login);
    assert!(!text.contains("pioggia"), "{text}");
    assert!(text.contains("anna"));
    assert!(text.contains("•••••••"), "{text}");
}

#[test]
fn only_the_owner_can_unlock_and_nothing_else_is_offered() {
    let (mut login, world) = start(Purpose::Unlock("anna".into()));
    let text = read(&mut login);
    for hidden in ["Ospite", "Riavvia", "Spegni", "Nome"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    write(&mut login, PASSWORD, "sbagliata");
    login.act(Action::Activate(ENTER));
    // Mentre si attende la risposta non parte un'altra richiesta.
    login.act(Action::Activate(ENTER));
    assert_eq!(world.borrow().asked, ["entra anna sbagliata"]);
    answer(&mut login, &world, Err(Refusal::Wrong));
    let text = read(&mut login);
    assert!(text.contains("Password errata"), "{text}");
    assert!(!text.contains('•'), "{text}");
    assert!(!login.is_done());
}

#[test]
fn the_keyboard_layout_is_shown_and_changed() {
    let (mut login, _) = start(Purpose::Unlock("anna".into()));
    // Finché non si sa quale sia, non se ne mostra una a caso.
    assert!(!read(&mut login).contains("Tastiera"));
    login.keyboard_changed(KeyboardLayout::Italian);
    write(&mut login, PASSWORD, "piog");
    login.act(Action::Activate(KEYBOARD));
    assert!(login.take_keyboard_request() && !login.take_keyboard_request());
    // Si continua a scrivere da dove si era.
    assert_eq!(focus(&login), PASSWORD);
    login.keyboard_changed(KeyboardLayout::American);
    let text = read(&mut login);
    assert!(text.contains("Tastiera: Americana"), "{text}");
    assert!(text.contains("••••"), "{text}");
}

#[test]
fn after_too_many_attempts_one_waits() {
    let (mut login, world) = start(Purpose::LogIn);
    write(&mut login, NAME, "anna");
    write(&mut login, PASSWORD, "sbagliata");
    login.act(Action::Submit(PASSWORD));
    answer(&mut login, &world, Err(Refusal::Blocked(1)));
    assert!(read(&mut login).contains("Riprova tra 1 secondo"));
    write(&mut login, PASSWORD, "pioggia");
    login.act(Action::Submit(PASSWORD));
    assert_eq!(world.borrow().asked.len(), 1);
    sleep(Duration::from_millis(1100));
    assert!(login.work());
    login.act(Action::Submit(PASSWORD));
    assert_eq!(world.borrow().asked[1], "entra anna pioggia");
}

#[test]
fn a_guest_enters_without_a_password() {
    let (mut login, world) = start(Purpose::LogIn);
    login.act(Action::Activate(GUEST));
    assert_eq!(world.borrow().asked, ["ospite"]);
    answer(&mut login, &world, Err(Refusal::Unavailable));
    assert!(read(&mut login).contains("Riprova"));
}

#[test]
fn an_empty_field_is_not_sent() {
    let (mut login, world) = start(Purpose::LogIn);
    login.act(Action::Activate(ENTER));
    assert!(read(&mut login).contains("Scrivi il nome"));
    write(&mut login, NAME, "anna");
    login.act(Action::Activate(ENTER));
    assert!(read(&mut login).contains("Scrivi la password"));
    assert!(world.borrow().asked.is_empty());
}

#[test]
fn encrypted_data_needs_only_the_phrase() {
    let (mut login, world) = start(Purpose::OpenData);
    assert_eq!(focus(&login), PASSWORD);
    let text = read(&mut login);
    for hidden in ["Ospite", "Nome", "Password"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    assert!(text.contains("chiave di recupero") && text.contains("Spegni"));
    login.act(Action::Submit(PASSWORD));
    assert!(read(&mut login).contains("Scrivi la frase"));
    write(&mut login, PASSWORD, "tre gatti");
    login.act(Action::Submit(PASSWORD));
    answer(&mut login, &world, Err(Refusal::Phrase));
    assert!(read(&mut login).contains("Frase errata"));
    write(&mut login, PASSWORD, "quattro gatti");
    login.act(Action::Activate(ENTER));
    assert_eq!(
        world.borrow().asked,
        ["apri tre gatti", "apri quattro gatti"]
    );
    answer(&mut login, &world, Ok(()));
    assert!(login.is_done());
}

#[test]
fn the_phrase_changes_before_opening_the_data() {
    let (mut login, world) = start(Purpose::OpenData);
    login.act(Action::Activate(CHANGE));
    write(&mut login, PASSWORD, "otto gatti");
    login.act(Action::Submit(PASSWORD));
    assert_eq!(focus(&login), NEW);
    write(&mut login, NEW, "nove cani");
    login.act(Action::Submit(NEW));
    assert_eq!(focus(&login), AGAIN);
    login.act(Action::Activate(ENTER));
    assert!(read(&mut login).contains("Servono almeno 12 caratteri"));
    write(&mut login, NEW, " al sole");
    write(&mut login, AGAIN, "nove cani");
    login.act(Action::Submit(AGAIN));
    assert!(read(&mut login).contains("Le due frasi sono diverse"));
    assert!(world.borrow().asked.is_empty());
    write(&mut login, AGAIN, " al sole");
    login.act(Action::Submit(AGAIN));
    assert_eq!(
        world.borrow().asked,
        ["cambia otto gatti in nove cani al sole"]
    );
    // La frase attuale era sbagliata: quella nuova non va riscritta.
    answer(&mut login, &world, Err(Refusal::Phrase));
    assert_eq!(focus(&login), PASSWORD);
    write(&mut login, PASSWORD, "sette gatti");
    login.act(Action::Submit(PASSWORD));
    let last = world.borrow().asked.last().cloned();
    assert_eq!(
        last.as_deref(),
        Some("cambia sette gatti in nove cani al sole")
    );
    answer(&mut login, &world, Ok(()));
    assert!(login.is_done());
}

#[test]
fn who_changes_idea_opens_the_data_as_before() {
    let (mut login, world) = start(Purpose::OpenData);
    login.act(Action::Activate(CHANGE));
    write(&mut login, PASSWORD, "una");
    login.act(Action::Activate(BACK));
    assert!(!read(&mut login).contains("Frase nuova"));
    write(&mut login, PASSWORD, "otto gatti");
    login.act(Action::Submit(PASSWORD));
    assert_eq!(world.borrow().asked, ["apri otto gatti"]);
    // Chi deve solo entrare non può cambiare nulla.
    let (mut login, _) = start(Purpose::LogIn);
    login.act(Action::Activate(CHANGE));
    assert!(!read(&mut login).contains("Frase"));
}
