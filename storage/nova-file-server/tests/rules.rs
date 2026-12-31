//! Prove delle regole del servizio su un vero filesystem ext4 in memoria.

#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nova_file_protocol::{
    Access, Bytes, Error, Lock, Options, Reply, Request, Scope, Transfer, entries,
};
use nova_file_server::saved::{self, Board, Stage};
use nova_file_server::{ASSURED, Client, MAX_ALL, MAX_LOCKS, MAX_OPEN, Memory, Outcome, Server};
use nova_filesystem::{Disk, DiskError, Ext4FileSystem, SECTOR};
use nova_vfs::{Error as FileError, FileSystem, Kind, Position};

#[derive(Clone)]
struct TestDisk {
    data: Rc<RefCell<Vec<u8>>>,
    broken: Rc<Cell<bool>>,
    flushes: Rc<Cell<usize>>,
}

impl Disk for TestDisk {
    fn sectors(&self) -> u64 {
        (self.data.borrow().len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        target.copy_from_slice(&self.data.borrow()[start..start + target.len()]);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        if self.broken.get() {
            return Err(DiskError);
        }
        let start = sector as usize * SECTOR;
        self.data.borrow_mut()[start..start + source.len()].copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.flushes.set(self.flushes.get() + 1);
        Ok(())
    }
}

struct Buffer {
    data: RefCell<Vec<u8>>,
    writable: bool,
}

impl Memory for Buffer {
    fn length(&self) -> usize {
        self.data.borrow().len()
    }

    fn is_writable(&self) -> bool {
        self.writable
    }

    fn read(&self, offset: usize, target: &mut [u8]) {
        target.copy_from_slice(&self.data.borrow()[offset..offset + target.len()]);
    }

    fn write(&self, offset: usize, source: &[u8]) {
        assert!(self.writable, "memoria in sola lettura modificata");
        self.data.borrow_mut()[offset..offset + source.len()].copy_from_slice(source);
    }
}

type Files = Ext4FileSystem<TestDisk>;
type Shared = Rc<RefCell<Server<Files>>>;

fn now() -> u64 {
    1_790_000_000
}

/// Servizio avviato, disco e un client che vede tutto.
fn start() -> (Shared, TestDisk, User) {
    let disk = TestDisk {
        data: Rc::new(RefCell::new(vec![0; 32 << 20])),
        broken: Rc::default(),
        flushes: Rc::default(),
    };
    let disk = nova_filesystem::format(disk, now).unwrap();
    let server = Server::new(Files::mount(disk.clone(), now).unwrap());
    let server = Rc::new(RefCell::new(server));
    let user = User::new(&server);
    (server, disk, user)
}

const ALL: Options = Options {
    access: Access::ALL,
    ..Options::READ
};
const CREATE: Options = Options {
    create: true,
    ..ALL
};
const WRITE_ONLY: Access = Access {
    read: false,
    write: true,
};
const NOT_FOUND: Reply = file_error(FileError::NotFound);
const INVALID: Reply = file_error(FileError::Invalid);
const DENIED: Reply = Reply::Error(Error::Denied);
const REFUSED: Reply = Reply::Error(Error::Request);
const CLOSED: Reply = Reply::Error(Error::Closed);
const BUSY: Reply = Reply::Error(Error::Busy);

const fn file_error(error: FileError) -> Reply {
    Reply::Error(Error::File(error))
}

/// Un client con la propria memoria.
struct User {
    server: Shared,
    client: Client,
    memory: Buffer,
}

impl User {
    fn new(server: &Shared) -> Self {
        let client = server.borrow_mut().connect(b"", Access::ALL).unwrap();
        Self::from(server, client)
    }

    fn from(server: &Shared, client: Client) -> Self {
        Self {
            server: Rc::clone(server),
            client,
            memory: Buffer {
                data: RefCell::new(vec![0; 256 * 1024]),
                writable: true,
            },
        }
    }

    fn leave(self) {
        self.server.borrow_mut().disconnect(self.client);
    }

    fn ask(&mut self, request: Request<'_>) -> Reply {
        let mut server = self.server.borrow_mut();
        match server.handle(&mut self.client, request, Some(&self.memory)) {
            Outcome::Reply(reply) => reply,
            Outcome::Shared(_) => panic!("client inatteso"),
        }
    }

