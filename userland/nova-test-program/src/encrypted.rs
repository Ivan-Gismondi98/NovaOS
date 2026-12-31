//! Prove di un volume cifrato, dal gestore dei volumi al servizio dei file.

use core::time::Duration;

use nova_block_client::{RemoteDisk, SECTOR};
use nova_disk_driver::MANIFEST;
use nova_file_protocol::owner::{self, Locked};
use nova_file_protocol::{Access, Request};
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Message};
use nova_rt::process::{Launch, Program};
use nova_volumes::{CLOSE, CLOSED, DISK_LOST, Id, LOCK, Refusal, State, UNLOCK, UNLOCKED};

use crate::drivers::Session;
use crate::files::{Client, FROM_LINUX, FROM_NOVA, VOLUME as PARTITION, partition};
use crate::ipc::{channel, ok};
use crate::volumes::{Manager, expect_closed};

// Gli stessi valori sono in tools/nova-dev, `encrypted.rs`: vanno cambiati insieme.
const PHRASE: &[u8] = "una frase di pr\u{f2}va".as_bytes();
const RECOVERY: &[u8] = b"RECUPERO-DI-PROVA";
/// KiB che servono a provare una frase.
const MEMORY: u32 = 1024;
/// Due servizi e la prova della frase.
const PAGES: u64 = 11_300;

pub(crate) fn use_encrypted_volume(handle: u64) {
    let kernel = channel(handle);
    let [first, second] = [(); 2].map(|()| ok(kernel.receive(&mut [], None)));
    let [Some(devices), Some(driver), Some(storage), Some(disk)] = first.handles else {
        panic!("risorse assenti");
    };
    let [Some(volumes), ..] = second.handles else {
        panic!("programmi assenti");
    };
    let [devices, driver, storage, volumes] = [devices, driver, storage, volumes].map(Program);
    let disk = Device(disk);
    let connect_disk = || {
        let session = Session::start(&devices, &disk);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };

    let session = connect_disk();
    let manager = Manager::start_with(&volumes, &storage, [0; 2], PAGES);
    manager.add_disk(session.connect(MANIFEST.name));
    let Some(id) = manager.volume(0).map(|volume| volume.id) else {
        panic!("volume assente");
    };
    refuse_without_phrase(&manager, id);
    let _ = nova_rt::log("Senza la frase il volume non si apre");

    unlock(&manager, id, PHRASE);
    let client = Client::new(manager.open(id, Access::ALL, ""));
    client.expect_content("documenti/linux.txt", FROM_LINUX);
    client.write("documenti/nova.txt", FROM_NOVA);
    client.write("documenti/prova", b"dati");
    client.succeed(Request::Remove {
        kind: nova_vfs::Kind::File,
        path: b"documenti/prova",
    });
    ask_unlock(&manager, id, MEMORY, PHRASE);
    manager.expect_refusal(Refusal::Busy);
    manager.send(LOCK, &id, None);
    manager.expect_refusal(Refusal::Busy);
    manager.close(id);
    expect_closed(&client.channel);
    let _ = nova_rt::log("Volume cifrato aperto e modificato");

    // La chiave resta nel suo processo: quando il disco torna la frase non serve.
    let reader = Client::new(manager.open(id, Access::READ, ""));
    reader.expect_content("documenti/nova.txt", FROM_NOVA);
    session.close(&disk);
    let lost = manager.receive();
    assert!(lost.kind == DISK_LOST, "avviso");
    expect_closed(&reader.channel);
    while manager.volume(0).map(|volume| volume.state) == Some(State::Closing) {
        ok(nova_rt::sleep(Duration::from_millis(5)));
    }
    let session = connect_disk();
    manager.add_disk(session.connect(MANIFEST.name));
    let client = Client::new(manager.open(id, Access::ALL, ""));
    client.expect_content("documenti/nova.txt", FROM_NOVA);
    client.write("documenti/ultimo.txt", FROM_NOVA);
    manager.close(id);
    let _ = nova_rt::log("Disco cifrato perso e ritrovato");

    manager.send(LOCK, &id, None);
    manager.request(id, Access::READ, "");
    manager.expect_refusal(Refusal::Locked);
    manager.send(LOCK, &id, None);
    manager.expect_refusal(Refusal::Missing);
    unlock(&manager, id, RECOVERY);
    let client = Client::new(manager.open(id, Access::READ, ""));
    client.expect_content("documenti/ultimo.txt", FROM_NOVA);
    manager.send(CLOSE, &id, None);
    assert!(manager.receive().kind == CLOSED, "chiusura");
    manager.stop();
    let _ = nova_rt::log("Volume bloccato e riaperto con la chiave di recupero");

    measure(&session, &storage);
    session.close(&disk);
}

