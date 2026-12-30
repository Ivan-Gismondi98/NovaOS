//! Prove del servizio dei file, con un disco vero e il suo driver.

use core::ops::Range;
use core::time::Duration;

use nova_block_client::RemoteDisk;
use nova_disk_driver::MANIFEST;
use nova_file_protocol::{
    Access, Error, MAX_LENGTH, Options, PROTOCOL, Reply, Request, Transfer, entries, owner,
};
use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::process::{Launch, Limits, MANY_THREADS, Outcome, Process, Program};
use nova_vfs::{Error as FileError, Kind, Position};

use crate::drivers::Session;
use crate::ipc::{channel, ok};

// Gli stessi valori sono in tools/nova-dev, `volume.rs`: vanno cambiati insieme.
/// Settori delle partizioni.
pub(crate) const VOLUME: Range<u64> = 2048..395_264;
const NEIGHBOR: Range<u64> = 395_264..397_312;
pub(crate) const FROM_LINUX: &[u8] = b"scritto da Linux\n";
pub(crate) const FROM_NOVA: &[u8] = b"scritto da NOVA OS\n";
const LARGE: usize = 3 << 20;

const MEMORY: usize = 1 << 20;
const PART: usize = 4096;
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
const LAUNCH: Launch = Launch {
    pages: 1500,
    stack_pages: 128,
    many_threads: true,
    limits: Limits {
        threads: MANY_THREADS,
        ..Limits::NONE
    },
    ..Launch::ORDINARY
};

pub(crate) const CREATE: Options = Options {
    access: Access::ALL,
    create: true,
    ..Options::READ
};
pub(crate) const DENIED: Reply = Reply::Error(Error::Denied);
const NOT_FOUND: Reply = Reply::Error(Error::File(FileError::NotFound));

fn large_content(start: usize) -> [u8; PART] {
    core::array::from_fn(|index| ((start + index) / 7 % 251) as u8)
}

/// Servizio in esecuzione.
pub(crate) struct Service {
    owner: Channel,
    process: Process,
}

impl Service {
    pub(crate) fn start(program: &Program, partition: Channel) -> Result<Self, u8> {
        let [near, far] = ok(Channel::pair());
        let process = ok(program.start_with(&LAUNCH, Some(far.0)));
        let mut mount = Message {
            protocol: owner::PROTOCOL,
            kind: owner::MOUNT,
            data: &[],
            handles: [Some(partition.0), None, None, None],
        };
        ok(near.send(&mut mount, None));
        let mut answer = [0];
        let received = ok(near.receive(&mut answer, TIMEOUT));
        let service = Self {
            owner: near,
            process,
        };
        match received.kind {
            owner::READY => {
                assert!(answer[0] == 0, "filesystem in sola lettura");
                Ok(service)
            }
            owner::FAILED => {
                service.expect_exit(Outcome::Exited(1));
                Err(answer[0])
            }
            _ => panic!("risposta inattesa"),
        }
    }

    fn expect_exit(&self, outcome: Outcome) {
        ok(wait(&[&self.process.0], TIMEOUT));
        let actual = ok(self.process.outcome());
        assert!(actual == Some(outcome), "esito errato");
    }

    pub(crate) fn connect(&self, path: &str, access: Access) -> Channel {
        let [near, far] = ok(Channel::pair());
        let mut data = [0; 64];
        data[0] = access.to_byte();
        data[1..=path.len()].copy_from_slice(path.as_bytes());
        let mut message = Message {
            protocol: owner::PROTOCOL,
            kind: owner::CLIENT,
            data: &data[..=path.len()],
            handles: [Some(far.0), None, None, None],
        };
        ok(self.owner.send(&mut message, None));
        near
    }

    fn client(&self, path: &str, access: Access) -> Client {
        Client::new(self.connect(path, access))
    }