    fn succeed(&mut self, request: Request<'_>) {
        assert_eq!(self.ask(request), Reply::Done, "{request:?}");
    }

    fn share(&mut self, path: &str, access: Access) -> Self {
        let request = Request::Share {
            access,
            path: path.as_bytes(),
        };
        let outcome = self
            .server
            .borrow_mut()
            .handle(&mut self.client, request, None);
        match outcome {
            Outcome::Shared(client) => Self::from(&self.server, client),
            Outcome::Reply(reply) => panic!("{reply:?}"),
        }
    }

    fn try_open(&mut self, options: Options, path: &str) -> Reply {
        let path = path.as_bytes();
        self.ask(Request::Open { options, path })
    }

    fn open(&mut self, options: Options, path: &str) -> u32 {
        match self.try_open(options, path) {
            Reply::Opened { file, .. } => file,
            reply => panic!("{path}: {reply:?}"),
        }
    }

    fn write(&mut self, file: u32, data: &[u8]) {
        self.memory.write(0, data);
        let reply = self.ask(Request::Write(transfer(file, 0, data.len())));
        assert_eq!(reply, Reply::Count(data.len() as u32));
    }

    fn read(&mut self, file: u32) -> Vec<u8> {
        let reply = self.ask(Request::Read(transfer(file, 0, self.memory.length())));
        let Reply::Count(count) = reply else {
            panic!("{reply:?}");
        };
        self.memory.data.borrow()[..count as usize].to_vec()
    }

    fn names(&mut self, file: u32, length: u32) -> Vec<String> {
        let mut names = Vec::new();
        let mut position = Position::Start;
        while position != Position::End {
            let reply = self.ask(list(file, position, length));
            let Reply::Listed {
                position: next,
                length: used,
            } = reply
            else {
                panic!("{reply:?}");
            };
            let data = self.memory.data.borrow();
            let mut rest = &data[8..8 + used as usize];
            while let Some((name, _, _, next)) = entries::decode(rest) {
                names.push(String::from_utf8(name.to_vec()).unwrap());
                rest = next;
            }
            assert!(rest.is_empty() && next != position);
            position = next;
        }
        names.sort();
        names
    }

    fn free(&mut self) -> u64 {
        match self.ask(Request::Space) {
            Reply::Space(space) => space.free,
            reply => panic!("{reply:?}"),
        }
    }
}

fn transfer(file: u32, position: u64, length: usize) -> Transfer {
    Transfer {
        file,
        position,
        offset: 0,
        length: length as u32,
    }
}

fn list<'a>(file: u32, position: Position, length: u32) -> Request<'a> {
    Request::List {
        file,
        position,
        offset: 8,
        length,
    }
}

fn create_directory(path: &str) -> Request<'_> {
    let path = path.as_bytes();
    Request::CreateDirectory { path }
}

fn remove(kind: Kind, path: &str) -> Request<'_> {
    let path = path.as_bytes();
    Request::Remove { kind, path }
}

fn rename<'a>(from: &'a str, to: &'a str) -> Request<'a> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    Request::Rename { from, to }
}

#[test]
fn files_are_written_read_and_listed() {
    let (server, _, mut user) = start();
    user.succeed(create_directory("a"));
    // Più grande dello spazio di copia del servizio.
    let data: Vec<u8> = (0..200_000_u32).map(|value| (value % 251) as u8).collect();
    let file = user.open(CREATE, "a/dati");
    user.write(file, &data);
    assert_eq!(user.read(file), data);

    let append = Options {
        append: true,
        ..ALL
    };
    let other = user.open(append, "a/dati");
    user.write(other, b"fine");
    assert_eq!(user.read(file), [&data[..], b"fine"].concat());
    user.succeed(Request::SetLength { file, length: 3 });
    assert_eq!(user.read(other), data[..3]);
    let truncate = Options {
        truncate: true,
        ..ALL
    };
    let empty = user.open(truncate, "a/dati");
    assert!(user.read(empty).is_empty());

    for name in ["b", "c", "d", "e"] {
        user.open(CREATE, &format!("a/{name}"));
    }
    let directory = user.open(Options::READ, "a");
    let length = entries::MAX_ENTRY as u32;
    let expected = ["b", "c", "d", "dati", "e"];
    assert_eq!(user.names(directory, length), expected);
    let short = list(directory, Position::Start, length - 1);
    assert_eq!(user.ask(short), REFUSED);

    assert!(server.borrow().is_changed());
    user.succeed(Request::Sync);
    assert!(!server.borrow().is_changed() && !server.borrow().has_failed());
}

