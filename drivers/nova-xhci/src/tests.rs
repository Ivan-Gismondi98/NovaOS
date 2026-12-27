extern crate std;

use core::ptr::NonNull;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;
use nova_usb::{Endpoint, Hub, Request, Transfer, descriptor};

use crate::{
    Command, Contexts, Controller, Error, Event, EventRing, Location, Outcome, PAGE, Place, Ring,
    Speed, Work, address_of,
};

/// Indirizzi inventati: il controller simulato non li usa.
const RING: u64 = 0x1_2345_6000;
const EVENTS: u64 = 0x2_0000_0000;

/// Memoria azzerata, allineata a una pagina.
fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page([u8; PAGE]);

    let pages = vec![Page([0; PAGE]); length.div_ceil(PAGE)].leak();
    assert!(pages.iter().all(|page| page.0[0] == 0));
    // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

const OPERATIONAL: usize = 0x40;
const STATUS: usize = OPERATIONAL + 4;
const FIRST_PORT: usize = OPERATIONAL + 0x400;
const LEGACY: usize = 0x900;

/// Registri di un controller con 8 porte e 32 dispositivi, che il firmware possiede.
fn registers() -> Registers {
    let registers = memory(0x4000);
    for (offset, value) in [
        (0x00, 0x0100_0040_u32),
        (0x04, 8 << 24 | 1 << 8 | 32),
        // 33 pagine: una nei bit bassi, 32 negli altri.
        (0x08, 1 << 21 | 1 << 27),
        (0x10, 0x200 << 16 | 1),
        (0x14, 0x2000),
        (0x18, 0x1000),
        (OPERATIONAL + 8, 1),
        // Due capacità: la prima riguarda altro.
        (0x800, 0x40 << 8 | 2),
        (LEGACY, 1 << 16 | 1),
        (LEGACY + 4, 0xffff),
    ] {
        registers.write(offset, value);
    }
    registers
}

#[test]
fn a_controller_is_described() {
    let controller = Controller::new(registers()).unwrap();
    assert_eq!((controller.ports(), controller.slots()), (8, 32));
    assert_eq!(controller.scratch_pages(), 33);
    assert_eq!(controller.context_size(), 32);
}

#[test]
fn incompatible_controllers_are_refused() {
    let with = |offset: usize, value: u32| {
        let registers = registers();
        registers.write(offset, value);
        Controller::new(registers).err()
    };
    // Solo indirizzi da 32 bit, pagine più grandi, nessuna porta, nessun dispositivo.
    assert_eq!(with(0x10, 0), Some(Error::Capabilities));
    assert_eq!(with(OPERATIONAL + 8, 2), Some(Error::Capabilities));
    assert_eq!(with(0x04, 32), Some(Error::Capabilities));
    assert_eq!(with(0x04, 8 << 24), Some(Error::Capabilities));
    // Registri che finirebbero fuori dalla memoria.
    assert_eq!(with(0x14, 0xffff_fffc), Some(Error::Registers));
    assert_eq!(with(0x18, 0x3fe0), Some(Error::Registers));
    assert_eq!(with(0x10, u32::MAX), Some(Error::Failed));
    assert_eq!(Controller::new(memory(16)).err(), Some(Error::Registers));
}

#[test]
fn the_firmware_leaves_the_controller() {
    let registers = registers();
    let controller = Controller::new(registers).unwrap();
    assert!(!controller.is_owned());
    controller.request_ownership();
    assert_eq!(registers.read::<u32>(LEGACY), 1 << 24 | 1 << 16 | 1);
    // Il firmware non risponde.
    controller.exclude_firmware();
    assert!(controller.is_owned());
    assert_eq!(registers.read::<u32>(LEGACY + 4), 7 << 29);

    // Senza la capacità non c'è nulla da chiedere, anche se l'elenco non finisce mai.
    let registers = self::registers();
    registers.write(0x800, 0x40_u32 << 8 | 2);
    registers.write(LEGACY, 2_u32);
    assert!(Controller::new(registers).unwrap().is_owned());
}