    /// Conclude il lavoro senza perdere nulla.
    pub(crate) fn close(self) {
        let Self { owner, process } = self;
        drop(owner);
        ok(wait(&[&process.0], TIMEOUT));
        let outcome = ok(process.outcome());
        assert!(outcome == Some(Outcome::Exited(0)), "chiusura errata");
    }
}

/// Canale limitato a una partizione.
pub(crate) fn partition(session: &Session, sectors: Range<u64>) -> Channel {
    let Ok(disk) = RemoteDisk::new(session.connect(MANIFEST.name)) else {
        panic!("disco non raggiungibile");
    };
    match disk.share(sectors.start, sectors.end - sectors.start) {
        Ok(channel) => channel,
        Err(_) => panic!("partizione non concessa"),
    }
}

pub(crate) struct Client {
    pub(crate) channel: Channel,
    memory: Mapping,
}

impl Client {
    pub(crate) fn new(channel: Channel) -> Self {
        let shared = ok(SharedMemory::new(MEMORY));
        let client = Self {
            channel,
            memory: ok(shared.map(true)),
        };
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER;
        let copy = ok(shared.0.duplicate(rights));
        let (reply, _) = client.exchange(Request::Attach, Some(copy));
        assert!(reply == Reply::Done, "memoria rifiutata");
        client
    }

    fn exchange(&self, request: Request<'_>, handle: Option<Handle>) -> (Reply, Option<Handle>) {
        let mut data = [0; MAX_LENGTH];
        let Some((kind, length)) = request.encode(&mut data) else {
            panic!("percorso troppo lungo");
        };
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            handles: [handle, None, None, None],
        };
        ok(self.channel.send(&mut message, None));
        let received = ok(self.channel.receive(&mut data, TIMEOUT));
        assert!(received.protocol == PROTOCOL, "protocollo errato");
        let [handle, ..] = received.handles;
        match Reply::decode(received.kind, &data[..received.length]) {
            Some(reply) => (reply, handle),
            None => panic!("risposta non valida"),
        }
    }

    pub(crate) fn ask(&self, request: Request<'_>) -> Reply {
        self.exchange(request, None).0
    }

    #[track_caller]
    pub(crate) fn succeed(&self, request: Request<'_>) {
        assert!(self.ask(request) == Reply::Done, "richiesta non riuscita");
    }

    pub(crate) fn try_open(&self, options: Options, path: &str) -> Reply {
        let path = path.as_bytes();
        self.ask(Request::Open { options, path })
    }

    #[track_caller]
    pub(crate) fn open(&self, options: Options, path: &str) -> u32 {
        match self.try_open(options, path) {
            Reply::Opened { file, .. } => file,
            _ => panic!("file non aperto"),
        }
    }

    pub(crate) fn write_part(&self, file: u32, position: usize, data: &[u8]) -> Reply {
        self.memory.write(0, data);
        self.ask(Request::Write(transfer(file, position, data.len())))
    }

    pub(crate) fn read_part(&self, file: u32, length: usize) -> Reply {
        self.ask(Request::Read(transfer(file, 0, length)))
    }

    /// Controlla l'inizio di un file aperto.
    #[track_caller]
    pub(crate) fn expect_part(&self, file: u32, expected: &[u8]) {
        self.memory.write(0, &[0; 64]);
        let count = expected.len();
        assert!(self.read_part(file, count) == Reply::Count(count as u32));
        let mut data = [0; 64];
        self.memory.read(0, &mut data);
        assert!(data[..count] == *expected, "contenuto errato");
    }

    pub(crate) fn write(&self, path: &str, data: &[u8]) {
        let file = self.open(CREATE, path);
        self.memory.write(0, data);
        let request = Request::Write(transfer(file, 0, data.len()));
        assert!(
            self.ask(request) == Reply::Count(data.len() as u32),
            "scrittura non riuscita"
        );
        self.succeed(Request::Close { file });
    }

    pub(crate) fn expect_content(&self, path: &str, expected: &[u8]) {
        let file = self.open(Options::READ, path);
        // Se il contenuto è già in memoria la lettura non prova nulla.
        self.memory.write(0, &[0; 64]);
        let request = Request::Read(transfer(file, 0, MEMORY));
        assert!(
            self.ask(request) == Reply::Count(expected.len() as u32),
            "lunghezza errata"
        );
        let mut data = [0; 64];
        self.memory.read(0, &mut data);
        assert!(data[..expected.len()] == *expected, "contenuto errato");
        self.succeed(Request::Close { file });
    }

    /// Come sopra, per un file di al massimo [`MEMORY`] byte con il contenuto di [`large_content`].
    pub(crate) fn expect_large(&self, path: &str, length: usize) {
        let file = self.open(Options::READ, path);
        let request = Request::Read(transfer(file, 0, MEMORY));
        assert!(
            self.ask(request) == Reply::Count(length as u32),
            "lunghezza errata"
        );
        for start in (0..length).step_by(PART) {
            let count = PART.min(length - start);
            let mut data = [0; PART];
            self.memory.read(start, &mut data[..count]);
            assert!(
                data[..count] == large_content(start)[..count],
                "contenuto errato"
            );
        }
        self.succeed(Request::Close { file });
    }

    /// Conta gli elementi della cartella e controlla che ci sia quello indicato.
    fn count(&self, path: &str, expected: &[u8]) -> usize {
        let file = self.open(Options::READ, path);
        let mut position = Position::Start;
        let (mut count, mut found) = (0, false);
        while position != Position::End {
            let request = Request::List {
                file,
                position,
                offset: 0,
                length: 512,
            };
            let Reply::Listed {
                position: next,
                length,
            } = self.ask(request)
            else {
                panic!("elenco non riuscito");
            };
            let mut data = [0; 512];
            self.memory.read(0, &mut data);
            let mut rest = &data[..length as usize];
            while let Some((name, _, _, next)) = entries::decode(rest) {
                count += 1;
                found |= name == expected;
                rest = next;
            }
            position = next;
        }
        assert!(found, "elemento assente");
        self.succeed(Request::Close { file });
        count
    }
}

