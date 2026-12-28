//! Suono: riproduzione e microfono.
//!
//! Ogni applicazione può suonare; il microfono vuole il permesso `microfono`. Per un suono breve bastano [`play`] e
//! [`record`], che lavorano per conto proprio. Chi produce o consuma il suono un pezzo alla volta usa [`Output`] e
//! [`Input`] da un proprio thread, perché attendono.
//!
//! Il volume di ogni applicazione lo decide l'utente. Un'applicazione tiene aperti al massimo quattro suoni e registrazioni
//! insieme; oltre, la risposta è [`Error::Busy`].

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use self::convert::Converter;
#[cfg(not(target_os = "nova"))]
use self::elsewhere::{Microphone, Speaker};
use crate::Error;
#[cfg(target_os = "nova")]
use crate::system::{Microphone, Speaker};

mod convert;
mod wave;

/// Un campione per canale: sinistra e destra. Un suono con un canale solo li ha uguali.
pub type Frame = [i16; 2];

/// Campioni al secondo del sistema. Con gli altri di [`RATES`] il suono si converte.
pub const RATE: u32 = 48_000;
/// Campioni al secondo che un suono può avere.
pub const RATES: [u32; 13] = [
    8000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, RATE, 88_200, 96_000, 176_400,
    192_000,
];

/// Campioni che il sistema scambia alla volta: 5 millisecondi.
pub(crate) const PERIOD: usize = 240;
/// Quanto dura l'attesa di un periodo, al massimo, prima di controllare se bisogna fermarsi.
const PATIENCE: Duration = Duration::from_millis(100);

/// Un suono in memoria, che occupa circa 11 MB al minuto. Copiarlo non costa nulla.
#[derive(Clone, PartialEq, Eq)]
pub struct Sound(Arc<[Frame]>);

/// Il contenuto non deve finire nei registri: può essere una voce.
impl fmt::Debug for Sound {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Sound({:?})", self.duration())
    }
}

impl Sound {
    /// `rate` è uno di [`RATES`].
    pub fn new(frames: &[Frame], rate: u32) -> Result<Self, Error> {
        let Some(mut converter) = Converter::new(rate)? else {
            return Ok(Self(frames.into()));
        };
        let mut converted = Vec::new();
        converter.convert(frames, &mut converted);
        converter.finish(&mut converted);
        Ok(Self(converted.into()))
    }

    /// Legge un file WAV non compresso, con uno o due canali, a 8, 16, 24 o 32 bit.
    pub fn from_wave(file: &[u8]) -> Result<Self, Error> {
        let (frames, rate) = wave::read(file).ok_or(Error::Invalid)?;
        Self::new(&frames, rate)
    }

    /// Il suono come file WAV, con due canali a 16 bit e [`RATE`] campioni al secondo. Un file WAV non supera 4 GiB.
    pub fn to_wave(&self) -> Result<Vec<u8>, Error> {
        wave::write(&self.0).ok_or(Error::Invalid)
    }

    /// Campioni, [`RATE`] al secondo.
    #[must_use]
    pub fn frames(&self) -> &[Frame] {
        &self.0
    }

    #[must_use]
    pub fn duration(&self) -> Duration {
        Duration::from_secs(self.0.len() as u64) / RATE
    }
}

