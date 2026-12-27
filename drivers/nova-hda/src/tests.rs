extern crate std;
use core::ptr::NonNull;
use std::collections::BTreeMap;
use std::vec::Vec;

use nova_registers::Registers;
use nova_sound::{PERIOD_LENGTH, SLOTS};

use super::*;

const ADDRESS: u64 = 0x12_3456_7000;
const TAG: u8 = 1;

/// Memoria azzerata, allineata a una pagina.
fn memory(length: usize) -> Registers {
    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page([u8; 4096]);

    let pages = std::vec![Page([0; 4096]); length.div_ceil(4096)].leak();
    assert!(pages.iter().all(|page| page.0[0] == 0));
    // SAFETY: la memoria non viene mai liberata e nessun altro la usa.
    unsafe { Registers::new(NonNull::from(pages).cast(), length) }
}

/// Codec simulato: risponde ai parametri e ricorda ciò che riceve.
#[derive(Default)]
struct Fake {
    parameters: BTreeMap<(u8, u8), u32>,
    connections: BTreeMap<u8, Vec<u32>>,
    usage: BTreeMap<u8, u32>,
    /// Prese in uso.
    plugged: Vec<u8>,
    /// Ultimo valore ricevuto da ogni nodo per ogni comando. Per i volumi il comando comprende lato, canali e ingresso.
    state: BTreeMap<(u8, u32), u32>,
}

impl Ask for Fake {
    type Error = ();

    fn ask(&mut self, verb: Verb) -> Result<u32, ()> {
        assert!(verb < 1 << 28);
        let node = (verb >> 20) as u8;
        let (command, data) = (verb >> 8 & 0xfff, verb & 0xff);
        Ok(match command {
            0xf00 => {
                let value = self.parameters.get(&(node, data as u8));
                value.copied().unwrap_or(0)
            }
            0xf02 => {
                let connections = &self.connections[&node];
                let wide = connections.iter().any(|node| *node > 0xff);
                let (count, bits) = if wide { (2, 16) } else { (4, 8) };
                let part = connections.iter().skip(data as usize).take(count);
                part.enumerate()
                    .fold(0, |all, (index, node)| all | node << (index * bits))
            }
            0xf09 => u32::from(self.plugged.contains(&node)) << 31,
            0xf1c => self.usage[&node],
            0x300..=0x3ff => {
                self.state.insert((node, command), data);
                0
            }
            0x200..=0x2ff => {
                self.state.insert((node, 2), verb & 0xffff);
                0
            }
            _ => {
                self.state.insert((node, command), data);
                0
            }
        })
    }
}

/// Tipi di nodo.
const DAC: u32 = 0;
const ADC: u32 = 1;
const MIXER: u32 = 2;
const SELECTOR: u32 = 3;
const PIN: u32 = 4;

const STEREO: u32 = 1;
const IN_VOLUME: u32 = 1 << 1;
const OUT_VOLUME: u32 = 1 << 2;
const NOTICES: u32 = 1 << 7;
const DIGITAL: u32 = 1 << 9;

const HEADPHONES: u32 = 2 << 20;
const SPEAKER: u32 = 2 << 30 | 1 << 20;
const LINE_OUT: u32 = 0;
const LINE_IN: u32 = 8 << 20;
const MICROPHONE: u32 = 0xa << 20;
const NOTHING: u32 = 1 << 30;

impl Fake {
    /// Gruppo al nodo 1, con nodi da 2 in poi.
    fn new(widgets: u32) -> Self {
        let mut codec = Self::default();
        codec.parameters.extend([
            ((0, 0x04), 1 << 16 | 1),
            ((1, 0x04), 2 << 16 | widgets),
            ((1, 0x05), 1),
            ((1, 0x0a), 1 << 17 | 1 << 6),
            ((1, 0x0b), 1),
            // Volume neutro al livello 0x57, il massimo.
            ((1, 0x12), 0x0002_5757),
            ((1, 0x0d), 0x0002_4017),
        ]);
        codec
    }

    fn widget(&mut self, node: u8, kind: u32, flags: u32, connections: &[u32]) {
        let has_connections = u32::from(!connections.is_empty()) << 8;
        let capabilities = kind << 20 | flags | has_connections;
        self.parameters.insert((node, 0x09), capabilities);
        let is_wide = connections.iter().any(|node| *node > 0xff);
        let length = connections.len() as u32 | u32::from(is_wide) << 7;
        self.parameters.insert((node, 0x0e), length);
        self.connections.insert(node, connections.to_vec());
    }

