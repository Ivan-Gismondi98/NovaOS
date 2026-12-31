//! Prove con un controller simulato, che legge gli elenchi come indicato dalla specifica e li esegue.

extern crate std;

use core::ptr::NonNull;
use core::time::Duration;
use std::boxed::Box;
use std::cell::Cell;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;
use nova_usb::{Endpoint, Request, Transfer};
use nova_usb_engine::{Area, MAX_CHANNELS, MAX_EVENTS};
use nova_xhci::{Command, Contexts, Event, Location, Outcome, Place, Ring, Speed, Work};

use crate::{Controller, Engine, MEMORY, Ports, Uhci};

const PAGE: usize = 4096;
/// Indirizzi, per il controller, della memoria dell'esecutore e di quella del driver.
const OWN: u64 = 0x10_0000;
const SHARED: u64 = 0x20_0000;
const SHARED_LENGTH: usize = 40 * PAGE;
/// Pagine della memoria del driver.
const COMMANDS: usize = 0;
const CONTEXTS: usize = 1;
const CONTROL: usize = 2;
const INPUT: usize = 3;
const OUTPUT: usize = 4;
const DATA: usize = 16;
const BUFFER: u64 = SHARED + (DATA * PAGE) as u64;

fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone, Copy)]
    struct Page {
        _bytes: [u8; PAGE],
    }
    let pages =
        Box::leak(vec![Page { _bytes: [0; PAGE] }; length.div_ceil(PAGE)].into_boxed_slice());
    // SAFETY: la memoria resta accessibile per sempre, e solo tramite il valore restituito.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

/// Pacchetto ricevuto dal dispositivo simulato.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Packet {
    address: u8,
    endpoint: u8,
    /// 0 richiesta di controllo, 1 riceve, 2 invia.
    kind: u32,
    is_low: bool,
    toggle: bool,
    data: Vec<u8>,
}

enum Answer {
    /// Dati per il computer, o pacchetto ricevuto.
    Data(Vec<u8>),
    Stall,
    Silence,
    Wait,
}

/// Registri simulati: chi li scrive ottiene gli effetti indicati dalla specifica.
#[derive(Debug, Default)]
struct State {
    command: Cell<u16>,
    is_halted: Cell<bool>,
    lists: Cell<u32>,
    ports: [Cell<u16>; 2],
    /// Collegamenti che la porta rifiuta ancora.
    refusals: Cell<u8>,
    is_missing: Cell<bool>,
}

