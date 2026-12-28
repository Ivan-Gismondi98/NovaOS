//! Connessione di un programma: divide i byte in messaggi e risponde a ciascuno.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::time::Duration;

use crate::format;
use crate::info;
use crate::streams::{Buffer, Card, Description, News, Output, Playing, Recording, Refusal};
use crate::tags::{Malformed, NONE, Properties, Reader, Specification, Writer};

/// Messaggi, con i numeri del protocollo.
pub(crate) mod command {
    pub(crate) const ERROR: u32 = 0;
    pub(crate) const REPLY: u32 = 2;
    pub(crate) const PLAY: u32 = 3;
    pub(crate) const STOP_PLAYING: u32 = 4;
    pub(crate) const RECORD: u32 = 5;
    pub(crate) const STOP_RECORDING: u32 = 6;
    pub(crate) const AUTHORIZE: u32 = 8;
    pub(crate) const SET_NAME: u32 = 9;
    pub(crate) const FIND_OUTPUT: u32 = 10;
    pub(crate) const FIND_INPUT: u32 = 11;
    pub(crate) const DRAIN: u32 = 12;
    pub(crate) const STATISTICS: u32 = 13;
    pub(crate) const OUTPUT_DELAY: u32 = 14;
    pub(crate) const SERVER: u32 = 20;
    pub(crate) const OUTPUT: u32 = 21;
    pub(crate) const OUTPUTS: u32 = 22;
    pub(crate) const INPUT: u32 = 23;
    pub(crate) const INPUTS: u32 = 24;
    pub(crate) const MODULE: u32 = 25;
    pub(crate) const MODULES: u32 = 26;
    pub(crate) const CLIENT: u32 = 27;
    pub(crate) const CLIENTS: u32 = 28;
    pub(crate) const PLAYING: u32 = 29;
    pub(crate) const ALL_PLAYING: u32 = 30;
    pub(crate) const RECORDING: u32 = 31;
    pub(crate) const ALL_RECORDING: u32 = 32;
    pub(crate) const SAMPLE: u32 = 33;
    pub(crate) const SAMPLES: u32 = 34;
    pub(crate) const SUBSCRIBE: u32 = 35;
    pub(crate) const SET_OUTPUT_VOLUME: u32 = 36;
    pub(crate) const SET_VOLUME: u32 = 37;
    pub(crate) const SET_INPUT_VOLUME: u32 = 38;
    pub(crate) const MUTE_OUTPUT: u32 = 39;
    pub(crate) const MUTE_INPUT: u32 = 40;
    pub(crate) const PAUSE: u32 = 41;
    pub(crate) const FLUSH: u32 = 42;
    pub(crate) const TRIGGER: u32 = 43;
    pub(crate) const CHOOSE_OUTPUT: u32 = 44;
    pub(crate) const CHOOSE_INPUT: u32 = 45;
    pub(crate) const RENAME_PLAYING: u32 = 46;
    pub(crate) const RENAME_RECORDING: u32 = 47;
    pub(crate) const INPUT_DELAY: u32 = 57;
    pub(crate) const PAUSE_RECORDING: u32 = 58;
    pub(crate) const FLUSH_RECORDING: u32 = 59;
    pub(crate) const WAIT_AGAIN: u32 = 60;
    pub(crate) const REQUEST: u32 = 61;
    pub(crate) const OVERFLOW: u32 = 62;
    pub(crate) const UNDERFLOW: u32 = 63;
    pub(crate) const PLAYING_ENDED: u32 = 64;
    pub(crate) const RECORDING_ENDED: u32 = 65;
    pub(crate) const MUTE: u32 = 69;
    pub(crate) const SET_BUFFER: u32 = 72;
    pub(crate) const SET_RECORDING_BUFFER: u32 = 73;
    pub(crate) const DESCRIBE_RECORDING: u32 = 80;
    pub(crate) const DESCRIBE_PLAYING: u32 = 81;
    pub(crate) const DESCRIBE_CLIENT: u32 = 82;
    pub(crate) const STARTED: u32 = 86;
    pub(crate) const EXTENSION: u32 = 87;
    pub(crate) const CARD: u32 = 88;
    pub(crate) const CARDS: u32 = 89;
}