#[test]
fn clients_cannot_leave_their_directory() {
    let (_, _, mut owner) = start();
    owner.succeed(create_directory("sua"));
    owner.open(CREATE, "segreto");
    let mut user = owner.share("sua", Access::ALL);
    assert_eq!(user.try_open(Options::READ, "segreto"), NOT_FOUND);
    for path in [
        "../segreto",
        "..",
        ".",
        "/segreto",
        "/",
        "x/",
        "./x",
        "sua/../../segreto",
        "sua//x",
        "a\0b",
    ] {
        let path_bytes = path.as_bytes();
        for request in [
            Request::Open {
                options: Options::READ,
                path: path_bytes,
            },
            Request::Open {
                options: CREATE,
                path: path_bytes,
            },
            create_directory(path),
            remove(Kind::File, path),
            rename(path, "y"),
        ] {
            let reply = user.ask(request);
            assert!([NOT_FOUND, INVALID].contains(&reply), "{path}: {reply:?}");
        }
        user.open(CREATE, "mio");
        let reply = user.ask(rename("mio", path));
        assert!([NOT_FOUND, INVALID].contains(&reply), "{path}: {reply:?}");
    }
    let mut names = |path| {
        let directory = owner.open(Options::READ, path);
        owner.names(directory, 4096)
    };
    assert_eq!(names(""), ["lost+found", "segreto", "sua"]);
    assert_eq!(names("sua"), ["mio"]);
}

#[test]
fn rights_are_enforced_and_never_grow() {
    let (_, _, mut owner) = start();
    let file = owner.open(CREATE, "file");
    owner.write(file, b"originale");

    let mut reader = owner.share("", Access::READ);
    let truncate = Options {
        truncate: true,
        ..Options::READ
    };
    assert_eq!(reader.try_open(ALL, "file"), DENIED);
    assert_eq!(reader.try_open(CREATE, "nuovo"), DENIED);
    assert_eq!(reader.try_open(truncate, "file"), REFUSED);
    let file = reader.open(Options::READ, "file");
    let path = b"";
    for request in [
        create_directory("x"),
        remove(Kind::File, "file"),
        rename("file", "altro"),
        Request::Write(transfer(file, 0, 4)),
        Request::SetLength { file, length: 0 },
        Request::Share {
            access: Access::ALL,
            path,
        },
        Request::Share {
            access: WRITE_ONLY,
            path,
        },
    ] {
        assert_eq!(reader.ask(request), DENIED, "{request:?}");
    }
    assert_eq!(reader.read(file), b"originale");

    // Chi può solo scrivere non legge né i file né gli elenchi.
    let mut writer = owner.share("", WRITE_ONLY);
    assert_eq!(writer.try_open(Options::READ, "file"), DENIED);
    assert_eq!(writer.try_open(Options::READ, ""), DENIED);
    let options = Options {
        access: WRITE_ONLY,
        ..CREATE
    };
    let file = writer.open(options, "scritto");
    writer.write(file, b"dati");
    assert_eq!(writer.ask(Request::Read(transfer(file, 0, 4))), DENIED);
}