    fn pin(&mut self, node: u8, functions: u32, usage: u32, flags: u32, connections: &[u32]) {
        self.widget(node, PIN, flags, connections);
        self.parameters.insert((node, 0x0c), functions);
        self.usage.insert(node, usage);
    }

    fn state(&self, node: u8, command: u32) -> Option<u32> {
        self.state.get(&(node, command)).copied()
    }

    /// Volume di un ingresso, `None` se non è stato toccato.
    fn input(&self, node: u8, input: u32) -> Option<u32> {
        self.state(node, 0x370 | input)
    }
}

/// Funzioni delle prese.
const SENSE: u32 = 1 << 2;
const DRIVES: u32 = 1 << 3;
const PLAYS: u32 = 1 << 4;
const RECORDS: u32 = 1 << 5;
const AMPLIFIER: u32 = 1 << 16;

/// Disposizione tipica di un portatile: due convertitori, mixer con il ritorno del microfono, altoparlanti e cuffie,
/// un'uscita digitale, microfono interno e presa per quello esterno.
fn laptop() -> Fake {
    let mut codec = Fake::new(14);
    codec.widget(2, DAC, STEREO | OUT_VOLUME, &[]);
    codec.widget(3, DAC, STEREO | OUT_VOLUME, &[]);
    codec.widget(4, DAC, STEREO | DIGITAL, &[]);
    codec.widget(5, MIXER, STEREO | IN_VOLUME, &[2, 10]);
    codec.widget(6, MIXER, STEREO | IN_VOLUME, &[10, 3]);
    codec.pin(7, PLAYS | AMPLIFIER, SPEAKER, STEREO | OUT_VOLUME, &[5, 6]);
    let flags = STEREO | OUT_VOLUME | NOTICES;
    let functions = PLAYS | SENSE | DRIVES;
    codec.pin(8, functions, HEADPHONES, flags, &[5, 6]);
    codec.pin(9, PLAYS, 5 << 20, STEREO | DIGITAL, &[4]);
    codec.pin(10, RECORDS | 0x12 << 8, MICROPHONE, STEREO, &[]);
    codec.pin(11, RECORDS, 2 << 30 | MICROPHONE, STEREO | IN_VOLUME, &[]);
    codec.widget(12, SELECTOR, STEREO, &[10, 11]);
    codec.widget(13, ADC, STEREO | IN_VOLUME, &[12]);
    codec.pin(14, PLAYS, NOTHING | LINE_OUT, STEREO, &[2]);
    codec.widget(15, 0xf, 0, &[]);
    codec
}

#[test]
fn every_output_gets_its_own_converter() {
    let mut fake = laptop();
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    assert!(codec.has_output() && codec.has_input());
    codec.prepare_output(&mut fake, TAG).unwrap();

    for converter in [2, 3] {
        assert_eq!(fake.state(converter, 0x706), Some(0x10));
        assert_eq!(fake.state(converter, 2), Some(0x11));
    }
    assert_eq!(fake.state(4, 0x706), None);
    // Gli altoparlanti dal primo mixer, le cuffie dal secondo.
    assert_eq!(fake.state(7, 0x701), Some(0));
    assert_eq!(fake.state(8, 0x701), Some(1));
    // Si apre solo l'ingresso del convertitore, al volume neutro.
    assert_eq!(fake.input(5, 0), Some(0x17));
    assert_eq!(fake.input(5, 1), Some(0x80));
    assert_eq!(fake.input(6, 0), Some(0x80));
    assert_eq!(fake.input(6, 1), Some(0x17));
    assert_eq!(fake.state(7, 0x70c), Some(2));
    assert_eq!(fake.state(8, 0x708), Some(0x81));
    assert_eq!(fake.state(7, 0x707), Some(0x40));
    assert_eq!(fake.state(8, 0x707), Some(0xc0));
    // Né quella digitale né la presa che non esiste.
    assert_eq!(fake.state(9, 0x707), None);
    assert_eq!(fake.state(14, 0x707), None);
}

#[test]
fn speakers_are_silent_while_headphones_are_connected() {
    let mut fake = laptop();
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    let outputs = codec.prepare_output(&mut fake, TAG).unwrap();
    fake.plugged.push(8);
    outputs.update(&mut fake).unwrap();
    assert_eq!(fake.state(7, 0x707), Some(0));
    assert_eq!(fake.state(8, 0x707), Some(0xc0));
    fake.plugged.clear();
    outputs.update(&mut fake).unwrap();
    assert_eq!(fake.state(7, 0x707), Some(0x40));
}

