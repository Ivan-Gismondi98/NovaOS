//! Prove del gestore dei volumi, con un disco vero e con un servizio dei file difettoso.

use core::time::Duration;

use nova_disk_driver::MANIFEST;
use nova_file_protocol::{Access, Error, Options, Reply, Request, owner};
use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Launch, Outcome, Process, Program};
use nova_supervision::MAX_FAILURES;
use nova_volumes::{
    ADD_DISK, CLOSE, CLOSED, DISK_LOST, DISK_READY, END, Id, LIST, MAX_OPEN, OPEN, OPENED,
    OpenRequest, PROTECT, PROTOCOL, REFUSED, Refusal, SET_PROGRAM, State, VOLUME, Volume,
};

use crate::behavior::Behavior;
use crate::drivers::Session;
use crate::files::{CREATE, Client, DENIED, FROM_LINUX, FROM_NOVA, VOLUME as PARTITION};
use crate::ipc::{channel, ok};

const READ_ONLY: Error = Error::File(nova_vfs::Error::ReadOnly);
const LIMIT: Option<Duration> = Some(Duration::from_secs(50));
/// Pagine del gestore e dei servizi che avvia.
const STACK_PAGES: u32 = 64;
/// Pagine del gestore, comprese quelle dei servizi dei file.
const PAGES: u64 = 9100;

/// Gestore dei volumi in esecuzione.
pub(crate) struct Manager {
    owner: Channel,
    process: Process,
}

pub(crate) struct Answer {
    pub(crate) kind: u32,
    data: [u8; Volume::LENGTH],
    length: usize,
    handle: Option<Handle>,
}

impl Answer {
    pub(crate) fn data(&self) -> &[u8] {
        &self.data[..self.length]
    }
}

impl Manager {
    pub(crate) fn start(program: &Program, storage: &Program, arguments: [u64; 2]) -> Self {
        Self::start_with(program, storage, arguments, PAGES)
    }

    pub(crate) fn start_with(
        program: &Program,
        storage: &Program,
        arguments: [u64; 2],
        pages: u64,
    ) -> Self {
        let launch = Launch {
            pages,
            stack_pages: STACK_PAGES,
            ..Launch::ORDINARY
        };
        let [near, far] = ok(Channel::pair());
        let manager = Self {
            owner: near,
            process: ok(program.start_with(&launch, Some(far.0))),
        };
        let mut data = [0; 16];
        data[..8].copy_from_slice(&arguments[0].to_le_bytes());
        data[8..].copy_from_slice(&arguments[1].to_le_bytes());
        let copy = ok(storage.0.duplicate(Rights::START | Rights::TRANSFER));
        manager.send(SET_PROGRAM, &data, Some(copy));
        manager
    }

    pub(crate) fn send(&self, kind: u32, data: &[u8], handle: Option<Handle>) {
        self.send_message(kind, data, [handle, None, None, None]);
    }

    pub(crate) fn send_all(&self, kind: u32, handles: [Option<Handle>; 4]) {
        self.send_message(kind, &[], handles);
    }