fn transfer(file: u32, position: usize, length: usize) -> Transfer {
    Transfer {
        file,
        position: position as u64,
        offset: 0,
        length: length as u32,
    }
}

pub(crate) fn use_files(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(storage), Some(disk)] = received.handles else {
        panic!("risorse assenti");
    };
    let [manager, driver, storage] = [manager, driver, storage].map(Program);
    let disk = Device(disk);
    let session = Session::start(&manager, &disk);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    // Il disco intero non è un filesystem e la seconda partizione è vuota.
    for channel in [
        session.connect(MANIFEST.name),
        partition(&session, NEIGHBOR),
    ] {
        let service = Service::start(&storage, channel);
        assert!(service.is_err(), "filesystem inventato");
    }
    let start = || match Service::start(&storage, partition(&session, VOLUME)) {
        Ok(service) => service,
        Err(_) => panic!("filesystem non riconosciuto"),
    };

    let service = start();
    let client = service.client("", Access::ALL);
    client.expect_content("documenti/linux.txt", FROM_LINUX);
    change_files(&client);
    let _ = nova_rt::log("File e cartelle provati");
    limit_clients(&service, &client);
    let _ = nova_rt::log("Permessi per cartella provati");

    // Interrotto senza preavviso: ciò che era stato reso permanente resta.
    client.write("documenti/nova.txt", FROM_NOVA);
    client.succeed(Request::Sync);
    client.write("documenti/incerto.txt", b"forse");
    ok(service.process.stop());
    service.expect_exit(Outcome::Stopped);
    drop((client, service));
    let service = start();
    let client = service.client("", Access::ALL);
    client.expect_content("documenti/nova.txt", FROM_NOVA);
    client.expect_content("documenti/linux.txt", FROM_LINUX);
    check_large(&client);
    let _ = nova_rt::log("Interruzione del servizio provata");

    // Ciò che si scrive prima di una chiusura regolare è permanente.
    client.write("documenti/chiusura.txt", b"ultimo");
    drop(client);
    service.close();
    let service = start();
    let client = service.client("documenti", Access::READ);
    client.expect_content("chiusura.txt", b"ultimo");
    drop(client);

    // Senza il disco il servizio si ferma da solo, e avvisa che una modifica si è persa.
    let client = service.client("", Access::ALL);
    session.close(&disk);
    let file = client.try_open(CREATE, "perso");
    if matches!(file, Reply::Opened { .. }) {
        let reply = client.ask(Request::Sync);
        assert!(matches!(reply, Reply::Error(_)), "disco ancora presente");
    }
    service.expect_exit(Outcome::Exited(owner::LOST_CHANGES));
    let _ = nova_rt::log("Assenza del disco provata");
}

