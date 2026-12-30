//! Prove con un controller simulato, che legge gli elenchi come indicato dalla specifica e li esegue.

extern crate std;

use core::ptr::NonNull;
use core::time::Duration;
use std::boxed::Box;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;
use nova_usb::{Endpoint, Request, Transfer};
use nova_xhci::{Command, Contexts, Event, Location, Outcome, Place, Ring, Speed, Work};

use nova_usb_engine::{Area, MAX_CHANNELS, MAX_EVENTS};

use crate::{Controller, Ehci, Engine, MEMORY};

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

const PORT: usize = 0x20 + 0x44;
const STATUS: usize = 0x20 + 4;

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
    /// 0 invia, 1 riceve, 2 richiesta di controllo.
    kind: u32,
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

struct Machine {
    registers: Registers,
    own: Registers,
    shared: Registers,
    engine: Engine,
    commands: Ring,
    contexts: Contexts,
    now: Duration,
    packets: Vec<Packet>,
}

impl Machine {
    fn new() -> Self {
        let registers = memory(PAGE);
        registers.write(0, 0x0100_0020_u32);
        registers.write(4, 2_u32);
        let (own, shared) = (memory(MEMORY), memory(SHARED_LENGTH));
        let page = |index: usize| shared.part(index * PAGE, PAGE).unwrap();
        let commands = Ring::new(page(COMMANDS), SHARED);
        let contexts = Contexts::for_program(page(CONTEXTS));
        let channels = Box::leak(Box::new([const { None }; MAX_CHANNELS]));
        let area = |memory, address| Area { memory, address };
        let controller = Controller::new(registers).unwrap();
        let engine = Engine::new(
            Ehci::start(controller, area(own, OWN)).unwrap(),
            area(own, OWN),
            area(shared, SHARED),
            &commands,
            contexts,
            channels,
            Box::leak(Box::new([None; MAX_EVENTS])),
        );
        Self {
            registers,
            own,
            shared,
            engine: engine.unwrap(),
            commands,
            contexts,
            now: Duration::from_secs(1),
            packets: Vec::new(),
        }
    }

    fn at(&self, address: u32) -> (Registers, usize) {
        let address = u64::from(address & !0x1f);
        assert!(
            (OWN..OWN + MEMORY as u64).contains(&address),
            "{address:#x}"
        );
        (self.own, (address - OWN) as usize)
    }

    fn copy(&self, address: u32) -> (Registers, usize) {
        let address = u64::from(address);
        if address >= SHARED {
            return (self.shared, (address - SHARED) as usize);
        }
        (self.own, (address - OWN) as usize)
    }

    /// Esegue una volta l'elenco circolare e un millisecondo di quello periodico.
    fn run(&mut self, frame: usize, answer: &mut dyn FnMut(&Packet) -> Answer) {
        let first: u32 = self.registers.read(0x20 + 0x18);
        let mut queue = first;
        for _ in 0..100 {
            queue = self.run_queue(queue, answer);
            if queue & !0x1f == first {
                break;
            }
        }
        assert_eq!(queue & !0x1f, first, "elenco circolare interrotto");
        let list: u32 = self.registers.read(0x20 + 0x14);
        let (memory, start) = self.at(list);
        let mut queue: u32 = memory.read(start + 4 * frame);
        while queue & 1 == 0 {
            queue = self.run_queue(queue, answer);
        }
        // Chi chiede di dimenticare le code tolte riceve subito l'avviso.
        let command: u32 = self.registers.read(0x20);
        if command & 1 << 6 != 0 {
            self.registers.write(0x20, command & !(1 << 6));
            self.registers.write(STATUS, 1_u32 << 5);
        }
    }

