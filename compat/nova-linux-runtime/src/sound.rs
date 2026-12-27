//! Dispositivo audio `/dev/dsp`, con le richieste di OSS: la più semplice delle interfacce audio di Linux. Quella di
//! ALSA è in [`pcm`].
//!
//! Il programma sceglie il formato, e qui il suono si converte in quello del servizio audio.

pub(crate) mod pcm;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::time::Duration;

use nova_audio_client::{Audio, Error, PERIOD, Playback, Recording, Refusal, SLOTS};
use nova_linux_abi::{Errno, Frame, Samples, SoundFormat, SoundReader, SoundWriter};

use crate::files::{BROKEN, HUNG_UP, INPUT, OUTPUT, flags};
use crate::sockets::Waited;

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Tutto il suono in attesa dura molto meno: oltre questo tempo il servizio non risponde.
const DRAIN: Option<Duration> = Some(Duration::from_secs(1));

/// Richieste di `ioctl`.
mod request {
    pub(super) const RESET: u64 = 0x5000;
    pub(super) const SYNC: u64 = 0x5001;
    pub(super) const RATE: u64 = 0xc004_5002;
    pub(super) const STEREO: u64 = 0xc004_5003;
    pub(super) const BLOCK: u64 = 0xc004_5004;
    pub(super) const FORMAT: u64 = 0xc004_5005;
    pub(super) const CHANNELS: u64 = 0xc004_5006;
    pub(super) const POST: u64 = 0x5008;
    pub(super) const DIVIDE: u64 = 0xc004_5009;
    pub(super) const BLOCKS: u64 = 0xc004_500a;
    pub(super) const FORMATS: u64 = 0x8004_500b;
    pub(super) const OUTPUT_SPACE: u64 = 0x8010_500c;
    pub(super) const INPUT_SPACE: u64 = 0x8010_500d;
    pub(super) const ABILITIES: u64 = 0x8004_500f;
    pub(super) const TRIGGER: u64 = 0x4004_5010;
    pub(super) const INPUT_POSITION: u64 = 0x800c_5011;
    pub(super) const OUTPUT_POSITION: u64 = 0x800c_5012;
    pub(super) const BOTH_WAYS: u64 = 0x5016;
    pub(super) const DELAY: u64 = 0x8004_5017;
    pub(super) const VERSION: u64 = 0x8004_4d76;
}

pub(crate) struct Sound(RefCell<State>);

struct State {
    audio: Rc<Audio>,
    format: SoundFormat,
    can_record: bool,
    output: Option<Playback>,
    input: Option<Recording>,
    reader: SoundReader,
    writer: SoundWriter,
    /// Suono convertito, in attesa di formare un periodo o di trovare posto.
    frames: Vec<Frame>,
    /// Suono registrato che il programma non ha ancora letto.
    recorded: Vec<u8>,
    /// Blocchi chiesti dal programma: byte di ciascuno, e quanti.
    blocks: Option<(usize, usize)>,
    played: Progress,
    captured: Progress,
}

/// Byte scambiati in una direzione. La posizione non torna mai indietro, anche se la conversione arrotonda.
#[derive(Default)]
struct Progress {
    /// Scambiati con il programma.
    total: u64,
    /// Ultima posizione del servizio.
    position: u64,
}

fn convert(error: Error) -> Errno {
    match error {
        Error::Refused(Refusal::Denied) => Errno::Access,
        Error::Refused(Refusal::NoDevice) => Errno::NoDevice,
        Error::Refused(Refusal::Full) => Errno::Busy,
        Error::TimedOut => Errno::TryAgain,
        _ => Errno::Io,
    }
}

impl Sound {
    /// `access` sono le opzioni di apertura.
    pub(crate) fn open(audio: Rc<Audio>, access: u64) -> Result<Self, Errno> {
        let mut state = State::new(audio);
        state.can_record = access != flags::WRITE_ONLY;
        if matches!(access, flags::WRITE_ONLY | flags::READ_WRITE) {
            state.output = Some(state.audio.play().map_err(convert)?);
        } else {
            // Con entrambi i versi il microfono si accende solo alla prima lettura.
            state.input()?;
        }
        Ok(Self(RefCell::new(state)))
    }

    /// Prende al massimo ciò che trova posto: senza, l'errore è [`Errno::TryAgain`].
    pub(crate) fn write(&self, source: &[u8]) -> Result<usize, Errno> {
        let state = &mut *self.0.borrow_mut();
        if state.output.is_none() {
            return Err(Errno::BadFile);
        }
        let mut done = 0;
        while done < source.len() {
            match state.send() {
                Ok(()) => {}
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            }
            let free = state.capacity().saturating_sub(state.delay()?);
            if free == 0 {
                if done > 0 {
                    break;
                }
                return Err(Errno::TryAgain);
            }
            let period = state.format.size_of(PERIOD).max(1);
            let size = period.min(free).min(source.len() - done);
            state
                .reader
                .read(&source[done..done + size], &mut state.frames);
            done += size;
        }
        state.played.total += done as u64;
        // Ciò che ora non trova posto parte con la prossima scrittura.
        let _ = state.send();
        Ok(done)
    }

