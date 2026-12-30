//! Prove con un controller simulato, che legge gli elenchi come indicato dalla specifica e li esegue.

extern crate std;

use core::ptr::NonNull;
use core::time::Duration;
use std::boxed::Box;
use std::collections::HashSet;
use std::vec;
use std::vec::Vec;

use nova_registers::Registers;
use nova_usb::{Endpoint, Request, Transfer};
use nova_usb_engine::{Area, MAX_CHANNELS, MAX_EVENTS};
use nova_xhci::{Command, Contexts, Event, Location, Outcome, Place, Ring, Speed, Work};

use crate::{Controller, Engine, MEMORY, Ohci};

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

struct Machine {
    registers: Registers,
    own: Registers,
    shared: Registers,
    engine: Engine,
    commands: Ring,
    contexts: Contexts,
    now: Duration,
    packets: Vec<Packet>,
    /// Trasferimenti conclusi, come li collega il controller.
    done: u32,
    /// Elenchi letti in questo millisecondo.
    is_paused: bool,
    /// Code con un pacchetto senza risposta.
    waiting: HashSet<usize>,
}

impl Machine {
    fn new() -> Self {
        let registers = memory(PAGE);
        registers.write(0, 0x10_u32);
        registers.write(0x48, 2_u32);
        let (own, shared) = (memory(MEMORY), memory(SHARED_LENGTH));
        let page = |index: usize| shared.part(index * PAGE, PAGE).unwrap();
        let commands = Ring::new(page(COMMANDS), SHARED);
        let contexts = Contexts::for_program(page(CONTEXTS));
        let area = |memory, address| Area { memory, address };
        let controller = Controller::new(registers).unwrap();
        let engine = Engine::new(
            Ohci::start(controller, area(own, OWN)).unwrap(),
            area(own, OWN),
            area(shared, SHARED),
            &commands,
            contexts,
            Box::leak(Box::new([const { None }; MAX_CHANNELS])),
            Box::leak(Box::new([None; MAX_EVENTS])),
        );
        assert_eq!(controller.check(), Ok(()));
        Self {
            registers,
            own,
            shared,
            engine: engine.unwrap(),
            commands,
            contexts,
            now: Duration::from_secs(1),
            packets: Vec::new(),
            done: 0,
            is_paused: false,
            waiting: HashSet::new(),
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

    /// Esegue un millisecondo: l'elenco periodico, poi le richieste di controllo e i dati se qualcosa è cambiato.
    fn run(&mut self, frame: usize, answer: &mut dyn FnMut(&Packet) -> Answer) {
        let control: u32 = self.registers.read(4);
        assert_eq!(control >> 6 & 3, 2);
        assert_ne!(control & 1 << 2, 0);
        let shared = self.own(self.registers.read(0x18));
        let first: u32 = self.own.read(shared + 4 * (frame % 32));
        self.run_list(first, answer);
        for (flag, news, head) in [(4, 1, 0x20), (5, 2, 0x28)] {
            let command: u32 = self.registers.read(8);
            if control & 1 << flag == 0 || command & 1 << news == 0 {
                continue;
            }
            self.registers.write(8, command & !(1 << news));
            if self.run_list(self.registers.read(head), answer) {
                // Finché trova trasferimenti il controller continua da sé.
                let command: u32 = self.registers.read(8);
                self.registers.write(8, command | 1 << news);
            }
        }
        self.is_paused = control & 3 << 4 == 0;
    }

    /// Vero se resta qualcosa da eseguire.
    fn run_list(&mut self, first: u32, answer: &mut dyn FnMut(&Packet) -> Answer) -> bool {
        let (mut queue, mut has_more) = (first, false);
        for _ in 0..100 {
            if queue == 0 {
                return has_more;
            }
            let start = self.own(queue);
            has_more |= self.run_queue(start, answer);
            queue = self.own.read(start + 12);
        }
        panic!("elenco senza fine");
    }

    fn run_queue(&mut self, start: usize, answer: &mut dyn FnMut(&Packet) -> Answer) -> bool {
        let memory = self.own;
        let device: u32 = memory.read(start);
        for _ in 0..30 {
            let (tail, head): (u32, u32) = (memory.read(start + 4), memory.read(start + 8));
            self.waiting.remove(&start);
            if device & 1 << 14 != 0 || head & 1 != 0 || head & !0xf == tail & !0xf {
                return false;
            }
            let part = self.own(head & !0xf);
            let read = |offset: usize| memory.read::<u32>(part + offset);
            let (state, from, to) = (read(0), read(4), read(12));
            let length = if from == 0 { 0 } else { to - from + 1 } as usize;
            // Un trasferimento passa al massimo da una pagina a un'altra.
            assert!(length <= 2 * PAGE - (from as usize % PAGE));
            let own_toggle = state & 1 << 25 != 0;
            let mut toggle = if own_toggle {
                state & 1 << 24 != 0
            } else {
                head & 2 != 0
            };
            let size = (device >> 16 & 0x7ff) as usize;
            let kind = match device >> 11 & 3 {
                0 | 3 => state >> 19 & 3,
                kind => kind,
            };
            let mut done = 0;
            let code = loop {
                let count = size.min(length - done);
                let mut data = vec![0; if kind == 2 { 0 } else { count }];
                for (index, byte) in data.iter_mut().enumerate() {
                    let (memory, offset) = self.copy(from + (done + index) as u32);
                    *byte = memory.read(offset);
                }
                let packet = Packet {
                    address: (device & 0x7f) as u8,
                    endpoint: (device >> 7 & 0xf) as u8,
                    kind,
                    is_low: device & 1 << 13 != 0,
                    toggle,
                    data,
                };
                match answer(&packet) {
                    // Ciò che è già passato resta scritto nel trasferimento.
                    Answer::Wait => {
                        assert_eq!(done, 0, "la prova non prevede attese a metà");
                        self.waiting.insert(start);
                        return true;
                    }
                    Answer::Stall => break 4,
                    Answer::Silence => break 5,
                    Answer::Data(sent) => {
                        toggle = !toggle;
                        let count = if kind == 2 { sent.len() } else { count };
                        for (index, byte) in sent.iter().enumerate() {
                            let (memory, offset) = self.copy(from + (done + index) as u32);
                            memory.write(offset, *byte);
                        }
                        done += count;
                        self.packets.push(packet);
                        if done == length {
                            break 0;
                        }
                        if count < size {
                            break if state & 1 << 18 == 0 { 9 } else { 0 };
                        }
                    }
                }
            };
            let next = read(8);
            let left = if done == length {
                0
            } else {
                from + done as u32
            };
            memory.write(part, state & !(0xf << 28) | code << 28);
            memory.write(part + 4, left);
            // Il controller collega qui quelli già conclusi.
            memory.write(part + 8, self.done);
            self.done = head & !0xf;
            let halted = u32::from(code != 0);
            memory.write(start + 8, next | u32::from(toggle) << 1 | halted);
        }
        panic!("coda senza fine");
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
    // La coda si ferma prima di toglierla, altrimenti il pacchetto resta in sospeso.
    assert!(machine.waiting.is_empty(), "pacchetto in sospeso");
    assert!(machine.is_paused, "elenchi letti mentre si toglieva");
    for frame in 0..32 {
        machine.run(frame, &mut |packet| panic!("ancora in uso: {packet:?}"));
    }
    // Il numero e i canali sono di nuovo liberi.
    machine.attach(&FULL);
}

#[test]
fn reports_ports_and_speeds() {
    const PORT: usize = 0x54;
    let mut machine = Machine::new();
    let controller = Controller::new(machine.registers).unwrap();
    assert_eq!(controller.ports(), 2);
    let connected = 1_u32 | 1 << 16;
    machine.registers.write(PORT, connected);
    machine.engine.update(machine.now);
    assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
    let state = controller.port(1);
    assert!(state.is_connected && state.has_changed && !state.is_enabled);
    assert_eq!(state.speed, None);
    // Scrivendo nella porta si chiede solo il ripristino: ogni altro bit è un ordine.
    controller.reset_port(1);
    assert_eq!(machine.registers.read::<u32>(PORT), 1 << 4);
    for (low, speed) in [(0, Speed::Full), (1 << 9, Speed::Low)] {
        machine.registers.write(PORT, 3_u32 | low | 1 << 20);
        machine.engine.update(machine.now);
        assert_eq!(machine.engine.next_event(), Some(Event::Port(1)));
        assert_eq!(controller.port(1).speed, Some(speed));
    }
    controller.acknowledge_port(1);
    assert_eq!(machine.registers.read::<u32>(PORT), 1 << 20);
}

#[test]
fn takes_the_controller_from_the_firmware() {
    let registers = memory(PAGE);
    registers.write(0, 0x110_u32);
    registers.write(0x48, 4_u32);
    registers.write(4, 1_u32 << 8 | 1 << 9 | 0xbf);
    let controller = Controller::new(registers).unwrap();
    assert!(!controller.is_owned());
    controller.request_ownership();
    assert_eq!(registers.read::<u32>(8), 1 << 3);
    registers.write(4, 1_u32 << 9 | 0xbf);
    assert!(controller.is_owned());
    controller.stop();
    assert_eq!(registers.read::<u32>(4), 1 << 9);
    assert!(controller.check().is_err());
}

#[test]
fn refuses_other_devices() {
    let registers = memory(PAGE);
    for (revision, ports) in [(0x20_u32, 2_u32), (0x10, 0), (0x10, 16), (u32::MAX, 2)] {
        registers.write(0, revision);
        registers.write(0x48, ports);
        assert!(Controller::new(registers).is_err());
    }
}
