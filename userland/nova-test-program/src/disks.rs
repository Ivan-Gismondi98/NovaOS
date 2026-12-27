//! Prove del driver dei dischi, avviato dal gestore dei dispositivi.

use core::ops::Range;
use core::time::Duration;

use nova_block::{
    Description, MAX_LENGTH, PROTOCOL, Part, Request, SECTOR, Transfer, removable, reply,
};
use nova_disk_driver::MANIFEST;
use nova_driver::MAX_CLIENTS;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::process::Program;
use nova_rt::{CONTIGUOUS_MEMORY, CallError, Rights};
use nova_sata_driver::MANIFEST as SATA;

use crate::drivers::Session;
use crate::ipc::{channel, ok};

// Gli stessi valori sono in tools/nova-dev, `disk.rs`: vanno cambiati insieme.
const SECTORS: u64 = 16384;
/// Settore del primo disco che non si riesce a leggere.
const UNREADABLE: u64 = 1000;
/// Settori del primo disco riscritti dalla prova.
pub(crate) const WRITTEN: Range<u64> = 100..164;
pub(crate) const ORIGINAL: u8 = 1;
pub(crate) const REWRITTEN: u8 = 2;
/// Memoria di ogni client, pari alla richiesta più grande.
const MEMORY: usize = 1 << 20;
/// Memoria dei client che leggono pochi settori.
const SMALL: usize = 4096;
pub(crate) const LIMIT: Option<Duration> = Some(Duration::from_secs(20));

fn content(sector: u64, seed: u8) -> [u8; SECTOR] {
    let mut data = core::array::from_fn(|index| (sector as usize * 31 + index * 7) as u8 ^ seed);
    data[..8].copy_from_slice(&sector.to_le_bytes());
    data
}

/// Un client con la propria memoria.
pub(crate) struct Disk {
    pub(crate) channel: Channel,
    memory: SharedMemory,
    mapping: Mapping,
}

impl Disk {
    pub(crate) fn new(channel: Channel) -> Self {
        Self::with_memory(channel, MEMORY)
    }

    fn with_memory(channel: Channel, length: usize) -> Self {
        let memory = ok(SharedMemory::new(length));
        let mapping = ok(memory.map(true));
        let disk = Self {
            channel,
            memory,
            mapping,
        };
        disk.attach(Rights::READ | Rights::WRITE, reply::DONE);
        disk
    }

    /// Invia una richiesta senza attendere la risposta.
    pub(crate) fn begin(&self, request: Request) {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        ok(self.channel.send(&mut message, None));
    }

