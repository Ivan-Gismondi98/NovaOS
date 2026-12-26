//! Prove del driver delle schede grafiche, avviato dal gestore dei dispositivi.
//!
//! Dopo ogni messaggio tools/nova-dev, `screen.rs`, controlla che cosa mostra la macchina virtuale, poi
//! cambia la dimensione di uno schermo: la prova attende sempre quel cambiamento per continuare. Dimensioni,
//! immagini e zone sono anche in quel file: vanno cambiate insieme.

use core::time::Duration;

use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Message, wait};
use nova_rt::memory::{Mapping, SharedMemory};
use nova_rt::process::Program;
use nova_screen::{Area, CURSOR_LENGTH, CURSOR_SIDE, Description, MAX_SIDE, PIXEL, Size};
use nova_screen_client::{Card, ScreenError};
use nova_screen_driver::MANIFEST;

use crate::PAGE;
use crate::drivers::Session;
use crate::ipc::{channel, ok};

const TIMEOUT: Duration = Duration::from_secs(20);

const FIRST: Size = size(1280, 800);
const LARGE: Size = size(3840, 2160);
const SMALL: Size = size(800, 600);
const AREA: Area = Area {
    x: 100,
    y: 50,
    width: 300,
    height: 200,
};
/// Punto attivo del puntatore.
const SPOT: [u32; 2] = [3, 5];

const fn size(width: u32, height: u32) -> Size {
    Size { width, height }
}

/// Punto di un'immagine di prova. L'ultimo byte va ignorato dalla scheda.
fn pixel(image: u32, x: u32, y: u32) -> u32 {
    let value = x.wrapping_mul(0x01_0203) ^ y.wrapping_mul(0x03_0501);
    value.wrapping_add(image.wrapping_mul(0x12_3457)) & 0xff_ffff | 0x5a00_0000
}

fn done<T>(result: Result<T, ScreenError>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("schermo non utilizzabile"),
    }
}

fn refused<T>(result: Result<T, ScreenError>) {
    assert!(
        result.err() == Some(ScreenError::Refused),
        "richiesta errata accettata"
    );
}

/// Memoria di un'immagine.
struct Canvas {
    memory: SharedMemory,
    mapping: Mapping,
    size: Size,
}

impl Canvas {
    fn new(size: Size) -> Self {
        let Some(length) = size.length() else {
            panic!("dimensione errata");
        };
        let memory = ok(SharedMemory::new(length.next_multiple_of(PAGE)));
        let mapping = ok(memory.map(true));
        Self {
            memory,
            mapping,
            size,
        }
    }

    fn draw(&self, image: u32) {
        let width = self.size.width as usize;
        let mut row = [[0; PIXEL]; MAX_SIDE as usize / 2];
        for y in 0..self.size.height {
            for (x, target) in row[..width].iter_mut().enumerate() {
                *target = pixel(image, x as u32, y).to_le_bytes();
            }
            let start = y as usize * width * PIXEL;
            self.mapping.write(start, row[..width].as_flattened());
        }
    }

    fn whole(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            width: self.size.width,
            height: self.size.height,
        }
    }
}

/// Attende l'avviso e controlla la nuova dimensione.
fn expect_change(card: &Card, changes: &Event, screen: u32, expected: Size) {
    while !is_size(done(card.describe(screen)), expected) {
        ok(wait(&[&changes.0], Some(TIMEOUT)));
    }
}

fn is_size(description: Description, size: Size) -> bool {
    (description.width, description.height) == (size.width, size.height)
}

pub(crate) fn use_screens(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(device), None] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let device = Device(device);
    let start = || {
        let session = Session::start(&manager, &device);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };

    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    let changes = show_images(&session, &card);
    refuse_bad_requests(&card);
    show_cursor(&card, &changes);
    show_two(&card, &changes);
    // Chi chiude lascia gli schermi, che si spengono, a chi viene dopo.
    drop((card, changes));
    let card = Card::new(session.connect(MANIFEST.name));
    let changes = open_after_another(&card);
    let _ = nova_rt::log("Schermi lasciati");
    let next = size(1280, 720);
    expect_change(&card, &changes, 0, next);
    refused(card.show(0, AREA));
    refused(card.move_cursor(0, 0, 0));

    // Il driver termina e quello successivo ricomincia.
    let canvas = Canvas::new(next);
    canvas.draw(6);
    done(card.attach(0, next, &canvas.memory));
    session.close(&device);
    assert!(
        card.show(0, AREA) == Err(ScreenError::Closed),
        "driver ancora attivo"
    );
    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    let changes = done(card.open());
    done(card.attach(0, next, &canvas.memory));
    let _ = nova_rt::log("Driver dello schermo sostituito");
    expect_change(&card, &changes, 0, size(1000, 700));
    drop((card, changes));
    session.close(&device);
}