/// Suono in corso. Lasciandolo il suono si ferma: per farlo finire da solo c'è [`Self::detach`].
#[derive(Debug)]
pub struct Playing {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Suona, senza attendere la fine. Se l'applicazione finisce, finisce anche il suono.
pub fn play(sound: &Sound) -> Result<Playing, Error> {
    let mut output = Output::open(RATE)?;
    let sound = sound.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let is_stopped = stop.clone();
    let thread = start("suono", move || {
        for part in sound.0.chunks(PERIOD) {
            if is_stopped.load(Ordering::Relaxed) || output.write(part).is_err() {
                return;
            }
        }
        // Un errore qui è solo il servizio che si è interrotto: il suono è comunque finito.
        let _ = output.finish();
    })?;
    Ok(Playing { stop, thread })
}

impl Playing {
    /// Vero anche se il servizio si è interrotto a metà.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Lascia finire il suono da solo. Non si potrà più fermare.
    pub fn detach(mut self) {
        self.stop = Arc::default();
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Registrazione in corso. Lasciandola si ferma, e ciò che ha registrato va perso.
#[derive(Debug)]
pub struct Recording {
    stop: Arc<AtomicBool>,
    /// Assente solo dopo [`Self::finish`].
    thread: Option<JoinHandle<Result<Sound, Error>>>,
}

/// Registra dal microfono fino a [`Recording::finish`], al massimo per `limit`. Senza il permesso `microfono` risponde
/// [`Error::Denied`].
pub fn record(limit: Duration) -> Result<Recording, Error> {
    let mut input = Input::open()?;
    let limit = limit.as_millis().saturating_mul(RATE.into()) / 1000;
    let limit = usize::try_from(limit).map_err(|_| Error::Invalid)?;
    let stop = Arc::new(AtomicBool::new(false));
    let is_stopped = stop.clone();
    let thread = start("microfono", move || {
        let mut frames = Vec::new();
        while frames.len() < limit && !is_stopped.load(Ordering::Relaxed) {
            if let Some(period) = input.read(PATIENCE)? {
                frames.extend(period);
            }
        }
        frames.truncate(limit);
        Ok(Sound(frames.into()))
    })?;
    let thread = Some(thread);
    Ok(Recording { stop, thread })
}

impl Recording {
    /// Vero se è arrivata al limite, oppure se il permesso è stato tolto o il servizio si è interrotto.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Ferma la registrazione, se è ancora in corso, e la restituisce.
    pub fn finish(mut self) -> Result<Sound, Error> {
        self.stop.store(true, Ordering::Relaxed);
        let thread = self.thread.take().ok_or(Error::Unavailable)?;
        thread.join().map_err(|_| Error::Unavailable)?
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn start<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<JoinHandle<T>, Error> {
    let builder = std::thread::Builder::new().name(name.into());
    builder.spawn(work).map_err(|_| Error::Unavailable)
}

/// Suono prodotto un pezzo alla volta, per esempio da un gioco o da chi legge un file compresso. Lasciandolo, ciò che non è
/// ancora uscito va perso.
pub struct Output {
    converter: Option<Converter>,
    /// Campioni che non riempiono ancora un periodo.
    waiting: Vec<Frame>,
    speaker: Speaker,
}

impl Output {
    /// `rate` è uno di [`RATES`].
    pub fn open(rate: u32) -> Result<Self, Error> {
        Ok(Self {
            converter: Converter::new(rate)?,
            waiting: Vec::new(),
            speaker: Speaker::open()?,
        })
    }

    /// Aggiunge dei campioni. Attende quando ce ne sono già 160 millisecondi in attesa di uscire; se invece restano indietro si
    /// sente una pausa.
    pub fn write(&mut self, frames: &[Frame]) -> Result<(), Error> {
        match &mut self.converter {
            Some(converter) => converter.convert(frames, &mut self.waiting),
            None => self.waiting.extend(frames),
        }
        self.send()
    }

    /// Attende che sia uscito tutto.
    pub fn finish(mut self) -> Result<(), Error> {
        if let Some(converter) = &mut self.converter {
            converter.finish(&mut self.waiting);
        }
        let length = self.waiting.len().next_multiple_of(PERIOD);
        self.waiting.resize(length, [0; 2]);
        self.send()?;
        self.speaker.drain()
    }

    fn send(&mut self) -> Result<(), Error> {
        let (periods, rest) = self.waiting.as_chunks::<PERIOD>();
        for period in periods {
            self.speaker.write(period)?;
        }
        let sent = self.waiting.len() - rest.len();
        self.waiting.drain(..sent);
        Ok(())
    }
}

impl fmt::Debug for Output {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Output").finish_non_exhaustive()
    }
}

/// Microfono, acceso finché non lo si lascia.
pub struct Input(Microphone);

impl Input {
    /// Senza il permesso `microfono` risponde [`Error::Denied`].
    pub fn open() -> Result<Self, Error> {
        Microphone::open().map(Self)
    }

    /// Attende i prossimi campioni, [`RATE`] al secondo, o `None` se non arrivano in tempo. Chi non legge per più di 160
    /// millisecondi ne perde.
    pub fn read(&mut self, timeout: Duration) -> Result<Option<Vec<Frame>>, Error> {
        self.0.read(timeout)
    }
}

impl fmt::Debug for Input {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Input").finish_non_exhaustive()
    }
}

/// Senza NOVA OS non si apre nulla.
#[cfg(not(target_os = "nova"))]
mod elsewhere {
    use std::time::Duration;

    use super::{Frame, PERIOD};
    use crate::Error;

    pub(super) enum Speaker {}

    impl Speaker {
        pub(super) fn open() -> Result<Self, Error> {
            Err(Error::NotNova)
        }

        pub(super) fn write(&mut self, _: &[Frame; PERIOD]) -> Result<(), Error> {
            match *self {}
        }

        pub(super) fn drain(&self) -> Result<(), Error> {
            match *self {}
        }
    }

    pub(super) enum Microphone {}

    impl Microphone {
        pub(super) fn open() -> Result<Self, Error> {
            Err(Error::NotNova)
        }

        pub(super) fn read(&mut self, _: Duration) -> Result<Option<Vec<Frame>>, Error> {
            match *self {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_survives_a_file() {
        let sound = Sound::new(&[[1, -1], [i16::MAX, i16::MIN], [300, 7]], RATE).unwrap();
        assert_eq!(Sound::from_wave(&sound.to_wave().unwrap()), Ok(sound));
        assert_eq!(Sound::new(&[], 44_099), Err(Error::Invalid));
        let second = Sound::new(&[[0; 2]; 8000], 8000).unwrap();
        assert_eq!(second.duration(), Duration::from_secs(1));
    }

    #[test]
    fn nothing_opens_elsewhere() {
        let sound = Sound::new(&[[1; 2]], RATE).unwrap();
        assert_eq!(play(&sound).err(), Some(Error::NotNova));
        assert_eq!(record(PATIENCE).err(), Some(Error::NotNova));
    }
}
