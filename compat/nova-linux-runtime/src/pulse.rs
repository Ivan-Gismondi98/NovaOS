//! Suono del programma attraverso la presa di PulseAudio, dietro cui ci sono il protocollo e il servizio audio di NOVA OS.
//!
//! Come per le finestre, il suono avanza quando il programma legge o attende: le librerie di PulseAudio lo fanno in un
//! thread apposito.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::time::Duration;

use nova_audio_client::{Audio, Error, PERIOD, Playback, Recording, SLOTS};
use nova_linux_abi::{Errno, Frame, SoundFormat, SoundReader, SoundWriter};
use nova_linux_pulse::{Card, Input, Output, Refusal, Server};

use crate::files::{ENDED, HUNG_UP, INPUT, OUTPUT};
use crate::sockets::Waited;

/// Con cui i programmi trovano la presa.
pub(crate) const VARIABLE: &str = "PULSE_SERVER=unix:/tmp/pulse-0";
/// La presa, che non è un file vero.
pub(crate) const SOCKET: &[u8] = b"/tmp/pulse-0";
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Connessione del programma, con i suoi flussi di suono.
pub(crate) struct Music(RefCell<Server<Speaker>>);

struct Speaker(Rc<Audio>);

struct Player {
    port: Playback,
    format: SoundFormat,
    reader: SoundReader,
    /// Suono convertito, in attesa di formare un periodo o di trovare posto.
    frames: Vec<Frame>,
}

struct Recorder {
    port: Recording,
    writer: SoundWriter,
}

fn convert(error: Error) -> Refusal {
    use nova_audio_client::Refusal as Cause;
    match error {
        Error::Refused(Cause::Denied) => Refusal::Denied,
        Error::Refused(Cause::NoDevice) => Refusal::NoDevice,
        Error::Refused(Cause::Full) => Refusal::Full,
        _ => Refusal::Failed,
    }
}

impl Card for Speaker {
    type Output = Player;
    type Input = Recorder;

    fn play(&self, format: SoundFormat) -> Result<Player, Refusal> {
        Ok(Player {
            port: self.0.play().map_err(convert)?,
            format,
            reader: SoundReader::new(format),
            frames: Vec::new(),
        })
    }

    fn record(&self, format: SoundFormat) -> Result<Recorder, Refusal> {
        Ok(Recorder {
            port: self.0.record().map_err(convert)?,
            writer: SoundWriter::new(format),
        })
    }
}

impl Player {
    /// Consegna i periodi completi che trovano posto.
    fn send(&mut self) -> Result<(), Refusal> {
        while let Some(period) = self.frames.first_chunk::<PERIOD>() {
            match self.port.write(period, NOW) {
                Ok(()) => drop(self.frames.drain(..PERIOD)),
                Err(Error::TimedOut) => break,
                Err(error) => return Err(convert(error)),
            }
        }
        Ok(())
    }
}

impl Output for Player {
    fn sizes(&self) -> (usize, usize) {
        let period = self.format.size_of(PERIOD);
        (self.format.size_of(PERIOD * SLOTS as usize), period)
    }

    fn waiting(&self) -> Result<usize, Refusal> {
        let waiting = self.port.waiting().map_err(convert)? as usize * PERIOD;
        Ok(self.format.size_of(waiting + self.frames.len()))
    }

    fn is_idle(&self) -> Result<bool, Refusal> {
        let waiting = self.port.waiting().map_err(convert)?;
        Ok(waiting == 0 && self.frames.len() < PERIOD)
    }

    fn write(&mut self, data: &[u8], gain: [u32; 2]) -> Result<(), Refusal> {
        let old = self.frames.len();
        self.reader.read(data, &mut self.frames);
        for frame in &mut self.frames[old..] {
            for (value, gain) in frame.iter_mut().zip(gain) {
                let changed = (i64::from(*value) * i64::from(gain)) >> 16;
                *value = changed.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            }
        }
        self.send()
    }

    fn finish(&mut self) -> Result<(), Refusal> {
        self.reader.finish(&mut self.frames);
        // Solo il silenzio dell'ultimo campione convertito non è suono.
        let length = self.frames.len().next_multiple_of(PERIOD);
        self.frames.resize(length, [0; 2]);
        self.send()
    }
}

impl Input for Recorder {
    fn read(&mut self, target: &mut Vec<u8>) -> Result<(), Refusal> {
        loop {
            match self.port.read(NOW) {
                Ok(period) => self.writer.write(&period, target),
                Err(Error::TimedOut) => return Ok(()),
                Err(error) => return Err(convert(error)),
            }
        }
    }
}

impl Music {
    pub(crate) fn new(audio: Rc<Audio>) -> Self {
        Self(RefCell::new(Server::new(Speaker(audio))))
    }

    /// Byte inviati dal programma.
    pub(crate) fn send(&self, data: &[u8]) -> Result<usize, Errno> {
        let server = &mut *self.0.borrow_mut();
        if server.is_broken() {
            return Err(Errno::Pipe);
        }
        server.receive(data, nova_rt::date().unwrap_or_else(nova_rt::now));
        Ok(data.len())
    }

    /// Al massimo `limit` byte per il programma. Niente quando la connessione è finita.
    pub(crate) fn receive(&self, limit: usize, changed: &Cell<bool>) -> Result<Vec<u8>, Errno> {
        let server = &mut *self.0.borrow_mut();
        if server.update() {
            changed.set(true);
        }
        let data = server.take_output(limit);
        if data.is_empty() && !server.is_broken() {
            return Err(Errno::TryAgain);
        }
        Ok(data)
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, changed: &Cell<bool>) -> u16 {
        let server = &mut *self.0.borrow_mut();
        if server.update() {
            changed.set(true);
        }
        let mut events = OUTPUT;
        if server.has_output() {
            events |= INPUT;
        }
        if server.is_broken() {
            events |= INPUT | ENDED | HUNG_UP;
        }
        events
    }

    /// Aggiunge gli oggetti da attendere.
    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        let server = self.0.borrow();
        let outputs = server.outputs().map(|player| player.port.news());
        let inputs = server.inputs().map(|recorder| recorder.port.news());
        list.extend(outputs.chain(inputs).cloned().map(Waited::Sound));
    }
}