/// Un'immagine, poi un'altra più grande e infine una sola zona.
fn show_images(session: &Session, card: &Card) -> Event {
    let first = done(card.describe(0));
    assert!(is_size(first, FIRST), "dimensione iniziale errata");
    assert!(
        first.screens == 2 && first.has_cursor && first.refresh > 0 && first.width_mm > 0,
        "descrizione errata"
    );
    assert!(!done(card.describe(1)).is_connected(), "schermo inatteso");
    refused(card.describe(2));

    let canvas = Canvas::new(FIRST);
    canvas.draw(1);
    // Prima va ottenuto l'uso degli schermi, che spetta a uno solo.
    refused(card.attach(0, FIRST, &canvas.memory));
    let changes = done(card.open());
    let other = Card::new(session.connect(MANIFEST.name));
    assert!(other.open().err() == Some(ScreenError::Busy));
    assert!(other.detach(0) == Err(ScreenError::Busy));
    assert!(is_size(done(other.describe(0)), FIRST));
    drop(other);
    done(card.attach(0, FIRST, &canvas.memory));
    // Ciò che si disegna non compare finché non lo si chiede.
    canvas.draw(9);
    let _ = nova_rt::log("Prima immagine mostrata");

    expect_change(card, &changes, 0, LARGE);
    let canvas = Canvas::new(LARGE);
    canvas.draw(2);
    let start = nova_rt::now();
    done(card.attach(0, LARGE, &canvas.memory));
    let attached = nova_rt::now();
    done(card.show(0, canvas.whole()));
    let whole = nova_rt::now();
    done(card.show(0, AREA));
    let _ = nova_rt::log_format(format_args!(
        "Immagine 4K: {} ms per collegarla, {} per aggiornarla, {} us per una zona",
        (attached - start).as_millis(),
        (whole - attached).as_millis(),
        (nova_rt::now() - whole).as_micros()
    ));
    let _ = nova_rt::log("Immagine 4K mostrata");

    expect_change(card, &changes, 0, SMALL);
    let canvas = Canvas::new(SMALL);
    canvas.draw(3);
    done(card.attach(0, SMALL, &canvas.memory));
    canvas.draw(4);
    done(card.show(0, AREA));
    let _ = nova_rt::log("Zona aggiornata");
    changes
}

/// Richieste errate, che non cambiano nulla sullo schermo.
fn refuse_bad_requests(card: &Card) {
    let canvas = Canvas::new(SMALL);
    for (screen, size) in [
        (2, SMALL),
        (u32::MAX, SMALL),
        (0, size(0, 600)),
        (0, size(MAX_SIDE + 1, 1)),
        // Una riga più della memoria, che arriva alla fine della pagina.
        (0, size(800, 603)),
        (0, size(MAX_SIDE, MAX_SIDE)),
    ] {
        refused(card.attach(screen, size, &canvas.memory));
    }
    let event = SharedMemory(ok(Event::new()).0);
    assert!(card.attach(0, SMALL, &event).is_err());
    let write_only = SharedMemory(ok(canvas
        .memory
        .0
        .duplicate(Rights::WRITE | Rights::DUPLICATE | Rights::TRANSFER)));
    assert!(card.attach(0, SMALL, &write_only).is_err());
    for area in [
        Area { x: 501, ..AREA },
        Area { width: 0, ..AREA },
        Area {
            y: u32::MAX,
            ..AREA
        },
    ] {
        refused(card.show(0, area));
    }
    refused(card.show(1, AREA));
    refused(card.detach(1));
    // Nessuna immagine del puntatore.
    refused(card.move_cursor(0, 1, 1));
    refused(card.set_cursor(&canvas.memory, CURSOR_SIDE, 0));
}

fn show_cursor(card: &Card, changes: &Event) {
    let memory = ok(SharedMemory::new(CURSOR_LENGTH));
    let mapping = ok(memory.map(true));
    for index in 0..CURSOR_SIDE * CURSOR_SIDE {
        let pixel = pixel(7, index % CURSOR_SIDE, index / CURSOR_SIDE);
        mapping.write(index as usize * PIXEL, &pixel.to_le_bytes());
    }
    done(card.set_cursor(&memory, SPOT[0], SPOT[1]));
    refused(card.move_cursor(0, SMALL.width, 0));
    refused(card.move_cursor(1, 0, 0));
    done(card.move_cursor(0, 10, 20));
    done(card.move_cursor(0, SMALL.width - 1, SMALL.height - 1));
    done(card.hide_cursor());
    done(card.move_cursor(0, 30, 40));
    let _ = nova_rt::log("Puntatore mostrato");
    expect_change(card, changes, 0, size(1024, 600));
}