/// Errori del protocollo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Problem {
    Access = 1,
    Invalid = 3,
    NoEntity = 5,
    Version = 17,
    NotSupported = 19,
    NoExtension = 21,
    Io = 25,
    Busy = 26,
}

impl From<Refusal> for Problem {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Denied => Self::Access,
            Refusal::NoDevice => Self::NoEntity,
            Refusal::Full => Self::Busy,
            Refusal::Failed => Self::Io,
        }
    }
}

/// Perché una richiesta non ha avuto risposta.
pub(crate) enum Failure {
    /// Il programma riceve l'errore e continua.
    Problem(Problem),
    /// La connessione finisce.
    Malformed,
}

impl From<Malformed> for Failure {
    fn from(_: Malformed) -> Self {
        Self::Malformed
    }
}

impl From<Problem> for Failure {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Problem(refusal.into())
    }
}

/// Le versioni dalla 22, del 2011, descrivono tutto allo stesso modo fino alla 32.
const OLDEST: u32 = 22;
const VERSION: u32 = 32;
/// Lunghezza, canale, posizione in due parti e opzioni.
const HEAD: usize = 20;
/// Canale dei messaggi che non contengono suono.
const CONTROL: u32 = u32::MAX;
const LONGEST_MESSAGE: usize = 1 << 20;
const LONGEST_SOUND: usize = 16 << 20;
const MOST_STREAMS: usize = 32;
/// Byte che il programma può lasciare senza leggerli.
const LONGEST_OUTPUT: usize = 8 << 20;

/// Connessione con un programma. Ogni istante è la data che conosce il programma.
pub struct Server<C: Card> {
    pub(crate) card: C,
    received: Vec<u8>,
    output: VecDeque<u8>,
    is_authorized: bool,
    is_broken: bool,
    next: u32,
    pub(crate) properties: Properties,
    pub(crate) playing: Vec<Playing<C::Output>>,
    pub(crate) recording: Vec<Recording<C::Input>>,
}

impl<C: Card> Server<C> {
    pub fn new(card: C) -> Self {
        Self {
            card,
            received: Vec::new(),
            output: VecDeque::new(),
            is_authorized: false,
            is_broken: false,
            next: 0,
            properties: Vec::new(),
            playing: Vec::new(),
            recording: Vec::new(),
        }
    }

    /// Il programma ha inviato qualcosa di incomprensibile, o non legge più: la connessione va chiusa.
    pub fn is_broken(&self) -> bool {
        self.is_broken
    }

    /// I flussi aperti, per attenderne le novità.
    pub fn outputs(&self) -> impl Iterator<Item = &C::Output> {
        self.playing.iter().map(|playing| &playing.output)
    }

    pub fn inputs(&self) -> impl Iterator<Item = &C::Input> {
        let inputs = self.recording.iter();
        inputs.filter_map(|recording| recording.input.as_ref())
    }

    /// Vero se c'è qualcosa da inviare al programma.
    pub fn has_output(&self) -> bool {
        !self.output.is_empty()
    }

    /// Al massimo `limit` byte per il programma.
    pub fn take_output(&mut self, limit: usize) -> Vec<u8> {
        let count = self.output.len().min(limit);
        self.output.drain(..count).collect()
    }

