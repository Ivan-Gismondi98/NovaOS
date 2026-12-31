//! Prove dei dischi esterni, collegati e tolti da tools/nova-dev, `external.rs`: i due file vanno cambiati insieme.

use core::time::Duration;

use nova_block::removable;
use nova_block_client::RemoteDisk;
use nova_file_protocol::{Access, Error, MAX_LENGTH, Options, PROTOCOL, Reply, Request};
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_rt::process::{Priority, Program};
use nova_usb_driver::MANIFEST;
use nova_vfs::Kind;
use nova_volumes::external::{Area, Disk, DiskState, Losses, MAX_NAME};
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
const PAGES: u64 = 12_900;
/// In settori.
const MIB: u64 = 2048;
/// Ogni parte del disco diviso.
const PART: u64 = 16 * MIB;
const LARGE: usize = 1_000_003;

/// Client del gestore dei dischi esterni, come una sessione.
struct User {
    channel: Channel,
    event: Event,
}

struct Answer {
    kind: u32,
    data: [u8; MAX_NAME],
    length: usize,
    handle: Option<Handle>,
    /// Solo in una riparazione.
    second: Option<Handle>,
}

/// Nome dei volumi creati durante la prova.
const NEW_NAME: &str = "Città 1";

fn request(channel: &Channel, kind: u32, data: &[u8]) -> Answer {
    let mut message = Message {
        protocol: external::PROTOCOL,
        kind,
        data,
        ..Message::default()
    };
    ok(channel.send(&mut message, None));
    let mut data = [0; MAX_NAME];
    let received = ok(channel.receive(&mut data, LIMIT));
    let [handle, second, ..] = received.handles;
    Answer {
        kind: received.kind,
        data,
        length: received.length,
        handle,
        second,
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

    fn disk(&self, index: u32) -> Option<Disk> {
        let answer = request(&self.channel, external::LIST_DISKS, &index.to_le_bytes());
        match answer.kind {
            external::DISK => Disk::decode(&answer.data[..answer.length]),
            external::END => None,
            _ => panic!("risposta inattesa"),
        }
    }

    #[track_caller]
    fn expect_name(&self, id: &Id, name: &str) {
        let answer = request(&self.channel, external::NAME, id);
        assert!(answer.kind == external::NAMED, "nome negato");
        assert!(
            answer.data[..answer.length] == *name.as_bytes(),
            "nome errato"
        );
    }

    fn losses(&self) -> Losses {
        let answer = request(&self.channel, external::LOSSES, &[]);
        assert!(answer.kind == external::LOST, "risposta inattesa");
        match Losses::decode(&answer.data[..answer.length]) {
            Some(losses) => losses,
            None => panic!("risposta errata"),
        }
    }

    fn open(&self, id: &Id) -> Client {
        self.open_as(external::OPEN, id)
    }

    fn open_as(&self, kind: u32, id: &Id) -> Client {
        let answer = request(&self.channel, kind, id);
        match (answer.kind, answer.handle) {
            (external::OPENED, Some(folder)) => Client::new(Channel(folder)),
            _ => panic!("volume non aperto: {} {}", answer.kind, answer.data[0]),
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
    let session = Session::start_with(&devices, &controller, Priority::Supervisor);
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
    // Anche mentre qualcuno usa il volume.
    user.expect_name(&volume.id, "LE MIE FOTO");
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
    user.expect_refusal(external::NAME, &volume.id, Refusal::Missing);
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
    user.expect_name(&volume.id, "");
    let client = user.open(&volume.id);
    client.expect_content("unico.txt", TEXT);
    assert!(client.try_open(Options::READ, "assente") != DENIED);
    let Some(volume) = user.volume(1) else {
        panic!("volume exFAT assente");
    };
    assert!((volume.disk, volume.sectors) == (2, 30_720));
    user.expect_name(&volume.id, "PROVA");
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
    // La memoria del gestore basta per tre servizi.
    let Some(volume) = user.volume(1) else {
        panic!("volume exFAT assente");
    };
    user.close(1, &volume.id);
    prepare_disk(&manager, &user);
    let _ = nova_rt::log("Disco illeggibile preparato");
    split_disk(&manager, &user);
    let _ = nova_rt::log("Disco diviso");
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

    fill(user, index, &volume.id);

    let reader = user.open(&volume.id);
    reader.expect_content("Creata da NOVA OS/prova.txt", TEXT);
    reader.expect_content("Creata da NOVA OS/Perché no.txt", TEXT);
    reader
}

/// Cancella il primo disco, che non era leggibile, due volte e con formati diversi.
fn prepare_disk(manager: &Manager, user: &User) {
    let disks = [0, 1, 2, 3].map(|index| match user.disk(index) {
        Some(disk) => disk,
        None => panic!("disco assente"),
    });
    assert!(user.disk(4).is_none(), "disco inventato");
    assert!(disks.map(|disk| disk.number) == [0, 1, 2, 3]);
    let [disk, used, ..] = disks;
    assert!(disk.state == DiskState::Unreadable && used.state == DiskState::Readable);
    let data = |disk: &Disk, format| {
        let mut data = [format; 17 + NEW_NAME.len()];
        data[..16].copy_from_slice(&disk.key());
        data[17..].copy_from_slice(NEW_NAME.as_bytes());
        data
    };
    let refuse = |disk: &Disk, format, reason| {
        user.expect_refusal(external::PREPARE, &data(disk, format), reason);
    };
    refuse(&disk, 0, Refusal::Request);
    refuse(&used, 1, Refusal::Busy);
    // Troppo piccolo per questo formato.
    refuse(&disks[2], 2, Refusal::Unsupported);
    user.expect_refusal(external::PREPARE, &disk.key(), Refusal::Request);
    let mut strange = data(&disk, 1);
    strange[17] = b'/';
    user.expect_refusal(external::PREPARE, &strange, Refusal::Request);
    // Un disco collegato in un altro momento, o di un'altra dimensione.
    for (connection, sectors) in [(1, 0), (0, 1)] {
        let other = Disk {
            connection: disk.connection + connection,
            sectors: disk.sectors + sectors,
            ..disk
        };
        refuse(&other, 1, Refusal::Missing);
    }

    let mut old = disk;
    for format in [2, 1] {
        let answer = request(&user.channel, external::PREPARE, &data(&old, format));
        assert!(answer.kind == external::PREPARING, "preparazione negata");
        refuse(&old, format, Refusal::Busy);
        assert!(user.volume(3).is_none(), "volume di un disco cancellato");
        expect_news(manager, DISK_READY, &[0, 0, 0, 0, 1, 0, 0, 0]);
        let Some(new) = user.disk(0) else {
            panic!("disco assente");
        };
        assert!(new.state == DiskState::Readable && new.connection != old.connection);
        refuse(&old, format, Refusal::Missing);
        let Some(volume) = user.volume(3) else {
            panic!("volume nuovo assente");
        };
        assert!((volume.disk, volume.state) == (0, State::Idle));
        user.expect_name(&volume.id, NEW_NAME);
        fill(user, 3, &volume.id);
        if format == 2 {
            let Some(other) = user.volume(1) else {
                panic!("volume assente");
            };
            repair(user, &volume, &other);
            old = lose_changes(manager, user, &volume.id);
        }
    }
}

/// Prende un volume per ripararlo: intanto nessun altro lo usa, e solo chi ne ha il diritto può farlo.
fn repair(user: &User, volume: &Volume, other: &Volume) {
    let key = |volume: &Volume, connection: u32| {
        let mut data = [0; 20];
        data[..16].copy_from_slice(&volume.id);
        data[16..].copy_from_slice(&(volume.connection + connection).to_le_bytes());
        data
    };
    let share = |channel: &Channel, kind| {
        let answer = request(channel, kind, &[]);
        let (external::OPENED, Some(channel)) = (answer.kind, answer.handle) else {
            panic!("collegamento negato");
        };
        User {
            channel: Channel(channel),
            event: ok(Event::new()),
        }
    };
    // Le applicazioni ricevono un collegamento senza il diritto, che non possono recuperare.
    let application = share(&user.channel, external::SHARE);
    application.expect_refusal(external::REPAIR, &key(volume, 0), Refusal::Request);
    application.expect_refusal(external::SHARE_REPAIR, &[], Refusal::Request);
    drop(application);
    let program = share(&user.channel, external::SHARE_REPAIR);
    let refuse = |data: &[u8], reason| program.expect_refusal(external::REPAIR, data, reason);
    refuse(&volume.id, Refusal::Request);
    refuse(&key(volume, 1), Refusal::Missing);
    // Non è di Linux.
    refuse(&key(other, 0), Refusal::Unsupported);
    let client = user.open(&volume.id);
    refuse(&key(volume, 0), Refusal::Busy);
    user.close(3, &volume.id);
    expect_closed(&client.channel);

    let answer = request(&program.channel, external::REPAIR, &key(volume, 0));
    let (external::REPAIRING, Some(partition), Some(end)) =
        (answer.kind, answer.handle, answer.second)
    else {
        panic!("riparazione negata");
    };
    let state = || user.volume(3).map(|volume| volume.state);
    assert!(state() == Some(State::Active), "stato errato");
    refuse(&key(volume, 0), Refusal::Busy);
    for kind in [external::OPEN, external::CHANGE] {
        user.expect_refusal(kind, &volume.id, Refusal::Busy);
    }
    user.expect_refusal(external::DELETE, &key(volume, 0), Refusal::Busy);
    let Ok(mut partition) = RemoteDisk::new(Channel(partition)) else {
        panic!("partizione negata");
    };
    assert!(partition.description().sectors == volume.sectors);
    let mut sector = [0; 512];
    assert!(partition.read(2, &mut sector).is_ok());
    assert!(sector[56..58] == [0x53, 0xEF], "non è la partizione");
    // Fuori non arriva.
    assert!(partition.read(volume.sectors, &mut sector).is_err());
    drop(partition);
    drop(end);
    let limit = nova_rt::now() + Duration::from_secs(20);
    while state() != Some(State::Idle) {
        assert!(nova_rt::now() < limit, "volume ancora in uso");
        ok(nova_rt::sleep(Duration::from_millis(10)));
    }
}

/// Elimina il volume del primo disco e ne crea tre, poi elimina quello in mezzo.
fn split_disk(manager: &Manager, user: &User) {
    let disk = || match user.disk(0) {
        Some(disk) => disk,
        None => panic!("disco assente"),
    };
    let last = |index| match user.volume(index) {
        Some(volume) => volume,
        None => panic!("volume assente"),
    };
    let free = |index: u32| {
        let mut data = [0; 20];
        data[..16].copy_from_slice(&disk().key());
        data[16..].copy_from_slice(&index.to_le_bytes());
        let answer = request(&user.channel, external::LIST_FREE, &data);
        match answer.kind {
            external::FREE_AREA => Area::decode(&answer.data[..answer.length]),
            external::END => None,
            _ => panic!("spazio negato"),
        }
    };
    let delete = |volume: &Volume, connection: u32| {
        let mut data = [0; 20];
        data[..16].copy_from_slice(&volume.id);
        data[16..].copy_from_slice(&(volume.connection + connection).to_le_bytes());
        data
    };
    let create = |area: Area, format: u8| {
        let mut data = [format; 33 + NEW_NAME.len()];
        data[..16].copy_from_slice(&disk().key());
        data[16..32].copy_from_slice(&area.encode());
        data[33..].copy_from_slice(NEW_NAME.as_bytes());
        data
    };
    let remove = |volume: &Volume, count: u8| {
        let answer = request(&user.channel, external::DELETE, &delete(volume, 0));
        assert!(answer.kind == external::DELETED, "eliminazione negata");
        expect_news(manager, DISK_READY, &[0, 0, 0, 0, count, 0, 0, 0]);
    };

    let whole = last(3);
    assert!(free(0).is_none(), "spazio inventato");
    let client = user.open(&whole.id);
    user.expect_refusal(external::DELETE, &delete(&whole, 0), Refusal::Busy);
    user.close(3, &whole.id);
    expect_closed(&client.channel);
    user.expect_refusal(external::DELETE, &delete(&whole, 1), Refusal::Missing);
    user.expect_refusal(external::DELETE, &whole.id, Refusal::Request);
    // Nel formato precedente, che si può solo leggere.
    let other = last(1);
    assert!(other.disk == 2, "disco inatteso");
    user.expect_refusal(external::DELETE, &delete(&other, 0), Refusal::Table);
    remove(&whole, 0);
    assert!(user.volume(3).is_none(), "volume ancora presente");
    user.expect_refusal(external::DELETE, &delete(&whole, 0), Refusal::Missing);

    let all = Area {
        first: MIB,
        sectors: whole.sectors,
    };
    assert!(free(0) == Some(all) && free(1).is_none(), "spazio errato");
    for (first, sectors, format, reason) in [
        (0, 16 * MIB, 1, Refusal::Request),
        (MIB + 8, 16 * MIB, 1, Refusal::Request),
        (MIB, 16 * MIB + 8, 1, Refusal::Request),
        (MIB, all.sectors + MIB, 1, Refusal::Request),
        (2 * MIB, all.sectors, 1, Refusal::Request),
        (u64::MAX - MIB + 1, 16 * MIB, 1, Refusal::Request),
        (MIB, 16 * MIB, 0, Refusal::Request),
        (MIB, 13 * MIB, 1, Refusal::Unsupported),
        (MIB, all.sectors - MIB, 2, Refusal::Unsupported),
    ] {
        let data = create(Area { first, sectors }, format);
        user.expect_refusal(external::CREATE, &data, reason);
    }
    // Ognuno all'inizio dello spazio rimasto.
    for count in 1..=3 {
        let Some(area) = free(0) else {
            panic!("spazio esaurito");
        };
        let data = create(
            Area {
                sectors: PART,
                ..area
            },
            1,
        );
        let answer = request(&user.channel, external::CREATE, &data);
        assert!(answer.kind == external::PREPARING, "creazione negata");
        assert!(user.volume(3).is_none(), "volume durante una creazione");
        expect_news(manager, DISK_READY, &[0, 0, 0, 0, count, 0, 0, 0]);
        let index = 2 + u32::from(count);
        let volume = last(index);
        assert!((volume.disk, volume.sectors) == (0, PART));
        user.expect_name(&volume.id, NEW_NAME);
        fill(user, index, &volume.id);
    }
    remove(&last(4), 2);
    let middle = Area {
        first: MIB + PART,
        sectors: PART,
    };
    assert!(free(0) == Some(middle), "spazio errato");
}

/// Il disco viene tolto mentre un programma vi scrive, poi ricollegato.
fn lose_changes(manager: &Manager, user: &User, id: &Id) -> Disk {
    assert!(user.losses() == Losses::default(), "modifiche già perse");
    let client = user.open_as(external::CHANGE, id);
    let _ = nova_rt::log("Disco da togliere durante una scrittura");
    let path = "Cartella perduta".as_bytes();
    let requests = [
        Request::CreateDirectory { path },
        Request::Remove {
            kind: Kind::Directory,
            path,
        },
    ];
    let mut requests = requests.iter().cycle();
    while requests
        .next()
        .is_some_and(|request| succeeds(&client.channel, request))
    {}
    expect_news(manager, DISK_LOST, &[0; 4]);
    let end = nova_rt::now() + Duration::from_secs(20);
    while user.losses().count == 0 {
        assert!(nova_rt::now() < end, "modifiche perse senza avviso");
        ok(nova_rt::sleep(Duration::from_millis(10)));
    }
    let expected = Losses {
        count: 1,
        volume: *id,
    };
    assert!(user.losses() == expected, "avviso errato");
    let _ = nova_rt::log("Disco tolto durante una scrittura");

    expect_news(manager, DISK_READY, &[0, 0, 0, 0, 1, 0, 0, 0]);
    let client = user.open(id);
    client.expect_content("Creata da NOVA OS/prova.txt", TEXT);
    user.close(3, id);
    match user.disk(0) {
        Some(disk) => disk,
        None => panic!("disco assente"),
    }
}

/// Falso anche se il canale è chiuso.
fn succeeds(channel: &Channel, request: &Request<'_>) -> bool {
    let mut data = [0; MAX_LENGTH];
    let Some((kind, length)) = request.encode(&mut data) else {
        return false;
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind,
        data: &data[..length],
        ..Message::default()
    };
    if channel.send(&mut message, None).is_err() {
        return false;
    }
    let received = channel.receive(&mut data, LIMIT);
    received.is_ok_and(|received| {
        Reply::decode(received.kind, &data[..received.length]) == Some(Reply::Done)
    })
}

/// Crea, rinomina ed elimina file, poi chiude il volume.
fn fill(user: &User, index: u32, id: &Id) {
    let client = user.open_as(external::CHANGE, id);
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
    user.close(index, id);
    expect_closed(&client.channel);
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
        (external::NAME, &[0; 15]),
        (external::LOSSES, &[0]),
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