    fn send_message(&self, kind: u32, data: &[u8], handles: [Option<Handle>; 4]) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            handles,
        };
        ok(self.owner.send(&mut message, None));
    }

    pub(crate) fn receive(&self) -> Answer {
        let mut data = [0; Volume::LENGTH];
        let received = ok(self.owner.receive(&mut data, LIMIT));
        assert!(received.protocol == PROTOCOL, "protocollo errato");
        let [handle, ..] = received.handles;
        Answer {
            kind: received.kind,
            data,
            length: received.length,
            handle,
        }
    }

    #[track_caller]
    pub(crate) fn expect_refusal(&self, reason: Refusal) {
        let answer = self.receive();
        assert!(
            answer.kind == REFUSED && answer.data() == [reason as u8],
            "rifiuto atteso"
        );
    }

    pub(crate) fn add_disk(&self, disk: Channel) {
        self.send(ADD_DISK, &0_u32.to_le_bytes(), Some(disk.0));
        let answer = self.receive();
        assert!(
            answer.kind == DISK_READY && answer.data() == [0, 0, 0, 0, 2, 0, 0, 0],
            "partizioni errate"
        );
    }

    pub(crate) fn volume(&self, index: u32) -> Option<Volume> {
        self.send(LIST, &index.to_le_bytes(), None);
        let answer = self.receive();
        match answer.kind {
            VOLUME => Volume::decode(answer.data()),
            END => None,
            _ => panic!("risposta inattesa"),
        }
    }

    #[track_caller]
    fn expect_states(&self, expected: [State; 2]) {
        let states = [0, 1].map(|index| self.volume(index).map(|volume| volume.state));
        assert!(states == expected.map(Some), "stato errato");
    }

    pub(crate) fn request(&self, id: Id, access: Access, path: &str) {
        let request = OpenRequest {
            id,
            access,
            path: path.as_bytes(),
        };
        let mut buffer = [0; MAX_OPEN];
        let Some(data) = request.encode(&mut buffer) else {
            panic!("percorso troppo lungo");
        };
        self.send(OPEN, data, None);
    }

    pub(crate) fn open(&self, id: Id, access: Access, path: &str) -> Channel {
        self.request(id, access, path);
        match self.receive() {
            Answer {
                kind: OPENED,
                handle: Some(handle),
                ..
            } => Channel(handle),
            _ => panic!("volume non aperto"),
        }
    }

    pub(crate) fn close(&self, id: Id) {
        self.send(CLOSE, &id, None);
        let answer = self.receive();
        let mut expected = [0; 17];
        expected[..16].copy_from_slice(&id);
        assert!(
            answer.kind == CLOSED && answer.data() == expected,
            "chiusura errata"
        );
    }

    pub(crate) fn stop(self) {
        drop(self.owner);
        ok(wait(&[&self.process.0], LIMIT));
        let outcome = ok(self.process.outcome());
        assert!(
            outcome == Some(Outcome::Exited(0)),
            "gestore dei volumi interrotto"
        );
    }
}

pub(crate) fn expect_closed(channel: &Channel) {
    assert!(channel.receive(&mut [], LIMIT).is_err(), "canale aperto");
}

