//! Flussi di suono: quelli che il programma riproduce e quelli che registra.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_linux_abi::SoundFormat;

use crate::tags::{Properties, Specification};

/// Perché un flusso non si apre, o si è interrotto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Manca il permesso.
    Denied,
    NoDevice,
    /// Troppi flussi.
    Full,
    Failed,
}

/// Con cui si suona e si registra.
pub trait Card {
    type Output: Output;
    type Input: Input;

    /// # Errors
    /// Il servizio audio rifiuta.
    fn play(&self, format: SoundFormat) -> Result<Self::Output, Refusal>;

    /// # Errors
    /// Il servizio audio rifiuta, per esempio senza il permesso del microfono.
    fn record(&self, format: SoundFormat) -> Result<Self::Input, Refusal>;
}

pub trait Output {
    /// Byte che possono attendere di uscire, e quanti ne escono insieme.
    fn sizes(&self) -> (usize, usize);

    /// Byte ricevuti e non ancora usciti.
    ///
    /// # Errors
    /// Il servizio audio non risponde.
    fn waiting(&self) -> Result<usize, Refusal>;

    /// Vero se tutto ciò che poteva uscire è uscito.
    ///
    /// # Errors
    /// Il servizio audio non risponde.
    fn is_idle(&self) -> Result<bool, Refusal>;

    /// Prende tutto `data`, che trova posto. `gain` è il volume a sinistra e a destra: 65536 non cambia il suono.
    ///
    /// # Errors
    /// Il servizio audio non risponde.
    fn write(&mut self, data: &[u8], gain: [u32; 2]) -> Result<(), Refusal>;

    /// Fa uscire anche gli ultimi campioni, troppo pochi per partire da soli.
    ///
    /// # Errors
    /// Il servizio audio non risponde.
    fn finish(&mut self) -> Result<(), Refusal>;
}

pub trait Input {
    /// Aggiunge a `target` ciò che è già stato registrato.
    ///
    /// # Errors
    /// Il servizio audio non risponde.
    fn read(&mut self, target: &mut Vec<u8>) -> Result<(), Refusal>;
}

/// Volume che non cambia il suono.
pub(crate) const NORMAL: u32 = 0x1_0000;
/// Byte che un flusso può tenere in attesa.
const LONGEST: u32 = 4 << 20;

/// Attese in byte, come le sceglie il programma. [`crate::tags::NONE`] lascia scegliere a chi suona.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Buffer {
    pub(crate) longest: u32,
    pub(crate) target: u32,
    /// Con cui il suono parte.
    pub(crate) start: u32,
    /// Il programma riceve richieste almeno di questa lunghezza.
    pub(crate) least: u32,
}

/// Ciò che i flussi nei due versi hanno in comune.
pub(crate) struct Description {
    pub(crate) index: u32,
    pub(crate) samples: Specification,
    pub(crate) format: SoundFormat,
    pub(crate) properties: Properties,
    pub(crate) is_paused: bool,
}

impl Description {
    pub(crate) fn name(&self) -> String {
        let (_, name) = self
            .properties
            .iter()
            .find(|(key, _)| key == "media.name")
            .cloned()
            .unwrap_or_default();
        String::from_utf8(name)
            .unwrap_or_default()
            .replace('\0', "")
    }

    pub(crate) fn duration(&self, bytes: usize) -> Duration {
        let second = u64::from(self.format.rate) * self.format.frame_size() as u64;
        Duration::from_micros(bytes as u64 * 1_000_000 / second)
    }

    fn bytes(&self, duration: Duration) -> u32 {
        let frames = u64::from(self.format.rate) * duration.as_millis() as u64 / 1000;
        frames as u32 * self.format.frame_size() as u32
    }
}

pub(crate) struct Playing<O> {
    pub(crate) description: Description,
    pub(crate) output: O,
    pub(crate) buffer: Buffer,
    pub(crate) volumes: Vec<u32>,
    pub(crate) is_muted: bool,
    /// Suono ricevuto che non trova ancora posto.
    queue: VecDeque<u8>,
    /// Posizione del primo byte di `queue`, e di quello che il programma scriverà.
    pub(crate) read: i64,
    pub(crate) write: i64,
    /// Byte chiesti al programma e non ancora ricevuti.
    requested: usize,
    /// Il suono esce. Falso anche dopo una pausa del programma, finché non arriva di nuovo abbastanza suono.
    pub(crate) is_running: bool,
    /// Posizione in cui è partito, o si è fermato.
    pub(crate) since: i64,
    /// Richieste di sapere quando sarà uscito tutto.
    pub(crate) drains: Vec<u32>,
}

