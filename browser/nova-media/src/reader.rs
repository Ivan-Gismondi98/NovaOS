//! Legge il file e lo decodifica, un poco prima di quando serve.

use std::collections::VecDeque;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::video::well_known::CODEC_ID_VP9;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, StandardTag};
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase};

use crate::feed::{Cursor, Feed};
use crate::player::{Info, News};
use crate::{Frame, Picture, RATE, audio, picture};

/// Immagini pronte in attesa: in 1080p ciascuna pesa 8 MB.
const PICTURES: usize = 5;
/// Suono pronto in attesa, in secondi.
const SOUND: f64 = 0.6;
/// Un'immagine almeno ogni tanto, in secondi, anche in ritardo.
const SLOWEST: f64 = 0.25;
/// Più pacchetti rovinati di seguito, e ci si ferma.
const MAX_ERRORS: u32 = 100;

/// Ciò che è pronto, e ciò che si chiede.
#[derive(Default)]
pub(crate) struct Ready {
    pub(crate) pictures: VecDeque<(f64, Picture)>,
    /// Suono da un certo istante, senza interruzioni.
    pub(crate) sound: VecDeque<Frame>,
    pub(crate) sound_start: f64,
    pub(crate) is_ended: bool,
    /// Dove è arrivato chi mostra: le immagini precedenti sono in ritardo.
    pub(crate) now: f64,
    /// Dove andare. Si toglie quando comincia a arrivare ciò che c'è da lì.
    pub(crate) seek: Option<f64>,
    /// L'ultimo salto riuscito, finché chi mostra non lo vede.
    pub(crate) landed: Option<f64>,
    pub(crate) is_closed: bool,
}

impl Ready {
    /// C'è abbastanza per cominciare, o per continuare dopo un'attesa.
    pub(crate) fn is_enough(&self, info: &Info) -> bool {
        self.seek.is_none()
            && (self.is_ended
                || self.is_stuffed()
                || (info.size.is_none() || self.pictures.len() >= 2)
                    && (!info.has_sound
                        || self.sound.len() as f64 >= SOUND / 3.0 * f64::from(RATE)))
    }
}

impl Ready {
    /// Nel file ci sono solo immagini, o solo suono, da un pezzo: attendere l'altro non serve.
    pub(crate) fn is_stuffed(&self) -> bool {
        self.pictures.len() >= PICTURES * 4
            || self.sound.len() as f64 >= SOUND * 20.0 * f64::from(RATE)
    }
}

pub(crate) struct Shared {
    ready: Mutex<Ready>,
    pub(crate) changed: Condvar,
}

impl Shared {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            ready: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Ready> {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Un contenuto da decodificare, e il suo orologio.
struct Content<D> {
    track: u32,
    base: TimeBase,
    decoder: D,
}

impl<D> Content<D> {
    fn time(&self, packet: &Packet) -> f64 {
        self.base.calc_time_saturating(packet.pts).as_secs_f64()
    }
}

struct Reader {
    feed: Feed,
    /// L'ultima lettura non ha dato nulla: di solito il file è finito.
    is_over: bool,
    format: Box<dyn FormatReader>,
    video: Option<Content<picture::Decoder>>,
    sound: Option<Content<audio::Decoder>>,
    /// Ciò che viene prima non si mostra: un salto arriva all'immagine chiave precedente.
    from: f64,
    /// L'ultima immagine preparata.
    made: f64,
    /// Letti cercando l'immagine chiave, da decodificare prima degli altri.
    pending: VecDeque<Packet>,
}

/// Legge fino alla chiusura. `tell` riceve [`News::Known`] appena si sa che cosa c'è nel file, oppure l'errore.
pub(crate) fn run(feed: &Feed, shared: &Shared, tell: &dyn Fn(News)) {
    // Una libreria che si interrompe su un file rovinato non deve portare con sé la pagina.
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        let (mut reader, info) = Reader::open(feed)?;
        tell(News::Known(info));
        reader.read(shared)
    }));
    let error = match result {
        Ok(Ok(())) => return,
        Ok(Err(error)) => error,
        Err(_) => "contenuto rovinato".into(),
    };
    let mut ready = shared.lock();
    ready.is_ended = true;
    if !ready.is_closed {
        drop(ready);
        tell(News::Failed(error));
    }
    shared.changed.notify_all();
}

/// Riconosce il file. Dice anche se si può saltare da un punto all'altro.
fn probe(feed: &Feed) -> Result<(Box<dyn FormatReader>, bool), String> {
    let source = Cursor::new(feed.clone()).map_err(|error| error.to_string())?;
    let is_seekable = symphonia::core::io::MediaSource::is_seekable(&source);
    let stream = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());
    let format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| error.to_string())?;
    Ok((format, is_seekable))
}