#[test]
fn the_built_in_microphone_is_preferred() {
    let mut fake = laptop();
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    codec.prepare_input(&mut fake, 2).unwrap();
    assert_eq!(fake.state(13, 0x706), Some(0x20));
    assert_eq!(fake.state(13, 2), Some(0x11));
    assert_eq!(fake.input(13, 0), Some(0x17));
    assert_eq!(fake.state(12, 0x701), Some(1));
    assert_eq!(fake.state(11, 0x707), Some(0x20));
    assert_eq!(fake.state(10, 0x707), None);

    // Senza quello interno resta la presa, che fornisce tensione.
    fake.usage.insert(11, NOTHING);
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    codec.prepare_input(&mut fake, 2).unwrap();
    assert_eq!(fake.state(12, 0x701), Some(0));
    assert_eq!(fake.state(10, 0x707), Some(0x24));

    fake.usage.insert(10, LINE_IN);
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    codec.prepare_input(&mut fake, 2).unwrap();
    assert_eq!(fake.state(10, 0x707), Some(0x20));
}

#[test]
fn one_converter_serves_all_outputs() {
    let mut fake = Fake::new(3);
    fake.widget(2, DAC, STEREO | OUT_VOLUME, &[]);
    fake.pin(3, PLAYS, LINE_OUT, STEREO, &[2]);
    fake.pin(4, PLAYS, HEADPHONES, STEREO, &[2]);
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    assert!(!codec.has_input());
    codec.prepare_output(&mut fake, TAG).unwrap();
    for pin in [3, 4] {
        assert_eq!(fake.state(pin, 0x707), Some(0x40));
        // Con un solo ingresso non c'è nulla da scegliere.
        assert_eq!(fake.state(pin, 0x701), None);
    }
}

#[test]
fn ranges_and_long_numbers_are_followed() {
    // Da 2 a 5, con l'ultimo convertitore utile: gli altri sono digitali.
    for list in [&[2, 0x85][..], &[2, 0x8005]] {
        let mut fake = Fake::new(5);
        for node in 2..5 {
            fake.widget(node, DAC, STEREO | DIGITAL, &[]);
        }
        fake.widget(5, DAC, STEREO, &[]);
        fake.pin(6, PLAYS, LINE_OUT, STEREO, list);
        let codec = Codec::read(&mut fake).unwrap().unwrap();
        codec.prepare_output(&mut fake, TAG).unwrap();
        assert_eq!(fake.state(6, 0x701), Some(3), "{list:?}");
        assert_eq!(fake.state(5, 0x706), Some(0x10));
    }
}

#[test]
fn strange_codecs_do_no_harm() {
    // Un modem.
    let mut fake = laptop();
    fake.parameters.insert((1, 0x05), 2);
    assert!(Codec::read(&mut fake).unwrap().is_none());

    // Mixer collegati in cerchio e a nodi inesistenti.
    let mut fake = Fake::new(4);
    fake.widget(2, MIXER, STEREO | IN_VOLUME, &[3, 99, 0, 2]);
    fake.widget(3, MIXER, STEREO | IN_VOLUME, &[2, 3]);
    fake.pin(4, PLAYS | RECORDS, LINE_OUT, STEREO, &[2, 3]);
    fake.widget(5, ADC, STEREO, &[2]);
    let codec = Codec::read(&mut fake).unwrap().unwrap();
    assert!(!codec.has_output() && !codec.has_input());

    // Un percorso troppo lungo.
    let mut fake = Fake::new(9);
    fake.widget(2, DAC, STEREO, &[]);
    for node in 3..10 {
        fake.widget(node, SELECTOR, STEREO, &[u32::from(node) - 1]);
    }
    fake.pin(10, PLAYS, LINE_OUT, STEREO, &[9]);
    assert!(!Codec::read(&mut fake).unwrap().unwrap().has_output());

    // Ogni risposta con tutti i bit accesi, oppure a caso.
    struct Any(u32);
    impl Ask for Any {
        type Error = ();
        fn ask(&mut self, verb: Verb) -> Result<u32, ()> {
            if self.0 != u32::MAX {
                self.0 = (self.0 ^ verb).wrapping_mul(0x9e37_79b1).rotate_left(13);
            }
            Ok(self.0)
        }
    }
    for seed in (0..500).chain([u32::MAX]) {
        let mut any = Any(seed);
        if let Some(codec) = Codec::read(&mut any).unwrap() {
            codec.prepare_output(&mut any, TAG).unwrap();
            codec.prepare_input(&mut any, 2).unwrap();
        }
    }
}

fn period(number: u8) -> [u8; PERIOD_LENGTH] {
    [number; PERIOD_LENGTH]
}