    pub(crate) fn read(&self, target: &mut [u8]) -> Result<usize, Errno> {
        self.0.borrow_mut().read(target)
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self) -> u16 {
        let state = &mut *self.0.borrow_mut();
        let mut events = 0;
        if state.output.is_some() {
            events |= match state.delay() {
                Ok(delay) if delay + state.block() <= state.capacity() => OUTPUT,
                Ok(_) => 0,
                Err(_) => BROKEN | HUNG_UP,
            };
        }
        if !state.recorded.is_empty() {
            events |= INPUT;
        } else if let Some(input) = &state.input {
            events |= match input.waiting() {
                Ok(0) => 0,
                Ok(_) => INPUT,
                Err(_) => BROKEN | HUNG_UP,
            };
        }
        events
    }

    /// Esegue una richiesta. Restituisce i numeri da scrivere all'indirizzo che il programma ha indicato.
    pub(crate) fn control(&self, command: u64, value: i32) -> Result<Vec<i32>, Errno> {
        /// Versione 3.8.1.
        const VERSION: i32 = 0x3_0801;
        /// Suona e registra insieme, sa indicare la posizione e quando partire.
        const ABILITIES: i32 = 0x100 | 0x200 | 0x1000;
        let state = &mut *self.0.borrow_mut();
        let old = state.format;
        let number = match command {
            request::RESET => {
                if state.output.take().is_some() {
                    // Una porta nuova: il suono in attesa nella precedente non esce.
                    state.output = Some(state.audio.play().map_err(convert)?);
                }
                state.set_format(old);
                state.frames.clear();
                return Ok(Vec::new());
            }
            request::SYNC => {
                state.finish()?;
                return Ok(Vec::new());
            }
            // I blocchi hanno sempre la stessa durata, e il suono parte subito.
            request::POST | request::TRIGGER | request::BOTH_WAYS => return Ok(Vec::new()),
            request::DIVIDE => value,
            request::BLOCKS => {
                // Nei 16 bit bassi il logaritmo della dimensione, negli altri il numero.
                let size = 1 << (value & 0xffff).clamp(4, 20);
                let count = (value as u32 >> 16).max(2);
                state.blocks = Some((size, count as usize));
                value
            }
            request::RATE => {
                let (first, last) = SoundFormat::RATES.into_inner();
                if value != 0 {
                    let rate = u32::try_from(value).unwrap_or(0).clamp(first, last);
                    state.set_format(SoundFormat { rate, ..old });
                }
                state.format.rate as i32
            }
            request::STEREO | request::CHANNELS => {
                let base = i32::from(command == request::CHANNELS);
                // Zero canali chiedono quelli attuali.
                if value != 0 || base == 0 {
                    let is_stereo = value > base;
                    state.set_format(SoundFormat { is_stereo, ..old });
                }
                state.format.channels() as i32 - 1 + base
            }
            request::FORMAT => {
                let wanted = Samples::ALL
                    .into_iter()
                    .find(|samples| samples.code() as i32 == value);
                if value != 0 {
                    // Un formato sconosciuto diventa il più comune, e il programma lo legge nella risposta.
                    let samples = wanted.unwrap_or(Samples::Short);
                    state.set_format(SoundFormat { samples, ..old });
                }
                state.format.samples.code() as i32
            }
            request::FORMATS => Samples::ALL
                .iter()
                .fold(0, |all, samples| all | samples.code() as i32),
            request::BLOCK => state.block() as i32,
            request::ABILITIES => ABILITIES,
            request::VERSION => VERSION,
            request::DELAY => state.delay()? as i32,
            request::OUTPUT_SPACE | request::INPUT_SPACE => {
                let block = state.block();
                let count = state.capacity() / block;
                let ready = if command == request::OUTPUT_SPACE {
                    (count * block).saturating_sub(state.delay()?)
                } else {
                    state.recorded()?
                };
                let numbers = [ready / block, count, block, ready];
                return Ok(numbers.map(|number| number as i32).into());
            }
            request::OUTPUT_POSITION | request::INPUT_POSITION => {
                let block = state.block();
                let own = (block, state.capacity() / block);
                // La posizione ricomincia alla fine dello spazio chiesto dal programma, anche se quello vero è minore.
                let (size, count) = state.blocks.unwrap_or(own);
                let (progress, seen) = if command == request::OUTPUT_POSITION {
                    let delay = state.delay()? as u64;
                    let seen = state.played.total.saturating_sub(delay);
                    (&mut state.played, seen)
                } else {
                    let seen = state.captured.total + state.recorded()? as u64;
                    (&mut state.captured, seen)
                };
                let seen = seen.max(progress.position);
                let passed = seen - core::mem::replace(&mut progress.position, seen);
                let numbers = [
                    seen & 0x7fff_ffff,
                    passed / size as u64,
                    seen % (size as u64 * count as u64),
                ];
                return Ok(numbers.map(|number| number as i32).into());
            }
            _ => return Err(Errno::Invalid),
        };
        Ok([number].into())
    }

