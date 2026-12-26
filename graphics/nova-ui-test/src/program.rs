//! Un giro per ogni accesso: `mario`, `anna`, il riavvio, di nuovo `anna` e `mario`, poi l'ospite.

use std::cell::Cell;
use std::os::nova::take_service;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use nova_display_client::{Access, Control, Door, Program, SERVICE, Size};
use nova_identity_client::{Error, Identity, Refusal, Reply, Request, Role, Ticket};
use nova_preferences_client::{
    Error as PreferencesError, Owner, Preferences, Refusal as PreferencesRefusal,
    Request as PreferencesRequest,
};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system;
use nova_ui::core::{Action, Layer};
use nova_ui::theme::{Mode, ResolvedTheme};
use nova_ui::{Application, Options};
use nova_ui_test::choices::theme;
use nova_ui_test::settings::Connection;
use nova_ui_test::steps::{DARK, INITIAL, READABLE, SIZE, STEPS, TITLES};
use nova_ui_test::{MINIMUM, Shopping};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Attesa delle finestre.
const LIMIT: Duration = Duration::from_secs(30);
/// Tempo per confrontare lo schermo con l'immagine attesa, che per ogni aspetto è la stessa finché dura.
const PAUSE: Duration = Duration::from_millis(900);

/// Chi conosce solo le precedenti capisce a che punto è la prova.
const MARIO: [&str; 2] = ["cavallo batteria graffetta", "cavallo batteria chiodo"];
const ANNA: [&str; 3] = ["pioggia sul tetto", "sole in terrazza", "vento di mare"];

/// I due temi che si alternano mentre il computer si riavvia.
const ALTERNATING: [&str; 2] = [
    "tema-scuro = cosmic\naspetto = scuro",
    "tema-scuro = deep-blue\naspetto = scuro",
];

fn service(name: &str) -> Channel {
    let handle = take_service(name).and_then(Handle::from_raw);
    Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
}

#[track_caller]
fn accepted(identity: &Identity, request: &Request<'_>) -> (Reply, Option<Identity>) {
    match identity.ask(request, TIMEOUT) {
        Ok(reply) => reply,
        Err(error) => panic!("{request:?}: {error:?}"),
    }
}

fn choices(name: &str) -> &'static str {
    let step = STEPS.iter().find(|(step, _)| *step == name);
    step.map(|(_, text)| *text).unwrap()
}

fn expected(name: &str) -> Preferences {
    Preferences::default().changed(choices(name)).unwrap()
}

pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    let system = service(system::SERVICE);
    let ticket = |request: &Request<'_>| match identity.ask(request, TIMEOUT) {
        Ok((Reply::Ticket(ticket), None)) => Ok(ticket),
        Err(Error::Refused(refusal)) => Err(refusal),
        other => panic!("biglietto atteso, ricevuto {other:?}"),
    };
    let enter = |name, password| ticket(&Request::LogIn { name, password });
    let ticket: Ticket = if accepted(&identity, &Request::Status).0 == Reply::Answer(false) {
        let (name, password) = ("mario", MARIO[0]);
        ticket(&Request::SetUp { name, password }).unwrap()
    } else {
        let result = enter("anna", ANNA[0])
            .or_else(|refusal| match refusal {
                Refusal::Wrong => enter("anna", ANNA[1]),
                refusal => Err(refusal),
            })
            .or_else(|refusal| match refusal {
                Refusal::Wrong => enter("mario", MARIO[0]),
                refusal => Err(refusal),
            });
        match result {
            Ok(ticket) => ticket,
            Err(Refusal::Wrong) => {
                // Al prossimo giro questo indica che è tutto fatto.
                while enter("anna", ANNA[0]) == Err(Refusal::Wrong) {}
                ticket(&Request::LogInAsGuest).unwrap()
            }
            Err(Refusal::Blocked(_)) => {
                println!("Preferenze provate");
                return;
            }
            Err(refusal) => panic!("accesso rifiutato: {refusal:?}"),
        }
    };
    let mut message = Message {
        protocol: system::PROTOCOL,
        kind: system::OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    system.send(&mut message, TIMEOUT).unwrap();
}

/// Le due finestre, ognuna di un programma diverso per il servizio grafico.
struct Desk {
    door: Arc<Door>,
    /// Tema dell'ultima immagine arrivata sullo schermo.
    shown: [Arc<Mutex<Option<ResolvedTheme>>>; 2],
}

