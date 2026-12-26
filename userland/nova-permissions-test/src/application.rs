//! Applicazione isolata: controlla di avere soltanto ciò che le è stato concesso.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::nova::take_service;

pub(crate) const LETTER: &str = "/documenti/lettera.txt";
pub(crate) const CHANGED: &str = "modificata dall'applicazione\n";

/// `documents` è ciò che deve poter fare con i documenti: `nulla`, `lettura` o `modifica`. `network` è
/// `isolata`, `internet` se può collegarsi ad altri computer, `rete` se anche a quelli della rete locale,
/// `ingresso` se può farsi raggiungere, ma non collegarsi alla rete locale.
/// `microphone` è `microfono` se può registrare, altrimenti `muta`.
/// `sounds` è `notifiche` se può chiedere i suoni generici, altrimenti `silenziosa`.
pub(crate) fn run(documents: &str, network: &str, microphone: &str, sounds: &str) {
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
        "/preferenze",
    ] {
        denied(path);
    }
    for name in ["identita", "permessi", "preferenze", "registro", "sistema"] {
        assert!(take_service(name).is_none(), "servizio {name} ricevuto");
    }
    assert_eq!(std::env::vars_os().count(), 0, "variabili ricevute");
    let mut folders: Vec<_> = fs::read_dir("/")
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    folders.sort();

    crate::secrets::check_application(!fs::exists("/dati/proprio.txt").unwrap());

    // I propri file si leggono soltanto.
    assert!(fs::exists("/applicazione/programma").unwrap());
    let error = fs::write("/applicazione/programma", "").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);

    // La propria cartella non contiene altro che ciò che vi ha scritto lei.
    for entry in fs::read_dir("/dati").unwrap() {
        assert_eq!(entry.unwrap().file_name(), "proprio.txt");
    }
    fs::write("/dati/proprio.txt", documents).unwrap();

    let change = || File::options().write(true).truncate(true).open(LETTER);
    if documents == "nulla" {
        assert_eq!(folders, ["applicazione", "dati"]);
        denied("/documenti");
        let error = fs::read(LETTER).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    } else {
        assert_eq!(folders, ["applicazione", "dati", "documenti"]);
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
    match network {
        "internet" => crate::connections::check_internet(),
        "rete" => crate::connections::check(),
        "ingresso" => crate::connections::check_listening(),
        "isolata" => crate::connections::check_denied(),
        _ => panic!("permesso sconosciuto: {network}"),
    }
    crate::audio::check(microphone == "microfono");
    crate::sounds::check_application(sounds == "notifiche");
    println!("Applicazione isolata, documenti: {documents}");
}
