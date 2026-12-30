//! Una sessione che scarica applicazioni e aggiornamenti dall'archivio preparato da `tools/nova-dev`,
//! `volume.rs`.

use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use nova_identity_client::Identity;
use nova_package::PublicKey;
use nova_package_client::Packages;
use nova_repository::Entry;
use nova_repository_client::{Address, Error, InstallError, download, index, install, installed};

use crate::session::administer;

/// `source` contiene l'indirizzo dell'archivio e la chiave di chi lo gestisce.
pub(crate) fn run(
    source: &str,
    identity: &Identity,
    packages: &Packages,
    administrator: &Packages,
) {
    let (address, key) = source.trim().split_once(' ').unwrap();
    let address = Address::parse(address).unwrap();
    let key = PublicKey::parse(key).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = now.as_secs();

    let stranger = index(&address, &PublicKey([1; 32]), 0, now);
    let refused = nova_repository::Error::Signature;
    assert!(matches!(stranger, Err(Error::Index(error)) if error == refused));
    let index = index(&address, &key, 1, now).unwrap();
    println!("Indice scaricato: {}", index.name);

    let names = |entries: &[&Entry]| -> Vec<String> {
        let name = |entry: &&Entry| entry.manifest.name.clone();
        entries.iter().map(name).collect()
    };
    let known = installed(packages).unwrap();
    let mut wanted = index.plan(&known, "disegno").unwrap();
    assert_eq!(names(&wanted), ["motore", "disegno"]);
    let updates = index.updates(&known);
    assert_eq!(names(&updates), ["editor"]);
    wanted.extend(updates);

    let installer = administrator.installer(None).unwrap();
    let mut missing = wanted[0].clone();
    missing.path = "assente.nova".into();
    assert!(matches!(
        download(&address, &missing),
        Err(Error::Status(404))
    ));
    // Il server offre un pacchetto diverso da quello indicato.
    let mut other = wanted[0].clone();
    other.path.clone_from(&wanted[1].path);
    let result = install(&address, &other, administrator, &installer, |_| true);
    assert!(matches!(
        result,
        Err(InstallError::Download(Error::Mismatch))
    ));

    for entry in wanted {
        let mut received = 0;
        install(&address, entry, administrator, &installer, |count| {
            received = count;
            true
        })
        .unwrap();
        assert_eq!(received, entry.length);
        println!("Scaricata e installata: {}", entry.manifest.name);
    }
    // Applicazioni con centinaia di file, due insieme e poi un'altra.
    let large = |name: &str| {
        let plan = index.plan(&installed(packages).unwrap(), name).unwrap();
        assert_eq!(names(&plan), [name]);
        plan[0].clone()
    };
    let other = administer(identity, packages);
    let (first, third) = (large("grande-1"), large("grande-3"));
    thread::scope(|scope| {
        let entry = large("grande-2");
        let (address, other) = (&address, &other);
        scope.spawn(move || {
            let installer = other.installer(None).unwrap();
            install(address, &entry, other, &installer, |_| true).unwrap();
        });
        install(address, &first, administrator, &installer, |_| true).unwrap();
    });
    println!("Due applicazioni grandi installate insieme");
    install(&address, &third, administrator, &installer, |_| true).unwrap();
    println!("Un'altra applicazione grande installata");

    let known = installed(packages).unwrap();
    assert!(index.updates(&known).is_empty());
    assert!(index.plan(&known, "disegno").unwrap().is_empty());
    println!("Applicazioni aggiornate");
}