/// Ciò che è successo a un flusso, da comunicare al programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum News {
    Started,
    /// Il suono è finito prima che arrivasse altro.
    Underflow(i64),
    /// Troppo suono, in parte scartato.
    Overflow,
    /// Quanti byte può inviare.
    Request(u32),
    /// È uscito tutto ciò che la richiesta con questo numero attendeva.
    Drained(u32),
}

impl<O: Output> Playing<O> {
    pub(crate) fn new(
        description: Description,
        output: O,
        wanted: Buffer,
        volumes: Vec<u32>,
        is_muted: bool,
    ) -> Self {
        let mut playing = Self {
            description,
            output,
            buffer: wanted,
            volumes,
            is_muted,
            queue: VecDeque::new(),
            read: 0,
            write: 0,
            requested: 0,
            is_running: false,
            since: 0,
            drains: Vec::new(),
        };
        playing.set_buffer(wanted);
        // La risposta alla creazione contiene la prima richiesta.
        playing.requested = playing.buffer.target as usize;
        playing
    }

    /// Sceglie le attese più vicine a quelle volute.
    pub(crate) fn set_buffer(&mut self, wanted: Buffer) {
        const SHORT: Duration = Duration::from_millis(20);
        const LONG: Duration = Duration::from_secs(2);
        let frame = self.description.format.frame_size() as u32;
        let whole = |bytes: u32| bytes / frame * frame;
        let (_, period) = self.output.sizes();
        // Il suono parte a periodi: con meno di quattro in attesa si interromperebbe.
        let shortest = whole(4 * period as u32).max(4 * frame);
        let longest = whole(wanted.longest.min(LONGEST)).max(shortest);
        let target = match wanted.target {
            crate::tags::NONE => self.description.bytes(LONG),
            target => whole(target),
        };
        let target = target.clamp(shortest, longest);
        let least = match wanted.least {
            crate::tags::NONE => self.description.bytes(SHORT).min(target / 4),
            least => least,
        };
        let least = whole(least).clamp(frame, target / 2);
        self.buffer = Buffer {
            longest,
            target,
            start: wanted.start.min(target + frame - least),
            least,
        };
    }

    /// Suono inviato dal programma alla posizione `position`.
    pub(crate) fn receive(&mut self, position: i64, data: &[u8]) -> Option<News> {
        self.requested = self.requested.saturating_sub(data.len());
        // Ciò che precede la posizione già suonata è in ritardo.
        let late = usize::try_from(self.read.saturating_sub(position)).unwrap_or(0);
        let start = usize::try_from(position.saturating_sub(self.read)).unwrap_or(0);
        self.write = position.saturating_add(data.len() as i64);
        let data = data.get(late..).unwrap_or_default();
        let room = (self.buffer.longest as usize).saturating_sub(start);
        let kept = &data[..data.len().min(room)];
        if !kept.is_empty() {
            let end = start + kept.len();
            if self.queue.len() < end {
                // Un salto in avanti lascia silenzio.
                self.queue.resize(end, self.description.format.silence());
            }
            for (target, byte) in self.queue.range_mut(start..end).zip(kept) {
                *target = *byte;
            }
        }
        if kept.len() < data.len() {
            self.write = self.read + self.queue.len() as i64;
            return Some(News::Overflow);
        }
        None
    }

    /// Posizione indicata dal programma con un modo e una distanza.
    pub(crate) fn position(&self, mode: u32, offset: i64) -> Option<i64> {
        let from = match mode {
            0 => self.write,
            1 => 0,
            2 => self.read,
            3 => self.read + self.queue.len() as i64,
            _ => return None,
        };
        from.checked_add(offset)
    }

    /// Scarta il suono in attesa.
    pub(crate) fn flush(&mut self) {
        self.queue.clear();
        self.write = self.read;
    }

    /// Fa partire il suono anche se è poco, oppure attende di nuovo che ce ne sia abbastanza.
    pub(crate) fn set_running(&mut self, is_running: bool, news: &mut Vec<News>) {
        if self.is_running != is_running {
            self.is_running = is_running;
            self.since = self.read;
            if is_running {
                news.push(News::Started);
            }
        }
    }