#[test]
fn removed_files_live_until_the_last_use() {
    let (server, disk, mut owner) = start();
    let mut other = User::new(&server);
    let free = owner.free();
    let data = [7; 100_000];
    let file = owner.open(CREATE, "file");
    owner.write(file, &data);
    let same = other.open(Options::READ, "file");
    let wrong = owner.ask(remove(Kind::Directory, "file"));
    assert_eq!(wrong, file_error(FileError::NotDirectory));
    owner.succeed(remove(Kind::File, "file"));
    owner.succeed(Request::Close { file });
    assert_eq!(owner.ask(Request::Close { file }), CLOSED);
    assert_eq!(owner.try_open(ALL, "file"), NOT_FOUND);
    // Un nuovo file con lo stesso nome non è quello che l'altro client sta usando.
    let new = owner.open(CREATE, "file");
    owner.write(new, b"nuovo");
    assert_eq!(other.read(same), data);

    // Lo stesso vale per i file sostituiti da uno spostamento.
    let replaced = other.open(Options::READ, "file");
    owner.open(CREATE, "secondo");
    let [from, to] = ["secondo", "file"].map(str::as_bytes);
    let refused = owner.ask(Request::RenameNew { from, to });
    assert_eq!(refused, file_error(FileError::Exists));
    let unused = b"terzo";
    owner.succeed(Request::RenameNew { from, to: unused });
    owner.succeed(Request::RenameNew {
        from: unused,
        to: from,
    });
    owner.succeed(rename("secondo", "file"));
    assert_eq!(other.read(replaced), b"nuovo");
    other.leave();
    owner.succeed(remove(Kind::File, "file"));

    // Nella cartella rimossa di un client non si crea più nulla.
    owner.succeed(create_directory("cartella"));
    let mut guest = owner.share("cartella", Access::ALL);
    let wrong = owner.ask(remove(Kind::File, "cartella"));
    assert_eq!(wrong, file_error(FileError::IsDirectory));
    owner.succeed(remove(Kind::Directory, "cartella"));
    assert_eq!(guest.try_open(CREATE, "x"), NOT_FOUND);
    assert_eq!(guest.ask(create_directory("x")), NOT_FOUND);
    guest.leave();
    owner.leave();

    let mut last = User::new(&server);
    assert_eq!(last.free(), free, "spazio perso");
    last.leave();
    stop(server).unmount().unwrap();
    assert_eq!(Files::mount(disk, now).unwrap().space().free, free);
}

fn stop(server: Shared) -> Files {
    Rc::into_inner(server).unwrap().into_inner().into_inner()
}

#[test]
fn stopping_releases_removed_files() {
    let (server, _, mut user) = start();
    let free = user.free();
    let file = user.open(CREATE, "file");
    user.write(file, &[1; 50_000]);
    user.succeed(remove(Kind::File, "file"));
    assert!(user.free() < free);
    drop(user);
    assert_eq!(stop(server).space().free, free);
}

#[test]
fn wrong_requests_change_nothing() {
    let (server, _, mut user) = start();
    let file = user.open(CREATE, "file");
    user.write(file, b"dati");
    let length = user.memory.length() as u32;
    for (offset, length) in [(0, length + 1), (length, 1), (u32::MAX, u32::MAX)] {
        let transfer = Transfer {
            file,
            position: 0,
            offset,
            length,
        };
        assert_eq!(user.ask(Request::Read(transfer)), REFUSED);
        assert_eq!(user.ask(Request::Write(transfer)), REFUSED);
    }
    for position in [u64::MAX, u64::MAX - 1, 1 << 62] {
        let reply = user.ask(Request::Write(transfer(file, position, 4)));
        assert!(matches!(reply, Reply::Error(Error::File(_))), "{reply:?}");
        let reply = user.ask(Request::Read(transfer(file, position, 4)));
        let is_nothing = matches!(reply, Reply::Count(0) | Reply::Error(Error::File(_)));
        assert!(is_nothing, "{reply:?}");
    }
    for file in [file + 1, MAX_OPEN as u32, u32::MAX] {
        assert_eq!(user.ask(Request::Info { file }), CLOSED);
        assert_eq!(user.ask(Request::Close { file }), CLOSED);
    }
    // Senza memoria, o con una che il servizio non può modificare.
    let read = Request::Read(transfer(file, 0, 4));
    let outcome = server.borrow_mut().handle(&mut user.client, read, None);
    assert!(matches!(outcome, Outcome::Reply(REFUSED)));
    user.memory.writable = false;
    assert_eq!(user.ask(read), REFUSED);
    user.write_from_read_only_memory(file);
    user.memory.writable = true;
    assert_eq!(user.read(file), b"dati");

    let new = Options {
        create_new: true,
        ..ALL
    };
    assert_eq!(user.try_open(new, "file"), file_error(FileError::Exists));
    let root = user.ask(create_directory(""));
    assert_eq!(root, file_error(FileError::Exists));
    assert_eq!(user.try_open(CREATE, "assente/x"), NOT_FOUND);
}