fn change_files(client: &Client) {
    let started = nova_rt::now();
    let file = client.open(CREATE, "documenti/grande.bin");
    for start in (0..LARGE).step_by(MEMORY) {
        for offset in (0..MEMORY).step_by(PART) {
            client.memory.write(offset, &large_content(start + offset));
        }
        let write = Request::Write(transfer(file, start, MEMORY));
        assert!(
            client.ask(write) == Reply::Count(MEMORY as u32),
            "scrittura non riuscita"
        );
    }
    client.succeed(Request::Sync);
    client.succeed(Request::Close { file });
    let written = nova_rt::now();
    check_large(client);
    // Tempi a scopo informativo: in una macchina emulata non provano nulla sull'hardware.
    let _ = nova_rt::log_format(format_args!(
        "3 MiB: {} ms per scriverli, {} ms per rileggerli",
        (written - started).as_millis(),
        (nova_rt::now() - written).as_millis()
    ));

    client.succeed(Request::CreateDirectory {
        path: b"temporaneo",
    });
    for index in 0..40_u8 {
        let name = [b'0' + index / 10, b'0' + index % 10];
        let mut path = *b"temporaneo/00";
        path[11..].copy_from_slice(&name);
        let Ok(path) = core::str::from_utf8(&path) else {
            panic!("nome errato");
        };
        client.write(path, &name);
    }
    // Compresi `.` e `..`, se il servizio li mostrasse.
    assert!(client.count("temporaneo", b"39") == 40, "elenco errato");
    let not_empty = Request::Remove {
        kind: Kind::Directory,
        path: b"temporaneo",
    };
    assert!(
        client.ask(not_empty) == Reply::Error(Error::File(FileError::NotEmpty)),
        "cartella piena eliminata"
    );
    for index in 0..40_u8 {
        let mut path = *b"temporaneo/00";
        path[11..].copy_from_slice(&[b'0' + index / 10, b'0' + index % 10]);
        client.succeed(Request::Remove {
            kind: Kind::File,
            path: &path,
        });
    }
    client.succeed(not_empty);
    client.write("bozza", b"testo");
    client.succeed(Request::Rename {
        from: b"bozza",
        to: b"documenti/spostato.txt",
    });
    client.expect_content("documenti/spostato.txt", b"testo");
    assert!(client.try_open(Options::READ, "bozza") == NOT_FOUND);
}

fn check_large(client: &Client) {
    let file = client.open(Options::READ, "documenti/grande.bin");
    for start in (0..LARGE).step_by(MEMORY) {
        let read = Request::Read(transfer(file, start, MEMORY));
        assert!(
            client.ask(read) == Reply::Count(MEMORY as u32),
            "lettura non riuscita"
        );
        for offset in (0..MEMORY).step_by(PART) {
            let mut data = [0; PART];
            client.memory.read(offset, &mut data);
            assert!(data == large_content(start + offset), "contenuto errato");
        }
    }
    client.succeed(Request::Close { file });
}