    /// Restituisce il tipo della risposta e i suoi dati.
    fn send<'a>(
        &self,
        kind: u32,
        data: &[u8],
        handle: Option<Handle>,
        answer: &'a mut [u8; Description::LENGTH],
    ) -> (u32, &'a [u8]) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            handles: [handle, None, None, None],
        };
        ok(self.channel.send(&mut message, None));
        let received = ok(self.channel.receive(answer, LIMIT));
        assert!(received.protocol == PROTOCOL, "protocollo errato");
        (received.kind, &answer[..received.length])
    }

    fn ask(&self, request: Request, handle: Option<Handle>) -> u32 {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        let mut answer = [0; Description::LENGTH];
        let (kind, answer) = self.send(kind, &data[..length], handle, &mut answer);
        assert!(answer.is_empty(), "dati inattesi");
        kind
    }

    pub(crate) fn expect(&self, request: Request, kind: u32) {
        assert!(self.ask(request, None) == kind, "risposta errata");
    }

    fn attach(&self, rights: Rights, kind: u32) {
        let copy = ok(self.memory.0.duplicate(rights | Rights::TRANSFER));
        assert!(
            self.ask(Request::Attach, Some(copy)) == kind,
            "collegamento errato"
        );
    }

    pub(crate) fn try_share(&self, sectors: Range<u64>) -> Result<Channel, u32> {
        let mut data = [0; MAX_LENGTH];
        let part = Part {
            first: sectors.start,
            sectors: sectors.end - sectors.start,
        };
        let (kind, length) = Request::Share(part).encode(&mut data);
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: &data[..length],
            ..Message::default()
        };
        ok(self.channel.send(&mut message, None));
        let received = ok(self.channel.receive(&mut [], LIMIT));
        match (received.kind, received.handles) {
            (reply::SHARED, [Some(channel), None, None, None]) => Ok(Channel(channel)),
            (kind, _) => Err(kind),
        }
    }

    /// Client che raggiunge solo una parte dei settori visti da questo.
    fn share(&self, sectors: Range<u64>) -> Self {
        match self.try_share(sectors) {
            Ok(channel) => Self::with_memory(channel, SMALL),
            Err(_) => panic!("parte non concessa"),
        }
    }

    pub(crate) fn describe(&self) -> Description {
        let (kind, length) = Request::Describe.encode(&mut [0; MAX_LENGTH]);
        let mut answer = [0; Description::LENGTH];
        let (kind, data) = self.send(kind, &[][..length], None, &mut answer);
        match Description::decode(data) {
            Some(description) if kind == reply::DESCRIPTION => description,
            _ => panic!("descrizione errata"),
        }
    }

    /// Legge i settori in una sola richiesta e ne controlla il contenuto.
    pub(crate) fn expect_content(&self, sectors: Range<u64>, seed: u8) {
        self.expect(Request::Read(transfer(&sectors, SECTOR)), reply::DONE);
        for (index, sector) in sectors.enumerate() {
            let mut data = [0; SECTOR];
            self.mapping.read((index + 1) * SECTOR, &mut data);
            assert!(data == content(sector, seed), "contenuto errato");
        }
    }

    /// Prepara in memoria il contenuto dei settori da scrivere.
    pub(crate) fn fill(&self, sectors: Range<u64>, seed: u8) {
        for (index, sector) in sectors.enumerate() {
            self.mapping
                .write((index + 1) * SECTOR, &content(sector, seed));
        }
    }
}

/// Canale con cui si ottengono i dischi, e avviso di quelli nuovi.
pub(crate) struct Finder {
    channel: Channel,
    event: Event,
}

/// Restituisce il tipo della risposta e il suo handle.
pub(crate) fn ask(channel: &Channel, kind: u32) -> Result<(u32, Option<Handle>), CallError> {
    let mut message = Message {
        protocol: removable::PROTOCOL,
        kind,
        ..Message::default()
    };
    channel.send(&mut message, None)?;
    let received = channel.receive(&mut [], LIMIT)?;
    let [handle, ..] = received.handles;
    Ok((received.kind, handle))
}

impl Finder {
    pub(crate) fn new(channel: Channel) -> Self {
        let (removable::WATCHING, Some(event)) = ok(ask(&channel, removable::WATCH)) else {
            panic!("avvisi negati");
        };
        let event = Event(event);
        Self { channel, event }
    }

    pub(crate) fn take(&self) -> Option<Channel> {
        match ok(ask(&self.channel, removable::TAKE)) {
            (removable::DISK, Some(disk)) => Some(Channel(disk)),
            (removable::NONE, None) => None,
            _ => panic!("risposta errata"),
        }
    }

    /// Attende un disco nuovo.
    pub(crate) fn wait(&self) -> Disk {
        ok(wait(&[&self.event.0], LIMIT));
        match self.take() {
            Some(disk) => Disk::new(disk),
            None => panic!("disco nuovo assente"),
        }
    }
}

pub(crate) fn transfer(sectors: &Range<u64>, offset: usize) -> Transfer {
    Transfer {
        sector: sectors.start,
        count: (sectors.end - sectors.start) as u32,
        offset: offset as u32,
    }
}