impl User {
    /// Scrivere un file richiede solo di leggere la memoria.
    fn write_from_read_only_memory(&mut self, file: u32) {
        self.memory.data.borrow_mut()[..4].copy_from_slice(b"dati");
        let reply = self.ask(Request::Write(transfer(file, 0, 4)));
        assert_eq!(reply, Reply::Count(4));
    }
}

#[test]
fn open_files_have_a_limit() {
    let (server, _, mut user) = start();
    let files: Vec<_> = (0..MAX_OPEN).map(|_| user.open(CREATE, "file")).collect();
    assert_eq!(user.try_open(CREATE, "altro"), Reply::Error(Error::Limit));
    // Il rifiuto non ha creato nulla, e il limite di un client non riguarda gli altri.
    let mut other = User::new(&server);
    assert_eq!(other.try_open(Options::READ, "altro"), NOT_FOUND);
    user.succeed(Request::Close { file: files[5] });
    assert_eq!(user.open(Options::READ, "file"), files[5]);
}

#[test]
fn many_clients_share_a_larger_limit() {
    let (server, _, mut user) = start();
    user.open(CREATE, "file");
    let mut users: Vec<_> = (0..MAX_ALL / MAX_OPEN)
        .map(|_| User::new(&server))
        .collect();
    let mut total = 1;
    for user in &mut users {
        while total < MAX_ALL
            && matches!(user.try_open(Options::READ, "file"), Reply::Opened { .. })
        {
            total += 1;
        }
    }
    assert_eq!(total, MAX_ALL);
    // Chi ne ha pochi può ancora aprirne.
    for _ in 1..ASSURED {
        user.open(Options::READ, "file");
    }
    assert_eq!(
        user.try_open(Options::READ, "file"),
        Reply::Error(Error::Limit)
    );
    server
        .borrow_mut()
        .disconnect(users.pop().expect("client").client);
    user.open(Options::READ, "file");
}

#[test]
fn disk_errors_are_remembered() {
    let (server, disk, mut user) = start();
    let file = user.open(CREATE, "file");
    user.write(file, &[1; 4096]);
    disk.broken.set(true);
    assert!(!server.borrow().has_failed());
    assert_eq!(user.ask(Request::Sync), file_error(FileError::Device));
    assert!(server.borrow().has_failed() && server.borrow().is_changed());
}

#[test]
fn one_sync_is_enough_for_everyone() {
    let (server, disk, mut first) = start();
    let mut second = User::new(&server);
    let files = [first.open(CREATE, "a"), second.open(CREATE, "b")];
    first.write(files[0], &[1; 4096]);
    second.write(files[1], &[2; 4096]);
    assert_eq!(first.ask(Request::Sync), Reply::Done);
    let flushes = disk.flushes.get();
    assert_eq!(second.ask(Request::Sync), Reply::Done);
    assert_eq!(disk.flushes.get(), flushes);

    second.write(files[1], &[3; 4096]);
    assert_eq!(second.ask(Request::Sync), Reply::Done);
    assert!(disk.flushes.get() > flushes);
}

fn lock(file: u32, lock: Lock, start: u64, end: u64) -> Request<'static> {
    Request::Lock {
        file,
        lock,
        range: Bytes { start, end },
        scope: Scope::Client,
        tries: false,
    }
}

fn whole_lock(file: u32, lock: Lock) -> Request<'static> {
    Request::Lock {
        file,
        lock,
        range: Bytes {
            start: 0,
            end: u64::MAX,
        },
        scope: Scope::File,
        tries: false,
    }
}