    fn run_queue(&mut self, address: u32, answer: &mut dyn FnMut(&Packet) -> Answer) -> u32 {
        assert_eq!(
            address >> 1 & 3 & u32::from(address & 6 != 0),
            address >> 1 & 1
        );
        let (memory, start) = self.at(address);
        let read = |offset: usize| memory.read::<u32>(start + offset);
        let next = read(0);
        for _ in 0..20 {
            let state = read(24);
            if state & 1 << 6 != 0 {
                break;
            }
            // Dopo dati più brevi del previsto conta il secondo indirizzo.
            let is_short = state >> 16 & 0x7fff != 0 && read(20) & 1 == 0;
            let part = if is_short { read(20) } else { read(16) };
            if part & 1 != 0 {
                break;
            }
            let (_, part) = self.at(part);
            let work = |offset: usize| memory.read::<u32>(part + offset);
            if work(8) & 1 << 7 == 0 {
                break;
            }
            let device = read(4);
            let own_toggle = device & 1 << 14 != 0;
            let mut toggle = if own_toggle { work(8) } else { state } & 1 << 31;
            let size = (device >> 16 & 0x7ff) as usize;
            let length = (work(8) >> 16 & 0x7fff) as usize;
            let kind = work(8) >> 8 & 3;
            let target = |offset: usize| {
                let place = (work(12) & 0xfff) as usize + offset;
                (work(12 + 4 * (place / PAGE)) & !0xfff) + (place % PAGE) as u32
            };
            let (mut done, mut end) = (0, 0_u32);
            loop {
                let count = size.min(length - done);
                let mut data = vec![0; if kind == 1 { 0 } else { count }];
                for (index, byte) in data.iter_mut().enumerate() {
                    let (memory, offset) = self.copy(target(done + index));
                    *byte = memory.read(offset);
                }
                let packet = Packet {
                    address: (device & 0x7f) as u8,
                    endpoint: (device >> 8 & 0xf) as u8,
                    kind,
                    toggle: toggle != 0,
                    data,
                };
                let found = answer(&packet);
                match found {
                    Answer::Wait => return next,
                    Answer::Stall => end = 1 << 6,
                    Answer::Silence => end = 1 << 6 | 1 << 3,
                    Answer::Data(sent) => {
                        toggle ^= 1 << 31;
                        let count = if kind == 1 { sent.len() } else { count };
                        for (index, byte) in sent.iter().enumerate() {
                            let (memory, offset) = self.copy(target(done + index));
                            memory.write(offset, *byte);
                        }
                        done += count;
                        self.packets.push(packet);
                        if count == size && done < length {
                            continue;
                        }
                    }
                }
                break;
            }
            let left = ((length - done) as u32) << 16;
            let attempts = if end & 1 << 3 == 0 { 3 << 10 } else { 0 };
            let state = toggle | left | attempts | kind << 8 | end;
            memory.write(part + 8, state);
            for (offset, value) in [(16, work(0)), (20, work(4)), (24, state)] {
                memory.write(start + offset, value);
            }
        }
        next
    }