    /// Byte inviati dal programma, divisi in un punto qualsiasi.
    pub fn receive(&mut self, data: &[u8], now: Duration) {
        self.received.extend(data);
        let mut done = 0;
        while !self.is_broken
            && let Some(head) = self.received[done..].first_chunk::<HEAD>()
        {
            let mut words = head
                .as_chunks()
                .0
                .iter()
                .map(|word| u32::from_be_bytes(*word));
            let [length, channel, high, low, options] =
                core::array::from_fn(|_| words.next().unwrap_or_default());
            let length = length as usize;
            let longest = if channel == CONTROL {
                LONGEST_MESSAGE
            } else {
                LONGEST_SOUND
            };
            if length > longest {
                self.is_broken = true;
                break;
            }
            let Some(body) = self.received.get(done + HEAD..done + HEAD + length) else {
                break;
            };
            // La memoria condivisa non si usa: senza averla concordata è un errore.
            if channel == CONTROL {
                let body = body.to_vec();
                self.is_broken |= self.answer(&body, now).is_err();
            } else {
                let offset = (u64::from(high) << 32 | u64::from(low)).cast_signed();
                let mut news = Vec::new();
                // Il suono di un flusso appena chiuso è normale.
                if let Some(playing) = find(&mut self.playing, channel) {
                    match playing.position(options, offset) {
                        Some(position) => news.extend(playing.receive(position, body)),
                        None => self.is_broken = true,
                    }
                }
                self.tell(channel, &news);
            }
            done += HEAD + length;
        }
        self.received.drain(..done);
        self.update();
    }

    /// Fa avanzare il suono in entrambi i versi. Vero se c'è qualcosa di nuovo per il programma.
    pub fn update(&mut self) -> bool {
        let old = self.output.len();
        let mut ended = Vec::new();
        for index in 0..self.playing.len() {
            let mut news = Vec::new();
            let playing = &mut self.playing[index];
            let channel = playing.description.index;
            let result = playing.advance(&mut news);
            self.tell(channel, &news);
            if result.is_err() {
                ended.push((command::PLAYING_ENDED, channel));
            }
        }
        for index in 0..self.recording.len() {
            let recording = &mut self.recording[index];
            let channel = recording.description.index;
            match recording.next_part() {
                // Chi non legge da molto perde il suono più recente.
                Ok(Some(part)) if self.output.len() < recording.longest as usize => {
                    self.send(channel, &part);
                }
                Ok(_) => {}
                Err(_) => ended.push((command::RECORDING_ENDED, channel)),
            }
        }
        for (command, channel) in ended {
            self.playing
                .retain(|playing| playing.description.index != channel);
            self.recording
                .retain(|recording| recording.description.index != channel);
            self.notify(command, |writer| {
                writer.number(channel);
            });
        }
        self.is_broken |= self.output.len() > LONGEST_OUTPUT;
        self.output.len() > old
    }

    fn send(&mut self, channel: u32, body: &[u8]) {
        for word in [body.len() as u32, channel, 0, 0, 0] {
            self.output.extend(word.to_be_bytes());
        }
        self.output.extend(body);
    }

    /// Messaggio che non risponde a una richiesta.
    fn notify(&mut self, command: u32, write: impl FnOnce(&mut Writer)) {
        let mut writer = Writer::default();
        writer.number(command).number(NONE);
        write(&mut writer);
        self.send(CONTROL, &writer.0);
    }

    fn tell(&mut self, channel: u32, news: &[News]) {
        for news in news {
            match *news {
                News::Started => self.notify(command::STARTED, |writer| {
                    writer.number(channel);
                }),
                News::Overflow => self.notify(command::OVERFLOW, |writer| {
                    writer.number(channel);
                }),
                News::Underflow(position) => self.notify(command::UNDERFLOW, |writer| {
                    writer.number(channel).signed(position);
                }),
                News::Request(length) => self.notify(command::REQUEST, |writer| {
                    writer.number(channel).number(length);
                }),
                News::Drained(tag) => {
                    let mut writer = Writer::default();
                    writer.number(command::REPLY).number(tag);
                    self.send(CONTROL, &writer.0);
                }
            }
        }
    }

