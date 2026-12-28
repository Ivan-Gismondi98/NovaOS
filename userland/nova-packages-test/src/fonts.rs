//! Pacchetti di caratteri: installazione, prestito alle applicazioni e rimozione. I file li prepara `tools/nova-dev`,
//! `volume.rs`.

use std::io::Read;
use std::os::nova::take_service;
use std::time::Duration;
use std::{fs, process, thread};

use nova_app_client::{Applications, Ended, FONTS, Outcome, Reply, Request, SERVICE};
use nova_identity_client::Identity;
use nova_package::{PREFIX, Package, head_length};
use nova_package_client::{Error, Installer, Packages, Refusal, Request as Change};
use nova_rt::ipc::Handle;
use nova_rt::memory::{Mapping, SharedMemory};

use crate::desktop::next_ended;
use crate::session::{TIMEOUT, administer, service};

/// Applicazione che dice quali caratteri riceve, una che li conserva fino al proprio secondo avvio, e una che resta aperta.
const READER: &str = "lettrice";
const KEEPER: &str = "custode";
const IDLE: &str = "attesa";
/// Pacchetto da installare, e uno guasto che è già sul disco.
const FONT: &str = "coreano";
/// Gli stessi valori sono in `tools/nova-dev`, `volume.rs`: vanno cambiati insieme.
const LENGTH: usize = (12 << 20) + 5;
/// File che la custode crea al primo e al secondo avvio.
const STARTED: &str = "/dati/primo";
const FINISHED: &str = "/dati/secondo";
/// Pagine di 4 KiB che possono occupare insieme quattro applicazioni in più: la metà dei caratteri, se ognuna ne avesse
/// una copia.
const MAX_PAGES: u64 = 4 * LENGTH as u64 / 4096 / 2;

/// Contenuto dei caratteri della versione indicata.
fn byte(position: usize, version: u8) -> u8 {
    (position % 251) as u8 ^ version
}

/// Versione dei caratteri, controllati per intero.
fn version(memory: &Mapping) -> u8 {
    let mut part = [0; 4096];
    memory.read(0, &mut part);
    let version = part[0];
    for start in (0..memory.length()).step_by(part.len()) {
        memory.read(start, &mut part);
        let is_whole = (start..).zip(&part).all(|(position, found)| {
            let expected = if position < LENGTH {
                byte(position, version)
            } else {
                0
            };
            *found == expected
        });
        assert!(is_whole, "caratteri diversi dopo {start}");
    }
    version
}

/// Installa un pacchetto, che qui non starebbe tutto in memoria.
fn install(administrator: &Packages, installer: &Installer<'_>, name: &str) -> Result<(), Error> {
    let mut file = fs::File::open(format!("/programmi/pacchetti/{name}.nova")).unwrap();
    let mut head = vec![0; PREFIX];
    file.read_exact(&mut head).unwrap();
    head.resize(head_length(head.first_chunk().unwrap()).unwrap(), 0);
    file.read_exact(&mut head[PREFIX..]).unwrap();
    let key = Package::parse(&head).unwrap().key;
    installer.begin(&head, TIMEOUT)?;
    let mut part = vec![0; Installer::CHUNK];
    loop {
        match file.read(&mut part).unwrap() {
            0 => break,
            length => installer.send(&part[..length], TIMEOUT)?,
        }
    }
    administrator.perform(&Change::Commit(key), TIMEOUT)
}

/// Esce con la versione dei caratteri ricevuti, o zero.
pub(crate) fn run_reader(keeps: bool) -> ! {
    let mut fonts = Vec::new();
    for name in FONTS {
        let Some(handle) = take_service(name).and_then(Handle::from_raw) else {
            break;
        };
        let memory = SharedMemory(handle);
        // Li usano anche le altre applicazioni.
        memory.map(true).unwrap_err();
        fonts.push(memory.map(false).unwrap());
    }
    assert!(fonts.len() <= 1, "ricevuti anche caratteri guasti");
    let found = fonts.first().map_or(0, version);
    if keeps && fs::File::create_new(STARTED).is_ok() {
        println!("Caratteri conservati");
        while !fs::exists(FINISHED).unwrap() {
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(version(&fonts[0]), found);
    } else if keeps {
        fs::write(FINISHED, "").unwrap();
    }
    process::exit(found.into());
}

pub(crate) fn run() {
    let identity = Identity(service("identita"));
    let packages = Packages(service(nova_package_client::SERVICE));
    let mut applications = Applications::new(service(SERVICE));
    let read = |applications: &mut Applications, expected: i32| {
        let id = applications.launch(READER, TIMEOUT).unwrap();
        let outcome = Outcome::Exited(expected);
        assert_eq!(next_ended(applications), Ended { id, outcome });
    };
    read(&mut applications, 0);
    println!("Caratteri guasti sul disco non prestati");

    let administrator = administer(&identity, &packages);
    let installer = administrator.installer(TIMEOUT).unwrap();
    for (name, refusal) in [
        ("caratteri-estranei", Refusal::Publisher),
        ("caratteri-alterati", Refusal::Package),
        ("caratteri-incompleti", Refusal::Package),
    ] {
        let result = install(&administrator, &installer, name);
        assert_eq!(result.unwrap_err(), Error::Refused(refusal), "{name}");
        // Un pacchetto incompleto resta in attesa del seguito.
        administrator.perform(&Change::Cancel, TIMEOUT).unwrap();
    }
    assert!(!fs::exists("/programmi/applicazioni/coreano").unwrap());
    println!("Caratteri alterati, incompleti o di altri rifiutati");

    install(&administrator, &installer, "caratteri-1").unwrap();
    let keeper = applications.launch(KEEPER, TIMEOUT).unwrap();
    read(&mut applications, 1);
    println!("Caratteri installati e prestati in sola lettura");

    let used = |applications: &mut Applications| {
        let reply = applications.ask(&Request::GetMachineUsage, TIMEOUT);
        let Ok(Reply::Usage(usage)) = reply else {
            panic!("risposta inattesa: {reply:?}");
        };
        usage.pages
    };
    let before = used(&mut applications);
    let idle: Vec<u32> = (0..4)
        .map(|_| applications.launch(IDLE, TIMEOUT).unwrap())
        .collect();
    let pages = used(&mut applications).saturating_sub(before);
    println!("Quattro applicazioni in più: {} KiB", pages * 4);
    assert!(pages < MAX_PAGES, "ognuna ha una copia");
    for id in idle {
        applications.perform(&Request::Stop(id), TIMEOUT).unwrap();
        let outcome = Outcome::Stopped;
        assert_eq!(next_ended(&mut applications), Ended { id, outcome });
    }
    println!("Una sola copia per tutte le applicazioni");

    install(&administrator, &installer, "caratteri-2").unwrap();
    read(&mut applications, 2);
    println!("Caratteri aggiornati");

    administrator
        .perform(&Change::Uninstall(FONT), TIMEOUT)
        .unwrap();
    let last = applications.launch(KEEPER, TIMEOUT).unwrap();
    let mut ended = [next_ended(&mut applications), next_ended(&mut applications)];
    ended.sort_by_key(|ended| ended.id);
    let expected = [(keeper, 1), (last, 0)];
    let expected = expected.map(|(id, code)| Ended {
        id,
        outcome: Outcome::Exited(code),
    });
    assert_eq!(ended, expected);
    println!("Caratteri rimossi, ma non a chi li stava usando");
}