    /// Esegue tutto fino a quando non resta un avviso da leggere.
    fn wait(&mut self, answer: &mut dyn FnMut(&Packet) -> Answer) -> Option<Event> {
        for frame in 0..4000 {
            self.now += Duration::from_millis(1);
            self.engine.update(self.now);
            if let Some(event) = self.engine.next_event() {
                return Some(event);
            }
            self.run(frame % 1024, answer);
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
        let done = |slot, event| {
            let expected = Outcome::Done;
            assert!(
                matches!(event, Event::Command { slot: found, outcome, .. }
                if found == slot && outcome == expected),
                "{event:?}"
            );
        };
        done(1, self.command(Command::EnableSlot, accept));
        let input = SHARED + (CONTEXTS * PAGE) as u64;
        let control = self.ring(CONTROL);
        self.contexts.describe(place, &control);
        done(1, self.command(Command::Address { slot: 1, input }, accept));
        let rings = [INPUT, OUTPUT, INPUT + 2].map(|page| self.ring(page));
        let endpoints = [
            endpoint(1, true, Transfer::Bulk),
            endpoint(2, false, Transfer::Bulk),
            endpoint(3, true, Transfer::Interrupt),
        ];
        self.contexts
            .describe_endpoints(place, endpoints.into_iter().zip(&rings));
        done(
            1,
            self.command(Command::Configure { slot: 1, input }, accept),
        );
        let [a, b, c] = rings;
        [control, a, b, c]
    }
}

fn endpoint(number: u8, is_input: bool, transfer: Transfer) -> Endpoint {
    Endpoint {
        number,
        is_input,
        transfer,
        packet: if transfer == Transfer::Bulk { 512 } else { 8 },
        burst: 0,
        interval: 7,
    }
}

const FAST: Place = Place {
    location: Location::root(1),
    speed: Speed::High,
    translator: None,
};
const BUFFER: u64 = SHARED + (DATA * PAGE) as u64;

#[test]
fn assigns_the_address() {
    let mut machine = Machine::new();
    machine.attach(&FAST);
    let [setup, status] = &machine.packets[..] else {
        panic!("{:?}", machine.packets);
    };
    assert_eq!((setup.address, setup.kind, setup.toggle), (0, 2, false));
    assert_eq!(setup.data, [0, 5, 1, 0, 0, 0, 0, 0]);
    assert_eq!((status.kind, status.toggle), (1, true));
}

#[test]
fn reads_with_a_control_request() {
    let mut machine = Machine::new();
    let [mut control, ..] = machine.attach(&FAST);
    machine.packets.clear();
    let works = Work::control(Request::read_descriptor(1, 100), BUFFER);
    // SAFETY: nella prova nessun riferimento indica la memoria dei dati.
    let [_, data, status] = works.map(|work| unsafe { control.push(work.unwrap()) });
    // Il dispositivo invia meno del previsto, e la conferma arriva lo stesso.
    let device = &mut |packet: &Packet| match packet.kind {
        1 => Answer::Data(vec![7; 18]),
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
    assert_eq!(kinds, [2, 1, 0]);
    assert!(machine.packets.iter().all(|packet| packet.address == 1));
    assert_eq!(machine.shared.read::<u8>(DATA * PAGE + 17), 7);
}

#[test]
fn moves_large_data_in_order() {
    let mut machine = Machine::new();
    let [_, mut input, mut output, _] = machine.attach(&FAST);
    for index in 0..16 * PAGE / 4 {
        machine.shared.write(DATA * PAGE + 4 * index, index as u32);
    }
    let mut toggle = false;
    for round in 0..40 {
        machine.packets.clear();
        // SAFETY: come sopra.
        let work = unsafe { output.push(Work::transfer(BUFFER, 1 << 16)) };
        let event = machine.wait(&mut |_| Answer::Data(Vec::new())).unwrap();
        assert!(
            matches!(event, Event::Transfer { work: found, endpoint: 4, outcome: Outcome::Done, left: 0, .. }
            if found == work),
            "{round}: {event:?}"
        );
        let sent = machine.packets.iter().flat_map(|packet| &packet.data);
        assert!(
            sent.copied()
                .eq((0..16 * PAGE / 4).flat_map(|index| (index as u32).to_le_bytes()))
        );
        for packet in &machine.packets {
            assert_eq!(packet.toggle, toggle);
            toggle = !toggle;
        }
    }
    // Una lettura più breve del previsto finisce al primo pacchetto incompleto; quella successiva ricomincia da capo.
    let mut toggle = false;
    for _ in 0..3 {
        machine.packets.clear();
        // SAFETY: come sopra.
        unsafe { input.push(Work::transfer(BUFFER, 1 << 16)) };
        let mut sent = 0;
        let event = machine.wait(&mut |_| {
            sent += 1;
            Answer::Data(vec![sent; if sent == 3 { 100 } else { 512 }])
        });
        assert!(matches!(event, Some(Event::Transfer { left, .. }) if left == (1 << 16) - 1124));
        assert_eq!(sent, 3);
        for packet in &machine.packets {
            assert_eq!(packet.toggle, toggle);
            toggle = !toggle;
        }
    }
}

#[test]
fn resumes_after_a_refusal() {
    let mut machine = Machine::new();
    let [_, mut input, ..] = machine.attach(&FAST);
    // SAFETY: come sopra.
    let work = unsafe { input.push(Work::transfer(BUFFER, 1024)) };
    let mut sent = 0;
    let event = machine.wait(&mut |_| {
        sent += 1;
        if sent == 1 {
            Answer::Data(vec![1; 512])
        } else {
            Answer::Stall
        }
    });
    let expected = Event::Transfer {
        work,
        slot: 1,
        endpoint: 3,
        outcome: Outcome::Stalled,
        left: 512,
    };
    assert_eq!(event, Some(expected));
    let accept = &mut |_: &Packet| Answer::Data(vec![2; 512]);
    // SAFETY: come sopra.
    let work = unsafe { input.push(Work::transfer(BUFFER, 512)) };
    assert_eq!(machine.wait(accept), None);
    let (slot, endpoint) = (1, 3);
    machine.command(Command::Restart { slot, endpoint }, accept);
    let position = work | 1;
    machine.packets.clear();
    let skip = Command::Skip {
        slot,
        endpoint,
        position,
    };
    machine.command(skip, accept);
    let event = machine.wait(accept);
    assert!(
        matches!(event, Some(Event::Transfer { work: found, outcome: Outcome::Done, .. }) if found == work)
    );
    assert!(!machine.packets[0].toggle);
}

#[test]
fn listens_and_forgets_a_device() {
    let mut machine = Machine::new();
    let [_, _, _, mut listened] = machine.attach(&FAST);
    // SAFETY: come sopra.
    let work = unsafe { listened.push(Work::transfer(BUFFER, 8)) };
    assert_eq!(machine.wait(&mut |_| Answer::Wait), None);
    let report = &mut |packet: &Packet| match packet.endpoint {
        3 => Answer::Data(vec![9; 8]),
        _ => Answer::Wait,
    };
    let event = machine.wait(report);
    assert!(
        matches!(event, Some(Event::Transfer { work: found, endpoint: 7, left: 0, .. }) if found == work)
    );
    // SAFETY: come sopra.
    unsafe { listened.push(Work::transfer(BUFFER, 8)) };
    let event = machine.command(Command::DisableSlot { slot: 1 }, &mut |_| Answer::Silence);
    assert!(matches!(
        event,
        Event::Command {
            outcome: Outcome::Done,
            ..
        }
    ));
    machine.run(0, &mut |packet| panic!("ancora in uso: {packet:?}"));
    // Il numero e i canali sono di nuovo liberi.
    machine.attach(&FAST);
}

#[test]
fn reports_a_silent_device() {
    let mut machine = Machine::new();
    let accept = &mut |_: &Packet| Answer::Data(Vec::new());
    machine.command(Command::EnableSlot, accept);
    let control = machine.ring(CONTROL);
    machine.contexts.describe(&FAST, &control);
    let input = SHARED + (CONTEXTS * PAGE) as u64;
    for answer in [Answer::Silence, Answer::Wait] {
        let command = Command::Address { slot: 1, input };
        let event = machine.command(command, &mut |_| match answer {
            Answer::Wait => Answer::Wait,
            _ => Answer::Silence,
        });
        assert!(matches!(
            event,
            Event::Command {
                outcome: Outcome::Failed(_),
                ..
            }
        ));
        machine.command(Command::DisableSlot { slot: 1 }, accept);
        machine.command(Command::EnableSlot, accept);
    }
}

#[test]
fn describes_a_slow_device_behind_a_hub() {
    let mut machine = Machine::new();
    let place = Place {
        location: Location::root(1).behind(3).unwrap(),
        speed: Speed::Low,
        translator: Some((5, 3)),
    };
    machine.attach(&place);
    // Il canale periodico è il quarto.
    let start = 2 * PAGE + 3 * 512;
    let [device, times] = [4, 8].map(|offset| machine.own.read::<u32>(start + offset));
    assert_eq!(device & 0x7f, 1);
    assert_eq!(device >> 12 & 3, 1);
    assert_eq!((times >> 16 & 0x7f, times >> 23 & 0x7f), (5, 3));
    let (first, last) = (times & 0xff, times >> 8 & 0xff);
    assert_eq!(first.count_ones(), 1);
    assert_eq!(last, first * 0x1c);
}

#[test]
fn resets_a_port_for_the_right_time() {
    const RESET: u32 = 1 << 8;
    let mut machine = Machine::new();
    let controller = Controller::new(machine.registers).unwrap();
    machine.registers.write(PORT, 1_u32 | 1 << 1);
    machine.engine.update(machine.now);
    assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
    // Nella memoria simulata scrivere un avviso non lo azzera.
    machine.registers.write(PORT, 1_u32);
    controller.reset_port(1);
    assert!(!controller.port(1).is_reset);
    let start = machine.now;
    machine.engine.update(start);
    machine.engine.update(start + Duration::from_millis(49));
    assert_ne!(machine.registers.read::<u32>(PORT) & RESET, 0);
    machine.engine.update(start + Duration::from_millis(50));
    assert_eq!(machine.registers.read::<u32>(PORT) & RESET, 0);
    machine.registers.write(PORT, 1_u32 | 1 << 2);
    machine.engine.update(start + Duration::from_millis(51));
    assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
    assert_eq!(controller.port(1).speed, Some(Speed::High));
    machine.engine.update(start + Duration::from_millis(52));
    assert_eq!(machine.engine.next_event(), None);
}

#[test]
fn passes_a_slow_device_to_another_controller() {
    const PASSED: u32 = 1 << 13;
    for has_companions in [false, true] {
        let mut machine = Machine::new();
        let companions = u32::from(has_companions) << 12;
        machine.registers.write(4, 2_u32 | companions);
        let controller = Controller::new(machine.registers).unwrap();
        machine.registers.write(PORT, 1_u32);
        controller.reset_port(1);
        for time in [0, 50, 51] {
            let now = machine.now + Duration::from_millis(time);
            machine.engine.update(now);
        }
        let state: u32 = machine.registers.read(PORT);
        assert_eq!(state & PASSED != 0, has_companions);
    }
}