#[test]
fn a_stopped_controller_is_noticed() {
    let registers = registers();
    let controller = Controller::new(registers).unwrap();
    assert_eq!(controller.check(), Ok(()));
    for status in [1_u32, 1 << 2, 1 << 12, u32::MAX] {
        registers.write(STATUS, status);
        assert_eq!(controller.check(), Err(Error::Failed));
    }
}

#[test]
fn port_changes_do_not_switch_the_port_off() {
    let registers = registers();
    let controller = Controller::new(registers).unwrap();
    let port = FIRST_PORT + 2 * 0x10;
    // Collegata, attiva, alimentata, alta velocità, ripristino concluso e collegamento cambiato.
    let state: u32 = 1 | 1 << 1 | 1 << 9 | 3 << 10 | 1 << 21 | 1 << 17;
    registers.write(port, state);
    let found = controller.port(3);
    assert!(found.is_connected && found.is_enabled && found.is_reset && found.has_changed);
    assert_eq!(found.speed, Some(Speed::High));
    controller.acknowledge_port(3);
    assert_eq!(
        registers.read::<u32>(port),
        1 << 9 | 1 << 21 | 1 << 17,
        "l'attivazione non va riscritta"
    );
    controller.reset_port(3);
    assert_eq!(registers.read::<u32>(port), 1 << 9 | 1 << 4);
    assert!(!controller.port(3).is_reset);
}

fn words(memory: &Registers, position: usize) -> [u32; 4] {
    core::array::from_fn(|index| memory.read(position * 16 + 4 * index))
}

#[test]
fn a_ring_starts_again_from_the_beginning() {
    let memory = memory(4 * 16);
    let mut ring = Ring::new(memory, RING);
    let mut push = |address| {
        // SAFETY: nessuno esegue i lavori.
        unsafe { ring.push(Work::transfer(address, 64)) }
    };
    let transfer = 1 << 10 | 1 << 5 | 1 << 2;
    assert_eq!([push(1), push(2)], [RING, RING + 16]);
    assert_eq!(words(&memory, 1), [2, 0, 64, transfer | 1]);
    assert_eq!(words(&memory, 3), [0; 4]);
    assert_eq!(push(3), RING + 32);
    // Il rimando diventa valido con l'ultimo lavoro del giro, e inverte il valore.
    let link = [RING as u32, (RING >> 32) as u32, 0, 6 << 10 | 2 | 1];
    assert_eq!(words(&memory, 3), link);
    assert_eq!(push(4), RING);
    assert_eq!(words(&memory, 0), [4, 0, 64, transfer]);
    assert_eq!([push(5), push(6), push(7)], [RING + 16, RING + 32, RING]);
    assert_eq!(words(&memory, 3)[3], 6 << 10 | 2);
    assert_eq!(words(&memory, 0), [7, 0, 64, transfer | 1]);
}

#[test]
fn events_are_read_once() {
    let memory = memory(16 * 16);
    let mut events = EventRing::new(memory, EVENTS);
    let mut written = 0;
    let mut write = |parameter: u64, status: u32, control: u32| {
        let start = written % 16 * 16;
        memory.write_u64(start, parameter);
        memory.write(start + 8, status);
        memory.write(start + 12, control | (1 - written as u32 / 16 % 2));
        written += 1;
    };
    assert_eq!(events.next(), None);
    write(RING, 13 << 24 | 5, 32 << 10 | 3 << 16 | 7 << 24);
    write(RING + 16, 5 << 24, 33 << 10 | 2 << 24);
    write(4 << 24, 1 << 24, 34 << 10);
    write(0, 1 << 24, 39 << 10);
    write(RING, 6 << 24, 32 << 10 | 2 << 16 | 1 << 24);
    let found: Vec<_> = events.by_ref().collect();
    let expected = [
        Event::Transfer {
            work: RING,
            slot: 7,
            endpoint: 3,
            outcome: Outcome::Done,
            left: 5,
        },
        Event::Command {
            work: RING + 16,
            slot: 2,
            outcome: Outcome::Failed(5),
        },
        Event::Port(4),
        Event::Other,
        Event::Transfer {
            work: RING,
            slot: 1,
            endpoint: 2,
            outcome: Outcome::Stalled,
            left: 0,
        },
    ];
    assert_eq!(found, expected);
    assert_eq!(events.position(), EVENTS + 80);
    // Più giri, senza leggere due volte lo stesso avviso.
    for port in 0..100 {
        write(port << 24, 1 << 24, 34 << 10);
        assert_eq!(events.next(), Some(Event::Port(port as u8)));
        assert_eq!(events.next(), None);
    }
}