#[test]
fn locks_coordinate_clients() {
    let (server, _, mut first) = start();
    let mut second = User::new(&server);
    let file = first.open(CREATE, "archivio");
    let other = second.open(ALL, "archivio");

    // In lettura insieme, in scrittura uno solo.
    first.succeed(lock(file, Lock::Shared, 0, 10));
    second.succeed(lock(other, Lock::Shared, 5, 20));
    assert_eq!(second.ask(lock(other, Lock::Exclusive, 5, 20)), BUSY);
    // Il rifiuto non cambia ciò che aveva.
    assert_eq!(first.ask(lock(file, Lock::Exclusive, 15, 16)), BUSY);
    second.succeed(lock(other, Lock::Exclusive, 10, 20));
    assert_eq!(first.ask(lock(file, Lock::Shared, 19, 30)), BUSY);
    first.succeed(lock(file, Lock::Shared, 20, 30));

    // Chiedere soltanto non blocca nulla.
    let asks = Request::Lock {
        file,
        lock: Lock::Exclusive,
        range: Bytes { start: 30, end: 40 },
        scope: Scope::Client,
        tries: true,
    };
    first.succeed(asks);
    second.succeed(lock(other, Lock::Exclusive, 30, 40));
    assert_eq!(first.ask(asks), BUSY);
    second.succeed(lock(other, Lock::Free, 0, u64::MAX));
    first.succeed(lock(file, Lock::Free, 0, u64::MAX));

    // Libera solo la parte in mezzo.
    first.succeed(lock(file, Lock::Exclusive, 0, 30));
    first.succeed(lock(file, Lock::Free, 10, 20));
    second.succeed(lock(other, Lock::Exclusive, 10, 20));
    assert_eq!(second.ask(lock(other, Lock::Shared, 9, 10)), BUSY);
    assert_eq!(second.ask(lock(other, Lock::Shared, 20, 21)), BUSY);

    // Valgono per il client finché tiene aperto il file, comunque lo abbia aperto.
    let again = first.open(ALL, "archivio");
    first.succeed(lock(again, Lock::Exclusive, 0, 5));
    first.succeed(Request::Close { file });
    assert_eq!(second.ask(lock(other, Lock::Shared, 0, 1)), BUSY);
    first.succeed(Request::Close { file: again });
    second.succeed(lock(other, Lock::Exclusive, 0, u64::MAX));
    // Finiscono anche con il client.
    let file = first.open(ALL, "archivio");
    assert_eq!(first.ask(lock(file, Lock::Shared, 0, 1)), BUSY);
    second.leave();
    first.succeed(lock(file, Lock::Shared, 0, 1));

    assert_eq!(first.ask(lock(file, Lock::Shared, 5, 5)), REFUSED);
    assert_eq!(first.ask(lock(60, Lock::Shared, 5, 6)), CLOSED);
}

#[test]
fn whole_locks_belong_to_the_open_file() {
    let (_, _, mut user) = start();
    let file = user.open(CREATE, "archivio");
    let other = user.open(ALL, "archivio");
    user.succeed(whole_lock(file, Lock::Exclusive));
    assert_eq!(user.ask(whole_lock(other, Lock::Shared)), BUSY);
    // Gli altri blocchi non lo vedono.
    user.succeed(lock(other, Lock::Exclusive, 0, 10));
    user.succeed(Request::Close { file });
    user.succeed(whole_lock(other, Lock::Shared));
}

#[test]
fn locks_have_a_limit() {
    let (server, _, mut user) = start();
    let file = user.open(CREATE, "archivio");
    for index in 0..MAX_LOCKS as u64 {
        user.succeed(lock(file, Lock::Shared, index * 2, index * 2 + 1));
    }
    let last = MAX_LOCKS as u64 * 2;
    let limit = Reply::Error(Error::Limit);
    assert_eq!(user.ask(lock(file, Lock::Shared, last, last + 1)), limit);
    // Un altro client non ne risente, e quelli vicini diventano uno solo.
    let mut other = User::new(&server);
    let number = other.open(ALL, "archivio");
    other.succeed(lock(number, Lock::Shared, last, last + 1));
    user.succeed(lock(file, Lock::Shared, 0, last));
    user.succeed(lock(file, Lock::Shared, last + 5, last + 6));
}