fn ask_unlock(manager: &Manager, id: Id, memory: u32, secret: &[u8]) {
    let mut data = [0; 64];
    let length = 20 + secret.len();
    data[..16].copy_from_slice(&id);
    data[16..20].copy_from_slice(&memory.to_le_bytes());
    data[20..length].copy_from_slice(secret);
    manager.send(UNLOCK, &data[..length], None);
}

/// Esito di una frase.
fn try_unlock(manager: &Manager, id: Id, memory: u32, secret: &[u8]) -> u8 {
    ask_unlock(manager, id, memory, secret);
    let answer = manager.receive();
    let [volume @ .., result] = answer.data() else {
        panic!("risposta vuota");
    };
    assert!(answer.kind == UNLOCKED && volume == id, "risposta inattesa");
    *result
}

#[track_caller]
fn unlock(manager: &Manager, id: Id, secret: &[u8]) {
    let result = try_unlock(manager, id, MEMORY, secret);
    assert!(result == 0, "volume non aperto");
}

fn refuse_without_phrase(manager: &Manager, id: Id) {
    let expect_locked = || {
        manager.request(id, Access::ALL, "");
        manager.expect_refusal(Refusal::Locked);
    };
    expect_locked();
    manager.send(UNLOCK, &id, None);
    manager.expect_refusal(Refusal::Request);
    ask_unlock(manager, [9; 16], MEMORY, PHRASE);
    manager.expect_refusal(Refusal::Missing);
    let wrong = try_unlock(manager, id, MEMORY, b"una frase di prova");
    assert!(wrong == Locked::Secret as u8, "frase sbagliata");
    let little = try_unlock(manager, id, MEMORY / 2, PHRASE);
    assert!(little == Locked::Memory as u8, "memoria insufficiente");
    // L'altra partizione non è cifrata.
    let Some(other) = manager.volume(1) else {
        panic!("volume assente");
    };
    let plain = try_unlock(manager, other.id, MEMORY, PHRASE);
    assert!(plain == Locked::Unsupported as u8, "volume non cifrato");
    expect_locked();
}

/// Legge gli stessi settori con e senza la cifratura, per lo stesso percorso.
fn measure(session: &Session, storage: &Program) {
    const PART: usize = 128 * 1024;
    const PARTS: usize = 64;
    let mut part = alloc::vec![0; PART];
    let mut speed = |disk: Channel| {
        let Ok(mut disk) = RemoteDisk::new(disk) else {
            panic!("disco non raggiungibile");
        };
        let start = nova_rt::now();
        for index in 0..PARTS {
            let sector = (index * PART / SECTOR) as u64;
            assert!(disk.read(sector, &mut part).is_ok(), "lettura non riuscita");
        }
        let elapsed = (nova_rt::now() - start).as_micros().max(1) as usize;
        PART * PARTS * 1000 / elapsed
    };
    let plain = speed(partition(session, PARTITION));

    let [near, far] = ok(Channel::pair());
    let launch = Launch {
        pages: 2000,
        stack_pages: 128,
        ..Launch::ORDINARY
    };
    let process = ok(storage.start_with(&launch, Some(far.0)));
    let mut data = [0; 64];
    let length = 4 + PHRASE.len();
    data[..4].copy_from_slice(&MEMORY.to_le_bytes());
    data[4..length].copy_from_slice(PHRASE);
    let send = |kind, data: &[u8], handle: Channel| {
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind,
            data,
            handles: [Some(handle.0), None, None, None],
        };
        ok(near.send(&mut message, None));
    };
    send(
        owner::UNLOCK,
        &data[..length],
        partition(session, PARTITION),
    );
    let answer = ok(near.receive(&mut [0], None));
    assert!(answer.kind == owner::READY, "volume non aperto");
    let [client, server] = ok(Channel::pair());
    send(owner::CLIENT, &[], server);
    let encrypted = speed(client);
    drop(near);
    ok(nova_rt::ipc::wait(&[&process.0], None));
    let _ = nova_rt::log_format(format_args!(
        "Velocità misurata: {plain} kB/s senza cifratura, {encrypted} kB/s con la cifratura"
    ));
}