    fn answer(&mut self, body: &[u8], now: Duration) -> Result<(), Malformed> {
        let mut reader = Reader(body);
        let [command, tag] = [reader.number()?, reader.number()?];
        let mut writer = Writer::default();
        writer.number(command::REPLY).number(tag);
        let result = if self.is_authorized || command == command::AUTHORIZE {
            self.execute(command, tag, &mut reader, &mut writer, now)
        } else {
            Err(Problem::Access.into())
        };
        match result {
            Ok(true) => self.send(CONTROL, &writer.0),
            // La risposta arriverà alla fine del suono.
            Ok(false) => {}
            Err(Failure::Problem(problem)) => {
                let mut writer = Writer::default();
                writer.number(command::ERROR).number(tag);
                writer.number(problem as u32);
                self.send(CONTROL, &writer.0);
            }
            Err(Failure::Malformed) => return Err(Malformed),
        }
        Ok(())
    }

    /// Esegue una richiesta e ne scrive la risposta. Falso se arriverà più tardi.
    fn execute(
        &mut self,
        command: u32,
        tag: u32,
        reader: &mut Reader<'_>,
        writer: &mut Writer,
        now: Duration,
    ) -> Result<bool, Failure> {
        let mut news = Vec::new();
        match command {
            command::AUTHORIZE => {
                // Le opzioni nei due byte più alti riguardano la memoria condivisa.
                let version = reader.number()? & 0xffff;
                // La chiave non serve: la presa esiste solo per questo programma.
                reader.data()?;
                if version < OLDEST {
                    return Err(Problem::Version.into());
                }
                self.is_authorized = true;
                writer.number(VERSION);
            }
            command::SET_NAME => {
                self.properties = reader.properties()?;
                writer.number(info::CLIENT);
            }
            command::PLAY => self.play(reader, writer)?,
            command::RECORD => self.record(reader, writer)?,
            command::STOP_PLAYING => {
                let index = reader.number()?;
                let position = position(&self.playing, index)?;
                self.playing.remove(position);
            }
            command::STOP_RECORDING => {
                let index = reader.number()?;
                let position = position(&self.recording, index)?;
                self.recording.remove(position);
            }
            command::DRAIN => {
                self.playing_for(reader.number()?)?.drains.push(tag);
                return Ok(false);
            }
            command::PAUSE => {
                let index = reader.number()?;
                let is_paused = reader.boolean()?;
                self.playing_for(index)?.description.is_paused = is_paused;
            }
            command::FLUSH => self.playing_for(reader.number()?)?.flush(),
            command::TRIGGER | command::WAIT_AGAIN => {
                let index = reader.number()?;
                let is_running = command == command::TRIGGER;
                self.playing_for(index)?.set_running(is_running, &mut news);
                self.tell(index, &news);
            }
            command::SET_VOLUME => {
                let index = reader.number()?;
                let volumes = reader.volumes()?;
                let playing = self.playing_for(index)?;
                if !matches!(volumes.len(), 1 | 2) {
                    return Err(Problem::Invalid.into());
                }
                playing.volumes = volumes;
            }
            command::MUTE => {
                let index = reader.number()?;
                let is_muted = reader.boolean()?;
                self.playing_for(index)?.is_muted = is_muted;
            }
            command::SET_BUFFER => {
                let index = reader.number()?;
                let mut number = || reader.number();
                let wanted = Buffer {
                    longest: number()?,
                    target: number()?,
                    start: number()?,
                    least: number()?,
                };
                let playing = self.playing_for(index)?;
                playing.set_buffer(wanted);
                write_buffer(playing, writer);
                writer.duration(Duration::ZERO);
            }
            command::PAUSE_RECORDING => {
                let index = reader.number()?;
                let is_paused = reader.boolean()?;
                let position = position(&self.recording, index)?;
                let recording = &mut self.recording[position];
                recording.description.is_paused = is_paused;
                if is_paused {
                    recording.input = None;
                } else if recording.input.is_none() {
                    recording.input = Some(self.card.record(recording.description.format)?);
                }
            }
            command::FLUSH_RECORDING => {
                let position = position(&self.recording, reader.number()?)?;
                self.recording[position].flush();
            }
            command::SET_RECORDING_BUFFER => {
                let index = reader.number()?;
                let [longest, fragment] = [reader.number()?, reader.number()?];
                let position = position(&self.recording, index)?;
                let recording = &mut self.recording[position];
                recording.set_buffer(longest, fragment);
                writer.number(recording.longest).number(recording.fragment);
                writer.duration(Duration::ZERO);
            }
            command::OUTPUT_DELAY => {
                let index = reader.number()?;
                let time = reader.time()?;
                let playing = self.playing_for(index)?;
                let delay = playing.output.waiting()?;
                writer
                    .duration(playing.description.duration(delay))
                    .duration(Duration::ZERO)
                    .boolean(playing.is_running && !playing.description.is_paused)
                    .same_time(time)
                    .time(now)
                    .signed(playing.write)
                    .signed(playing.read);
                let passed = playing.read.abs_diff(playing.since);
                let (stopped, running) = if playing.is_running {
                    (0, passed)
                } else {
                    (1, 0)
                };
                writer.long(stopped).long(running);
            }
            command::INPUT_DELAY => {
                let index = reader.number()?;
                let time = reader.time()?;
                let position = position(&self.recording, index)?;
                let recording = &self.recording[position];
                let delay = recording.description.duration(recording.waiting());
                writer
                    .duration(Duration::ZERO)
                    .duration(delay)
                    .boolean(recording.input.is_some())
                    .same_time(time)
                    .time(now)
                    .signed(recording.sent + recording.waiting() as i64)
                    .signed(recording.sent);
            }
            // Dispositivi e volumi non cambiano da qui, quindi non ci sono avvisi da inviare.
            command::SUBSCRIBE => {
                reader.number()?;
            }
            command::RENAME_PLAYING
            | command::RENAME_RECORDING
            | command::DESCRIBE_RECORDING
            | command::DESCRIBE_PLAYING
            | command::DESCRIBE_CLIENT => {}
            // Spettano all'utente, dalle Impostazioni.
            command::SET_OUTPUT_VOLUME
            | command::SET_INPUT_VOLUME
            | command::MUTE_OUTPUT
            | command::MUTE_INPUT
            | command::CHOOSE_OUTPUT
            | command::CHOOSE_INPUT => return Err(Problem::Access.into()),
            command::EXTENSION => return Err(Problem::NoExtension.into()),
            _ => info::answer(self, command, reader, writer)?,
        }
        Ok(true)
    }