/// Confronto, byte per byte, con un modello semplice.
#[test]
fn locks_match_a_simple_model() {
    const LENGTH: usize = 12;
    let (server, _, first) = start();
    let mut users = [first, User::new(&server), User::new(&server)];
    let files = [CREATE, ALL, ALL];
    let files: [u32; 3] = std::array::from_fn(|index| users[index].open(files[index], "archivio"));
    let mut model = [[Lock::Free; LENGTH]; 3];
    let mut seed = 5_u64;
    let mut next = |limit: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % limit as u64) as usize
    };
    for _ in 0..20_000 {
        let (user, start) = (next(3), next(LENGTH));
        let end = start + 1 + next(LENGTH - start);
        let wanted = [Lock::Free, Lock::Shared, Lock::Exclusive][next(3)];
        let is_blocked = (0..3).filter(|other| *other != user).any(|other| {
            model[other][start..end].iter().any(|held| {
                *held != Lock::Free
                    && wanted != Lock::Free
                    && (*held == Lock::Exclusive || wanted == Lock::Exclusive)
            })
        });
        let request = lock(files[user], wanted, start as u64, end as u64);
        let expected = if is_blocked { BUSY } else { Reply::Done };
        assert_eq!(users[user].ask(request), expected);
        if !is_blocked {
            model[user][start..end].fill(wanted);
        }
    }
}

/// Un servizio che si può interrompere, con la memoria che gli sopravvive.
struct Kept {
    disk: TestDisk,
    board: Board<Buffer>,
}

impl Kept {
    const CLIENTS: usize = 4;

    fn new(disk: &TestDisk) -> Self {
        let memory = Buffer {
            data: RefCell::new(vec![0; saved::length(Self::CLIENTS)]),
            writable: true,
        };
        Self {
            disk: disk.clone(),
            board: Board::new(memory, Self::CLIENTS).unwrap(),
        }
    }

    fn save(&self, server: &Shared, users: &[&User]) {
        self.board.save_server(&server.borrow());
        for (place, user) in users.iter().enumerate() {
            self.board
                .save_client(place, &user.client, &server.borrow());
        }
    }

    /// Un altro servizio riparte da ciò che c'è sul disco in questo momento.
    fn restart(&self, places: usize) -> (Shared, Vec<Option<User>>) {
        let data = Rc::new(RefCell::new(self.disk.data.borrow().clone()));
        let disk = TestDisk {
            data,
            broken: Rc::default(),
            flushes: Rc::default(),
        };
        let losses = self.board.losses();
        let server = Server::new(Files::mount(disk, now).unwrap());
        let server = Rc::new(RefCell::new(server));
        let users = (0..places).map(|place| {
            let client = server.borrow_mut().restore(&self.board, place, &losses);
            Some(User::from(&server, client?))
        });
        let users = users.collect();
        (server, users)
    }
}

const LOST: Reply = file_error(FileError::Device);

fn read_request(file: u32, length: usize) -> Request<'static> {
    Request::Read(transfer(file, 0, length))
}

#[test]
fn clients_survive_the_end_of_the_service() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    user.ask(create_directory("casa"));
    let written = user.open(CREATE, "casa/scritto");
    user.write(written, b"ciao");
    let mut inner = user.share("casa", Access::READ);
    let read_only = inner.open(Options::READ, "scritto");
    let appended = user.open(
        Options {
            append: true,
            ..CREATE
        },
        "registro",
    );
    assert_eq!(user.ask(Request::Sync), Reply::Done);
    kept.save(&server, &[&user, &inner]);

    let (_, mut users) = kept.restart(2);
    let mut inner = users.pop().flatten().unwrap();
    let mut user = users.pop().flatten().unwrap();
    // Gli stessi numeri, con gli stessi diritti.
    for (user, file) in [(&mut user, written), (&mut inner, read_only)] {
        assert_eq!(user.read(file), b"ciao");
    }
    assert_eq!(inner.ask(Request::Write(transfer(read_only, 0, 4))), DENIED);
    assert_eq!(inner.ask(create_directory("altra")), DENIED);
    assert_eq!(inner.try_open(Options::READ, "../registro"), INVALID);
    for _ in 0..2 {
        user.write(appended, b"riga");
    }
    assert_eq!(user.ask(read_request(appended, 10)), Reply::Count(8));
    // Un file nuovo prende un numero libero.
    let other = user.open(Options::READ, "registro");
    assert!(![written, appended].contains(&other));
}

