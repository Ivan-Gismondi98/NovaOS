extern crate std;

use alloc::rc::Rc;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_linux_abi::{Samples, SoundFormat};

use crate::format;
use crate::server::{Problem, command};
use crate::tags::{NONE, Reader, Specification, Writer};
use crate::{Card, Input, Output, Refusal, Server};

/// Scheda finta: il suono esce solo quando la prova lo chiede.
#[derive(Clone, Default)]
struct Fake(Rc<State>);

#[derive(Default)]
struct State {
    waiting: Cell<usize>,
    played: RefCell<Vec<u8>>,
    gain: Cell<[u32; 2]>,
    has_microphone: Cell<bool>,
    is_gone: Cell<bool>,
    /// Quanti microfoni sono accesi.
    listening: Cell<usize>,
}

struct Listening(Rc<State>);

/// Dieci millesimi di secondo, a 48000 campioni su due canali da 16 bit.
const PERIOD: usize = 1920;

impl Fake {
    fn pass(&self, periods: usize) {
        let left = self.0.waiting.get().saturating_sub(periods * PERIOD);
        self.0.waiting.set(left);
    }
}

impl Card for Fake {
    type Output = Self;
    type Input = Listening;

    fn play(&self, _: SoundFormat) -> Result<Self, Refusal> {
        Ok(self.clone())
    }

    fn record(&self, _: SoundFormat) -> Result<Listening, Refusal> {
        if !self.0.has_microphone.get() {
            return Err(Refusal::Denied);
        }
        self.0.listening.update(|count| count + 1);
        Ok(Listening(Rc::clone(&self.0)))
    }
}

impl Output for Fake {
    fn sizes(&self) -> (usize, usize) {
        (8 * PERIOD, PERIOD)
    }

    fn waiting(&self) -> Result<usize, Refusal> {
        if self.0.is_gone.get() {
            return Err(Refusal::Failed);
        }
        Ok(self.0.waiting.get())
    }

    fn is_idle(&self) -> Result<bool, Refusal> {
        Ok(self.waiting()? == 0)
    }

    fn write(&mut self, data: &[u8], gain: [u32; 2]) -> Result<(), Refusal> {
        self.0.waiting.update(|waiting| waiting + data.len());
        assert!(self.0.waiting.get() <= 8 * PERIOD, "troppo suono");
        self.0.played.borrow_mut().extend(data);
        self.0.gain.set(gain);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Refusal> {
        Ok(())
    }
}

impl Input for Listening {
    fn read(&mut self, target: &mut Vec<u8>) -> Result<(), Refusal> {
        target.extend([1; PERIOD]);
        Ok(())
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.listening.update(|count| count - 1);
    }
}

struct Program {
    card: Fake,
    server: Server<Fake>,
}

/// Messaggio del servizio: numero, richiesta a cui risponde e resto.
type Message = (u32, u32, Vec<u8>);

fn packet(channel: u32, body: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    for word in [body.len() as u32, channel, 0, 0, 0] {
        data.extend(word.to_be_bytes());
    }
    data.extend(body);
    data
}

const STEREO: Specification = Specification {
    code: 3,
    channels: 2,
    rate: 48_000,
};

impl Program {
    fn new() -> Self {
        let card = Fake::default();
        let server = Server::new(card.clone());
        let mut program = Self { card, server };
        let mut body = Writer::default();
        body.number(command::AUTHORIZE).number(1).number(35);
        body.0.extend([b'x', 0, 0, 0, 1, 7]);
        program.send(&packet(NONE, &body.0));
        let [(command::REPLY, 1, version)] = &program.messages()[..] else {
            panic!("nessuna risposta");
        };
        assert_eq!(Reader(version).number().unwrap(), 32);
        program
    }

    fn send(&mut self, data: &[u8]) {
        self.server.receive(data, Duration::from_secs(1000));
    }

    fn ask(&mut self, command: u32, write: impl FnOnce(&mut Writer)) -> Vec<Message> {
        let mut body = Writer::default();
        body.number(command).number(9);
        write(&mut body);
        self.send(&packet(NONE, &body.0));
        self.messages()
    }

    fn update(&mut self) -> Vec<Message> {
        self.server.update();
        self.messages()
    }