#[derive(Clone, Copy, Debug)]
struct Simulated(&'static State);

impl Ports for Simulated {
    fn read(&self, offset: u16) -> u16 {
        let state = self.0;
        match offset {
            _ if state.is_missing.get() => u16::MAX,
            0 => state.command.get(),
            2 => u16::from(state.is_halted.get()) << 5,
            0x10 | 0x12 => state.ports[usize::from(offset - 0x10) / 2].get() | 1 << 7,
            // Dopo le porte c'è altro, con il bit che le distingue a zero.
            _ => 0,
        }
    }

    fn write(&self, offset: u16, value: u16) {
        let state = self.0;
        match offset {
            // Il ripristino finisce subito.
            0 => {
                state.command.set(value & !2);
                state.is_halted.set(value & 1 == 0);
            }
            0x10 | 0x12 => {
                let port = &state.ports[usize::from(offset - 0x10) / 2];
                let old = port.get();
                let mut new = old & !(value & 0xa) & !0x204 | value & 0x204;
                // Durante il ripristino la porta non si attiva, e nemmeno senza un dispositivo.
                if new & 1 << 9 != 0 || old & 1 == 0 {
                    new &= !4;
                } else if new & 4 != 0 && state.refusals.get() > 0 {
                    state.refusals.set(state.refusals.get() - 1);
                    new &= !4;
                }
                port.set(new);
            }
            _ => {}
        }
    }

    fn write_long(&self, offset: u16, value: u32) {
        assert_eq!(offset, 8);
        self.0.lists.set(value);
    }
}

fn simulated() -> Simulated {
    Simulated(Box::leak(Box::default()))
}

struct Machine {
    state: &'static State,
    own: Registers,
    shared: Registers,
    engine: Engine<Simulated>,
    commands: Ring,
    contexts: Contexts,
    now: Duration,
    packets: Vec<Packet>,
}

impl Machine {
    fn new() -> Self {
        let registers = simulated();
        let (own, shared) = (memory(MEMORY), memory(SHARED_LENGTH));
        let page = |index: usize| shared.part(index * PAGE, PAGE).unwrap();
        let commands = Ring::new(page(COMMANDS), SHARED);
        let contexts = Contexts::for_program(page(CONTEXTS));
        let area = |memory, address| Area { memory, address };
        let controller = Controller::new(registers).unwrap();
        controller.stop();
        assert!(controller.is_stopped() && controller.check().is_err());
        let engine = Engine::new(
            Uhci::start(controller, area(own, OWN)).unwrap(),
            area(own, OWN),
            area(shared, SHARED),
            &commands,
            contexts,
            Box::leak(Box::new([const { None }; MAX_CHANNELS])),
            Box::leak(Box::new([None; MAX_EVENTS])),
        );
        assert_eq!(controller.check(), Ok(()));
        Self {
            state: registers.0,
            own,
            shared,
            engine: engine.unwrap(),
            commands,
            contexts,
            now: Duration::from_secs(1),
            packets: Vec::new(),
        }
    }

    fn own(&self, address: u32) -> usize {
        assert!(address.is_multiple_of(16), "{address:#x}");
        let address = u64::from(address);
        assert!(
            (OWN..OWN + MEMORY as u64).contains(&address),
            "{address:#x}"
        );
        (address - OWN) as usize
    }

    fn copy(&self, address: u32) -> (Registers, usize) {
        let address = u64::from(address);
        if address >= SHARED {
            return (self.shared, (address - SHARED) as usize);
        }
        (self.own, (address - OWN) as usize)
    }

    /// Esegue un millisecondo: le code collegate, ognuna finché ha pacchetti e il dispositivo risponde.
    fn run(&mut self, frame: usize, answer: &mut dyn FnMut(&Packet) -> Answer) {
        assert_eq!(self.state.command.get() & 1, 1);
        let lists = self.own(self.state.lists.get());
        assert!(lists.is_multiple_of(PAGE));
        let mut link: u32 = self.own.read(lists + 4 * (frame % 1024));
        // In un millisecondo entrano al massimo 19 pacchetti da 64 byte.
        let mut room = 19;
        for _ in 0..100 {
            if link & 1 != 0 {
                return;
            }
            assert_eq!(link & 2, 2, "non è una coda");
            let queue = self.own(link & !0xf);
            while room > 0 && self.run_packet(queue, answer) {
                room -= 1;
            }
            link = self.own.read(queue);
        }
        panic!("elenco senza fine");
    }

    /// Vero se si prosegue nella stessa coda.
    fn run_packet(&mut self, queue: usize, answer: &mut dyn FnMut(&Packet) -> Answer) -> bool {
        let memory = self.own;
        let first: u32 = memory.read(queue + 4);
        if first & 1 != 0 {
            return false;
        }
        assert_eq!(first & 2, 0, "non è un pacchetto");
        let start = self.own(first & !0xf);
        let read = |offset: usize| memory.read::<u32>(start + offset);
        let (next, status, token, from) = (read(0), read(4), read(8), read(12));
        if status & 1 << 23 == 0 {
            return false;
        }
        let length = (((token >> 21) + 1) & 0x7ff) as usize;
        let kind = match token & 0xff {
            0x2d => 0,
            0xe1 => 1,
            0x69 => 2,
            other => panic!("tipo {other:#x}"),
        };
        let mut data = vec![0; if kind == 2 { 0 } else { length }];
        for (index, byte) in data.iter_mut().enumerate() {
            let (memory, offset) = self.copy(from + index as u32);
            *byte = memory.read(offset);
        }
        let packet = Packet {
            address: (token >> 8 & 0x7f) as u8,
            endpoint: (token >> 15 & 0xf) as u8,
            kind,
            is_low: status & 1 << 26 != 0,
            toggle: token & 1 << 19 != 0,
            data,
        };
        let finish = |flags: u32, count: usize| {
            let length = (count as u32).wrapping_sub(1) & 0x7ff;
            memory.write(start + 4, status & !(1 << 23 | 0x7ff) | flags | length);
        };
        let count = match answer(&packet) {
            Answer::Wait => {
                // Il dispositivo ha risposto di non avere nulla: il pacchetto resta da fare.
                memory.write(start + 4, status | 1 << 19);
                return false;
            }
            Answer::Stall => {
                finish(1 << 22, 0);
                return false;
            }
            Answer::Silence => {
                assert_eq!(status >> 27 & 3, 3, "tentativi");
                finish(1 << 22 | 1 << 18, 0);
                return false;
            }
            Answer::Data(sent) => {
                let count = if kind == 2 { sent.len() } else { length };
                assert!(count <= length);
                for (index, byte) in sent.iter().enumerate() {
                    let (memory, offset) = self.copy(from + index as u32);
                    memory.write(offset, *byte);
                }
                count
            }
        };
        finish(0, count);
        self.packets.push(packet);
        if count < length && status & 1 << 29 != 0 {
            return false;
        }
        memory.write(queue + 4, next);
        next & 1 == 0 && next & 4 != 0
    }

    /// Esegue tutto fino a quando non resta un avviso da leggere.
    fn wait(&mut self, answer: &mut dyn FnMut(&Packet) -> Answer) -> Option<Event> {
        for frame in 0..4000 {
            self.now += Duration::from_millis(1);
            self.engine.update(self.now);
            if let Some(event) = self.engine.next_event() {
                return Some(event);
            }
            self.run(frame, answer);
        }
        None
    }

    fn command(&mut self, command: Command, answer: &mut dyn FnMut(&Packet) -> Answer) -> Event {
        // SAFETY: nella prova nessun riferimento indica la memoria dei comandi.
        let expected = unsafe { self.commands.push(command.into()) };
        let event = self.wait(answer).unwrap();
        let Event::Command { work, .. } = event else {
            panic!("avviso inatteso: {event:?}");
        };
        assert_eq!(work, expected);
        event
    }

    fn ring(&self, page: usize) -> Ring {
        let memory = self.shared.part(page * PAGE, 256).unwrap();
        Ring::new(memory, SHARED + (page * PAGE) as u64)
    }

    /// Assegna l'indirizzo a un dispositivo e aggiunge due canali per i dati e uno periodico.
    fn attach(&mut self, place: &Place) -> [Ring; 4] {
        let accept = &mut |_: &Packet| Answer::Data(Vec::new());
        let input = SHARED + (CONTEXTS * PAGE) as u64;
        is_done(&self.command(Command::EnableSlot, accept));
        let control = self.ring(CONTROL);
        self.contexts.describe(place, &control);
        is_done(&self.command(Command::Address { slot: 1, input }, accept));
        let rings = [INPUT, OUTPUT, INPUT + 2].map(|page| self.ring(page));
        let endpoints = [
            endpoint(1, true, Transfer::Bulk),
            endpoint(2, false, Transfer::Bulk),
            endpoint(3, true, Transfer::Interrupt),
        ];
        self.contexts
            .describe_endpoints(place, endpoints.into_iter().zip(&rings));
        is_done(&self.command(Command::Configure { slot: 1, input }, accept));
        let [a, b, c] = rings;
        [control, a, b, c]
    }
}

#[track_caller]
fn is_done(event: &Event) {
    assert!(
        matches!(
            event,
            Event::Command {
                slot: 1,
                outcome: Outcome::Done,
                ..
            }
        ),
        "{event:?}"
    );
}

fn endpoint(number: u8, is_input: bool, transfer: Transfer) -> Endpoint {
    Endpoint {
        number,
        is_input,
        transfer,
        packet: if transfer == Transfer::Bulk { 64 } else { 8 },
        burst: 0,
        interval: 10,
    }
}

const FULL: Place = Place {
    location: Location::root(1),
    speed: Speed::Full,
    translator: None,
};

#[test]
fn assigns_the_address() {
    for speed in [Speed::Full, Speed::Low] {
        let mut machine = Machine::new();
        machine.attach(&Place { speed, ..FULL });
        let [setup, status] = &machine.packets[..] else {
            panic!("{:?}", machine.packets);
        };
        assert_eq!((setup.address, setup.kind, setup.toggle), (0, 0, false));
        assert_eq!(setup.data, [0, 5, 1, 0, 0, 0, 0, 0]);
        assert_eq!((status.kind, status.toggle), (2, true));
        assert_eq!(setup.is_low, speed == Speed::Low);
    }
}

#[test]
fn reads_with_a_control_request() {
    let mut machine = Machine::new();
    let [mut control, ..] = machine.attach(&FULL);
    machine.packets.clear();
    let works = Work::control(Request::read_descriptor(1, 100), BUFFER);
    // SAFETY: nella prova nessun riferimento indica la memoria dei dati.
    let [_, data, status] = works.map(|work| unsafe { control.push(work.unwrap()) });
    // Il dispositivo invia meno del previsto, e la conferma arriva lo stesso.
    let mut sent = 0;
    let device = &mut |packet: &Packet| match packet.kind {
        2 => {
            sent += 1;
            Answer::Data(vec![7; if sent == 3 { 2 } else { 8 }])
        }
        _ => Answer::Data(Vec::new()),
    };
    let expected = |work, left| Event::Transfer {
        work,
        slot: 1,
        endpoint: 1,
        outcome: Outcome::Done,
        left,
    };
    assert_eq!(machine.wait(device), Some(expected(data, 82)));
    assert_eq!(machine.wait(device), Some(expected(status, 0)));
    let kinds: Vec<_> = machine.packets.iter().map(|packet| packet.kind).collect();
    assert_eq!(kinds, [0, 2, 2, 2, 1]);
    let toggles: Vec<_> = machine.packets.iter().map(|packet| packet.toggle).collect();
    assert_eq!(toggles, [false, true, false, true, true]);
    assert!(machine.packets.iter().all(|packet| packet.address == 1));
    assert_eq!(machine.shared.read::<u8>(DATA * PAGE + 17), 7);
}

#[test]
fn moves_large_data_in_order() {
    let mut machine = Machine::new();
    let [_, mut input, mut output, _] = machine.attach(&FULL);
    for index in 0..16 * PAGE / 4 {
        machine.shared.write(DATA * PAGE + 4 * index, index as u32);
    }
    let mut toggle = false;
    // Anche da un indirizzo a metà di una pagina.
    for (start, length) in [(0, 1 << 16), (0, 100), (2052, 60_000)].repeat(10) {
        machine.packets.clear();
        // SAFETY: come sopra.
        let work = unsafe { output.push(Work::transfer(BUFFER + start, length)) };
        let event = machine.wait(&mut |_| Answer::Data(Vec::new())).unwrap();
        assert!(
            matches!(event, Event::Transfer { work: found, endpoint: 4, outcome: Outcome::Done, left: 0, .. }
            if found == work),
            "{event:?}"
        );
        let sent = machine.packets.iter().flat_map(|packet| &packet.data);
        let expected = (0..16 * PAGE / 4).flat_map(|index| (index as u32).to_le_bytes());
        let expected = expected.skip(start as usize).take(length as usize);
        assert!(sent.copied().eq(expected));
        for packet in &machine.packets {
            assert_eq!(packet.toggle, toggle);
            toggle = !toggle;
        }
    }
    // Una lettura più breve del previsto finisce al primo pacchetto incompleto; quella successiva ricomincia da capo.
    let mut toggle = false;
    for last in [3, 64, 65, 200].repeat(2) {
        machine.packets.clear();
        // SAFETY: come sopra.
        unsafe { input.push(Work::transfer(BUFFER, 1 << 16)) };
        let mut sent = 0;
        let event = machine.wait(&mut |_| {
            sent += 1;
            Answer::Data(vec![1; if sent == last { 10 } else { 64 }])
        });
        let expected = (1 << 16) - (64 * (last - 1) + 10);
        assert!(
            matches!(event, Some(Event::Transfer { left, outcome: Outcome::Done, .. }) if left == expected),
            "{last}: {event:?}"
        );
        assert_eq!(sent, last);
        for packet in &machine.packets {
            assert_eq!(packet.toggle, toggle);
            toggle = !toggle;
        }
    }
}

#[test]
fn resumes_after_a_refusal() {
    let mut machine = Machine::new();
    let [_, mut input, ..] = machine.attach(&FULL);
    for (answer, outcome) in [
        (Answer::Stall, Outcome::Stalled),
        (Answer::Silence, Outcome::Failed(4)),
    ] {
        // SAFETY: come sopra.
        let work = unsafe { input.push(Work::transfer(BUFFER, 8192)) };
        let mut sent = 0;
        let event = machine.wait(&mut |_| {
            sent += 1;
            match answer {
                _ if sent <= 65 => Answer::Data(vec![1; 64]),
                Answer::Stall => Answer::Stall,
                _ => Answer::Silence,
            }
        });
        let expected = Event::Transfer {
            work,
            slot: 1,
            endpoint: 3,
            outcome,
            left: 8192 - 65 * 64,
        };
        assert_eq!(event, Some(expected));
        let accept = &mut |_: &Packet| Answer::Data(vec![2; 64]);
        // SAFETY: come sopra.
        let work = unsafe { input.push(Work::transfer(BUFFER, 64)) };
        assert_eq!(machine.wait(accept), None);
        let (slot, endpoint) = (1, 3);
        is_done(&machine.command(Command::Restart { slot, endpoint }, accept));
        let position = work | 1;
        machine.packets.clear();
        let skip = Command::Skip {
            slot,
            endpoint,
            position,
        };
        is_done(&machine.command(skip, accept));
        let event = machine.wait(accept);
        assert!(
            matches!(event, Some(Event::Transfer { work: found, outcome: Outcome::Done, .. }) if found == work)
        );
        // Anche il dispositivo ricomincia l'alternanza.
        assert!(!machine.packets[0].toggle);
        let skipped = machine.command(Command::Restart { slot, endpoint }, accept);
        assert!(!matches!(
            skipped,
            Event::Command {
                outcome: Outcome::Done,
                ..
            }
        ));
        let position = position + 16;
        is_done(&machine.command(
            Command::Skip {
                slot,
                endpoint,
                position,
            },
            accept,
        ));
    }
}

#[test]
fn listens_and_forgets_a_device() {
    let mut machine = Machine::new();
    let [_, _, _, mut listened] = machine.attach(&FULL);
    // SAFETY: come sopra.
    let work = unsafe { listened.push(Work::transfer(BUFFER, 8)) };
    let mut asked = 0;
    let event = machine.wait(&mut |_| {
        asked += 1;
        Answer::Wait
    });
    assert_eq!(event, None);
    // Il dispositivo chiede 10 millisecondi: ogni 8.
    assert_eq!(asked, 500);
    let event = machine.wait(&mut |_| Answer::Data(vec![9; 8]));
    assert!(
        matches!(event, Some(Event::Transfer { work: found, endpoint: 7, left: 0, .. }) if found == work)
    );
    // SAFETY: come sopra.
    unsafe { listened.push(Work::transfer(BUFFER, 8)) };
    is_done(&machine.command(Command::DisableSlot { slot: 1 }, &mut |_| Answer::Wait));
    for frame in 0..32 {
        machine.run(frame, &mut |packet| panic!("ancora in uso: {packet:?}"));
    }
    // Il numero e i canali sono di nuovo liberi.
    machine.attach(&FULL);
}

#[test]
fn reports_ports_and_speeds() {
    let mut machine = Machine::new();
    let ports = &machine.state.ports;
    let controller = Controller::new(Simulated(machine.state)).unwrap();
    assert_eq!(controller.ports(), 2);
    for (low, speed) in [(0, Speed::Full), (1 << 8, Speed::Low)] {
        ports[0].set(3 | low);
        machine.engine.update(machine.now);
        assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
        let state = controller.port(1);
        assert!(state.is_connected && state.has_changed && !state.is_enabled);
        assert_eq!(state.speed, None);
        controller.acknowledge_port(1);
        assert_eq!(ports[0].get(), 1 | low);

        // Il ripristino dura quanto deve, poi la porta va attivata anche se all'inizio rifiuta.
        machine.state.refusals.set(3);
        controller.reset_port(1);
        for _ in 0..12 {
            machine.engine.update(machine.now);
            assert_eq!(machine.engine.next_event(), None);
            assert!(!controller.port(1).is_reset);
            machine.now += Duration::from_millis(4);
        }
        // Il ripristino può segnalare un falso cambiamento.
        ports[0].set(ports[0].get() | 2);
        machine.now += Duration::from_millis(4);
        machine.engine.update(machine.now);
        machine.engine.update(machine.now);
        assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
        let state = controller.port(1);
        assert!(state.is_reset && state.is_enabled && !state.has_changed);
        assert_eq!(state.speed, Some(speed));
        assert_eq!(ports[1].get(), 0);
    }
}

#[test]
fn a_removed_controller_is_not_a_device() {
    let registers = simulated();
    registers.0.ports[0].set(5);
    let controller = Controller::new(registers).unwrap();
    assert!(controller.port(1).is_connected);
    registers.0.is_missing.set(true);
    let state = controller.port(1);
    assert!(!state.is_connected && !state.is_enabled && !state.has_changed);
    assert!(controller.check().is_err());
    assert!(Controller::new(registers).is_err());
}
