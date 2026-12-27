//! Prove dei dischi esterni, collegati e tolti da tools/nova-dev, `external.rs`: i due file vanno cambiati insieme.

use core::time::Duration;

use nova_block::removable;
use nova_file_protocol::{Access, Error, Options, Reply, Request};
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_rt::process::Program;
use nova_usb_driver::MANIFEST;
use nova_vfs::Kind;
use nova_volumes::{
    ADD_CLIENT, ADD_SOURCE, DISK_LOST, DISK_READY, Id, OPEN, REFUSED, Refusal, SOURCE_LOST, State,
    Volume, external,
};

use crate::disks::{LIMIT, ask};
use crate::drivers::Session;
use crate::files::{CREATE, Client, DENIED};
use crate::ipc::{channel, ok};
use crate::volumes::{Manager, expect_closed};

const TEXT: &[u8] = b"scritto da un altro sistema\n";
/// Bastano per tre volumi aperti insieme.
const PAGES: u64 = 5400;
const LARGE: usize = 1_000_003;

/// Client del gestore dei dischi esterni, come una sessione.
struct User {
    channel: Channel,
    event: Event,
}

struct Answer {
    kind: u32,
    data: [u8; Volume::LENGTH],
    length: usize,
    handle: Option<Handle>,
}

fn request(channel: &Channel, kind: u32, data: &[u8]) -> Answer {
    let mut message = Message {
        protocol: external::PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    ok(channel.send(&mut message, None));
    let mut data = [0; Volume::LENGTH];
    let received = ok(channel.receive(&mut data, LIMIT));
    let [handle, ..] = received.handles;
    Answer {
        kind: received.kind,
        data,
        length: received.length,
        handle,
    }
}

impl User {
    fn new(manager: &Manager) -> Self {
        let [channel, far] = ok(Channel::pair());
        manager.send(ADD_CLIENT, &[], Some(far.0));
        let answer = request(&channel, external::WATCH, &[]);
        let (external::WATCHING, Some(event)) = (answer.kind, answer.handle) else {
            panic!("avvisi negati");
        };
        Self {
            channel,
            event: Event(event),
        }
    }

    fn wait(&self) {
        ok(wait(&[&self.event.0], LIMIT));
    }

    fn volume(&self, index: u32) -> Option<Volume> {
        let answer = request(&self.channel, external::LIST, &index.to_le_bytes());
        match answer.kind {
            external::VOLUME => Volume::decode(&answer.data[..answer.length]),
            external::END => None,
            _ => panic!("risposta inattesa"),
        }
    }

    fn open(&self, id: &Id) -> Client {
        self.open_as(external::OPEN, id)
    }

    fn open_as(&self, kind: u32, id: &Id) -> Client {
        let answer = request(&self.channel, kind, id);
        match (answer.kind, answer.handle) {
            (external::OPENED, Some(folder)) => Client::new(Channel(folder)),
            _ => panic!("volume non aperto"),
        }
    }

    /// Chiude un volume: quando non risulta più in uso il disco si può togliere.
    fn close(&self, index: u32, id: &Id) {
        let answer = request(&self.channel, external::CLOSE, id);
        assert!(answer.kind == external::CLOSING, "chiusura negata");
        let end = nova_rt::now() + Duration::from_secs(20);
        while self.volume(index).map(|volume| volume.state) != Some(State::Idle) {
            assert!(nova_rt::now() < end, "volume ancora in uso");
            ok(nova_rt::sleep(Duration::from_millis(10)));
        }
    }

    #[track_caller]
    fn expect_refusal(&self, kind: u32, data: &[u8], reason: Refusal) {
        let answer = request(&self.channel, kind, data);
        assert!(
            answer.kind == external::REFUSED && answer.data[..answer.length] == [reason as u8],
            "rifiuto atteso"
        );
    }
}

pub(crate) fn use_external_disks(handle: u64) {
    let kernel = channel(handle);
    let [first, second] = [(); 2].map(|()| ok(kernel.receive(&mut [], None)));
    let [Some(devices), Some(driver), Some(controller), None] = first.handles else {
        panic!("risorse assenti");
    };
    let [Some(storage), Some(volumes), None, None] = second.handles else {
        panic!("programmi assenti");
    };
    let [devices, driver, storage, volumes] = [devices, driver, storage, volumes].map(Program);
    let controller = nova_rt::device::Device(controller);
    let session = Session::start(&devices, &controller);
    session.add_driver(&MANIFEST, &driver, [0; 2]);

    let manager = Manager::start_with(&volumes, &storage, [0; 2], PAGES);
    let user = User::new(&manager);
    assert!(user.volume(0).is_none(), "disco inventato");
    let source = session.connect(MANIFEST.name);
    let (removable::WATCHING, Some(event)) = ok(ask(&source, removable::WATCH)) else {
        panic!("avvisi negati");
    };
    manager.send_all(ADD_SOURCE, [Some(source.0), Some(event), None, None]);

    expect_news(&manager, DISK_READY, &[0, 0, 0, 0, 1, 0, 0, 0]);
    user.wait();
    let Some(volume) = user.volume(0) else {
        panic!("volume assente");
    };
    assert!((volume.state, volume.sectors) == (State::Idle, 30_720));
    assert!(user.volume(1).is_none(), "volume inventato");
    let client = user.open(&volume.id);
    client.expect_content("Relazione finale.txt", TEXT);
    client.expect_content("relazione FINALE.TXT", TEXT);
    client.expect_large("Vacanze al mare/foto.raw", LARGE);
    let _ = nova_rt::log("Disco esterno letto");

    // Il client non può scrivere, e nemmeno chi ha avviato il gestore.
    assert!(client.try_open(CREATE, "nuovo.txt") == DENIED);
    let owner = Client::new(manager.open(volume.id, Access::ALL, ""));
    let refused = Reply::Error(Error::File(nova_vfs::Error::ReadOnly));
    assert!(owner.try_open(CREATE, "nuovo.txt") == refused);
    drop(owner);
    refuse_bad_requests(&manager, &user);
    let _ = nova_rt::log("Scritture e richieste errate rifiutate");

    let _ = nova_rt::log("Disco esterno da togliere");
    expect_news(&manager, DISK_LOST, &[0; 4]);
    user.wait();
    assert!(user.volume(0).is_none(), "volume ancora presente");
    user.expect_refusal(external::OPEN, &volume.id, Refusal::Missing);
    expect_closed(&client.channel);
    let _ = nova_rt::log("Disco esterno tolto");

    // Il primo non è leggibile, ma non impedisce di usare gli altri.
    expect_news(&manager, DISK_READY, &[0; 8]);
    expect_news(&manager, DISK_READY, &[1, 0, 0, 0, 1, 0, 0, 0]);
    expect_news(&manager, DISK_READY, &[2, 0, 0, 0, 1, 0, 0, 0]);
    expect_news(&manager, DISK_READY, &[3, 0, 0, 0, 1, 0, 0, 0]);
    let Some(volume) = user.volume(0) else {
        panic!("volume assente");
    };
    assert!((volume.disk, volume.sectors) == (1, 32_768));
    let client = user.open(&volume.id);
    client.expect_content("unico.txt", TEXT);
    assert!(client.try_open(Options::READ, "assente") != DENIED);
    let Some(volume) = user.volume(1) else {
        panic!("volume exFAT assente");
    };
    assert!((volume.disk, volume.sectors) == (2, 30_720));
    let exfat = user.open(&volume.id);
    exfat.expect_content("relazione finale.TXT", TEXT);
    exfat.expect_large("Vacanze al mare/foto.raw", LARGE);
    exfat.expect_large("Vacanze al mare/copia.raw", LARGE);
    assert!(exfat.try_open(CREATE, "nuovo.txt") == DENIED);
    let _ = nova_rt::log("Disco exFAT letto");
    let Some(volume) = user.volume(2) else {
        panic!("volume NTFS assente");
    };
    assert!((volume.disk, volume.sectors) == (3, 30_720));
    let ntfs = user.open(&volume.id);
    ntfs.expect_content("relazione finale.TXT", TEXT);
    ntfs.expect_large("Vacanze al mare/foto.raw", LARGE);
    ntfs.expect_large("Vacanze al mare/copia.raw", LARGE);
    ntfs.expect_content("Molti nomi/Nome numero 149.txt", TEXT);
    assert!(ntfs.try_open(CREATE, "nuovo.txt") == DENIED);
    user.expect_refusal(external::CHANGE, &volume.id, Refusal::Unsupported);
    let _ = nova_rt::log("Disco NTFS letto");
    let client = change(&user, 0, client);
    let exfat = change(&user, 1, exfat);
    let _ = nova_rt::log("Dischi FAT ed exFAT modificati");
    let _ = nova_rt::log("Altri dischi esterni provati");

    session.close(&controller);
    let mut lost = [0; 3];
    for _ in 0..5 {
        match manager.receive().kind {
            DISK_LOST => lost[0] += 1,
            SOURCE_LOST => lost[1] += 1,
            _ => lost[2] += 1,
        }
    }
    assert!(lost == [4, 1, 0], "avvisi errati");
    expect_closed(&client.channel);
    expect_closed(&exfat.channel);
    expect_closed(&ntfs.channel);
    drop(user);
    manager.stop();
    let _ = nova_rt::log("Driver dei dischi esterni chiuso");
}

/// Modifica un volume che qualcuno stava leggendo, poi lo riapre in lettura.
fn change(user: &User, index: u32, reader: Client) -> Client {
    let Some(volume) = user.volume(index) else {
        panic!("volume assente");
    };
    user.expect_refusal(external::CHANGE, &volume.id, Refusal::Busy);
    user.close(index, &volume.id);
    expect_closed(&reader.channel);

    let client = user.open_as(external::CHANGE, &volume.id);
    let folder = b"Creata da NOVA OS";
    client.succeed(Request::CreateDirectory { path: folder });
    client.write("Creata da NOVA OS/prova.txt", TEXT);
    client.write("Creata da NOVA OS/Da rinominare", TEXT);
    client.succeed(Request::Rename {
        from: b"Creata da NOVA OS/Da rinominare",
        to: "Creata da NOVA OS/Perché no.txt".as_bytes(),
    });
    client.write("Da eliminare", TEXT);
    let path = b"Da eliminare";
    client.succeed(Request::Remove {
        kind: Kind::File,
        path,
    });
    user.close(index, &volume.id);
    expect_closed(&client.channel);

    let reader = user.open(&volume.id);
    reader.expect_content("Creata da NOVA OS/prova.txt", TEXT);
    reader.expect_content("Creata da NOVA OS/Perché no.txt", TEXT);
    reader
}

#[track_caller]
fn expect_news(manager: &Manager, kind: u32, data: &[u8]) {
    let answer = manager.receive();
    assert!(
        (answer.kind, answer.data()) == (kind, data),
        "avviso errato"
    );
}

fn refuse_bad_requests(manager: &Manager, user: &User) {
    for (kind, data) in [
        (0, &[][..]),
        (external::WATCH, &[0]),
        (external::LIST, &[0; 3]),
        (external::OPEN, &[0; 15]),
        (99, &[]),
    ] {
        user.expect_refusal(kind, data, Refusal::Request);
    }
    user.expect_refusal(external::OPEN, &[7; 16], Refusal::Missing);
    for kind in [ADD_SOURCE, ADD_CLIENT] {
        manager.send(kind, &[], None);
        manager.expect_refusal(Refusal::Request);
    }
    // Le richieste del proprietario non valgono per gli altri: il canale si chiude.
    let other = User::new(manager);
    let mut message = Message {
        protocol: nova_volumes::PROTOCOL,
        kind: OPEN,
        ..Message::default()
    };
    ok(other.channel.send(&mut message, None));
    expect_closed(&other.channel);
    const _: () = assert!(REFUSED != external::REFUSED);
}