impl Desk {
    /// Apre le finestre una alla volta: la seconda ha il focus.
    fn open(preferences: &Preferences) -> Self {
        let door = Arc::new(Door(service(SERVICE)));
        let shown = [Arc::default(), Arc::default()];
        let desk = Self { door, shown };
        for (title, shown) in TITLES.into_iter().zip(&desk.shown) {
            let (door, last) = (Arc::clone(&desk.door), Arc::clone(shown));
            thread::spawn(move || run_window(&door, title, &last));
            wait_for(shown, preferences);
        }
        desk
    }

    /// Attende che entrambe mostrino questo aspetto.
    fn wait(&self, preferences: &Preferences) {
        for shown in &self.shown {
            wait_for(shown, preferences);
        }
    }

    /// Lascia il tempo di confrontare lo schermo.
    fn show(&self, message: &str, preferences: &Preferences) {
        self.wait(preferences);
        println!("{message}");
        thread::sleep(PAUSE);
    }
}

fn wait_for(shown: &Mutex<Option<ResolvedTheme>>, preferences: &Preferences) {
    let (expected, _) = theme(preferences).unwrap();
    let end = Instant::now() + LIMIT;
    loop {
        // Il dock non riguarda le finestre.
        let last = shown.lock().unwrap().map(|theme| ResolvedTheme {
            dock: expected.dock,
            ..theme
        });
        if last == Some(expected) {
            return;
        }
        assert!(Instant::now() < end, "aspetto non arrivato: {last:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// L'applicazione, con una copia dell'ultimo tema ricevuto.
struct Watched {
    app: Shopping,
    last: Rc<Cell<ResolvedTheme>>,
}

impl Application for Watched {
    fn restyled(&mut self, theme: &ResolvedTheme) {
        self.last.set(*theme);
        self.app.restyled(theme);
    }

    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        self.app.layers(theme, width, height)
    }

    fn act(&mut self, action: Action) {
        self.app.act(action);
    }
}

fn run_window(door: &Door, title: &str, shown: &Mutex<Option<ResolvedTheme>>) {
    let size = |(width, height)| Size::new(width, height).unwrap();
    let options = Options {
        title,
        size: size(SIZE),
        minimum: size(MINIMUM),
        portable: true,
    };
    let mut connect = || {
        let control = Control(door.open()?);
        control.share(Access::Windows(Program::new(title)))
    };
    let app = Shopping::new(Box::new(|_| {})).unwrap();
    let last = Rc::new(Cell::new(*app.theme()));
    let mut app = Watched {
        app,
        last: Rc::clone(&last),
    };
    nova_ui::run(&mut connect, &options, &mut app, &mut |_| {
        *shown.lock().unwrap() = Some(last.get());
    })
    .unwrap();
}

pub(crate) fn use_session() {
    let identity = Identity(service("identita"));
    let (Reply::User(user), None) = accepted(&identity, &Request::WhoAmI) else {
        panic!("utente atteso");
    };
    let mut connection = Connection::open().unwrap();
    let start = connection.read().unwrap();
    let desk = Desk::open(&start);
    match user.role {
        Role::Administrator => {
            let request = Request::Administer { password: MARIO[0] };
            let (Reply::Shared, Some(administrator)) = accepted(&identity, &request) else {
                panic!("canale di amministrazione atteso");
            };
            let create = Request::CreateUser {
                name: "anna",
                password: ANNA[0],
                role: Role::Standard,
            };
            match administrator.ask(&create, TIMEOUT) {
                Ok(_) => use_first(&mut connection, &desk),
                Err(Error::Refused(Refusal::Exists)) => {
                    assert_eq!(start, expected(DARK));
                    desk.show("Dopo il riavvio mario ritrova il suo aspetto", &start);
                    accepted(&administrator, &Request::DeleteUser { name: "anna" });
                    change_password(&identity, MARIO[0], MARIO[1]).unwrap();
                }
                other => panic!("risposta inattesa: {other:?}"),
            }
        }
        Role::Standard => match change_password(&identity, ANNA[0], ANNA[1]) {
            Ok(()) => {
                // Il suo file era rovinato.
                assert_eq!(start, Preferences::default());
                desk.show("Anna ha i valori iniziali", &start);
                println!("Salvataggi continui");
                loop {
                    for text in ALTERNATING {
                        connection.change(text);
                    }
                }
            }
            Err(Refusal::Wrong) => {
                let possible =
                    ALTERNATING.map(|text| Preferences::default().changed(text).unwrap());
                assert!(possible.contains(&start), "preferenze a metà: {start:?}");
                println!("Salvataggio interrotto: {}", start.dark_theme.0);
                change_password(&identity, ANNA[1], ANNA[2]).unwrap();
            }
            Err(refusal) => panic!("password rifiutata: {refusal:?}"),
        },
        Role::Guest => {
            assert_eq!(start, Preferences::default());
            desk.show("L'ospite ha i valori iniziali", &start);
            connection.try_change(choices(DARK)).unwrap();
            desk.wait(&expected(DARK));
            println!("Ospite provato");
        }
    }
    // Le finestre appartengono ad altri thread.
    std::process::exit(0);
}

fn change_password(identity: &Identity, old: &str, new: &str) -> Result<(), Refusal> {
    match identity.ask(&Request::ChangePassword { old, new }, TIMEOUT) {
        Ok(_) => Ok(()),
        Err(Error::Refused(refusal)) => Err(refusal),
        other => panic!("risposta inattesa: {other:?}"),
    }
}

/// La prima sessione prova quasi tutto.
fn use_first(connection: &mut Connection, desk: &Desk) {
    assert_eq!(connection.read(), Ok(Preferences::default()));
    desk.show("Aspetto iniziale", &expected(INITIAL));
    connection.try_change(choices(READABLE)).unwrap();
    desk.show("Aspetto leggibile", &expected(READABLE));

    refuse(connection, desk);

    // Le finestre restano com'erano mentre il servizio non c'è, e le preferenze tornano.
    let result = connection.try_change("# guasto");
    assert!(
        matches!(result, Err(PreferencesError::Call(_))),
        "{result:?}"
    );
    desk.show("Servizio interrotto", &expected(READABLE));
    connection.reopen().unwrap();
    assert_eq!(connection.read(), Ok(expected(READABLE)));

    check_schedule(connection, desk);

    // Torna ai valori iniziali per tutto ciò che la prossima scelta non cambia.
    let text = "colore = tema\ncontrasto = normale\ntesto = 100%\nchiaro-dalle = 07:00\nscuro-dalle = 19:00\n";
    connection
        .try_change(&format!("{text}{}", choices(DARK)))
        .unwrap();
    assert_eq!(connection.read(), Ok(expected(DARK)));
    desk.show("Aspetto scuro", &expected(DARK));
}

/// Nessuno può cambiare l'aspetto senza passare dal servizio, che controlla le scelte.
fn refuse(connection: &Connection, desk: &Desk) {
    for text in [
        "tema-chiaro = cosmic",
        "testo = 90%",
        "sfondo = mare",
        "aspetto",
    ] {
        let result = connection.try_change(text);
        let expected = Err(PreferencesError::Refused(PreferencesRefusal::Invalid));
        assert_eq!(result, expected, "{text}");
    }
    // Il canale di una sessione non arriva alle preferenze di altri.
    for request in [
        PreferencesRequest::ReadOf(Owner::User(1001)),
        PreferencesRequest::Share(Owner::User(1001)),
        PreferencesRequest::Begin(Owner::Guest),
        PreferencesRequest::Watch,
        PreferencesRequest::Delete(1001),
    ] {
        let result = connection.settings().perform(&request, TIMEOUT);
        let expected = Err(PreferencesError::Refused(PreferencesRefusal::Denied));
        assert_eq!(result, expected, "{request:?}");
    }
    // Il servizio grafico accetta un aspetto solo da chi avvia il sistema: non dalla sessione né da
    // un'applicazione.
    let text = expected(DARK).to_string();
    let session = Control(desk.door.open().unwrap());
    let program = session.share(Access::Windows(Program::new("Intruso")));
    for channel in [program.unwrap(), session.0] {
        let control = Control(channel);
        control.request_style(&text, TIMEOUT).unwrap();
        assert!(!matches!(control.receive_style(TIMEOUT), Ok(Ok(true))));
    }
    desk.show("Cambiamenti rifiutati", &expected(READABLE));
}

/// L'aspetto automatico segue l'orologio del computer.
fn check_schedule(connection: &Connection, desk: &Desk) {
    let hour = nova_rt::date().unwrap().as_secs() / 3600 % 24;
    let at = |hours: u64| format!("{:02}:00", (hour + hours) % 24);
    for (light, dark, mode) in [(23, 2, Mode::Light), (2, 23, Mode::Dark)] {
        let text = format!(
            "aspetto = automatico\nchiaro-dalle = {}\nscuro-dalle = {}\n",
            at(light),
            at(dark)
        );
        connection.try_change(&text).unwrap();
        let fixed = match mode {
            Mode::Light => "aspetto = chiaro",
            Mode::Dark => "aspetto = scuro",
        };
        desk.wait(&expected(READABLE).changed(fixed).unwrap());
    }
    println!("Aspetto automatico provato");
}
