//! Scrivania che avvia le applicazioni preparate da `tools/nova-dev`, `volume.rs`, e il programma di
//! queste ultime.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::nova::take_service;
use std::path::Path;
use std::time::Duration;
use std::{fs, process, thread};

use nova_app_client::{
    Applications, Ended, Error, Outcome, Refusal, Reply, Request, SERVICE, Volume,
};
use nova_app_manifest::Platform;
use nova_identity_client::Identity;
use nova_package_client::Packages;
use nova_permissions::{Evaluation, Resource, Resources};
use nova_rt::ipc::{Channel, Handle, wait};

use crate::session::{TIMEOUT, administer, install, service};

/// Applicazioni create con il kit.
const COUNTER: &str = "contatore";
const RECORDER: &str = "registratore";
const COLORS: &str = "colori";
const WORDS: &str = "conta-parole";
const TEXT: &str = "parole";
const QUESTIONS: &str = "domande";
/// Applicazione che usa la rete.
const CONNECTED: &str = "collegata";
/// Applicazione che mostra testi cinesi, giapponesi e coreani.
const WRITINGS: &str = "scritture";
/// Codice con cui finisce l'applicazione `breve`.
const CODE: i32 = 3;

/// Applicazione installata: che cosa fare lo dice uno dei suoi file.
pub(crate) fn run_application() {
    let task = fs::read_to_string("/applicazione/risorse/compito").unwrap();
    println!("Applicazione avviata: {task}");
    if task == "collegarsi" {
        connect();
        process::exit(CODE);
    }
    if let "caratteri" | "conservare" = &*task {
        crate::fonts::run_reader(task == "conservare");
    }
    if task == "attendere" {
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }
    let engine = fs::read_to_string("/richieste/motore/risorse/compito").unwrap();
    assert_eq!(engine, "servire");
    fs::write("/richieste/motore/risorse/compito", "").unwrap_err();
    fs::write("/documenti/lettera.txt", "").unwrap_err();
    assert_eq!(fs::read_dir("/documenti").unwrap().count(), 0);
    process::exit(CODE);
}

/// Usa la rete. La prima volta poi interrompe il servizio, che si guasta quando gli si chiede l'indirizzo di questo nome.
/// Il computer è quello di `network/nova-net-simulator`.
fn connect() {
    let mut stream = TcpStream::connect("198.51.100.1:7").unwrap();
    stream.set_read_timeout(TIMEOUT).unwrap();
    stream.write_all(b"nova").unwrap();
    let mut answer = [0; 4];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"nova");
    println!("Rete usata");
    if fs::File::create_new("/dati/interrotta").is_ok() {
        "guasto.prova:7".to_socket_addrs().map(drop).unwrap_err();
    }
}

/// Rete e audio si interrompono durante la sessione, che poi li ritrova.
fn run_restored() {
    let mut applications = Applications::new(service(SERVICE));
    allow(&mut applications, CONNECTED, Resource::Network);
    for _ in 0..2 {
        let id = applications.launch(CONNECTED, TIMEOUT).unwrap();
        let outcome = Outcome::Exited(CODE);
        assert_eq!(next_ended(&mut applications), Ended { id, outcome });
    }
    println!("Rete ritrovata da un'altra applicazione");

    let volume = |applications: &mut Applications| {
        let reply = applications.ask(&Request::GetControls, TIMEOUT);
        let Ok(Reply::Controls(controls)) = reply else {
            panic!("risposta inattesa: {reply:?}");
        };
        assert!(controls.network.is_some());
        controls.volume
    };
    assert!(volume(&mut applications).is_some());
    // Con questo volume il servizio audio della prova si guasta.
    let request = Request::SetVolume(Volume::new(13, false).unwrap());
    check_refusal(
        applications.perform(&request, TIMEOUT),
        Refusal::Unavailable,
    );
    assert!(volume(&mut applications).is_some());
    let request = Request::SetVolume(Volume::new(14, false).unwrap());
    let reply = applications.ask(&request, TIMEOUT);
    assert!(matches!(reply, Ok(Reply::Controls(_))), "{reply:?}");
    assert_eq!(volume(&mut applications), Volume::new(14, false));
    println!("Audio ritrovato");
}