impl Reader {
    fn open(feed: &Feed) -> Result<(Self, Info), String> {
        let (mut format, is_seekable) = probe(feed)?;
        let mut info = Info {
            is_seekable,
            ..Info::default()
        };
        let track = format.default_track(TrackType::Video).or_else(|| {
            let is_video = |track: &&Track| track.track_type() == Some(TrackType::Video);
            format.tracks().iter().find(is_video)
        });
        let video = track.and_then(|track| {
            let Some(CodecParameters::Video(parameters)) = &track.codec_params else {
                return None;
            };
            if parameters.codec != CODEC_ID_VP9 {
                return None;
            }
            info.size = Some((
                parameters.width.unwrap_or(0).into(),
                parameters.height.unwrap_or(0).into(),
            ));
            info.duration = duration(track);
            Some(Content {
                track: track.id,
                base: track.time_base?,
                decoder: picture::Decoder::new(),
            })
        });
        let sound = format.tracks().iter().find_map(|track| {
            let Some(CodecParameters::Audio(parameters)) = &track.codec_params else {
                return None;
            };
            let decoder = audio::Decoder::new(parameters)?;
            info.has_sound = true;
            info.duration = info.duration.max(duration(track));
            let base = track
                .time_base
                .or_else(|| TimeBase::try_from_recip(parameters.sample_rate?))?;
            Some(Content {
                track: track.id,
                base,
                decoder,
            })
        });
        let whole = format.media_info();
        info.duration = info.duration.or_else(|| {
            let time = whole.time_base?.calc_duration(whole.duration?)?;
            Duration::try_from_secs_f64(time.as_secs_f64()).ok()
        });
        if video.is_none() && sound.is_none() {
            return Err("contenuto in un formato che non si conosce".into());
        }
        if let Some(revision) = format.metadata().skip_to_latest() {
            info.title = revision.media.tags.iter().find_map(|tag| match &tag.std {
                Some(StandardTag::TrackTitle(title)) => Some(title.to_string()),
                _ => None,
            });
        }
        Ok((
            Self {
                feed: feed.clone(),
                format,
                is_over: false,
                video,
                sound,
                from: 0.0,
                made: f64::NEG_INFINITY,
                pending: VecDeque::new(),
            },
            info,
        ))
    }

