//! Una sessione per ognuno: `mario`, che crea gli altri utenti, poi `anna` e `luca`. Se `mario` riavvia il computer, la
//! prima sessione dopo il riavvio è ancora sua.

use std::fs::File;
use std::os::nova::take_service;
use std::time::Duration;

use nova_app_client::Applications;
use nova_desktop::{End, Options, State};
use nova_desktop_test::{FAULT, FAULTS, Notes, SIZE};
use nova_display_client::{
    Display, Door, EVENTS_LENGTH, EventKind, Panel, Place, SERVICE, Size, Window, WindowId,
};
use nova_display_protocol::Refusal as DisplayRefusal;
use nova_identity_client::{Error, Identity, Refusal, Reply, Request, Role, Ticket};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system;
use nova_system_sounds_client::SystemSounds;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
const MARIO: &str = "cavallo batteria graffetta";
/// Password di `mario` dopo aver chiesto un riavvio, e nella sessione successiva.
const RESTARTED: [&str; 2] = ["riparto tra poco", "eccomi di nuovo"];
/// Altri utenti. La seconda password indica che la loro sessione è già cominciata.
const OTHERS: [(&str, [&str; 2]); 2] = [
    ("anna", ["pioggia sul tetto", "sole in terrazza"]),
    ("luca", ["vento di mare", "neve sui monti"]),
];

fn service(name: &str) -> Channel {
    let handle = take_service(name).and_then(Handle::from_raw);
    Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
}

pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    let system = service(system::SERVICE);
    let ticket = |request: &Request<'_>| match identity.ask(request, TIMEOUT) {
        Ok((Reply::Ticket(ticket), None)) => Ok(ticket),
        Err(Error::Refused(refusal)) => Err(refusal),
        other => panic!("biglietto atteso, ricevuto {other:?}"),
    };
    let ticket: Ticket = match identity.ask(&Request::Status, TIMEOUT) {
        Ok((Reply::Answer(false), _)) => ticket(&Request::SetUp {
            name: "mario",
            password: MARIO,
        })
        .unwrap(),
        _ => {
            let users = [("mario", RESTARTED)].into_iter().chain(OTHERS);
            let mut next = users.filter_map(|(name, [password, _])| {
                match ticket(&Request::LogIn { name, password }) {
                    Ok(ticket) => Some(ticket),
                    Err(Refusal::Wrong) => None,
                    Err(refusal) => panic!("accesso rifiutato: {refusal:?}"),
                }
            });
            let Some(ticket) = next.next() else {
                println!("Scrivania provata");
                return;
            };
            ticket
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

/// Dopo un'interruzione trova tutto già fatto.
fn prepare(identity: &Identity, name: &str, role: Role) {
    if role == Role::Guest {
        return;
    }
    if role != Role::Administrator {
        let user = OTHERS.iter().find(|(other, _)| *other == name);
        let (_, [old, new]) = user.unwrap();
        identity
            .ask(&Request::ChangePassword { old, new }, TIMEOUT)
            .unwrap();
        return;
    }
    let request = Request::Administer { password: MARIO };
    let administrator = match identity.ask(&request, TIMEOUT) {
        Ok((Reply::Shared, Some(administrator))) => administrator,
        Err(Error::Refused(Refusal::Wrong)) => {
            let [old, new] = RESTARTED;
            identity
                .ask(&Request::ChangePassword { old, new }, TIMEOUT)
                .unwrap();
            return;
        }
        other => panic!("canale di amministrazione atteso, ricevuto {other:?}"),
    };
    for (name, [password, _]) in OTHERS {
        let request = Request::CreateUser {
            name,
            password,
            role: Role::Standard,
        };
        match administrator.ask(&request, TIMEOUT) {
            Ok(_) | Err(Error::Refused(Refusal::Exists)) => {}
            Err(error) => panic!("{name} non creato: {error:?}"),
        }
    }
}

/// Si interrompe più volte di seguito quando una finestra ha il titolo convenuto.
fn fail(state: &State) {
    let is_reached = |window: &nova_display_client::OpenWindow| window.title.as_str() == FAULT;
    if state.windows().iter().any(is_reached)
        && let Some(number) =
            (1..=FAULTS).find(|number| File::create_new(format!("/dati/guasto-{number}")).is_ok())
    {
        panic!("guasto numero {number} chiesto dalla prova");
    }
}

/// Restituisce il codice con cui finire.
pub(crate) fn show_desktop() -> u32 {
    let identity = Identity(service("identita"));
    let Ok((Reply::User(user), None)) = identity.ask(&Request::WhoAmI, TIMEOUT) else {
        panic!("utente atteso");
    };
    prepare(&identity, &user.name, user.role);
    let applications = Applications::new(service(nova_app_client::SERVICE));
    let options = Options {
        user: &user.name,
        can_lock: user.role != Role::Guest,
        portable: true,
        sounds: take_service(nova_system_sounds_client::SERVICE)
            .and_then(Handle::from_raw)
            .map(|handle| SystemSounds(Channel(handle))),
        vpn: take_service(nova_vpn_client::SERVICE)
            .and_then(Handle::from_raw)
            .map(|handle| nova_vpn_client::Door(Channel(handle))),
        wifi: take_service(nova_wifi_client::SERVICE)
            .and_then(Handle::from_raw)
            .map(|handle| nova_wifi_client::Door(Channel(handle))),
        cards: take_service(nova_device_access_client::SERVICE)
            .and_then(Handle::from_raw)
            .map(|handle| nova_device_access_client::Cards(Channel(handle))),
        search: take_service(nova_update_search_control::SERVICE)
            .and_then(Handle::from_raw)
            .map(|handle| nova_update_search_control::Search(Channel(handle))),
        changed: &mut fail,
    };
    println!("Scrivania di {}", user.name);
    let preferences = nova_preferences_client::Door(service(nova_preferences_client::SERVICE));
    let door = Door(service(SERVICE));
    let end = nova_desktop::run(door, applications, Some(preferences), options).unwrap();
    if end == End::Restart {
        let request = Request::ChangePassword {
            old: MARIO,
            new: RESTARTED[0],
        };
        identity.ask(&request, TIMEOUT).unwrap();
    }
    end.code()
}

/// Solo un pacchetto che lo dichiara può avviare un motore isolato. Il traduttore c'è quando l'applicazione sta accanto a
/// NOVA Browser.
fn check_no_engine() {
    let translator = "/programmi/compatibilita/linux";
    assert!(!std::path::Path::new(translator).exists());
    std::process::Command::new(translator).spawn().unwrap_err();
    println!("Motore isolato rifiutato a un'applicazione");
}

/// Un'applicazione non può mettersi sopra a tutte le finestre.
fn check_refusal(display: &Display) {
    let size = Size::new(200, 100).unwrap();
    let panel = Panel {
        place: Place::Top,
        border: 0,
        gap: 0,
        radius: 0,
    };
    Window::open_panel(display, WindowId(1), panel, size).unwrap();
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        let events = display.receive(&mut buffer, TIMEOUT).unwrap();
        for event in events {
            match event.kind {
                EventKind::Refused(refusal) => {
                    assert_eq!(refusal, DisplayRefusal::Forbidden);
                    println!("Superficie fissa rifiutata a un'applicazione");
                    return;
                }
                EventKind::Configured(_) => panic!("superficie concessa"),
                _ => {}
            }
        }
    }
}

pub(crate) fn run_application() {
    let door = Door(service(SERVICE));
    check_refusal(&Display(door.open().unwrap()));
    check_no_engine();
    let size = Size::new(SIZE.0, SIZE.1).unwrap();
    let options = nova_ui::Options {
        title: "Appunti",
        size,
        minimum: size,
        portable: true,
    };
    nova_ui::run(
        &mut || door.open(),
        &options,
        &mut Notes::default(),
        &mut |_| {},
    )
    .unwrap();
}