/// Applicazioni per Linux, che non sanno di trovarsi su NOVA OS.
fn run_linux() {
    let channel = |name| take_service(name).and_then(Handle::from_raw).map(Channel);
    let packages = Packages(channel(nova_package_client::SERVICE).unwrap());
    let installed: Vec<_> = (0..)
        .map_while(|index| packages.get(index, TIMEOUT).unwrap())
        .map(|application| (application.name, application.platform))
        .collect();
    if installed == [("strumenti".into(), Platform::Linux)] {
        return run_linux_tools(Applications::new(channel(SERVICE).unwrap()));
    }
    let names = ["attesa", "doppia", "libreria-c", "prova-linux"];
    assert_eq!(installed, names.map(|name| (name.into(), Platform::Linux)));
    println!("Applicazioni per Linux riconosciute");

    let mut applications = Applications::new(channel(SERVICE).unwrap());
    check_refusal(applications.launch("doppia", TIMEOUT), Refusal::Application);

    const NAME: &str = "prova-linux";
    let id = applications.launch(NAME, TIMEOUT).unwrap();
    let outcome = Outcome::Exited(5);
    assert_eq!(next_ended(&mut applications), Ended { id, outcome });
    allow(&mut applications, NAME, Resource::Network);
    allow(&mut applications, NAME, Resource::LocalNetwork);
    allow(&mut applications, NAME, Resource::Listening);
    let id = applications.launch(NAME, TIMEOUT).unwrap();
    let outcome = Outcome::Exited(0);
    assert_eq!(next_ended(&mut applications), Ended { id, outcome });

    let id = applications.launch("attesa", TIMEOUT).unwrap();
    applications.perform(&Request::Stop(id), TIMEOUT).unwrap();
    let outcome = Outcome::Stopped;
    assert_eq!(next_ended(&mut applications), Ended { id, outcome });
    println!("Applicazione per Linux fermata");
}

/// Per questa sessione.
fn allow(applications: &mut Applications, name: &str, resource: Resource) {
    let choice = Request::Choose {
        name,
        resource,
        is_allowed: true,
        is_permanent: false,
    };
    applications.perform(&choice, TIMEOUT).unwrap();
}

/// Permessi di un'applicazione.
fn evaluate(applications: &mut Applications, name: &str) -> Evaluation {
    let reply = applications.ask(&Request::Evaluate(name), TIMEOUT);
    let Ok(Reply::Evaluation(evaluation)) = reply else {
        panic!("risposta inattesa: {reply:?}");
    };
    evaluation
}

fn run_linux_tools(mut applications: Applications) {
    const NAME: &str = "strumenti";
    allow(&mut applications, NAME, Resource::Network);
    allow(&mut applications, NAME, Resource::Listening);
    let launch = |applications: &mut Applications| {
        let id = applications.launch(NAME, TIMEOUT).unwrap();
        // Decine di programmi, avviati uno dopo l'altro: il limite è quello dello scenario.
        let outcome = Outcome::Exited(0);
        assert_eq!(wait_ended(applications, None), Ended { id, outcome });
    };
    launch(&mut applications);
    // Chi chiede il microfono parte prima senza, poi con il permesso.
    if evaluate(&mut applications, NAME)
        .ask
        .contains(Resource::Microphone)
    {
        allow(&mut applications, NAME, Resource::Microphone);
        launch(&mut applications);
    }
}

fn set(resources: &[Resource]) -> Resources {
    resources.iter().copied().collect()
}

#[track_caller]
fn check_refusal<T: std::fmt::Debug>(result: Result<T, Error>, expected: Refusal) {
    assert_eq!(result.unwrap_err(), Error::Refused(expected));
}

/// Attende la fine della prossima applicazione.
pub(crate) fn next_ended(applications: &mut Applications) -> Ended {
    wait_ended(applications, TIMEOUT)
}

fn wait_ended(applications: &mut Applications, timeout: Option<Duration>) -> Ended {
    loop {
        if let Some(ended) = applications.ended().unwrap() {
            return ended;
        }
        wait(&[applications.handle()], timeout).unwrap();
    }
}

/// Installa i pacchetti creati con il kit per gli sviluppatori. Li usa la persona simulata da `tools/nova-dev`, `sdk.rs`.
fn run_kit() {
    let identity = Identity(service("identita"));
    let packages = Packages(service(nova_package_client::SERVICE));
    let administrator = administer(&identity, &packages);
    let installer = administrator.installer(TIMEOUT).unwrap();
    for name in [COUNTER, RECORDER, COLORS, WORDS, TEXT, QUESTIONS] {
        install(&administrator, &installer, name).unwrap();
    }
    println!("Pacchetti del kit installati");
    let mut applications = Applications::new(service(SERVICE));
    // Due avvii: il secondo ritrova ciò che ha scritto il primo. Chi chiede un permesso parte prima senza.
    for (name, permission) in [
        (COUNTER, None),
        (COUNTER, None),
        (RECORDER, None),
        (RECORDER, Some(Resource::Microphone)),
        (COLORS, None),
        (COLORS, Some(Resource::Screen)),
        (QUESTIONS, None),
        (QUESTIONS, Some(Resource::Intelligence)),
    ] {
        if let Some(permission) = permission {
            allow(&mut applications, name, permission);
        }
        let id = applications.launch(name, TIMEOUT).unwrap();
        println!("Applicazione del kit avviata");
        let outcome = Outcome::Exited(0);
        assert_eq!(wait_ended(&mut applications, None), Ended { id, outcome });
        println!("Applicazione del kit chiusa");
    }
    run_service(&mut applications);
}