/// Ciò che la scheda legge in un periodo, contato dall'avvio.
fn heard(memory: Registers, slot: usize) -> u8 {
    let mut data = period(0xee);
    memory.read_bytes(512 + slot % 32 * 1024, &mut data);
    assert!(data.iter().all(|byte| *byte == data[0]));
    data[0]
}

const LENGTH: u32 = PERIOD_LENGTH as u32;

#[test]
fn the_card_finds_every_period() {
    let memory = memory(STREAM_LENGTH);
    let _ = Playback::new(memory, ADDRESS);
    for index in 0..SLOTS as usize {
        let address = memory.read_u64(index * 16);
        assert_eq!(address, ADDRESS + 512 + index as u64 * 1024);
        assert!(address.is_multiple_of(128));
        assert_eq!(memory.read::<u32>(index * 16 + 8), LENGTH);
        assert_eq!(memory.read::<u32>(index * 16 + 12), 1);
    }
}

#[test]
fn sound_is_played_in_order_and_then_silence() {
    let memory = memory(STREAM_LENGTH);
    let mut playback = Playback::new(memory, ADDRESS);
    for number in 1..=3 {
        playback.push(&period(number));
    }
    playback.set_running();
    assert_eq!([0, 1, 2, 3].map(|slot| heard(memory, slot)), [1, 2, 3, 0]);
    assert_eq!(playback.update(LENGTH - 4), 0);
    assert_eq!(playback.update(2 * LENGTH + 4), 2);
    // I posti già suonati tacciono al giro successivo.
    assert_eq!([0, 1, 2].map(|slot| heard(memory, slot)), [0, 0, 3]);

    // In tempo: il periodo nuovo segue subito l'ultimo.
    playback.push(&period(4));
    assert_eq!(heard(memory, 3), 4);
    assert_eq!(playback.update(5 * LENGTH), 2);
    // Un suono nuovo, dopo un po' di silenzio: non subito dopo il posto in corso, che la scheda può aver già letto.
    assert_eq!(playback.update(20 * LENGTH), 0);
    playback.push(&period(5));
    assert_eq!([21, 22].map(|slot| heard(memory, slot)), [0, 5]);

    // Tre secondi dopo l'ultimo periodo la scheda si può fermare.
    let mut done = 0;
    for slot in 22..23 + 600 {
        assert!(!playback.can_stop());
        done += playback.update(slot % SLOTS * LENGTH);
    }
    assert_eq!(done, 1);
    playback.update(623 % SLOTS * LENGTH);
    assert!(playback.can_stop());
    playback.set_stopped();
    playback.push(&period(7));
    assert_eq!(heard(memory, 0), 7);
}

#[test]
fn a_late_driver_leaves_a_pause_but_loses_nothing() {
    let memory = memory(STREAM_LENGTH);
    let mut playback = Playback::new(memory, ADDRESS);
    playback.push(&period(1));
    playback.push(&period(2));
    playback.set_running();
    // La scheda sta per iniziare il posto 2, in cui sarebbe tardi per scrivere.
    assert_eq!(playback.update(2 * LENGTH - 8), 1);
    playback.push(&period(3));
    assert_eq!([1, 2, 3].map(|slot| heard(memory, slot)), [2, 0, 3]);
    // Il posto rimasto in silenzio non conta tra i periodi conclusi.
    assert_eq!(playback.update(3 * LENGTH + 4), 1);
    playback.push(&period(4));
    assert_eq!(heard(memory, 4), 4);
    assert_eq!(playback.update(5 * LENGTH), 2);
    // Fila svuotata nel mezzo di un suono: riprende più avanti, perché il ritardo può durare.
    playback.push(&period(5));
    playback.push(&period(6));
    assert_eq!([12, 13, 14].map(|slot| heard(memory, slot)), [0, 5, 6]);
    assert_eq!(playback.update(15 * LENGTH), 2);
}

#[test]
fn the_ring_goes_round() {
    let memory = memory(STREAM_LENGTH);
    let mut playback = Playback::new(memory, ADDRESS);
    let (mut sent, mut done) = (0_u8, 0);
    while playback.has_room() {
        sent += 1;
        playback.push(&period(sent));
    }
    assert_eq!(sent, 31);
    playback.set_running();
    for slot in 1..200_u32 {
        done += playback.update(slot * LENGTH % (SLOTS * LENGTH) + 8);
        assert_eq!(done, u64::from(slot));
        while playback.has_room() {
            sent = sent.wrapping_add(1);
            playback.push(&period(sent));
        }
        assert_eq!(heard(memory, slot as usize), slot as u8 + 1);
        assert_eq!(heard(memory, slot as usize + 30), slot as u8 + 31);
    }
    playback.clear();
    assert!((0..32).all(|slot| heard(memory, slot) == 0));
    // Posizioni impossibili.
    for position in [u32::MAX, SLOTS * LENGTH, 0] {
        playback.update(position);
        assert!(playback.has_room());
    }
}