pub(crate) fn use_disks(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(disk), Some(read_only)] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let with_disk = |device: &Device, test: &dyn Fn(&Session, &Disk)| {
        let session = Session::start(&manager, device);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        test(&session, &Disk::new(session.connect(MANIFEST.name)));
        session.close(device);
    };

    let disk = Device(disk);
    with_disk(&disk, &|session, disk| {
        use_disk(&|| session.connect(MANIFEST.name), disk);
    });
    // Un nuovo driver, dopo il ripristino del dispositivo.
    with_disk(&disk, &|_, disk| {
        disk.expect_content(WRITTEN, REWRITTEN);
        let _ = nova_rt::log("Contenuto conservato");
    });
    with_disk(&Device(read_only), &|_, disk| {
        assert!(disk.describe().read_only, "disco scrivibile");
        disk.fill(WRITTEN, REWRITTEN);
        let write = Request::Write(transfer(&WRITTEN, SECTOR));
        disk.expect(write, reply::REFUSED);
        disk.expect_content(WRITTEN, ORIGINAL);
        let _ = nova_rt::log("Disco in sola lettura provato");
    });
}

/// Le prove comuni a ogni tipo di disco. `connect` restituisce un nuovo canale verso lo stesso disco.
fn use_disk(connect: &dyn Fn() -> Channel, disk: &Disk) {
    write_and_read(disk, MEMORY);
    let _ = nova_rt::log("Letture e scritture provate");
    provoke_errors(disk);
    let _ = nova_rt::log("Errori del disco provati");
    replace_clients(connect, disk);
    let _ = nova_rt::log("Memoria dei client provata");
    share_parts(connect, disk);
    let _ = nova_rt::log("Parti del disco provate");
    measure(disk);
    wait_for_slow_disk(disk);
    let _ = nova_rt::log("Disco lento atteso");
}

/// Due dischi dello stesso controller, che il kernel non può ripristinare.
pub(crate) fn use_sata_disks(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(controller), None] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver, controller) = (Program(manager), Program(driver), Device(controller));
    let start = || {
        let session = Session::start(&manager, &controller);
        session.add_driver(&SATA, &driver, [0; 2]);
        session
    };

    let session = start();
    let finder = Finder::new(session.connect(SATA.name));
    let first = finder.wait();
    {
        let Some(second) = finder.take().map(Disk::new) else {
            panic!("secondo disco assente");
        };
        assert!(finder.take().is_none(), "disco consegnato due volte");
        second.expect_content(WRITTEN, ORIGINAL);
    }
    let connect = || match first.try_share(0..SECTORS) {
        Ok(channel) => channel,
        Err(_) => panic!("canale non concesso"),
    };
    use_disk(&connect, &first);
    drop(first);
    session.close(&controller);

    let session = start();
    let finder = Finder::new(session.connect(SATA.name));
    let first = finder.wait();
    first.expect_content(WRITTEN, REWRITTEN);
    let _ = nova_rt::log("Contenuto conservato");
    drop(first);
    session.close(&controller);
}

pub(crate) fn write_and_read(disk: &Disk, largest: usize) {
    let description = disk.describe();
    assert!(
        description.sectors == SECTORS && !description.read_only,
        "descrizione errata"
    );
    assert!(description.largest as usize == largest / SECTOR, "limite");
    for sectors in [0..1, 1..10, 90..200, SECTORS - 1..SECTORS] {
        disk.expect_content(sectors, ORIGINAL);
    }
    disk.fill(WRITTEN, REWRITTEN);
    let write = Request::Write(transfer(&WRITTEN, SECTOR));
    disk.expect(write, reply::DONE);
    disk.expect(Request::Flush, reply::DONE);
    // La memoria conteneva già questi dati: vanno riletti dal disco.
    disk.fill(WRITTEN, ORIGINAL);
    disk.expect_content(WRITTEN, REWRITTEN);
    for sector in [WRITTEN.start - 1, WRITTEN.end] {
        disk.expect_content(sector..sector + 1, ORIGINAL);
    }

    // La richiesta più grande possibile.
    let largest = 4096..4096 + (largest / SECTOR) as u64;
    disk.expect(Request::Read(transfer(&largest, 0)), reply::DONE);
    for (index, sector) in largest.enumerate() {
        let mut data = [0; SECTOR];
        disk.mapping.read(index * SECTOR, &mut data);
        assert!(data == content(sector, ORIGINAL), "contenuto errato");
    }
    // Una lettura breve non tocca il resto della memoria.
    let before = [0xa5; SECTOR];
    for offset in [0, 2 * SECTOR] {
        disk.mapping.write(offset, &before);
    }
    disk.expect_content(7..8, ORIGINAL);
    for offset in [0, 2 * SECTOR] {
        let mut data = [0; SECTOR];
        disk.mapping.read(offset, &mut data);
        assert!(data == before, "memoria modificata fuori dalla richiesta");
    }
}

