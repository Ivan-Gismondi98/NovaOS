//! Una sessione che installa la versione del sistema preparata da `tools/nova-dev`, `installed.rs`.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::time::{SystemTime, UNIX_EPOCH};

use nova_identity_client::Identity;
use nova_rt::ipc::Message;
use nova_supervision::system;
use nova_system_image::{PREFIX, head_length};
use nova_update_client::{Error, Installer, Refusal, Request, SERVICE, Updates, Versions};
use nova_update_downloader::{Source, install};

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

/// Come [`run`], con l'immagine pubblicata da un server. `source` indica dove.
pub(crate) fn run_online(identity: &Identity, source: &str) {
    let source = Source::parse(source).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = now.as_secs();
    let updates = Updates(service(SERVICE));
    let active = updates.versions(TIMEOUT).unwrap().active;
    assert_eq!(source.check([1, 1, 0], now).unwrap(), None);
    let announcement = source.check(active, now).unwrap().unwrap();
    let [major, minor, patch] = announcement.version;
    println!("Nuova versione disponibile: {major}.{minor}.{patch}");

    let administrator = updates.administer(authorize(identity), TIMEOUT).unwrap();
    let installer = administrator.installer(TIMEOUT).unwrap();
    let mut received = 0;
    install(
        &source,
        &announcement,
        &administrator,
        &installer,
        |count| {
            received = count;
        },
    )
    .unwrap();
    assert_eq!(received, announcement.length);
    let ready = updates.versions(TIMEOUT).unwrap().ready;
    assert_eq!(ready, Some(announcement.version));
    println!("Nuova versione scaricata e installata");
}