pub(crate) fn use_volumes(handle: u64) {
    let kernel = channel(handle);
    let [first, second] = [(); 2].map(|()| ok(kernel.receive(&mut [], None)));
    let [Some(devices), Some(driver), Some(storage), Some(disk)] = first.handles else {
        panic!("risorse assenti");
    };
    let [Some(volumes), Some(faulty), None, None] = second.handles else {
        panic!("programmi assenti");
    };
    let [devices, driver, storage, volumes, faulty] =
        [devices, driver, storage, volumes, faulty].map(Program);
    let disk = Device(disk);
    let connect_disk = || {
        let session = Session::start(&devices, &disk);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };

    let session = connect_disk();
    let manager = Manager::start(&volumes, &storage, [0; 2]);
    refuse_bad_requests(&manager);
    manager.add_disk(session.connect(MANIFEST.name));
    let [Some(volume), Some(empty), None] = [0, 1, 2].map(|index| manager.volume(index)) else {
        panic!("volumi errati");
    };
    assert!((volume.number, volume.sectors) == (0, PARTITION.end - PARTITION.start));
    assert!((empty.number, empty.sectors) == (1, 2048));
    manager.expect_states([State::Idle; 2]);
    let _ = nova_rt::log("Volumi trovati");

    use_folders(&manager, volume.id);
    // La seconda partizione non contiene un filesystem.
    let channel = manager.open(empty.id, Access::ALL, "");
    expect_closed(&channel);
    // Il canale si chiude poco prima che il gestore veda la fine del servizio.
    let end = nova_rt::now() + Duration::from_secs(10);
    while manager.volume(1).map(|volume| volume.state) == Some(State::Active) {
        assert!(nova_rt::now() < end, "servizio ancora attivo");
        ok(nova_rt::sleep(Duration::from_millis(10)));
    }
    manager.request(empty.id, Access::ALL, "");
    manager.expect_refusal(Refusal::Failed);
    manager.expect_states([State::Active, State::Failed]);
    let _ = nova_rt::log("Volumi aperti con permessi");

    // Chiudere un volume rende permanente ciò che contiene e scollega chi lo usa.
    let client = Client::new(manager.open(volume.id, Access::ALL, ""));
    client.write("documenti/nova.txt", FROM_NOVA);
    manager.close(volume.id);
    expect_closed(&client.channel);
    manager.send(CLOSE, &volume.id, None);
    manager.expect_refusal(Refusal::Missing);
    manager.expect_states([State::Idle, State::Failed]);
    let reader = Client::new(manager.open(volume.id, Access::READ, "documenti"));
    reader.expect_content("nova.txt", FROM_NOVA);
    let _ = nova_rt::log("Chiusura di un volume provata");

    // Il disco scompare durante l'uso, poi torna.
    session.close(&disk);
    let lost = manager.receive();
    assert!(lost.kind == DISK_LOST && lost.data() == [0; 4], "avviso");
    expect_closed(&reader.channel);
    while manager.volume(0).map(|volume| volume.state) == Some(State::Closing) {
        ok(nova_rt::sleep(Duration::from_millis(5)));
    }
    manager.expect_states([State::Missing; 2]);
    manager.request(volume.id, Access::READ, "");
    manager.expect_refusal(Refusal::Missing);
    let session = connect_disk();
    manager.add_disk(session.connect(MANIFEST.name));
    manager.expect_states([State::Idle; 2]);
    let client = Client::new(manager.open(volume.id, Access::ALL, ""));
    client.expect_content("documenti/nova.txt", FROM_NOVA);
    client.write("documenti/ultimo.txt", FROM_NOVA);
    manager.stop();
    expect_closed(&client.channel);
    let _ = nova_rt::log("Disco perso e ritrovato");

    // Un volume protetto si può solo leggere, con qualunque permesso.
    let manager = Manager::start(&volumes, &storage, [0; 2]);
    manager.add_disk(session.connect(MANIFEST.name));
    manager.send(PROTECT, &[1; 16], None);
    manager.expect_refusal(Refusal::Missing);
    manager.send(PROTECT, &volume.id, None);
    let client = Client::new(manager.open(volume.id, Access::ALL, ""));
    client.expect_content("documenti/ultimo.txt", FROM_NOVA);
    assert!(client.try_open(CREATE, "documenti/altro.txt") == Reply::Error(READ_ONLY));
    manager.send(PROTECT, &volume.id, None);
    manager.expect_refusal(Refusal::Busy);
    manager.stop();
    let _ = nova_rt::log("Volume protetto provato");

    // Un'applicazione continua a usare i suoi file quando il servizio riparte.
    let manager = Manager::start(&volumes, &storage, [RESUMED_REQUESTS, 0]);
    manager.add_disk(session.connect(MANIFEST.name));
    resume_files(&manager, volume.id);
    manager.stop();
    let manager = Manager::start(&volumes, &storage, [0; 2]);
    manager.add_disk(session.connect(MANIFEST.name));
    let client = Client::new(manager.open(volume.id, Access::ALL, ""));
    client.expect_content("documenti/salvato", b"nova");
    manager.stop();
    let _ = nova_rt::log("Servizio dei file ripreso");

    // Un servizio che si interrompe sempre non viene riavviato senza fine.
    let arguments = [Behavior::FaultyStorage as u64, 0];
    let manager = Manager::start(&volumes, &faulty, arguments);
    manager.add_disk(session.connect(MANIFEST.name));
    let mut failures = 0;
    loop {
        manager.request(volume.id, Access::ALL, "");
        let answer = manager.receive();
        match (answer.kind, answer.handle, &answer.data[..1]) {
            (OPENED, Some(handle), _) => {
                expect_closed(&Channel(handle));
                failures += 1;
            }
            (REFUSED, None, [reason]) if *reason == Refusal::Busy as u8 => {
                ok(nova_rt::sleep(Duration::from_millis(5)));
            }
            (REFUSED, None, [reason]) if *reason == Refusal::Failed as u8 => break,
            _ => panic!("risposta inattesa"),
        }
    }
    assert!(failures == MAX_FAILURES, "tentativi errati");
    manager.expect_states([State::Failed, State::Idle]);
    manager.stop();
    session.close(&disk);
    let _ = nova_rt::log("Servizi interrotti provati");
}

/// Richieste dopo le quali il servizio s'interrompe: quelle di ogni parte di [`resume_files`].
const RESUMED_REQUESTS: u64 = 7;