pub(crate) fn provoke_errors(disk: &Disk) {
    const LAST: u32 = (MEMORY - SECTOR) as u32;
    for (sector, count, offset) in [
        (SECTORS, 1, 0),
        (SECTORS - 1, 2, 0),
        (1 << 55, 1, 0),
        (u64::MAX, 1, 0),
        (0, 0, 0),
        (0, 2, LAST),
        (0, 1, LAST + 512),
        (0, 1, 1),
        (0, u32::MAX, 0),
        (0, 1, u32::MAX - 511),
    ] {
        let transfer = Transfer {
            sector,
            count,
            offset,
        };
        disk.expect(Request::Read(transfer), reply::REFUSED);
        disk.expect(Request::Write(transfer), reply::REFUSED);
    }
    for (kind, length) in [(0, 0), (1, 8), (2, 1), (3, 15), (4, 8), (5, 1), (99, 0)] {
        let data = [0; MAX_LENGTH];
        let mut answer = [0; Description::LENGTH];
        let (kind, _) = disk.send(kind, &data[..length], None, &mut answer);
        assert!(kind == reply::REFUSED, "richiesta errata accettata");
    }
    // Un errore di lettura riguarda solo le richieste con quel settore.
    for _ in 0..2 {
        let sectors = UNREADABLE - 3..UNREADABLE + 3;
        disk.expect(Request::Read(transfer(&sectors, 0)), reply::FAILED);
        disk.expect_content(UNREADABLE + 1..UNREADABLE + 9, ORIGINAL);
    }
}

/// Memoria senza diritti sufficienti, già usata, assente o sostituita.
fn replace_clients(connect: &dyn Fn() -> Channel, disk: &Disk) {
    let read = Request::Read(transfer(&(0..1), 0));
    let write = Request::Write(transfer(&WRITTEN, SECTOR));
    // Il disco legge questa memoria ma non la può modificare.
    disk.attach(Rights::READ, reply::DONE);
    disk.expect(read, reply::REFUSED);
    disk.fill(WRITTEN, REWRITTEN);
    disk.expect(write, reply::DONE);
    disk.expect(Request::Flush, reply::DONE);

    // Handle assente o di altro tipo: la memoria precedente non vale più.
    disk.expect(Request::Attach, reply::REFUSED);
    disk.expect(write, reply::REFUSED);
    let event = ok(Event::new());
    assert!(
        disk.ask(Request::Attach, Some(event.0)) == reply::REFUSED,
        "evento accettato come memoria"
    );
    disk.attach(Rights::WRITE, reply::REFUSED);
    // Oltre questa dimensione la memoria non è contigua.
    let large = ok(SharedMemory::new(CONTIGUOUS_MEMORY as usize + SMALL));
    let answer = disk.ask(Request::Attach, Some(large.0));
    assert!(answer == reply::REFUSED, "memoria non contigua accettata");
    disk.attach(Rights::READ | Rights::WRITE, reply::DONE);
    disk.expect_content(0..1, ORIGINAL);

    // Più client di quanti il driver ne accolga insieme: ogni chiusura libera posto e memoria.
    for _ in 0..3 * MAX_CLIENTS {
        let other = Disk::new(connect());
        other.expect_content(0..2, ORIGINAL);
        disk.expect_content(2..4, ORIGINAL);
        // La stessa memoria non serve due client.
        let copy = ok(disk
            .memory
            .0
            .duplicate(Rights::READ | Rights::WRITE | Rights::TRANSFER));
        let answer = other.ask(Request::Attach, Some(copy));
        assert!(answer == reply::REFUSED, "memoria di un altro accettata");
    }
}