#[test]
fn recordings_are_read_in_order() {
    let memory = memory(STREAM_LENGTH);
    let mut capture = Capture::new(memory, ADDRESS);
    let mut data = period(0);
    let mut next = 0_u8;
    for slot in 0..100_u32 {
        memory.write_bytes(512 + slot as usize % 32 * 1024, &period(slot as u8));
        let position = || (slot * LENGTH + 100) % (SLOTS * LENGTH);
        if slot % 7 == 0 {
            while capture.take(&mut data, position) {
                assert_eq!(data, period(next));
                next += 1;
            }
            assert_eq!(u32::from(next), slot);
        }
    }
    capture.set_stopped();
    assert!(capture.take(&mut data, || LENGTH) && !capture.take(&mut data, || LENGTH));
}

#[test]
fn a_recording_overwritten_while_reading_is_skipped() {
    let memory = memory(STREAM_LENGTH);
    for slot in 0..32 {
        memory.write_bytes(512 + slot * 1024, &period(slot as u8));
    }
    let mut capture = Capture::new(memory, ADDRESS);
    let mut data = period(0);
    // Durante la copia del posto 0 la scheda finisce il giro e ricomincia a scriverlo.
    let positions = core::cell::RefCell::new([31 * LENGTH, 8].into_iter());
    let moving = || positions.borrow_mut().next().unwrap();
    assert!(!capture.take(&mut data, moving));
    for number in 16..32 {
        assert!(capture.take(&mut data, || 8));
        assert_eq!(data, period(number));
    }
    assert!(!capture.take(&mut data, || 8));
}

#[test]
fn commands_and_responses_follow_their_queues() {
    let registers = memory(4096);
    // Quattro ingressi, quattro uscite, 64 bit.
    registers.write(0, 0x4401_u16);
    registers.write(0x4e, 0x42_u8);
    registers.write(0x5e, 0x42_u8);
    let controller = Controller::new(registers).unwrap();
    let queues = memory(Commands::LENGTH);
    let mut commands = Commands::new(&controller, queues, ADDRESS);
    assert_eq!(registers.read_u64(0x40), ADDRESS);
    assert_eq!(registers.read_u64(0x50), ADDRESS + 2048);
    registers.write(0x58, 0_u16);
    assert_eq!(commands.receive(), None);
    for number in 1..600_u32 {
        commands.send(3, number);
        let place = number as usize % 256;
        assert_eq!(usize::from(registers.read::<u16>(0x48)), place);
        assert_eq!(queues.read::<u32>(place * 4), 3 << 28 | number);
        queues.write(2048 + place * 8, number * 2);
        queues.write(2048 + place * 8 + 4, 3 | (number & 1) << 4);
        assert_eq!(commands.receive(), None);
        registers.write(0x58, place as u16);
        let response = Response {
            codec: 3,
            value: number * 2,
            is_notice: number % 2 == 1,
        };
        assert_eq!(commands.receive(), Some(response));
        assert_eq!(commands.receive(), None);
    }
}

#[test]
fn streams_are_where_the_controller_puts_them() {
    let registers = memory(4096);
    registers.write(0, 0x4400_u16);
    registers.write(0x0e, 0b101_u16);
    let controller = Controller::new(registers).unwrap();
    assert!(!controller.reaches(ADDRESS) && controller.reaches(0xffff_f000));
    assert!(controller.codecs().eq([0, 2]));
    controller.start();
    assert_eq!(registers.read::<u32>(0x20), 0xc000_00ff);
    let output = controller.output().unwrap();
    output.prepare(ADDRESS, TAG);
    output.start();
    assert_eq!(registers.read::<u32>(0x100), 0x10_0006);
    assert_eq!(registers.read::<u32>(0x108), 32 * 960);
    assert_eq!(registers.read::<u16>(0x10c), 31);
    assert_eq!(registers.read::<u16>(0x112), 0x11);
    assert_eq!(registers.read_u64(0x118), ADDRESS);
    controller.input().unwrap().prepare(ADDRESS, 2);
    assert_eq!(registers.read::<u32>(0x80), 0x20_0004);

    registers.write(0, 0x1000_u16);
    assert!(controller.input().is_none());
    // Più flussi di quanti ne entrino nei registri.
    registers.write(0, 0xff00_u16);
    assert!(Controller::new(registers.part(0, 0x200).unwrap()).is_none());
}