fn resume_files(manager: &Manager, id: Id) {
    let lost = Reply::Error(Error::File(nova_vfs::Error::Device));
    // Le modifiche diventano permanenti dopo un secondo senza richieste.
    let wait_until_saved = || ok(nova_rt::sleep(Duration::from_secs(3)));
    let client = Client::new(manager.open(id, Access::ALL, ""));
    let old = client.open(Options::READ, "documenti/linux.txt");
    let saved = client.open(CREATE, "documenti/salvato");
    assert!(client.write_part(saved, 0, b"nuvo") == Reply::Count(4));
    wait_until_saved();
    client.expect_part(old, FROM_LINUX);
    client.expect_part(old, FROM_LINUX);
    // Il servizio s'interrompe: solo questa richiesta non riesce, e non occorre chiedere un altro canale.
    assert!(client.read_part(old, 1) == lost, "interruzione attesa");

    client.expect_part(old, FROM_LINUX);
    assert!(client.write_part(saved, 1, b"ova") == Reply::Count(3));
    wait_until_saved();
    let new = client.open(CREATE, "documenti/nuovo");
    assert!(client.write_part(new, 0, b"x") == Reply::Count(1));
    client.expect_part(old, FROM_LINUX);
    client.expect_part(old, FROM_LINUX);
    // Questa volta c'erano modifiche non ancora permanenti: chi scriveva deve saperlo.
    assert!(client.read_part(old, 1) == lost, "interruzione attesa");

    client.expect_part(old, FROM_LINUX);
    for file in [saved, new] {
        assert!(client.write_part(file, 0, b"x") == lost, "file perduto");
    }
    for file in [new, saved, old] {
        client.succeed(Request::Close { file });
    }
    manager.expect_states([State::Active, State::Idle]);
}

fn refuse_bad_requests(manager: &Manager) {
    for (kind, data) in [
        (0, &[][..]),
        (SET_PROGRAM, &[0; 16]),
        (ADD_DISK, &[0; 4]),
        (LIST, &[0; 3]),
        (OPEN, &[0; 16]),
        (CLOSE, &[0; 15]),
        (PROTECT, &[0; 15]),
        (99, &[0; 40]),
    ] {
        manager.send(kind, data, None);
        manager.expect_refusal(Refusal::Request);
    }
    assert!(manager.volume(0).is_none(), "volume inventato");
    manager.request([1; 16], Access::ALL, "");
    manager.expect_refusal(Refusal::Missing);
    // Un canale che non porta a un disco.
    let [near, far] = ok(Channel::pair());
    drop(near);
    manager.send(ADD_DISK, &[0; 4], Some(far.0));
    manager.expect_refusal(Refusal::Missing);
}

fn use_folders(manager: &Manager, id: Id) {
    let client = Client::new(manager.open(id, Access::ALL, ""));
    client.expect_content("documenti/linux.txt", FROM_LINUX);
    let reader = Client::new(manager.open(id, Access::READ, "documenti"));
    reader.expect_content("linux.txt", FROM_LINUX);
    assert!(reader.try_open(CREATE, "linux.txt") == DENIED);
    client.write("documenti/prova", b"dati");
    reader.expect_content("prova", b"dati");
    client.succeed(Request::Remove {
        kind: nova_vfs::Kind::File,
        path: b"documenti/prova",
    });
    // Una cartella assente non disturba gli altri.
    expect_closed(&manager.open(id, Access::READ, "assente"));
    let opened = reader.try_open(Options::READ, "linux.txt");
    assert!(matches!(opened, Reply::Opened { .. }));
}

/// Accetta il filesystem, poi si interrompe quando arriva un client.
pub(crate) fn fail_at_first_client(handle: u64) -> ! {
    let owner = channel(handle);
    let mount = ok(owner.receive(&mut [], None));
    assert!(mount.kind == owner::MOUNT, "richiesta inattesa");
    let mut ready = Message {
        protocol: owner::PROTOCOL,
        kind: owner::READY,
        data: &[0],
        ..Message::default()
    };
    ok(owner.send(&mut ready, None));
    let _client = ok(owner.receive(&mut [0; 16], None));
    panic!("errore di prova")
}
