//! Scrivania che avvia le applicazioni preparate da `tools/nova-dev`, `volume.rs`, e il programma di
//! queste ultime.

use std::os::nova::take_service;
use std::time::Duration;
use std::{fs, process, thread};

use nova_app_client::{Applications, Ended, Error, Outcome, Refusal, Reply, Request, SERVICE};
use nova_permissions::{Resource, Resources};
use nova_rt::ipc::{Channel, Handle, wait};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Codice con cui finisce l'applicazione `breve`.
const CODE: i32 = 3;

/// Applicazione installata: che cosa fare lo dice uno dei suoi file.
pub(crate) fn run_application() {
    let task = fs::read_to_string("/applicazione/risorse/compito").unwrap();
    println!("Applicazione avviata: {task}");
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

fn set(resources: &[Resource]) -> Resources {
    resources.iter().copied().collect()
}

#[track_caller]
fn check_refusal<T: std::fmt::Debug>(result: Result<T, Error>, expected: Refusal) {
    assert_eq!(result.unwrap_err(), Error::Refused(expected));
}

/// Attende la fine della prossima applicazione.
fn next_ended(applications: &mut Applications) -> Ended {
    loop {
        if let Some(ended) = applications.ended().unwrap() {
            return ended;
        }
        wait(&[applications.handle()], TIMEOUT).unwrap();
    }
}

pub(crate) fn run() {
    // Ciò che serve per avviare un'applicazione resta al gestore.
    for name in ["permessi", "segreti", "rete", "audio"] {
        assert!(take_service(name).is_none(), "servizio {name} ricevuto");
    }
    for name in ["identita", "pacchetti"] {
        assert!(take_service(name).is_some(), "servizio {name} assente");
    }
    let channel = take_service(SERVICE).and_then(Handle::from_raw).unwrap();
    let mut applications = Applications::new(Channel(channel));

    let evaluate = |applications: &mut Applications| {
        let reply = applications.ask(&Request::Evaluate("breve"), TIMEOUT);
        let Ok(Reply::Evaluation(evaluation)) = reply else {
            panic!("risposta inattesa: {reply:?}");
        };
        evaluation
    };
    assert_eq!(evaluate(&mut applications).ask, set(&[Resource::Documents]));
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
    let documents = choose(Resource::Documents);
    applications.perform(&documents, TIMEOUT).unwrap();
    let evaluation = evaluate(&mut applications);
    assert_eq!(evaluation.allowed, set(&[Resource::Documents]));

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
        outcome: Outcome::Interrupted,
    };
    assert_eq!(next_ended(&mut applications), ended);
    check_refusal(applications.perform(&stop, TIMEOUT), Refusal::NotFound);
    assert_eq!(running(&mut applications), [second]);
    // L'altra la ferma il gestore, alla fine della sessione.
    println!("Applicazione fermata");
}
