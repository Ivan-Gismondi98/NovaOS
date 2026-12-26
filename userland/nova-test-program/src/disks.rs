//! Prove del driver dei dischi, avviato dal gestore dei dispositivi.

use core::ops::Range;
use core::time::Duration;

use nova_block::{Description, MAX_LENGTH, PROTOCOL, Request, SECTOR, reply};
use nova_disk_driver::MANIFEST;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Message};
use nova_rt::process::Program;

use crate::drivers::Session;
use crate::ipc::{channel, ok};

// Gli stessi valori sono in tools/nova-dev, `disk.rs`: vanno cambiati insieme.
const SECTORS: u64 = 16384;
/// Settore del primo disco che non si riesce a leggere.
const UNREADABLE: u64 = 1000;
/// Settori del primo disco riscritti dalla prova.
const WRITTEN: Range<u64> = 100..164;
const ORIGINAL: u8 = 1;
const REWRITTEN: u8 = 2;

fn content(sector: u64, seed: u8) -> [u8; SECTOR] {
    let mut data = core::array::from_fn(|index| (sector as usize * 31 + index * 7) as u8 ^ seed);
    data[..8].copy_from_slice(&sector.to_le_bytes());
    data
}

struct Disk(Channel);

impl Disk {
    /// Restituisce il tipo della risposta e i suoi dati.
    fn send<'a>(
        &self,
        kind: u32,
        data: &[u8],
        answer: &'a mut [u8; MAX_LENGTH],
    ) -> (u32, &'a [u8]) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        ok(self.0.send(&mut message, None));
        let received = ok(self.0.receive(answer, Some(Duration::from_secs(20))));
        assert!(received.protocol == PROTOCOL, "protocollo errato");
        (received.kind, &answer[..received.length])
    }

    fn ask<'a>(&self, request: Request<'_>, answer: &'a mut [u8; MAX_LENGTH]) -> (u32, &'a [u8]) {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        self.send(kind, &data[..length], answer)
    }

    fn expect(&self, request: Request<'_>, kind: u32) {
        let mut answer = [0; MAX_LENGTH];
        let (found, data) = self.ask(request, &mut answer);
        assert!(found == kind && data.is_empty(), "risposta errata");
    }

    fn expect_description(&self, read_only: bool) {
        let mut answer = [0; MAX_LENGTH];
        let (kind, data) = self.ask(Request::Describe, &mut answer);
        let expected = Description {
            sectors: SECTORS,
            read_only,
        };
        assert!(
            kind == reply::DESCRIPTION && Description::decode(data) == Some(expected),
            "descrizione errata"
        );
    }

    fn expect_content(&self, sector: u64, seed: u8) {
        let mut answer = [0; MAX_LENGTH];
        let (kind, data) = self.ask(Request::Read { sector }, &mut answer);
        assert!(
            kind == reply::DATA && data == content(sector, seed),
            "contenuto errato"
        );
    }
}

pub(crate) fn use_disks(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(disk), Some(read_only)] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let with_disk = |device: &Device, test: &dyn Fn(&Disk)| {
        let session = Session::start(&manager, device);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        test(&Disk(session.connect(MANIFEST.name)));
        session.close(device);
    };

    let disk = Device(disk);
    with_disk(&disk, &|disk| {
        write_and_read(disk);
        let _ = nova_rt::log("Letture e scritture provate");
        provoke_errors(disk);
        let _ = nova_rt::log("Errori del disco provati");
    });
    // Un nuovo driver, dopo il ripristino del dispositivo.
    with_disk(&disk, &|disk| {
        WRITTEN.for_each(|sector| disk.expect_content(sector, REWRITTEN));
        let _ = nova_rt::log("Contenuto conservato");
    });
    with_disk(&Device(read_only), &|disk| {
        disk.expect_description(true);
        let data = content(WRITTEN.start, REWRITTEN);
        let sector = WRITTEN.start;
        let write = Request::Write {
            sector,
            data: &data,
        };
        disk.expect(write, reply::REFUSED);
        disk.expect_content(sector, ORIGINAL);
        let _ = nova_rt::log("Disco in sola lettura provato");
    });
}

fn write_and_read(disk: &Disk) {
    disk.expect_description(false);
    for sector in [0, 1, WRITTEN.start, SECTORS - 1] {
        disk.expect_content(sector, ORIGINAL);
    }
    for sector in WRITTEN {
        let data = content(sector, REWRITTEN);
        let write = Request::Write {
            sector,
            data: &data,
        };
        disk.expect(write, reply::DONE);
    }
    disk.expect(Request::Flush, reply::DONE);
    WRITTEN.for_each(|sector| disk.expect_content(sector, REWRITTEN));
    for sector in [WRITTEN.start - 1, WRITTEN.end] {
        disk.expect_content(sector, ORIGINAL);
    }
}

fn provoke_errors(disk: &Disk) {
    let data = [0; SECTOR];
    for sector in [SECTORS, SECTORS + 1, 1 << 55, u64::MAX] {
        disk.expect(Request::Read { sector }, reply::REFUSED);
        let write = Request::Write {
            sector,
            data: &data,
        };
        disk.expect(write, reply::REFUSED);
    }
    for (kind, length) in [(0, 0), (1, 8), (2, 7), (3, 8), (4, 1), (99, 0)] {
        let (kind, _) = disk.send(kind, &data[..length], &mut [0; MAX_LENGTH]);
        assert!(kind == reply::REFUSED, "richiesta errata accettata");
    }
    // Un errore di lettura riguarda solo quel settore.
    for _ in 0..2 {
        let sector = UNREADABLE;
        disk.expect(Request::Read { sector }, reply::FAILED);
        disk.expect_content(UNREADABLE + 1, ORIGINAL);
    }
}