/// Un'applicazione che ne richiede un'altra senza finestra: si avviano e finiscono insieme.
fn run_service(applications: &mut Applications) {
    check_refusal(applications.launch(WORDS, TIMEOUT), Refusal::Application);
    println!("Un servizio non si apre da solo");
    for _ in 0..2 {
        let id = applications.launch(TEXT, TIMEOUT).unwrap();
        let running = |applications: &mut Applications| -> Vec<(u32, String)> {
            (0..)
                .map_while(|index| applications.running(index, TIMEOUT).unwrap())
                .map(|(id, name)| (id, name.into()))
                .collect()
        };
        let first = running(applications);
        assert_eq!(first.len(), 2);
        assert_eq!((&*first[0].1, &first[1]), (WORDS, &(id, TEXT.into())));
        // Una seconda finestra usa lo stesso servizio.
        let second = applications.launch(TEXT, TIMEOUT).unwrap();
        let both = running(applications);
        assert_eq!(both, [&first[..], &[(second, TEXT.into())]].concat());
        applications
            .perform(&Request::Stop(second), TIMEOUT)
            .unwrap();
        let outcome = Outcome::Stopped;
        let ended = Ended {
            id: second,
            outcome,
        };
        assert_eq!(wait_ended(applications, None), ended);
        assert_eq!(running(applications), first);
        println!("Applicazione del kit avviata");
        for (id, _) in first.iter().rev() {
            let outcome = Outcome::Exited(0);
            assert_eq!(wait_ended(applications, None), Ended { id: *id, outcome });
        }
        println!("Applicazione del kit chiusa");
    }
}

/// Lo scenario la guarda e la chiude dalla tastiera.
fn run_writings() {
    let mut applications = Applications::new(service(SERVICE));
    let id = applications.launch(WRITINGS, TIMEOUT).unwrap();
    let outcome = Outcome::Exited(0);
    assert_eq!(wait_ended(&mut applications, None), Ended { id, outcome });
    println!("Testi cinesi, giapponesi e coreani mostrati");
}

pub(crate) fn run() {
    if Path::new("/programmi/pacchetti")
        .join(format!("{COUNTER}.nova"))
        .exists()
    {
        return run_kit();
    }
    if Path::new("/programmi/applicazioni").join(WRITINGS).exists() {
        return run_writings();
    }
    if Path::new("/programmi/pacchetti/caratteri-1.nova").exists() {
        return crate::fonts::run();
    }
    if Path::new("/programmi/applicazioni")
        .join(CONNECTED)
        .exists()
    {
        return run_restored();
    }
    if Path::new("/programmi/compatibilita").exists() {
        return run_linux();
    }
    // Ciò che serve per avviare un'applicazione resta al gestore.
    for name in ["permessi", "segreti", "rete", "audio"] {
        assert!(take_service(name).is_none(), "servizio {name} ricevuto");
    }
    for name in ["identita", "pacchetti"] {
        assert!(take_service(name).is_some(), "servizio {name} assente");
    }
    let channel = take_service(SERVICE).and_then(Handle::from_raw).unwrap();
    let mut applications = Applications::new(Channel(channel));

    let documents = set(&[Resource::Documents]);
    assert_eq!(evaluate(&mut applications, "breve").ask, documents);
    let choose = |resource| Request::Choose {
        name: "breve",
        resource,
        is_allowed: true,
        is_permanent: true,
    };
    // Il manifesto non lo chiede.
    check_refusal(
        applications.perform(&choose(Resource::Microphone), TIMEOUT),
        Refusal::Forbidden,
    );
    let choice = choose(Resource::Documents);
    applications.perform(&choice, TIMEOUT).unwrap();
    assert_eq!(evaluate(&mut applications, "breve").allowed, documents);

    let id = applications.launch("breve", TIMEOUT).unwrap();
    let outcome = Outcome::Exited(CODE);
    assert_eq!(next_ended(&mut applications), Ended { id, outcome });
    println!("Applicazione finita da sola");

    for (name, refusal) in [
        ("alterata", Refusal::Signature),
        ("non-firmata", Refusal::Signature),
        ("incompleta", Refusal::Application),
        ("assente", Refusal::NotFound),
        ("../accesso", Refusal::Request),
    ] {
        check_refusal(applications.launch(name, TIMEOUT), refusal);
    }
    println!("Applicazioni alterate rifiutate");
    let refused = applications.launch("per-linux", TIMEOUT);
    check_refusal(refused, Refusal::Compatibility);
    println!("Il sistema funziona senza il supporto per Linux");

    let first = applications.launch("lunga", TIMEOUT).unwrap();
    let second = applications.launch("lunga", TIMEOUT).unwrap();
    let running = |applications: &mut Applications| -> Vec<u32> {
        (0..)
            .map_while(|index| applications.running(index, TIMEOUT).unwrap())
            .map(|(id, name)| {
                assert_eq!(name, "lunga");
                id
            })
            .collect()
    };
    assert_eq!(running(&mut applications), [first, second]);
    let stop = Request::Stop(first);
    applications.perform(&stop, TIMEOUT).unwrap();
    let ended = Ended {
        id: first,
        outcome: Outcome::Stopped,
    };
    assert_eq!(next_ended(&mut applications), ended);
    check_refusal(applications.perform(&stop, TIMEOUT), Refusal::NotFound);
    assert_eq!(running(&mut applications), [second]);
    // L'altra la ferma il gestore, alla fine della sessione.
    println!("Applicazione fermata");
}
