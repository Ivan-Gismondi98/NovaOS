//! Applicazione isolata: controlla di avere soltanto ciò che le è stato concesso.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::nova::take_service;
use std::thread;
use std::time::{Duration, Instant};

use nova_net_client::Network;
use nova_rt::ipc::{Channel, Handle};

/// Eco realizzata da QEMU. Lo stesso valore è in tools/nova-dev, `vm.rs`: vanno cambiati insieme.
const ECHO: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(10, 0, 2, 100), 7);

pub(crate) const LETTER: &str = "/documenti/lettera.txt";
pub(crate) const CHANGED: &str = "modificata dall'applicazione\n";

/// `documents` è ciò che deve poter fare con i documenti: `nulla`, `lettura` o `modifica`. `network` è
/// `rete` se la può usare.
pub(crate) fn run(documents: &str, network: &str) {
    let denied = |path: &str| {
        let error = fs::read_dir(path).map(drop).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{path}");
    };
    for path in [
        "/programmi",
        "/dati/../programmi",
        "/utenti",
        "/permessi",
        "/identita",
        "/segreti",
    ] {
        denied(path);
    }
    for name in ["identita", "permessi", "registro", "sistema"] {
        assert!(take_service(name).is_none(), "servizio {name} ricevuto");
    }
    assert_eq!(std::env::vars_os().count(), 0, "variabili ricevute");
    let mut folders: Vec<_> = fs::read_dir("/")
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    folders.sort();

    crate::secrets::check_application(!fs::exists("/dati/proprio.txt").unwrap());

    // La propria cartella non contiene altro che ciò che vi ha scritto lei.
    for entry in fs::read_dir("/dati").unwrap() {
        assert_eq!(entry.unwrap().file_name(), "proprio.txt");
    }
    fs::write("/dati/proprio.txt", documents).unwrap();

    let change = || File::options().write(true).truncate(true).open(LETTER);
    if documents == "nulla" {
        assert_eq!(folders, ["dati"]);
        denied("/documenti");
        let error = fs::read(LETTER).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    } else {
        assert_eq!(folders, ["dati", "documenti"]);
        assert!(!fs::read(LETTER).unwrap().is_empty());
        if documents == "modifica" {
            fs::write(LETTER, CHANGED).unwrap();
        } else {
            let error = change().map(drop).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
            let error = fs::remove_file(LETTER).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        }
    }
    let channel = take_service(nova_net_client::SERVICE).and_then(Handle::from_raw);
    match channel {
        Some(channel) if network == "rete" => use_network(&Network(Channel(channel))),
        None if network == "isolata" => {}
        _ => panic!("rete diversa da quella concessa"),
    }
    println!("Applicazione isolata, documenti: {documents}");
}

fn use_network(network: &Network) {
    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(20));
    // Il sistema può essere partito da poco.
    let start = Instant::now();
    while network.status().unwrap().address.is_none() {
        assert!(
            start.elapsed() < TIMEOUT.unwrap(),
            "indirizzo non assegnato"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let mut stream = network.connect(ECHO, TIMEOUT).unwrap();
    let text = b"dalla rete";
    assert_eq!(stream.send(text, TIMEOUT), Ok(text.len()));
    let mut answer = [0; 32];
    let mut length = 0;
    while length < text.len() {
        length += stream.receive(&mut answer[length..], TIMEOUT).unwrap();
    }
    assert_eq!(answer[..length], *text);
    println!("Rete usata da un'applicazione con il permesso");
}