    /// Fa avanzare il suono.
    pub(crate) fn advance(&mut self, news: &mut Vec<News>) -> Result<(), Refusal> {
        let mut waiting = self.output.waiting()?;
        if !self.description.is_paused {
            let is_enough = self.queue.len() >= self.buffer.start as usize;
            if !self.queue.is_empty() && (is_enough || !self.drains.is_empty()) {
                self.set_running(true, news);
            }
            if self.is_running {
                let (capacity, _) = self.output.sizes();
                let frame = self.description.format.frame_size();
                let limit = capacity.min(self.buffer.target as usize);
                let room = limit.saturating_sub(waiting).min(self.queue.len()) / frame * frame;
                let gain = self.gain();
                let (first, second) = self.queue.as_slices();
                let head = &first[..room.min(first.len())];
                self.output.write(head, gain)?;
                self.output.write(&second[..room - head.len()], gain)?;
                self.queue.drain(..room);
                self.read += room as i64;
                waiting += room;
            }
            if self.queue.len() < self.description.format.frame_size() {
                if !self.drains.is_empty() {
                    self.output.finish()?;
                }
                if self.output.is_idle()? {
                    if !self.drains.is_empty() {
                        news.extend(self.drains.drain(..).map(News::Drained));
                        self.set_running(false, news);
                    } else if self.is_running && self.buffer.start > 0 {
                        self.set_running(false, news);
                        news.push(News::Underflow(self.read));
                    }
                }
            }
        }
        let expected = self.queue.len() + waiting + self.requested;
        let missing = (self.buffer.target as usize).saturating_sub(expected);
        if missing >= self.buffer.least as usize {
            self.requested += missing;
            news.push(News::Request(missing as u32));
        }
        Ok(())
    }

    /// Il volume di PulseAudio cresce con il cubo, come lo sente l'orecchio.
    fn gain(&self) -> [u32; 2] {
        const LOUDEST: u32 = NORMAL + NORMAL / 2;
        let gain = |volume: Option<&u32>| {
            let volume = u64::from(*volume.unwrap_or(&NORMAL).min(&LOUDEST));
            let gain = (volume * volume * volume) >> 32;
            if self.is_muted { 0 } else { gain as u32 }
        };
        [gain(self.volumes.first()), gain(self.volumes.last())]
    }
}

pub(crate) struct Recording<I> {
    pub(crate) description: Description,
    /// Niente mentre è in pausa: il microfono è spento.
    pub(crate) input: Option<I>,
    pub(crate) longest: u32,
    pub(crate) fragment: u32,
    pending: Vec<u8>,
    /// Byte inviati al programma.
    pub(crate) sent: i64,
}

impl<I: Input> Recording<I> {
    pub(crate) fn new(description: Description, longest: u32, fragment: u32) -> Self {
        let mut recording = Self {
            description,
            input: None,
            longest: 0,
            fragment: 0,
            pending: Vec::new(),
            sent: 0,
        };
        recording.set_buffer(longest, fragment);
        recording
    }

    pub(crate) fn set_buffer(&mut self, longest: u32, fragment: u32) {
        /// Un programma che non sceglie non attende comunque a lungo.
        const LONG: Duration = Duration::from_millis(100);
        let frame = self.description.format.frame_size() as u32;
        let whole = |bytes: u32| bytes / frame * frame;
        self.longest = whole(longest.min(LONGEST)).max(frame);
        let most = self.description.bytes(LONG).min(self.longest).max(frame);
        self.fragment = whole(fragment).clamp(frame, most);
    }

    /// Prossima parte da inviare.
    pub(crate) fn next_part(&mut self) -> Result<Option<Vec<u8>>, Refusal> {
        let Some(input) = &mut self.input else {
            return Ok(None);
        };
        if self.pending.len() < self.fragment as usize {
            input.read(&mut self.pending)?;
        }
        let ready = self.pending.len() / self.fragment as usize * self.fragment as usize;
        // Un programma che non legge da molto perde il suono, non la memoria.
        let part: Vec<u8> = self.pending.drain(..ready).collect();
        self.sent += part.len() as i64;
        Ok((!part.is_empty()).then_some(part))
    }

    pub(crate) fn waiting(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn flush(&mut self) {
        self.pending.clear();
    }
}