/// Un secondo schermo, collegato mentre il primo è in uso.
fn show_two(card: &Card, changes: &Event) {
    let second = size(640, 480);
    expect_change(card, changes, 1, second);
    let canvas = Canvas::new(second);
    canvas.draw(5);
    done(card.attach(1, second, &canvas.memory));
    done(card.move_cursor(1, 50, 60));
    let _ = nova_rt::log("Secondo schermo mostrato");
    expect_change(card, changes, 1, size(700, 500));
}

/// Lo schermo del firmware: una sola dimensione, nessun puntatore.
pub(crate) fn use_firmware_screen(handle: u64) {
    use nova_boot_screen_driver::MANIFEST;

    let kernel = channel(handle);
    let received = ok(kernel.receive(&mut [], None));
    let [Some(manager), Some(driver), Some(device), None] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver) = (Program(manager), Program(driver));
    let device = Device(device);
    let start = || {
        let session = Session::start(&manager, &device);
        session.add_driver(&MANIFEST, &driver, [0; 2]);
        session
    };
    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    let found = done(card.describe(0));
    assert!(
        found.screens == 1 && found.is_connected() && !found.has_cursor,
        "descrizione errata"
    );
    let full = size(found.width, found.height);
    refused(card.describe(1));
    let _changes = done(card.open());
    let canvas = Canvas::new(full);
    canvas.draw(1);
    done(card.attach(0, full, &canvas.memory));
    canvas.draw(2);
    expect_screen(&kernel, 1, full, 1);
    done(card.show(0, AREA));
    expect_screen(&kernel, 1, full, 2);
    let _ = nova_rt::log("Schermo del firmware aggiornato");

    // Un'immagine più piccola lascia il resto nero; di una più grande si vede solo l'inizio.
    let small = Canvas::new(size(500, 300));
    small.draw(3);
    done(card.attach(0, small.size, &small.memory));
    expect_screen(&kernel, 3, small.size, 3);
    let large = Canvas::new(size(full.width + 100, full.height + 50));
    large.draw(4);
    done(card.attach(0, large.size, &large.memory));
    expect_screen(&kernel, 4, full, 4);
    let outside = Area {
        x: full.width + 10,
        y: full.height + 10,
        width: 20,
        height: 20,
    };
    done(card.show(0, outside));
    done(card.show(0, large.whole()));

    refused(card.show(
        0,
        Area {
            x: large.size.width,
            ..AREA
        },
    ));
    refused(card.show(1, AREA));
    refused(card.attach(0, full, &small.memory));
    refused(card.attach(1, full, &large.memory));
    refused(card.move_cursor(0, 1, 1));
    refused(card.set_cursor(&large.memory, 0, 0));
    refused(card.hide_cursor());
    expect_screen(&kernel, 4, full, 4);
    done(card.detach(0));
    expect_screen(&kernel, 0, size(0, 0), 0);

    // La scheda non viene ripristinata, quindi un nuovo driver ritrova lo schermo.
    done(card.attach(0, full, &canvas.memory));
    session.close(&device);
    expect_screen(&kernel, 2, full, 2);
    let session = start();
    let card = Card::new(session.connect(MANIFEST.name));
    done(card.open());
    canvas.draw(5);
    done(card.attach(0, full, &canvas.memory));
    expect_screen(&kernel, 5, full, 5);
    drop(card);
    // Il driver annerisce lo schermo quando si accorge della chiusura: prima non va fermato.
    open_after_another(&Card::new(session.connect(MANIFEST.name)));
    session.close(&device);
    expect_screen(&kernel, 0, size(0, 0), 0);
    let _ = nova_rt::log("Driver dello schermo del firmware sostituito");
}

/// Il driver può accorgersi della chiusura del client precedente poco dopo il nuovo collegamento.
fn open_after_another(card: &Card) -> Event {
    loop {
        match card.open() {
            Err(ScreenError::Busy) => ok(nova_rt::sleep(Duration::from_millis(10))),
            result => return done(result),
        }
    }
}

/// Il kernel rilegge la memoria video: un'immagine di queste dimensioni, con un'altra in [`AREA`], e nero
/// altrove.
fn expect_screen(kernel: &Channel, image: u32, size: Size, zone: u32) {
    let data = [image, size.width, size.height, zone].map(u32::to_le_bytes);
    let mut message = Message {
        data: data.as_flattened(),
        ..Message::default()
    };
    ok(kernel.send(&mut message, None));
    ok(kernel.receive(&mut [], Some(TIMEOUT)));
}