    /// Attende che il suono sia uscito. Va chiamata prima di lasciare il dispositivo, altrimenti la fine va persa.
    pub(crate) fn finish(&self) {
        let _ = self.0.borrow_mut().finish();
    }

    /// Aggiunge gli oggetti da attendere.
    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        self.0.borrow().waited(list);
    }
}

impl State {
    fn new(audio: Rc<Audio>) -> Self {
        let format = SoundFormat::INITIAL;
        Self {
            audio,
            format,
            can_record: false,
            output: None,
            input: None,
            reader: SoundReader::new(format),
            writer: SoundWriter::new(format),
            frames: Vec::new(),
            recorded: Vec::new(),
            blocks: None,
            played: Progress::default(),
            captured: Progress::default(),
        }
    }

    fn read(&mut self, target: &mut [u8]) -> Result<usize, Errno> {
        while self.recorded.len() < target.len() {
            match self.input()?.read(NOW) {
                Ok(period) => self.writer.write(&period, &mut self.recorded),
                Err(_) if !self.recorded.is_empty() => break,
                Err(error) => return Err(convert(error)),
            }
        }
        let count = self.recorded.len().min(target.len());
        for (target, value) in target.iter_mut().zip(self.recorded.drain(..count)) {
            *target = value;
        }
        self.captured.total += count as u64;
        Ok(count)
    }

    fn waited(&self, list: &mut Vec<Waited>) {
        let output = self.output.iter().map(Playback::news);
        let input = self.input.iter().map(Recording::news);
        list.extend(output.chain(input).cloned().map(Waited::Sound));
    }

    fn input(&mut self) -> Result<&mut Recording, Errno> {
        if !self.can_record {
            return Err(Errno::BadFile);
        }
        if self.input.is_none() {
            self.input = Some(self.audio.record().map_err(convert)?);
        }
        self.input.as_mut().ok_or(Errno::Io)
    }

    /// Consegna i periodi completi.
    fn send(&mut self) -> Result<(), Errno> {
        let output = self.output.as_mut().ok_or(Errno::BadFile)?;
        while let Some(period) = self.frames.first_chunk::<PERIOD>() {
            output.write(period, NOW).map_err(convert)?;
            self.frames.drain(..PERIOD);
        }
        Ok(())
    }

    fn set_format(&mut self, format: SoundFormat) {
        self.reader.finish(&mut self.frames);
        self.format = format;
        self.reader = SoundReader::new(format);
        self.writer = SoundWriter::new(format);
        self.recorded.clear();
        self.played = Progress::default();
        self.captured = Progress::default();
    }

    fn finish(&mut self) -> Result<(), Errno> {
        let Some(output) = &mut self.output else {
            return Ok(());
        };
        self.reader.finish(&mut self.frames);
        let length = self.frames.len().next_multiple_of(PERIOD);
        self.frames.resize(length, [0; 2]);
        for period in self.frames.as_chunks::<PERIOD>().0 {
            output.write(period, DRAIN).map_err(convert)?;
        }
        self.frames.clear();
        output.drain(DRAIN).map_err(convert)
    }

    /// Byte ricevuti e non ancora presi dal servizio.
    fn delay(&self) -> Result<usize, Errno> {
        let output = self.output.as_ref().ok_or(Errno::BadFile)?;
        let waiting = output.waiting().map_err(convert)? as usize * PERIOD;
        Ok(self.format.size_of(waiting + self.frames.len()))
    }

    /// Byte che il programma può leggere subito.
    fn recorded(&mut self) -> Result<usize, Errno> {
        let waiting = self.input()?.waiting().map_err(convert)? as usize * PERIOD;
        Ok(self.recorded.len() + self.format.size_of(waiting))
    }

    /// Byte di un blocco, una potenza di due: quelli chiesti, altrimenti un periodo al massimo.
    fn block(&self) -> usize {
        let period = self.format.size_of(PERIOD).max(1);
        let (size, _) = self.blocks.unwrap_or((period, 0));
        // Almeno due blocchi devono trovare posto.
        1 << size.min(period * SLOTS as usize / 2).ilog2()
    }

    /// Byte che possono attendere: quelli chiesti, per chi vuole poco ritardo, se bastano a non fermarsi.
    fn capacity(&self) -> usize {
        let period = self.format.size_of(PERIOD).max(1);
        let most = period * SLOTS as usize;
        let least = most.min(2 * period + self.block());
        self.blocks
            .map_or(most, |(size, count)| (size * count).clamp(least, most))
    }
}