#[test]
fn whoever_wrote_learns_that_something_may_be_missing() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    let old = user.open(CREATE, "vecchio");
    let reader = user.open(Options::READ, "vecchio");
    assert_eq!(user.ask(Request::Sync), Reply::Done);
    let new = user.open(CREATE, "nuovo");
    let new_reader = user.open(Options::READ, "nuovo");
    kept.save(&server, &[&user]);

    let (server, mut users) = kept.restart(1);
    let mut user = users.pop().flatten().unwrap();
    assert_eq!(user.ask(read_request(reader, 10)), Reply::Count(0));
    for file in [old, new, new_reader] {
        for request in [
            read_request(file, 10),
            Request::Write(transfer(file, 0, 4)),
            Request::Info { file },
        ] {
            assert_eq!(user.ask(request), LOST);
        }
    }
    // Non è un errore del disco, e il client può ricominciare.
    assert!(!server.borrow().has_failed());
    for file in [old, new, new_reader] {
        assert_eq!(user.ask(Request::Close { file }), Reply::Done);
        assert_eq!(user.ask(read_request(file, 10)), CLOSED);
    }
    let again = user.open(CREATE, "nuovo");
    user.write(again, b"ciao");
}

#[test]
fn a_second_interruption_changes_nothing() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    let file = user.open(CREATE, "file");
    kept.save(&server, &[&user]);
    let (server, users) = kept.restart(1);
    kept.save(&server, &[users[0].as_ref().unwrap()]);
    let (_, mut users) = kept.restart(1);
    assert_eq!(users[0].as_mut().unwrap().ask(read_request(file, 1)), LOST);
}

#[test]
fn removed_and_locked_files_are_lost() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    user.ask(create_directory("tolta"));
    let removed_folder = user.share("tolta", Access::ALL);
    user.ask(remove(Kind::Directory, "tolta"));
    let files = ["tolto", "bloccato", "libero"].map(|name| user.open(CREATE, name));
    let [removed, locked, free] = files;
    user.ask(remove(Kind::File, "tolto"));
    for file in [locked, free] {
        assert_eq!(user.ask(lock(file, Lock::Shared, 0, 1)), Reply::Done);
    }
    assert_eq!(user.ask(lock(free, Lock::Free, 0, 1)), Reply::Done);
    assert_eq!(user.ask(Request::Sync), Reply::Done);
    kept.save(&server, &[&user, &removed_folder]);

    let (_, mut users) = kept.restart(2);
    assert!(users.pop().flatten().is_none());
    let mut user = users.pop().flatten().unwrap();
    let answers = [removed, locked, free].map(|file| user.ask(read_request(file, 1)));
    assert_eq!(answers, [LOST, LOST, Reply::Count(0)]);
}

#[test]
fn a_shared_folder_is_already_on_the_disk() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    user.ask(create_directory("nuova"));
    assert!(server.borrow().is_changed());
    let shared = user.share("nuova", Access::ALL);
    assert!(!server.borrow().is_changed());
    user.ask(create_directory("altra"));
    kept.save(&server, &[&shared]);
    let (_, mut users) = kept.restart(1);
    let mut shared = users.pop().flatten().unwrap();
    shared.open(CREATE, "file");
}

#[test]
fn stages_belong_to_one_client() {
    let (server, disk, user) = start();
    let kept = Kept::new(&disk);
    kept.board.set_stage(1, Stage::Busy);
    kept.save(&server, &[&user, &user]);
    let stages = [0, 1, 2].map(|place| kept.board.stage(place));
    assert_eq!(stages, [Stage::Free, Stage::Busy, Stage::Free]);
}

#[test]
fn a_client_with_many_files_is_not_found_again() {
    let (server, disk, mut user) = start();
    let kept = Kept::new(&disk);
    let mut files: Vec<_> = (0..=ASSURED).map(|_| user.open(CREATE, "file")).collect();
    assert_eq!(user.ask(Request::Sync), Reply::Done);
    kept.save(&server, &[&user]);
    // Un file dimenticato lascerebbe il suo numero a un altro.
    assert!(kept.restart(1).1[0].is_none());

    let last = files.pop().unwrap();
    assert_eq!(user.ask(Request::Close { file: last }), Reply::Done);
    assert_eq!(user.ask(Request::Sync), Reply::Done);
    kept.save(&server, &[&user]);
    let mut user = kept.restart(1).1.remove(0).unwrap();
    // Il conto dei file aperti continua, e chiuderli tutti lo riporta a zero.
    for file in files {
        assert_eq!(user.ask(Request::Close { file }), Reply::Done);
    }
}