    /// Ciò che il servizio ha inviato. Il suono registrato ha come numero il proprio canale più mille.
    fn messages(&mut self) -> Vec<Message> {
        let data = self.server.take_output(usize::MAX);
        let mut rest = &data[..];
        let mut messages = Vec::new();
        while !rest.is_empty() {
            let word = |index: usize| {
                let bytes = rest[index * 4..].first_chunk().unwrap();
                u32::from_be_bytes(*bytes)
            };
            let (length, channel) = (word(0) as usize, word(1));
            let body = &rest[20..20 + length];
            if channel == NONE {
                let mut reader = Reader(body);
                let head = (reader.number().unwrap(), reader.number().unwrap());
                messages.push((head.0, head.1, reader.0.into()));
            } else {
                messages.push((1000 + channel, NONE, body.into()));
            }
            rest = &rest[20 + length..];
        }
        messages
    }

    /// Apre un flusso con quattro periodi di attesa.
    fn play(&mut self, samples: Specification) -> Vec<Message> {
        self.ask(command::PLAY, |body| {
            body.specification(samples)
                .channels(format::positions(samples.channels))
                .number(NONE)
                .no_text()
                .number(NONE)
                .boolean(false);
            for value in [4 * PERIOD as u32, NONE, PERIOD as u32, 0] {
                body.number(value);
            }
            body.volumes(&[0x1_0000, 0x8000]);
            for _ in 0..9 {
                body.boolean(false);
            }
            body.properties(&[("media.name".into(), b"Brano\0".into())]);
            body.boolean(true);
            for _ in 0..6 {
                body.boolean(false);
            }
            body.byte(0);
        })
    }