    fn playing_for(&mut self, index: u32) -> Result<&mut Playing<C::Output>, Problem> {
        find(&mut self.playing, index).ok_or(Problem::NoEntity)
    }

    /// Numero di un nuovo flusso.
    fn next(&mut self) -> Result<u32, Problem> {
        if self.playing.len() + self.recording.len() >= MOST_STREAMS {
            return Err(Problem::Busy);
        }
        let index = self.next;
        // Non raggiunge mai il canale dei messaggi.
        self.next = (index + 1) % CONTROL;
        Ok(index)
    }

    fn play(&mut self, reader: &mut Reader<'_>, writer: &mut Writer) -> Result<(), Failure> {
        let mut samples = reader.specification()?;
        reader.channels()?;
        let device = (reader.number()?, reader.text()?);
        let longest = reader.number()?;
        let is_paused = reader.boolean()?;
        let wanted = Buffer {
            longest,
            target: reader.number()?,
            start: reader.number()?,
            least: reader.number()?,
        };
        // Flusso con cui restare insieme: qui ognuno è indipendente.
        reader.number()?;
        let mut volumes = reader.volumes()?;
        // Scelte su formato e dispositivo, che qui non cambiano.
        reader.booleans::<7>()?;
        let [is_muted, _] = reader.booleans()?;
        let properties = reader.properties()?;
        let [has_volume, _, _, _, _, _, is_passed] = reader.booleans()?;
        let proposals = proposals(reader)?;
        if !reader.is_empty() {
            return Err(Failure::Malformed);
        }
        info::check_device(device, info::OUTPUT)?;
        if let Some(proposal) = format::choose(&proposals) {
            samples = proposal;
        }
        let format = format::convert(samples).ok_or(Problem::NotSupported)?;
        if is_passed {
            return Err(Problem::NotSupported.into());
        }
        if !has_volume || !matches!(volumes.len(), 1 | 2) {
            volumes = [crate::streams::NORMAL].repeat(samples.channels.into());
        }
        let description = Description {
            index: self.next()?,
            samples,
            format,
            properties,
            is_paused,
        };
        let output = self.card.play(format)?;
        let playing = Playing::new(description, output, wanted, volumes, is_muted);
        let index = playing.description.index;
        writer.number(index).number(index);
        writer.number(playing.buffer.target);
        write_buffer(&playing, writer);
        write_choices(writer, samples, info::OUTPUT);
        self.playing.push(playing);
        Ok(())
    }

