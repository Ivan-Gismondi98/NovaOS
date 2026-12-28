//! Una sessione che installa la versione del sistema preparata da `tools/nova-dev`, `installed.rs`.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::thread;
use std::time::{Duration, Instant};

use nova_identity_client::Identity;
use nova_net_client::{Access, Network};
use nova_rt::ipc::Message;
use nova_supervision::system;
use nova_system_image::{PREFIX, head_length};
use nova_update_client::{Error, Installer, Refusal, Request, SERVICE, Updates, Versions};
use nova_update_search::command;
use nova_update_search_control::{
    Activity, Choice, Error as SearchError, Failure, Outcome, Request as Search, State,
};

use crate::session::{TIMEOUT, authorize, service};

pub(crate) const IMAGE: &str = "/dati/sistema.nova";
/// Versione a cui appartiene il volume in uso.
const VERSION: &str = "/programmi/versione.txt";

/// Conclude gli accessi. Dalla prima versione passa a quella appena installata.
pub(crate) fn leave() {
    match fs::read_to_string(VERSION) {
        Ok(version) if version == "1.0.0" => {
            let mut message = Message {
                protocol: system::PROTOCOL,
                kind: system::RESTART,
                ..Message::default()
            };
            service(system::SERVICE)
                .send(&mut message, TIMEOUT)
                .unwrap();
        }
        Err(error) if error.kind() != ErrorKind::NotFound => panic!("{error}"),
        _ => println!("Nessun altro accesso"),
    }
}

#[track_caller]
fn check_refusal<T: std::fmt::Debug>(result: Result<T, Error>, expected: Refusal) {
    assert_eq!(result.unwrap_err(), Error::Refused(expected));
}

pub(crate) fn run(identity: &Identity) {
    let updates = Updates(service(SERVICE));
    let mut versions = Versions {
        active: [1, 0, 0],
        ready: None,
        failed: None,
    };
    assert_eq!(updates.versions(TIMEOUT).unwrap(), versions);
    check_refusal(updates.installer(TIMEOUT), Refusal::Denied);
    check_refusal(updates.administer([7; 16], TIMEOUT), Refusal::Denied);
    let ticket = authorize(identity);
    let administrator = updates.administer(ticket, TIMEOUT).unwrap();
    check_refusal(updates.administer(ticket, TIMEOUT), Refusal::Denied);
    let installer = administrator.installer(TIMEOUT).unwrap();

    let mut file = File::open(IMAGE).unwrap();
    let mut prefix = [0; PREFIX];
    file.read_exact(&mut prefix).unwrap();
    let mut head = vec![0; head_length(&prefix).unwrap()];
    file.rewind().unwrap();
    file.read_exact(&mut head).unwrap();

    let last = head.len() - 1;
    head[last] ^= 1;
    check_refusal(installer.begin(&head, TIMEOUT), Refusal::Signature);
    head[last] ^= 1;
    let mut block = vec![0; Installer::CHUNK];
    file.read_exact(&mut block).unwrap();
    installer.begin(&head, TIMEOUT).unwrap();
    // Manca quasi tutto il contenuto.
    let commit = administrator.perform(&Request::Commit, TIMEOUT);
    check_refusal(commit, Refusal::Request);
    block[1000] ^= 1;
    check_refusal(installer.send(&block, TIMEOUT), Refusal::Image);
    assert_eq!(updates.versions(TIMEOUT).unwrap(), versions);
    println!("Immagini alterate rifiutate");

    let version = installer.begin(&head, TIMEOUT).unwrap();
    file.seek(SeekFrom::Start(head.len() as u64)).unwrap();
    loop {
        let count = file.read(&mut block).unwrap();
        if count == 0 {
            break;
        }
        installer.send(&block[..count], TIMEOUT).unwrap();
    }
    administrator.perform(&Request::Commit, TIMEOUT).unwrap();
    versions.ready = Some(version);
    assert_eq!(updates.versions(TIMEOUT).unwrap(), versions);
    let [major, minor, patch] = version;
    println!("Nuova versione installata: {major}.{minor}.{patch}");
}