#[test]
fn control_requests_have_two_or_three_parts() {
    let request = Request::read_descriptor(descriptor::DEVICE, 18);
    let [Some(setup), Some(data), Some(status)] = Work::control(request, 0x1000) else {
        panic!("parti assenti");
    };
    assert_eq!(setup.parameter, request.encode());
    assert_eq!(setup.control, 2 << 10 | 1 << 6 | 3 << 16);
    assert_eq!((data.parameter, data.status), (0x1000, 18));
    assert_eq!(data.control, 3 << 10 | 1 << 5 | 1 << 16);
    assert_eq!(status.control, 4 << 10 | 1 << 5);

    let [Some(setup), None, Some(status)] = Work::control(Request::set_configuration(1), 0) else {
        panic!("dati inattesi");
    };
    assert_eq!(setup.control, 2 << 10 | 1 << 6);
    assert_eq!(status.control, 4 << 10 | 1 << 5 | 1 << 16);
}

#[test]
fn commands_name_their_device() {
    let work = Work::from(Command::Configure {
        slot: 9,
        input: 0x5000,
    });
    assert_eq!(work.parameter, 0x5000);
    assert_eq!(work.control, 12 << 10 | 9 << 24);
}

#[test]
fn a_device_is_described_to_the_controller() {
    for (capabilities, size) in [(1_u32, 32), (1 | 1 << 2, 64)] {
        let registers = registers();
        registers.write(0x10, capabilities);
        let controller = Controller::new(registers).unwrap();
        let memory = memory(PAGE);
        let contexts = Contexts::new(&controller, memory);
        let ring = Ring::new(self::memory(PAGE), RING);
        let read = |place: usize, word: usize| memory.read::<u32>((1 + place) * size + 4 * word);

        let place = |speed| Place {
            location: Location::root(3),
            speed,
            translator: None,
        };
        contexts.describe(&place(Speed::Full), &ring);
        assert_eq!(memory.read::<u32>(4), 0b11);
        assert_eq!((read(0, 0), read(0, 1)), (1 << 20 | 1 << 27, 3 << 16));
        assert_eq!(read(1, 1), 3 << 1 | 4 << 3 | 8 << 16);
        assert_eq!(memory.read_u64(2 * size + 8), RING | 1);

        contexts.describe_control(64);
        assert_eq!(memory.read::<u32>(4), 0b10);
        assert_eq!(read(1, 1) >> 16, 64);

        let endpoint = Endpoint {
            number: 2,
            is_input: true,
            transfer: Transfer::Interrupt,
            packet: 16,
            burst: 1,
            interval: 10,
        };
        assert_eq!(address_of(&endpoint), 5);
        contexts.describe_endpoints(&place(Speed::Full), [(endpoint, &ring)].into_iter());
        assert_eq!(memory.read::<u32>(4), 1 | 1 << 5);
        assert_eq!(read(0, 0), 1 << 20 | 5 << 27);
        // 10 ms diventano 2^6 intervalli da 125 microsecondi, cioè 8 ms.
        assert_eq!(read(5, 0), 6 << 16);
        assert_eq!(read(5, 1), 3 << 1 | 7 << 3 | 1 << 8 | 16 << 16);
        assert_eq!(read(5, 4), 32 | 32 << 16);
        contexts.describe_endpoints(&place(Speed::High), [(endpoint, &ring)].into_iter());
        assert_eq!(read(5, 0), 9 << 16);
    }
}