    fn listen(&mut self, is_paused: bool) -> Vec<Message> {
        self.ask(command::RECORD, |body| {
            body.specification(STEREO)
                .channels(&[1, 2])
                .number(NONE)
                .no_text()
                .number(NONE)
                .boolean(is_paused)
                .number(PERIOD as u32);
            for _ in 0..9 {
                body.boolean(false);
            }
            body.properties(&[]).number(NONE);
            for _ in 0..3 {
                body.boolean(false);
            }
            body.byte(0).volumes(&[0x1_0000; 2]);
            for _ in 0..5 {
                body.boolean(false);
            }
        })
    }
}

fn numbers<const COUNT: usize>(data: &[u8]) -> [u32; COUNT] {
    let mut reader = Reader(data);
    core::array::from_fn(|_| reader.number().unwrap())
}

fn kinds(messages: &[Message]) -> Vec<u32> {
    messages.iter().map(|(kind, ..)| *kind).collect()
}

fn problem(messages: &[Message]) -> u32 {
    let [(command::ERROR, 9, body)] = messages else {
        panic!("errore atteso: {messages:?}");
    };
    numbers::<1>(body)[0]
}

#[test]
fn sound_starts_ends_and_starts_again() {
    let mut program = Program::new();
    let messages = program.play(STEREO);
    let target = 4 * PERIOD;
    // La prima richiesta è nella risposta.
    assert_eq!(kinds(&messages), [command::REPLY]);
    let [stream, _, first, longest, wanted, start, least] = numbers(&messages[0].2);
    assert_eq!((first, wanted), (target as u32, target as u32));
    assert_eq!((longest, start), (4 << 20, (target + 4 - PERIOD) as u32));
    assert_eq!(least, PERIOD as u32);

    // Poco suono non parte.
    program.send(&packet(stream, &[1; PERIOD]));
    assert_eq!(program.messages(), []);
    assert_eq!(program.card.0.played.borrow().len(), 0);
    // Basta per partire. Il volume a destra è un ottavo.
    program.send(&packet(stream, &[2; 3 * PERIOD]));
    assert_eq!(kinds(&program.messages()), [command::STARTED]);
    assert_eq!(program.card.0.played.borrow().len(), target);
    assert_eq!(program.card.0.gain.get(), [0x1_0000, 0x2000]);

    // Quando esce, il servizio ne chiede altro.
    program.card.pass(2);
    let messages = program.update();
    assert_eq!(kinds(&messages), [command::REQUEST]);
    assert_eq!(numbers(&messages[0].2), [stream, 2 * PERIOD as u32]);
    assert_eq!(program.update(), []);
    // Se non arriva in tempo, il programma lo sa.
    program.card.pass(2);
    let messages = program.update();
    assert_eq!(kinds(&messages), [command::UNDERFLOW, command::REQUEST]);

    // Una fine attesa fa uscire anche poco suono, e risponde quando è uscito.
    program.send(&packet(stream, &[3; 100]));
    let messages = program.ask(command::DRAIN, |body| {
        body.number(stream);
    });
    assert!(!kinds(&messages).contains(&command::REPLY));
    program.card.pass(1);
    let messages = program.update();
    assert!(messages.contains(&(command::REPLY, 9, vec![])));
    assert_eq!(program.card.0.played.borrow().len(), target + 100);
    let messages = program.ask(command::STOP_PLAYING, |body| {
        body.number(stream);
    });
    assert_eq!(messages, [(command::REPLY, 9, vec![])]);
    let messages = program.ask(command::FLUSH, |body| {
        body.number(stream);
    });
    assert_eq!(problem(&messages), Problem::NoEntity as u32);
}

#[test]
fn a_position_can_move_and_too_much_sound_is_lost() {
    let mut program = Program::new();
    let [stream] = numbers(&program.play(STEREO)[0].2);
    // Quattro byte più avanti: prima c'è silenzio. Poi si riscrivono i primi due.
    let mut data = packet(stream, &[5; 4]);
    data[15] = 4;
    program.send(&data);
    let mut data = packet(stream, &[6; 2]);
    data[19] = 1;
    program.send(&data);
    program.messages();
    program.ask(command::DRAIN, |body| {
        body.number(stream);
    });
    assert_eq!(*program.card.0.played.borrow(), [6, 6, 0, 0, 5, 5, 5, 5]);
    let long = vec![1; (4 << 20) + 16];
    program.send(&packet(stream, &long));
    assert!(kinds(&program.messages()).contains(&command::OVERFLOW));
}

#[test]
fn pauses_keep_the_sound() {
    let mut program = Program::new();
    let [stream] = numbers(&program.play(STEREO)[0].2);
    let pause = |program: &mut Program, is_paused| {
        program.ask(command::PAUSE, |body| {
            body.number(stream).boolean(is_paused);
        })
    };
    pause(&mut program, true);
    program.send(&packet(stream, &[1; 4 * PERIOD]));
    assert_eq!(program.messages(), []);
    let kinds = kinds(&pause(&mut program, false));
    assert_eq!(kinds, [command::REPLY, command::STARTED]);
    assert_eq!(program.card.0.played.borrow().len(), 4 * PERIOD);
}

#[test]
fn the_microphone_needs_permission_and_rests_when_paused() {
    let mut program = Program::new();
    assert_eq!(problem(&program.listen(false)), Problem::Access as u32);
    // Anche in pausa il permesso serve subito.
    assert_eq!(problem(&program.listen(true)), Problem::Access as u32);
    program.card.0.has_microphone.set(true);
    let messages = program.listen(true);
    let [stream] = numbers(&messages[0].2);
    assert_eq!(program.card.0.listening.get(), 0);
    let pause = |program: &mut Program, is_paused| {
        program.ask(command::PAUSE_RECORDING, |body| {
            body.number(stream).boolean(is_paused);
        })
    };
    let messages = pause(&mut program, false);
    assert_eq!(kinds(&messages), [command::REPLY, 1000 + stream]);
    assert_eq!(messages[1].2.len(), PERIOD);
    assert_eq!(program.card.0.listening.get(), 1);
    pause(&mut program, true);
    assert_eq!(program.card.0.listening.get(), 0);
}

#[test]
fn a_lost_service_ends_the_stream() {
    let mut program = Program::new();
    let [stream] = numbers(&program.play(STEREO)[0].2);
    program.card.0.is_gone.set(true);
    let messages = program.update();
    assert_eq!(kinds(&messages), [command::PLAYING_ENDED]);
    assert_eq!(numbers(&messages[0].2), [stream]);
    assert_eq!(program.server.outputs().count(), 0);
}

#[test]
fn volumes_of_the_computer_belong_to_the_user() {
    let mut program = Program::new();
    for command in [
        command::SET_OUTPUT_VOLUME,
        command::MUTE_OUTPUT,
        command::CHOOSE_OUTPUT,
    ] {
        let messages = program.ask(command, |body| {
            body.number(0).no_text();
        });
        assert_eq!(problem(&messages), Problem::Access as u32);
    }
    // Più di due canali non si sanno convertire.
    let samples = Specification {
        channels: 6,
        ..STEREO
    };
    assert_eq!(
        problem(&program.play(samples)),
        Problem::NotSupported as u32
    );
}

#[test]
fn formats_can_be_words() {
    let proposal = |text: &[(&str, &str)]| {
        let values = text.iter().map(|(key, value)| {
            let value = value.bytes().chain([0]).collect();
            (key.to_string(), value)
        });
        vec![(1, values.collect())]
    };
    let found = format::choose(&proposal(&[
        ("format.sample_format", "[ \"ulaw\", \"float32le\" ]"),
        ("format.rate", "{ \"min\": 44100, \"max\": 96000 }"),
        ("format.channels", "1"),
    ]));
    let found = found.unwrap();
    let expected = Specification {
        code: 5,
        channels: 1,
        rate: 44_100,
    };
    assert_eq!(found, expected);
    assert_eq!(format::convert(found).unwrap().samples, Samples::Float);
    // La descrizione torna uguale.
    assert_eq!(format::choose(&[format::describe(found)]), Some(found));
    let compressed = [(2, Vec::new())];
    assert_eq!(format::choose(&compressed), None);
}

#[test]
fn everything_can_be_described() {
    let mut program = Program::new();
    program.card.0.has_microphone.set(true);
    program.play(STEREO);
    program.listen(false);
    for command in [
        command::SERVER,
        command::OUTPUTS,
        command::INPUTS,
        command::CLIENTS,
        command::ALL_PLAYING,
        command::ALL_RECORDING,
        command::MODULES,
        command::CARDS,
        command::STATISTICS,
    ] {
        let messages = program.ask(command, |_| {});
        assert!(kinds(&messages).contains(&command::REPLY), "{command}");
    }
}

#[test]
fn a_program_must_introduce_itself() {
    let mut server = Server::new(Fake::default());
    let mut body = Writer::default();
    body.number(command::SERVER).number(9);
    server.receive(&packet(NONE, &body.0), Duration::ZERO);
    let mut program = Program {
        card: Fake::default(),
        server,
    };
    assert_eq!(problem(&program.messages()), Problem::Access as u32);
}

#[test]
fn hostile_requests_never_panic() {
    let mut seed = 7_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as u32
    };
    let mut broken = 0;
    for _ in 0..2000 {
        let mut program = Program::new();
        program.card.0.has_microphone.set(next() % 2 == 0);
        program.play(STEREO);
        program.listen(next() % 2 == 0);
        for _ in 0..20 {
            let mut body = Writer::default();
            body.number(next() % 100).number(next());
            for _ in 0..next() % 8 {
                match next() % 8 {
                    0 => body.number(next() % 3),
                    1 => body.number(next()),
                    2 => body.boolean(next() % 2 == 0),
                    3 => body.no_text(),
                    4 => body.volumes(&[next(), next()]),
                    5 => body.properties(&[]),
                    6 => body.same_time([0; 8]),
                    _ => {
                        body.0.push(next() as u8);
                        &mut body
                    }
                };
            }
            let mut data = if next() % 4 == 0 {
                packet(next() % 3, &body.0)
            } else {
                packet(NONE, &body.0)
            };
            if next() % 8 == 0 {
                let place = next() as usize % data.len();
                data[place] = next() as u8;
            }
            // In due parti, divise ovunque.
            let (first, second) = data.split_at(next() as usize % data.len());
            program.send(first);
            program.card.pass(next() as usize % 9);
            program.send(second);
            if program.server.is_broken() {
                broken += 1;
                break;
            }
            if next() % 2 == 0 {
                program.server.take_output(next() as usize % 5000);
            }
        }
    }
    assert!(broken > 100);
}