/// Messaggi che un canale tiene in attesa.
const STORED: usize = 8;

fn limit_clients(service: &Service, client: &Client) {
    client.write("segreto", b"riservato");
    // Un client che vede solo una cartella, e solo in lettura.
    let reader = service.client("documenti", Access::READ);
    reader.expect_content("linux.txt", FROM_LINUX);
    for path in ["segreto", "documenti/linux.txt"] {
        assert!(reader.try_open(Options::READ, path) == NOT_FOUND);
    }
    let invalid = Reply::Error(Error::File(FileError::Invalid));
    for path in ["../segreto", "/segreto", "./linux.txt"] {
        assert!(reader.try_open(Options::READ, path) == invalid);
    }
    assert!(reader.try_open(CREATE, "linux.txt") == DENIED);
    assert!(reader.ask(Request::CreateDirectory { path: b"x" }) == DENIED);
    let grow = Request::Share {
        access: Access::ALL,
        path: b"",
    };
    assert!(reader.ask(grow) == DENIED);

    // Chi ha una cartella ne può concedere una parte.
    client.succeed(Request::CreateDirectory { path: b"concessa" });
    let share = Request::Share {
        access: Access::ALL,
        path: b"concessa",
    };
    let (Reply::Shared, Some(handle)) = client.exchange(share, None) else {
        panic!("cartella non concessa");
    };
    let guest = Client::new(Channel(handle));
    guest.write("suo", b"dati");
    client.expect_content("concessa/suo", b"dati");
    assert!(guest.try_open(Options::READ, "segreto") == NOT_FOUND);

    // Cartelle assenti e client oltre il limite trovano il canale chiuso; gli altri continuano.
    let missing = service.connect("assente", Access::ALL);
    assert!(
        missing.receive(&mut [], TIMEOUT).is_err(),
        "client accettato"
    );
    // Il servizio attende tutti i client insieme. Sono più degli handle di questo processo: attendono in altri canali.
    let share = Request::Share {
        access: Access::READ,
        path: b"",
    };
    let mut stores = [const { None }; nova_rt::MAX_WAIT / STORED];
    let mut count = 0;
    let refusal = loop {
        let handle = match client.exchange(share, None) {
            (Reply::Shared, Some(handle)) => handle,
            (reply, _) => break reply == Reply::Error(Error::Limit),
        };
        let store = stores[count / STORED].get_or_insert_with(|| ok(Channel::pair()));
        count += 1;
        let mut message = Message {
            handles: [Some(handle), None, None, None],
            ..Message::default()
        };
        ok(store[0].send(&mut message, None));
    };
    assert!(
        refusal && count > nova_rt::MAX_WAIT * 9 / 10,
        "limite errato"
    );
    let last = service.connect("", Access::READ);
    assert!(last.receive(&mut [], TIMEOUT).is_err(), "limite assente");
    drop(stores);
    // Intanto il servizio si accorge di chi se n'è andato.
    reader.expect_content("linux.txt", FROM_LINUX);

    // Chi non segue il protocollo perde solo il proprio canale.
    let intruder = service.connect("", Access::ALL);
    let mut message = Message {
        protocol: 1,
        ..Message::default()
    };
    ok(intruder.send(&mut message, None));
    assert!(intruder.receive(&mut [], TIMEOUT).is_err());
    let mut data = [0xff; MAX_LENGTH];
    for kind in 0..20 {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data,
            ..Message::default()
        };
        ok(reader.channel.send(&mut message, None));
        let received = ok(reader.channel.receive(&mut data, TIMEOUT));
        let reply = Reply::decode(received.kind, &data[..received.length]);
        assert!(reply == Some(Reply::Error(Error::Request)), "accettata");
        data.fill(0xff);
    }
    reader.expect_content("linux.txt", FROM_LINUX);
}