/// Come [`run`], con l'immagine pubblicata da un server e il programma che la cerca.
pub(crate) fn run_online(identity: &Identity) {
    let updates = Updates(service(SERVICE));
    let versions = updates.versions(TIMEOUT).unwrap();
    let network = Network(service(nova_net_client::SERVICE));
    let start = || {
        // Il server della prova sta nella rete locale.
        let network = network.share(Access::ALL).unwrap();
        command::start(network, updates.share(TIMEOUT).unwrap()).unwrap()
    };
    let (mut program, search) = start();
    let state = search.state().unwrap();
    assert!(state.is_configured);
    assert_eq!(state.choice, Choice::Unasked);
    // Senza una scelta non ha cercato nulla.
    thread::sleep(Duration::from_secs(2));
    assert_eq!(search.state().unwrap(), state);
    let error = search.perform(&Search::Install([7; 16])).unwrap_err();
    assert_eq!(error, SearchError::Refused);
    println!("Nessuna ricerca senza consenso");

    search.perform(&Search::SetDaily(true)).unwrap();
    let state = wait_for(&search, |state| state.outcome.is_some());
    assert_eq!(state.outcome, Some(Outcome::Found));
    let found = state.found.unwrap();
    let [major, minor, patch] = found.version;
    println!("Nuova versione disponibile: {major}.{minor}.{patch}");

    // La scelta e la versione trovata restano, e la ricerca non si ripete.
    program.kill().unwrap();
    program.wait().unwrap();
    let (_program, first) = start();
    let search = first.share().unwrap();
    drop(first);
    let kept = search.state().unwrap();
    assert_eq!((kept.choice, kept.found), (Choice::Daily, state.found));
    assert_eq!(kept.last_search, state.last_search);
    assert_eq!(kept.activity, Activity::Idle);
    println!("Scelta conservata");

    let finish = |ticket| {
        search.perform(&Search::Install(ticket)).unwrap();
        wait_for(&search, |state| state.activity == Activity::Idle)
    };
    let failed = |failure| Some(Outcome::Failed(failure));
    assert_eq!(finish([7; 16]).outcome, failed(Failure::Denied));

    search
        .perform(&Search::Install(authorize(identity)))
        .unwrap();
    wait_for(
        &search,
        |state| matches!(state.activity, Activity::Installing { done, .. } if done > 0),
    );
    search.perform(&Search::Cancel).unwrap();
    let state = wait_for(&search, |state| state.activity == Activity::Idle);
    assert_eq!(state.outcome, failed(Failure::Cancelled));
    assert_eq!(state.found, Some(found));
    assert_eq!(updates.versions(TIMEOUT).unwrap(), versions);
    println!("Scaricamento interrotto dall'utente");

    let state = finish(authorize(identity));
    assert_eq!(state.outcome, Some(Outcome::Installed(found.version)));
    assert_eq!(state.found, None);
    let ready = updates.versions(TIMEOUT).unwrap().ready;
    assert_eq!(ready, Some(found.version));

    // Pronta per il prossimo avvio: non va proposta di nuovo.
    search.perform(&Search::Search).unwrap();
    let state = wait_for(&search, |state| state.activity == Activity::Idle);
    assert_eq!(state.outcome, Some(Outcome::Latest));
    println!("Nuova versione scaricata e installata");
}

/// Attende che lo stato sia quello voluto, come una finestra che lo mostra.
#[track_caller]
fn wait_for(
    search: &nova_update_search_control::Search,
    is_reached: impl Fn(&State) -> bool,
) -> State {
    let start = Instant::now();
    loop {
        let state = search.state().unwrap();
        if is_reached(&state) {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "{state:?}");
        thread::sleep(Duration::from_millis(20));
    }
}