#[test]
fn a_stopped_channel_restarts_from_the_next_work() {
    let memory = memory(4 * 16);
    let mut ring = Ring::new(memory, RING);
    assert_eq!(ring.position(), RING | 1);
    for expected in [(RING + 16) | 1, (RING + 32) | 1, RING, RING + 16] {
        // SAFETY: nessuno esegue il lavoro.
        unsafe { ring.push(Work::transfer(0x1000, 8)) };
        assert_eq!(ring.position(), expected);
    }
    let command = |command: Command| {
        let work = Work::from(command);
        (work.parameter, work.status, work.control)
    };
    let (slot, endpoint) = (2, 5);
    assert_eq!(
        command(Command::Restart { slot, endpoint }),
        (0, 0, 14 << 10 | 5 << 16 | 2 << 24)
    );
    let position = ring.position();
    assert_eq!(
        command(Command::Skip {
            slot,
            endpoint,
            position
        }),
        (position, 0, 16 << 10 | 5 << 16 | 2 << 24)
    );
}

#[test]
#[should_panic(expected = "LIMIT")]
fn a_transfer_stays_within_64_kib() {
    let _ = Work::transfer(0x1_f000, 0x1000);
    let _ = Work::transfer(0x1_f000, 0x1001);
}

#[test]
fn a_location_crosses_at_most_five_hubs() {
    let root = Location::root(3);
    assert_eq!(
        (root.root_port(), root.parent(), root.depth()),
        (Some(3), None, 0)
    );
    assert_eq!((root.behind(0), root.behind(16)), (None, None));
    let mut location = root;
    for port in [1, 15, 2, 4, 5] {
        let next = location.behind(port).unwrap();
        assert_eq!(next.parent(), Some((location, port)));
        assert!(next.is_behind(location) && next.is_behind(root));
        assert!(!location.is_behind(next) && !next.is_behind(next));
        assert_eq!(next.root_port(), None);
        location = next;
    }
    assert_eq!(std::format!("{location}"), "3.1.15.2.4.5");
    assert_eq!(location.behind(1), None);
    let other = root.behind(2).unwrap();
    assert!(!location.is_behind(other));
    assert!(!location.is_behind(Location::root(2)));
}

#[test]
fn a_hub_is_described_to_the_controller() {
    let registers = registers();
    registers.write(0x10, 1_u32);
    let controller = Controller::new(registers).unwrap();
    let memory = memory(PAGE);
    let contexts = Contexts::new(&controller, memory);
    let ring = Ring::new(self::memory(PAGE), RING);
    let read = |word: usize| memory.read::<u32>(32 + 4 * word);

    let hub = Place {
        location: Location::root(3),
        speed: Speed::High,
        translator: None,
    };
    let description = Hub {
        ports: 4,
        power_delay: 100,
        think_time: 2,
    };
    let endpoint = Endpoint {
        number: 1,
        is_input: true,
        transfer: Transfer::Interrupt,
        packet: 1,
        burst: 0,
        interval: 12,
    };
    contexts.describe_hub(&hub, &description, &endpoint);
    assert_eq!(memory.read::<u32>(4), 1);
    assert_eq!(read(0), 3 << 20 | 1 << 26 | 3 << 27);
    assert_eq!((read(1), read(2)), (3 << 16 | 4 << 24, 2 << 16));

    // Un dispositivo lento passa dal concentratore veloce più vicino.
    let slow = Place::behind(&hub, 7, 2, Speed::Full).unwrap();
    let slower = Place::behind(&slow, 8, 1, Speed::Low).unwrap();
    assert_eq!(
        (slow.translator, slower.translator),
        (Some((7, 2)), Some((7, 2)))
    );
    let fast = Place::behind(&hub, 7, 2, Speed::High).unwrap();
    assert_eq!(fast.translator, None);
    contexts.describe(&slower, &ring);
    assert_eq!(read(0), 0x12 | 2 << 20 | 1 << 27);
    assert_eq!((read(1), read(2)), (3 << 16, 7 | 2 << 8));
}