    fn read(&mut self, shared: &Shared) -> Result<(), String> {
        let mut errors = 0;
        loop {
            let seek = {
                let mut ready = shared.lock();
                loop {
                    if ready.is_closed {
                        return Ok(());
                    }
                    let is_video_full = self.video.is_none() || ready.pictures.len() >= PICTURES;
                    let is_sound_full =
                        self.sound.is_none() || ready.sound.len() as f64 >= SOUND * f64::from(RATE);
                    // Nel file immagini e suono sono mescolati: si continua finché manca uno dei due, senza esagerare.
                    let is_full = is_video_full && is_sound_full || ready.is_stuffed();
                    if ready.seek.is_some() || !is_full && !ready.is_ended {
                        break ready.seek;
                    }
                    ready = shared
                        .changed
                        .wait(ready)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            if let Some(time) = seek {
                self.seek(time);
                let mut ready = shared.lock();
                // Se intanto ne è stato chiesto un altro, si riparte da quello.
                if ready.seek == Some(time) {
                    ready.seek = None;
                    ready.landed = Some(time);
                }
                ready.pictures.clear();
                ready.sound.clear();
                ready.sound_start = time;
                ready.now = time;
                ready.is_ended = false;
                self.made = f64::NEG_INFINITY;
                self.from = time;
                shared.changed.notify_all();
                continue;
            }
            let next = match self.pending.pop_front() {
                Some(packet) => Ok(Some(packet)),
                None => self.next_packet(),
            };
            match next {
                Ok(Some(packet)) => match self.decode(&packet, shared) {
                    Ok(()) => errors = 0,
                    Err(error) if errors >= MAX_ERRORS => return Err(error),
                    Err(_) => errors += 1,
                },
                Ok(None) => {
                    shared.lock().is_ended = true;
                    shared.changed.notify_all();
                }
                Err(Error::DecodeError(_)) if errors < MAX_ERRORS => errors += 1,
                // Un file interrotto finisce dov'è arrivato.
                Err(Error::IoError(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                    shared.lock().is_ended = true;
                    shared.changed.notify_all();
                }
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    fn next_packet(&mut self) -> symphonia::core::errors::Result<Option<Packet>> {
        let next = self.format.next_packet();
        self.is_over = !matches!(next, Ok(Some(_)));
        next
    }

    /// Va all'immagine chiave che precede `time`. Se non si può, si continua da dove si è.
    fn seek(&mut self, time: f64) {
        let track = self
            .video
            .as_ref()
            .map(|video| video.track)
            .or(self.sound.as_ref().map(|sound| sound.track));
        // Opus ha bisogno di qualche pacchetto per tornare a posto: si riparte poco prima.
        let mut back = if self.video.is_none() { 0.1 } else { 0.0 };
        loop {
            // Arrivata alla fine, la libreria per WebM non sa più tornare indietro: si riapre il file.
            if self.is_over
                && let Ok((format, _)) = probe(&self.feed)
            {
                self.format = format;
                self.is_over = false;
            }
            let begin = (time - back).max(0.0);
            let Some(place) = Time::try_from_secs_f64(begin) else {
                return;
            };
            if self
                .format
                .seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time: place,
                        track_id: track,
                    },
                )
                .is_err()
            {
                // Oltre la fine: non c'è altro da mostrare che l'ultimo tratto.
                if back < 0.5 && begin > 0.0 {
                    back += 0.5;
                    continue;
                }
                return;
            }
            self.pending.clear();
            if let Some(sound) = &mut self.sound {
                sound.decoder.reset();
            }
            // La libreria si ferma all'istante chiesto, che di solito non è un'immagine chiave: se prima di quell'istante
            // non ce n'è una, si torna più indietro.
            if self.video.is_none() || self.find_key(time) || begin == 0.0 {
                return;
            }
            back = (back * 2.0).max(2.0);
        }
    }

    /// Legge fino a `time`, tenendo solo ciò che c'è dall'ultima immagine chiave.
    fn find_key(&mut self, time: f64) -> bool {
        let mut has_key = false;
        while let Ok(Some(packet)) = self.next_packet() {
            let Some(video) = &self.video else {
                break;
            };
            if packet.track_id == video.track {
                let is_late = video.time(&packet) > time;
                if !is_late && picture::is_key(&packet.data) {
                    has_key = true;
                    // Il suono si tiene: quello di troppo si salta dopo.
                    self.pending.retain(|old| old.track_id != packet.track_id);
                }
                self.pending.push_back(packet);
                if is_late {
                    break;
                }
            } else {
                self.pending.push_back(packet);
            }
        }
        has_key
    }

    fn decode(&mut self, packet: &Packet, shared: &Shared) -> Result<(), String> {
        if let Some(video) = self
            .video
            .as_mut()
            .filter(|video| video.track == packet.track_id)
        {
            let time = video.time(packet);
            let length = video
                .base
                .calc_duration_saturating(packet.dur)
                .as_secs_f64();
            // L'immagine di quell'istante comincia un poco prima.
            let end = time + length.max(0.02);
            // Se il computer non fa in tempo, quelle in ritardo si saltano. Non tutte: qualcosa si deve vedere.
            let is_late = end < shared.lock().now && time - self.made < SLOWEST;
            let is_wanted = end > self.from && !is_late;
            if let Some(picture) = video.decoder.decode(&packet.data, is_wanted)? {
                self.made = time;
                let mut ready = shared.lock();
                if ready.seek.is_none() {
                    ready.pictures.push_back((time, picture));
                }
                shared.changed.notify_all();
            }
        } else if let Some(sound) = self
            .sound
            .as_mut()
            .filter(|sound| sound.track == packet.track_id)
        {
            let time = sound.time(packet);
            let mut frames = sound.decoder.decode(packet);
            // Ciò che serve solo a far partire il decodificatore, e il riempimento alla fine.
            let trim = |amount| {
                (sound.base.calc_duration_saturating(amount).as_secs_f64() * f64::from(RATE))
                    as usize
            };
            let (start, end) = (trim(packet.trim_start), trim(packet.trim_end));
            frames.truncate(frames.len().saturating_sub(end));
            frames.drain(..start.min(frames.len()));
            let mut ready = shared.lock();
            if ready.seek.is_none() {
                ready.add_sound(time, &frames);
            }
            shared.changed.notify_all();
        }
        Ok(())
    }
}

impl Ready {
    /// Aggiunge suono che nel file comincia a `time`. Un buco diventa silenzio, ciò che c'è già si salta.
    fn add_sound(&mut self, time: f64, frames: &[Frame]) {
        let rate = f64::from(RATE);
        let next = self.sound_start + self.sound.len() as f64 / rate;
        let offset = ((time - next) * rate).round();
        // Gli orari di WebM sono in millesimi: sotto questa differenza valgono i campioni.
        let offset = if offset.abs() < rate * 0.02 && !self.sound.is_empty() {
            0.0
        } else {
            offset
        };
        if offset > 0.0 {
            let silence = (offset as usize).min(RATE as usize * 10);
            self.sound.extend(std::iter::repeat_n([0.0; 2], silence));
        }
        let skip = (-offset).max(0.0) as usize;
        self.sound.extend(frames.iter().skip(skip));
    }

    /// Toglie il suono già consegnato.
    pub(crate) fn take_sound(&mut self, count: usize) -> Vec<Frame> {
        let frames: Vec<_> = self.sound.drain(..count.min(self.sound.len())).collect();
        self.sound_start += frames.len() as f64 / f64::from(RATE);
        frames
    }
}

fn duration(track: &Track) -> Option<Duration> {
    let base = track.time_base?;
    let time = base.calc_duration(track.duration?)?;
    Duration::try_from_secs_f64(time.as_secs_f64()).ok()
}