/// Chi riceve una parte del disco non deve raggiungere il resto.
fn share_parts(connect: &dyn Fn() -> Channel, disk: &Disk) {
    let whole = disk.describe();
    let part = disk.share(WRITTEN);
    let expected = Description {
        sectors: WRITTEN.end - WRITTEN.start,
        ..whole
    };
    assert!(part.describe() == expected, "dimensione errata");
    let read = |disk: &Disk, sectors, kind| {
        disk.expect(Request::Read(transfer(&sectors, 0)), kind);
    };
    let first_is = |disk: &Disk, sector| {
        read(disk, 0..1, reply::DONE);
        let mut data = [0; SECTOR];
        disk.mapping.read(0, &mut data);
        assert!(data == content(sector, REWRITTEN), "settore errato");
    };
    first_is(&part, WRITTEN.start);
    read(&part, 63..65, reply::REFUSED);
    read(&part, 64..65, reply::REFUSED);
    read(&part, u64::MAX - 1..u64::MAX, reply::REFUSED);
    part.expect(Request::Write(transfer(&(64..65), 0)), reply::REFUSED);

    // Una parte ne può concedere solo di più piccole.
    let inner = part.share(8..16);
    first_is(&inner, WRITTEN.start + 8);
    read(&inner, 7..9, reply::REFUSED);
    for sectors in [0..0, 0..9, 8..9, 1..u64::MAX] {
        assert!(inner.try_share(sectors).err() == Some(reply::REFUSED));
    }
    // Il limite resta anche senza chi lo ha concesso.
    drop(part);
    read(&inner, 8..9, reply::REFUSED);
    first_is(&inner, WRITTEN.start + 8);
    drop(inner);

    // Chi rinuncia a scrivere non può tornare indietro, e nemmeno chi dipende da lui.
    let part = disk.share(WRITTEN);
    part.expect(Request::Protect, reply::DONE);
    for part in [&part, &part.share(0..8)] {
        assert!(part.describe().read_only, "parte ancora scrivibile");
        first_is(part, WRITTEN.start);
        part.expect(Request::Write(transfer(&(0..1), 0)), reply::REFUSED);
    }
    drop(part);

    // Un posto liberato non conserva i limiti di chi lo occupava, né li perde chi resta.
    for _ in 0..3 * MAX_CLIENTS {
        let part = disk.share(WRITTEN);
        let other = Disk::with_memory(connect(), SMALL);
        assert!(other.describe() == whole, "limite di un altro client");
        first_is(&part, WRITTEN.start);
    }
    let mut parts = [const { None }; MAX_CLIENTS];
    let mut given = 0;
    while let Ok(channel) = disk.try_share(WRITTEN) {
        parts[given] = Some(channel);
        given += 1;
    }
    assert!((1..MAX_CLIENTS).contains(&given), "posti errati");
    disk.expect_content(0..2, ORIGINAL);
}

/// Un disco che risponde tardi non è guasto: il driver lo aspetta e nessuna richiesta fallisce.
fn wait_for_slow_disk(disk: &Disk) {
    const EXPECTED: Duration = Duration::from_secs(6);
    let _ = nova_rt::log("Disco da rallentare");
    let start = nova_rt::now();
    loop {
        let before = nova_rt::now();
        disk.expect_content(WRITTEN, REWRITTEN);
        let end = nova_rt::now();
        if end - before >= EXPECTED {
            return;
        }
        assert!(end - start < 5 * EXPECTED, "disco mai rallentato");
        let _ = nova_rt::sleep(Duration::from_millis(50));
    }
}

/// Tempi a scopo informativo: in una macchina emulata non provano nulla sull'hardware.
fn measure(disk: &Disk) {
    const REQUESTS: u32 = 64;
    let average = |action: &dyn Fn()| {
        let start = nova_rt::now();
        (0..REQUESTS).for_each(|_| action());
        (nova_rt::now() - start).as_micros() / u128::from(REQUESTS)
    };
    let message = average(&|| {
        disk.describe();
    });
    let [one, all] = [1, (MEMORY / SECTOR) as u64].map(|count| {
        let read = Request::Read(transfer(&(8192..8192 + count), 0));
        average(&|| disk.expect(read, reply::DONE))
    });
    let _ = nova_rt::log_format(format_args!(
        "Microsecondi per richiesta: {message} senza disco, {one} per un settore, {all} per 1 MiB"
    ));
}