    fn record(&mut self, reader: &mut Reader<'_>, writer: &mut Writer) -> Result<(), Failure> {
        let mut samples = reader.specification()?;
        reader.channels()?;
        let device = (reader.number()?, reader.text()?);
        let longest = reader.number()?;
        let is_paused = reader.boolean()?;
        let fragment = reader.number()?;
        reader.booleans::<7>()?;
        reader.booleans::<2>()?;
        let properties = reader.properties()?;
        let source = reader.number()?;
        reader.booleans::<3>()?;
        let proposals = proposals(reader)?;
        reader.volumes()?;
        reader.booleans::<5>()?;
        if !reader.is_empty() {
            return Err(Failure::Malformed);
        }
        info::check_device(device, info::INPUT)?;
        // Registrare ciò che suona un altro flusso.
        if source != NONE {
            return Err(Problem::NotSupported.into());
        }
        if let Some(proposal) = format::choose(&proposals) {
            samples = proposal;
        }
        let format = format::convert(samples).ok_or(Problem::NotSupported)?;
        let description = Description {
            index: self.next()?,
            samples,
            format,
            properties,
            is_paused,
        };
        // Senza il permesso l'errore arriva subito, anche se la registrazione comincia più tardi.
        let input = self.card.record(format)?;
        let index = description.index;
        let mut recording = Recording::new(description, longest, fragment);
        recording.input = (!is_paused).then_some(input);
        writer.number(index).number(index);
        writer.number(recording.longest).number(recording.fragment);
        write_choices(writer, samples, info::INPUT);
        self.recording.push(recording);
        Ok(())
    }
}

/// Formati proposti a parole.
fn proposals(reader: &mut Reader<'_>) -> Result<Vec<(u8, Properties)>, Malformed> {
    let count = reader.byte()?;
    (0..count).map(|_| reader.format()).collect()
}

fn write_buffer<O: Output>(playing: &Playing<O>, writer: &mut Writer) {
    let buffer = playing.buffer;
    for value in [buffer.longest, buffer.target, buffer.start, buffer.least] {
        writer.number(value);
    }
}

/// Formato, dispositivo e ritardo scelti per un flusso.
fn write_choices(writer: &mut Writer, samples: Specification, device: &str) {
    let (encoding, properties) = format::describe(samples);
    writer
        .specification(samples)
        .channels(format::positions(samples.channels))
        .number(info::DEVICE)
        .text(device)
        .boolean(false)
        .duration(Duration::ZERO)
        .format(encoding, &properties);
}

/// Flusso con un numero.
pub(crate) trait Stream {
    fn index(&self) -> u32;
}

impl<O> Stream for Playing<O> {
    fn index(&self) -> u32 {
        self.description.index
    }
}

impl<I> Stream for Recording<I> {
    fn index(&self) -> u32 {
        self.description.index
    }
}

fn find<S: Stream>(streams: &mut [S], index: u32) -> Option<&mut S> {
    streams.iter_mut().find(|stream| stream.index() == index)
}

pub(crate) fn position<S: Stream>(streams: &[S], index: u32) -> Result<usize, Problem> {
    let position = streams.iter().position(|stream| stream.index() == index);
    position.ok_or(Problem::NoEntity)
}
