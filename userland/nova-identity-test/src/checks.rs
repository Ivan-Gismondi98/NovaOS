//! Un giro per ogni utente: `mario`, amministratore, poi `anna`, poi l'ospite.

use std::fs;
use std::io::ErrorKind;
use std::os::nova::take_service;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nova_identity_client::{Error, Identity, Refusal, Reply, Request, Role, Ticket};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system::{OPEN_SESSION, PROTOCOL, SERVICE};
use nova_system_sounds_client::{
    Error as SoundError, Outcome, Preset, Profile, Refusal as SoundRefusal, Reply as SoundReply,
    Request as SoundRequest, SystemSounds,
};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
const MARIO: &str = "cavallo batteria graffetta";
const ANNA: &str = "pioggia sul tetto";
const NEW_ANNA: &str = "sole in terrazza è meglio";
const WRONG: &str = "password sbagliata";

fn service(name: &str) -> Channel {
    let handle = take_service(name).and_then(Handle::from_raw);
    Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
}

#[track_caller]
fn refused(identity: &Identity, request: &Request<'_>, expected: Refusal) {
    let result = identity.ask(request, TIMEOUT);
    match result {
        Err(Error::Refused(refusal)) if refusal == expected => {}
        other => panic!("{request:?}: atteso {expected:?}, ricevuto {other:?}"),
    }
}

#[track_caller]
fn accepted(identity: &Identity, request: &Request<'_>) -> (Reply, Option<Identity>) {
    match identity.ask(request, TIMEOUT) {
        Ok(reply) => reply,
        Err(error) => panic!("{request:?}: {error:?}"),
    }
}

#[track_caller]
fn ticket(identity: &Identity, request: &Request<'_>) -> Ticket {
    match accepted(identity, request) {
        (Reply::Ticket(ticket), None) => ticket,
        other => panic!("biglietto atteso, ricevuto {other:?}"),
    }
}

pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    assert!(
        take_service("identita").is_none(),
        "canale consegnato due volte"
    );
    let system = service(SERVICE);
    assert_eq!(
        fs::read_dir("/dati").map(drop).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    // Il canale di accesso non dà altri diritti.
    for request in [
        Request::ShareLogin,
        Request::OpenGuest,
        Request::Redeem(Ticket([0; 16])),
        Request::WhoAmI,
        Request::Administer { password: MARIO },
        Request::GetUser(0),
    ] {
        refused(&identity, &request, Refusal::Denied);
    }

    let log_in = |name, password| Request::LogIn { name, password };
    let set_up = |name, password| Request::SetUp { name, password };
    let ticket = if accepted(&identity, &Request::Status).0 == Reply::Answer(false) {
        for name in ["", "Mario", "due parole", "ospite", "sistema"] {
            refused(&identity, &set_up(name, MARIO), Refusal::Name);
        }
        for password in ["", "corta", "MARIOMAR"] {
            refused(&identity, &set_up("mariomar", password), Refusal::Password);
        }
        refused(&identity, &log_in("mario", MARIO), Refusal::Wrong);
        println!("Primo utente creato");
        ticket(&identity, &set_up("mario", MARIO))
    } else {
        refused(&identity, &set_up("intruso", MARIO), Refusal::Denied);
        match identity.ask(&log_in("anna", ANNA), TIMEOUT) {
            Ok((Reply::Ticket(ticket), None)) => {
                println!("Accesso con password riuscito");
                ticket
            }
            // La sessione di `anna` ha cambiato la password.
            Err(Error::Refused(Refusal::Wrong)) => {
                accepted(&identity, &log_in("anna", NEW_ANNA));
                compare_times(&identity);
                block(&identity, "anna");
                println!("Tentativi ripetuti bloccati");
                ticket(&identity, &Request::LogInAsGuest)
            }
            Err(Error::Refused(Refusal::Blocked(seconds))) => {
                assert!((1..=30).contains(&seconds), "attesa errata: {seconds}");
                match identity.ask(&log_in("inventato", WRONG), TIMEOUT) {
                    Err(Error::Refused(Refusal::Wrong)) => {
                        // Il blocco di un utente non riguarda gli altri.
                        accepted(&identity, &log_in("mario", MARIO));
                        block(&identity, "inventato");
                        // Un biglietto falso non apre nulla e fa tornare qui.
                        println!("Biglietto falso inviato");
                        Ticket([7; 16])
                    }
                    // Tutto provato: senza un biglietto il sistema si chiude.
                    Err(Error::Refused(Refusal::Blocked(_))) => {
                        println!("Accessi provati");
                        return;
                    }
                    other => panic!("risposta inattesa: {other:?}"),
                }
            }
            other => panic!("risposta inattesa: {other:?}"),
        }
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    system.send(&mut message, TIMEOUT).unwrap();
}

/// Sbaglia la password finché il servizio non rifiuta di controllarla.
fn block(identity: &Identity, name: &str) {
    for _ in 0..8 {
        let request = Request::LogIn {
            name,
            password: WRONG,
        };
        match identity.ask(&request, TIMEOUT) {
            Err(Error::Refused(Refusal::Wrong)) => {}
            Err(Error::Refused(Refusal::Blocked(_))) => return,
            other => panic!("risposta inattesa: {other:?}"),
        }
    }
    panic!("{name} non bloccato");
}

/// Un nome inventato non deve ricevere una risposta più rapida di uno vero.
fn compare_times(identity: &Identity) {
    let time = |name| {
        let start = Instant::now();
        let request = Request::LogIn {
            name,
            password: WRONG,
        };
        refused(identity, &request, Refusal::Wrong);
        start.elapsed()
    };
    let (known, unknown) = (time("mario"), time("assente"));
    assert!(unknown * 3 > known, "{unknown:?} contro {known:?}");
    // Riporta a zero gli errori di `mario`.
    let request = Request::LogIn {
        name: "mario",
        password: MARIO,
    };
    accepted(identity, &request);
}

pub(crate) fn use_session() {
    let identity = Identity(service("identita"));
    let (Reply::User(user), None) = accepted(&identity, &Request::WhoAmI) else {
        panic!("utente atteso");
    };
    // Nessuna cartella di altri, e la propria senza file di altri.
    for path in ["/utenti", "/dati/../utenti", "/identita", "/registro"] {
        let error = fs::read_dir(path).map(drop).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{path}");
    }
    assert_eq!(fs::read_dir("/dati").unwrap().count(), 0, "cartella usata");
    for request in [
        Request::Status,
        Request::OpenGuest,
        Request::ShareLogin,
        Request::GetUser(0),
        Request::DeleteUser { name: "mario" },
    ] {
        refused(&identity, &request, Refusal::Denied);
    }
    match user.role {
        Role::Administrator => {
            assert_eq!((user.id, user.name.as_str()), (1000, "mario"));
            administer(&identity);
            check_sounds();
        }
        Role::Standard => {
            assert_eq!((user.id, user.name.as_str()), (1001, "anna"));
            use_standard(&identity);
            // Le scelte di un altro utente non contano, e un file alterato non impedisce l'accesso.
            check_profile(&sounds(), Preset::Standard);
        }
        Role::Guest => {
            assert_eq!((user.id, user.name.as_str()), (1, "ospite"));
            use_guest(&identity);
            let sounds = sounds();
            check_profile(&sounds, Preset::Standard);
            let select = SoundRequest::SetProfile(Profile::Preset(Preset::Complete));
            sounds.perform(&select, TIMEOUT).unwrap();
            check_profile(&sounds, Preset::Complete);
            let reply = sounds.replace("rete.persa", SMALLEST_WAVE, TIMEOUT);
            assert_eq!(reply, Err(SoundError::Refused(SoundRefusal::Denied)));
        }
    }
    fs::write("/dati/personale.txt", &user.name).unwrap();
    println!("Sessione di {} provata", user.name);
}

fn sounds() -> SystemSounds {
    SystemSounds(service(nova_system_sounds_client::SERVICE))
}

#[track_caller]
fn check_profile(sounds: &SystemSounds, expected: Preset) {
    let mut buffer = [0; nova_system_sounds_client::MAX_LENGTH];
    let reply = sounds.ask(&SoundRequest::Status, &mut buffer, TIMEOUT);
    let (SoundReply::Status { profile, .. }, _) = reply.unwrap() else {
        panic!("stato atteso");
    };
    assert_eq!(profile, Profile::Preset(expected));
}

/// Un solo campione, a 48 kHz, stereo, 16 bit.
const SMALLEST_WAVE: &[u8] =
    b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\
      \x04\0\x10\0data\x04\0\0\0\0\0\0\0";

/// Il computer di questa prova non ha una scheda audio: gli eventi non si sentono, ma si possono segnalare.
fn check_sounds() {
    let sounds = sounds();
    for _ in 0..2 {
        let outcome = sounds.play("notifiche.avviso", TIMEOUT);
        assert_eq!(outcome, Ok(Outcome::Unavailable));
        // Oltre il tempo in cui lo stesso evento non si ripete.
        std::thread::sleep(Duration::from_secs(1));
    }
    let select = SoundRequest::SetProfile(Profile::Preset(Preset::Silent));
    sounds.perform(&select, TIMEOUT).unwrap();
    println!("Suoni senza scheda audio provati");
}

fn administer(session: &Identity) {
    refused(
        session,
        &Request::Administer { password: WRONG },
        Refusal::Wrong,
    );
    let request = Request::Administer { password: MARIO };
    let (Reply::Shared, Some(identity)) = accepted(session, &request) else {
        panic!("canale di amministrazione atteso");
    };
    let create = |name, password, role| Request::CreateUser {
        name,
        password,
        role,
    };
    let standard = Role::Standard;
    let (Reply::User(anna), None) = accepted(&identity, &create("anna", ANNA, standard)) else {
        panic!("utente atteso");
    };
    assert_eq!(anna.id, 1001);
    refused(&identity, &create("anna", ANNA, standard), Refusal::Exists);
    refused(&identity, &create("Luca", ANNA, standard), Refusal::Name);
    refused(
        &identity,
        &create("luca", "corta", standard),
        Refusal::Password,
    );
    refused(&identity, &create("luca", ANNA, Role::Guest), Refusal::Name);
    refused(
        &identity,
        &Request::DeleteUser { name: "mario" },
        Refusal::LastAdministrator,
    );
    let demote = Request::SetRole {
        name: "mario",
        role: standard,
    };
    refused(&identity, &demote, Refusal::LastAdministrator);

    let asks = |expected| {
        let reply = accepted(session, &Request::AsksPassword).0;
        assert_eq!(reply, Reply::Answer(expected));
    };
    asks(true);
    refused(session, &Request::AuthorizeDownload, Refusal::Denied);
    // Dalla sessione non si può cambiare: serve la password.
    refused(session, &Request::SetAsksPassword(false), Refusal::Denied);
    accepted(&identity, &Request::SetAsksPassword(false));
    asks(false);
    ticket(session, &Request::AuthorizeDownload);
    accepted(&identity, &Request::SetAsksPassword(true));
    asks(true);
    refused(session, &Request::AuthorizeDownload, Refusal::Denied);
    accepted(&identity, &Request::SetAsksPassword(false));

    let (group, user) = ("famiglia", "anna");
    let member = |expected| {
        let reply = accepted(&identity, &Request::IsMember { group, user }).0;
        assert_eq!(reply, Reply::Answer(expected));
    };
    accepted(&identity, &Request::CreateGroup { name: group });
    member(false);
    accepted(&identity, &Request::AddMember { group, user });
    member(true);
    refused(
        &identity,
        &Request::AddMember { group, user },
        Refusal::Exists,
    );
    accepted(&identity, &create("temporaneo", ANNA, standard));
    accepted(&identity, &Request::DeleteUser { name: "temporaneo" });

    let mut names = Vec::new();
    for index in 0.. {
        match identity.ask(&Request::GetUser(index), TIMEOUT) {
            Ok((Reply::User(user), _)) => names.push(user.name),
            Err(Error::Refused(Refusal::NotFound)) => break,
            other => panic!("risposta inattesa: {other:?}"),
        }
    }
    assert_eq!(names, ["mario", "anna"]);
    println!("Amministrazione provata");
}

fn use_standard(session: &Identity) {
    refused(
        session,
        &Request::Administer { password: ANNA },
        Refusal::Denied,
    );
    refused(session, &Request::AuthorizeDownload, Refusal::Denied);
    accepted(session, &Request::Verify { password: ANNA });
    let change = |old, new| Request::ChangePassword { old, new };
    refused(session, &change(WRONG, NEW_ANNA), Refusal::Wrong);
    refused(session, &change(ANNA, "corta"), Refusal::Password);
    accepted(session, &change(ANNA, NEW_ANNA));
    refused(session, &Request::Verify { password: ANNA }, Refusal::Wrong);
    accepted(session, &Request::Verify { password: NEW_ANNA });
}

fn use_guest(session: &Identity) {
    for request in [
        Request::AuthorizeDownload,
        Request::Administer { password: "" },
        Request::Verify { password: "" },
        Request::ChangePassword {
            old: "",
            new: NEW_ANNA,
        },
    ] {
        refused(session, &request, Refusal::Denied);
    }
    // Cartelle annidate e molti file, che il sistema deve eliminare per intero.
    let mut path = PathBuf::from("/dati");
    for index in 0..12 {
        path.push(format!("{index}-{}", "x".repeat(70)));
        fs::create_dir(&path).unwrap();
        if index % 5 == 0 {
            fs::write(path.join("file.txt"), "temporaneo").unwrap();
        }
    }
    for index in 0..8 {
        let name = format!("{index}-{}", "y".repeat(200));
        fs::write(Path::new("/dati").join(name), "temporaneo").unwrap();
    }
}
