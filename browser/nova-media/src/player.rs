//! Mostra le immagini e consegna il suono, insieme.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::feed::Feed;
use crate::reader::{self, Shared};
use crate::source::{LINK, Source};
use crate::{Frame, Picture, RATE};

/// Suono consegnato in anticipo: protegge dai ritardi della finestra che lo riproduce.
const AHEAD: f64 = 0.2;
/// Ogni quanto dire dove si è arrivati.
const POSITION: Duration = Duration::from_millis(100);
/// Quanto passa, in secondi, tra la consegna di un'immagine e la pagina disegnata: la si consegna prima.
const DRAWING: f64 = 0.02;
/// Ogni quanto guardare, se non c'è altro da attendere.
const TICK: Duration = Duration::from_millis(10);
/// In quanti secondi le immagini seguono il suono. Un dispositivo può prenderne 100 o 200 millesimi per volta: seguito
/// alla lettera, il film si fermerebbe e salterebbe più volte al secondo.
const FOLLOWING: f64 = 0.5;
/// Di quanti secondi le immagini possono precedere il suono uscito. Se il suono si ferma, dopo tanto lo attendono.
const FORWARD: f64 = 0.25;
/// Se il suono consegnato non esce per tutto questo tempo, non c'è nessuno che lo riproduce: si prosegue con l'orologio.
const SILENT: Duration = Duration::from_millis(700);

/// Che cosa c'è nel file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub duration: Option<Duration>,
    /// Larghezza e altezza, se c'è un video.
    pub size: Option<(u32, u32)>,
    pub has_sound: bool,
    pub is_seekable: bool,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Known(Info),
    /// La durata è cambiata: senza fine è assente.
    Duration(Option<Duration>),
    Position(f64),
    /// Il primo istante dopo un salto è pronto.
    Seeked(f64),
    Playing,
    Paused,
    /// Si attende il resto del file.
    Waiting,
    Ended,
    Failed(String),
}

/// Dove vanno immagini e notizie.
pub trait Screen: Send + Sync {
    fn show(&self, picture: Picture);
    fn tell(&self, news: News);
}

/// Chi riproduce il suono.
pub trait Speaker: Send + Sync {
    /// Aggiunge suono a quello in attesa.
    fn play(&self, frames: &[Frame]);
    /// Toglie quello in attesa.
    fn hush(&self);
    /// Istanti usciti dall'inizio, senza quelli tolti.
    fn heard(&self) -> u64;
}

#[derive(Clone, Copy)]
struct Wishes {
    is_playing: bool,
    volume: f32,
    is_muted: bool,
    /// La scheda intera è in silenzio.
    is_silenced: bool,
    rate: f64,
    is_closed: bool,
}

impl Wishes {
    fn is_silent(self) -> bool {
        self.is_muted || self.is_silenced || self.volume == 0.0
    }
}

struct State {
    wishes: Mutex<Wishes>,
    changed: Condvar,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Wishes> {
        self.wishes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Wishes)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }
}

/// Un video o un brano in una pagina. Lasciandolo si ferma.
pub struct Player {
    feed: Feed,
    state: Arc<State>,
    shared: Arc<Shared>,
    info: Arc<Mutex<Info>>,
    /// Se il film lo consegna la pagina.
    source: Arc<OnceLock<Source>>,
}

impl Player {
    /// Comincia a leggere, fermo.
    #[must_use]
    pub fn new(feed: Feed, screen: Arc<dyn Screen>, speaker: Arc<dyn Speaker>) -> Self {
        let wishes = Wishes {
            is_playing: false,
            volume: 1.0,
            is_muted: false,
            is_silenced: false,
            rate: 1.0,
            is_closed: false,
        };
        let state = Arc::new(State {
            wishes: Mutex::new(wishes),
            changed: Condvar::new(),
        });
        let shared = Shared::new();
        let info = Arc::new(Mutex::new(Info::default()));
        let source = Arc::<OnceLock<Source>>::default();
        let (own_feed, own_shared, own_state, own_info, own_source) = (
            feed.clone(),
            shared.clone(),
            state.clone(),
            info.clone(),
            source.clone(),
        );
        thread::spawn(move || {
            if let Some(found) = own_feed.peek(LINK).as_deref().and_then(Source::find) {
                found.attach(&own_shared);
                let _ = own_source.set(found);
            }
            reader::run(&own_feed, own_source.get(), &own_shared, &|news| {
                if let News::Duration(duration) = &news {
                    let mut info = own_info.lock().unwrap_or_else(PoisonError::into_inner);
                    info.duration = *duration;
                }
                if let News::Known(known) = &news {
                    own_info
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone_from(known);
                    screen.tell(news.clone());
                    let stage = Stage::new(known.clone(), screen.clone(), speaker.clone());
                    let (state, shared) = (own_state.clone(), own_shared.clone());
                    thread::spawn(move || stage.run(&state, &shared));
                    return;
                }
                screen.tell(news);
            });
        });
        Self {
            feed,
            state,
            shared,
            info,
            source,
        }
    }

    pub fn play(&self) {
        self.state.change(|wishes| wishes.is_playing = true);
    }

    pub fn pause(&self) {
        self.state.change(|wishes| wishes.is_playing = false);
    }

    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.state.lock().is_playing
    }

    /// Volume da 0 a 1.
    pub fn set_volume(&self, volume: f64) {
        self.state
            .change(|wishes| wishes.volume = volume.clamp(0.0, 1.0) as f32);
    }

    #[must_use]
    pub fn volume(&self) -> f64 {
        self.state.lock().volume.into()
    }

    pub fn set_muted(&self, is_muted: bool) {
        self.state.change(|wishes| wishes.is_muted = is_muted);
    }

    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.state.lock().is_muted
    }

    /// Silenzio deciso da fuori della pagina.
    pub fn set_silenced(&self, is_silenced: bool) {
        self.state.change(|wishes| wishes.is_silenced = is_silenced);
    }

    pub fn set_rate(&self, rate: f64) {
        self.state.change(|wishes| {
            wishes.rate = if rate.is_finite() {
                rate.clamp(0.0, 4.0)
            } else {
                1.0
            }
        });
    }

    #[must_use]
    pub fn rate(&self) -> f64 {
        self.state.lock().rate
    }

    /// Va a `time`, in secondi. Finito, arriva [`News::Seeked`].
    pub fn seek(&self, time: f64) {
        self.shared.lock().seek = Some(if time.is_finite() { time.max(0.0) } else { 0.0 });
        self.shared.changed.notify_all();
        self.state.changed.notify_all();
    }

    /// Parti già arrivate, in secondi. Il file dà solo i byte: la proporzione è la stima di tutti i browser semplici.
    #[must_use]
    pub fn buffered(&self) -> Vec<Range<f64>> {
        if let Some(source) = self.source.get() {
            return source.whole_buffered();
        }
        let duration = self
            .info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .duration;
        let (parts, size) = self.feed.received();
        let (Some(duration), Some(size)) = (duration, size) else {
            return Vec::new();
        };
        let time = |byte: u64| byte as f64 / size as f64 * duration.as_secs_f64();
        let mut ranges: Vec<Range<f64>> = Vec::new();
        for part in parts.into_iter().filter(|part| !part.is_empty()) {
            let range = time(part.start)..time(part.end.min(size));
            match ranges.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => ranges.push(range),
            }
        }
        ranges
    }

    /// Istanti a cui si può andare.
    #[must_use]
    pub fn seekable(&self) -> Option<Range<f64>> {
        let info = self.info.lock().unwrap_or_else(PoisonError::into_inner);
        // Una trasmissione senza fine arriva fin dove è stata consegnata.
        if let Some(source) = self.source.get()
            && info.is_seekable
            && info.duration.is_none()
        {
            return source.whole_buffered().last().map(|range| 0.0..range.end);
        }
        info.duration
            .filter(|_| info.is_seekable)
            .map(|duration| 0.0..duration.as_secs_f64())
    }

    #[must_use]
    pub fn feed(&self) -> &Feed {
        &self.feed
    }

    pub fn close(&self) {
        self.feed.close();
        self.shared.lock().is_closed = true;
        self.shared.changed.notify_all();
        self.state.change(|wishes| wishes.is_closed = true);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.close();
    }
}

/// Il thread che mostra.
struct Stage {
    info: Info,
    screen: Arc<dyn Screen>,
    speaker: Arc<dyn Speaker>,
    /// Dove si è, quando si è cominciato a contare da `since`.
    base: f64,
    /// Quando si è cominciato. Assente se si è fermi.
    since: Option<Instant>,
    rate: f64,
    /// Suono consegnato e uscito quando si è cominciato.
    sent: u64,
    heard: u64,
    /// L'ultimo suono uscito, e quando lo si è visto.
    last_heard: (u64, Instant),
    /// Quanto il suono è avanti rispetto all'orologio del computer, di solito meno di zero, e quando lo si è misurato.
    lead: Option<(f64, Instant)>,
    /// Mai indietro senza un salto.
    position: f64,
    /// La fine di un film consegnato dalla pagina, quando non arriva altro: non si va oltre.
    end: f64,
    told: Instant,
    /// Parte di campione rimasta, a una velocità diversa da 1.
    rest: f64,
    /// L'ultimo suono consegnato, com'era nel file: se ci si ferma, quello non ancora uscito si riprende.
    recent: VecDeque<Frame>,
    /// Il suono non esce: lo si butta, e il tempo è quello del computer.
    is_deaf: bool,
    /// In silenzio non si consegna nulla.
    is_silent: bool,
}

impl Stage {
    fn new(info: Info, screen: Arc<dyn Screen>, speaker: Arc<dyn Speaker>) -> Self {
        let now = Instant::now();
        let heard = speaker.heard();
        Self {
            info,
            screen,
            speaker,
            base: 0.0,
            since: None,
            rate: 1.0,
            sent: heard,
            heard,
            last_heard: (heard, now),
            lead: None,
            position: 0.0,
            end: f64::INFINITY,
            told: now,
            rest: 0.0,
            recent: VecDeque::new(),
            is_deaf: false,
            is_silent: false,
        }
    }

    /// Comincia a contare da dove si è, o dal suono che esce per primo se è lì vicino: così restano insieme.
    fn start(&mut self, sound: Option<f64>) {
        let near = sound.filter(|sound| (sound - self.position).abs() < 1.0);
        self.base = near.unwrap_or(self.position);
        self.is_deaf = self.is_silent;
        self.heard = self.speaker.heard();
        self.sent = self.heard;
        self.since = Some(Instant::now());
        self.last_heard = (self.heard, Instant::now());
        self.lead = None;
    }

    /// Si ferma dove è arrivato il suono, e riprende da lì quello non ancora uscito.
    fn stop(&mut self) {
        self.since = None;
        self.speaker.hush();
        self.rest = 0.0;
        self.recent.clear();
    }

    /// Dove si è. Il tempo avanza con l'orologio del computer, e quello del suono lo corregge poco per volta.
    fn now(&mut self) -> f64 {
        let Some(since) = self.since else {
            return self.position;
        };
        let now = Instant::now();
        let heard = self.speaker.heard();
        if heard != self.last_heard.0 {
            self.last_heard = (heard, now);
        }
        let quiet = now - self.last_heard.1;
        let has_sound = self.sent > self.heard;
        let time = if has_sound && quiet < SILENT {
            if heard <= self.heard {
                // Prima che esca il primo suono si è ancora all'inizio.
                self.base
            } else {
                let mut played = (heard.min(self.sent) - self.heard) as f64 / f64::from(RATE);
                if heard >= self.sent {
                    // Il suono consegnato è finito, il film forse no.
                    played += quiet.as_secs_f64();
                }
                let elapsed = (now - since).as_secs_f64();
                let found = played - elapsed;
                let lead = self.lead.map_or(found, |(lead, before)| {
                    let part = 1.0 - (-(now - before).as_secs_f64() / FOLLOWING).exp();
                    lead + (found - lead) * part
                });
                self.lead = Some((lead, now));
                self.base + (elapsed + lead).clamp(0.0, played + FORWARD) * self.rate
            }
        } else if has_sound {
            // Il suono non esce: si riparte da qui con l'orologio.
            self.base = self.position;
            self.since = Some(Instant::now());
            self.speaker.hush();
            self.heard = self.speaker.heard();
            self.sent = self.heard;
            self.is_deaf = true;
            self.position
        } else {
            self.base + since.elapsed().as_secs_f64() * self.rate
        };
        self.position = self.position.max(time).min(self.end);
        self.position
    }

    fn run(mut self, state: &State, shared: &Shared) {
        // Ciò che si è detto per ultimo.
        let mut told: Option<News> = None;
        let mut is_waiting = true;
        let mut is_first = true;
        let mut target: Option<f64> = None;
        let mut has_ended = false;
        loop {
            let wishes = *state.lock();
            if wishes.is_closed {
                self.speaker.hush();
                return;
            }
            let mut ready = shared.lock();
            if let Some(time) = ready.seek.or(ready.landed.take()) {
                // Un salto: ciò che si stava mostrando non serve più.
                self.stop();
                self.position = time;
                target = Some(time);
                is_waiting = true;
                is_first = true;
                has_ended = false;
                // Un salto alla fine fa finire il film un'altra volta, e va detto anche allora.
                told = told.filter(|told| *told != News::Ended);
                if ready.seek.is_some() {
                    let _ = shared.changed.wait_timeout(ready, TICK);
                    continue;
                }
            }
            if (wishes.rate - self.rate).abs() > 1e-9 || wishes.is_silent() != self.is_silent {
                self.now();
                self.rewind(&mut ready);
                self.stop();
                self.rate = wishes.rate;
                self.is_silent = wishes.is_silent();
            }
            // Un file finito prima del previsto, o un salto oltre la fine.
            let is_enough = ready.is_enough(&self.info);
            self.end = ready
                .duration
                .filter(|_| ready.is_ended)
                .unwrap_or(f64::INFINITY);
            if is_waiting && is_enough {
                is_waiting = false;
                if let Some(time) = target.take() {
                    self.screen.tell(News::Seeked(time));
                }
            }
            if is_first && !is_waiting {
                is_first = false;
                // Da fermi si vede la prima immagine.
                if let Some((_, picture)) = ready.pictures.front() {
                    self.screen.show(picture.clone());
                }
            }
            let is_running = wishes.is_playing && !is_waiting && !has_ended && self.rate > 0.0;
            if is_running && self.since.is_none() {
                let has_sound = !self.is_silent && !ready.sound.is_empty();
                self.start(has_sound.then_some(ready.sound_start));
            } else if !is_running && self.since.is_some() {
                self.now();
                self.rewind(&mut ready);
                self.stop();
            }
            let mut next = Instant::now() + TICK;
            let mut picture = None;
            if is_running {
                self.send(&mut ready, wishes);
                let now = self.now();
                let soon = now + DRAWING * self.rate;
                while ready
                    .pictures
                    .front()
                    .is_some_and(|(time, _)| *time <= soon)
                {
                    picture = ready.pictures.pop_front();
                }
                if let Some((time, _)) = ready.pictures.front() {
                    let left = (time - soon) / self.rate;
                    next = next.min(Instant::now() + Duration::from_secs_f64(left.clamp(0.0, 1.0)));
                }
                ready.now = now;
                // Una pausa nel suono si nota più di un'immagine saltata: se mancano solo le immagini si continua.
                let is_empty = !ready.is_stuffed()
                    && if self.info.has_sound && !ready.has_all_sound {
                        ready.sound.is_empty() && self.sent <= self.speaker.heard()
                            || ready.is_missing && ready.pictures.is_empty()
                    } else {
                        ready.pictures.is_empty()
                    };
                if ready.is_ended && ready.pictures.is_empty() && ready.sound.is_empty() {
                    let is_silent =
                        self.sent <= self.speaker.heard() || self.last_heard.1.elapsed() > SILENT;
                    // L'ultima immagine resta per il suo tempo.
                    let known = self.info.duration.map(|duration| duration.as_secs_f64());
                    let end = ready.duration.or(known).unwrap_or(now);
                    if is_silent
                        && (now >= end - 0.02
                            || now >= end.min(ready.sound_start) && self.info.has_sound)
                    {
                        has_ended = true;
                        self.position = self.position.max(end).min(self.end);
                    }
                } else if is_empty && !ready.is_ended {
                    is_waiting = true;
                }
            }
            shared.changed.notify_all();
            drop(ready);
            if let Some((_, picture)) = picture {
                self.screen.show(picture);
            }
            if is_running && self.told.elapsed() >= POSITION
                || has_ended && told != Some(News::Ended)
            {
                self.told = Instant::now();
                self.screen.tell(News::Position(self.position));
            }
            let news = if has_ended {
                News::Ended
            } else if is_waiting {
                News::Waiting
            } else if wishes.is_playing {
                News::Playing
            } else {
                News::Paused
            };
            // Prima dei primi contenuti non c'è ancora nulla da dire.
            if told.as_ref() != Some(&news) && !(is_waiting && told.is_none()) {
                self.screen.tell(news.clone());
                told = Some(news);
            }
            let wait = next.saturating_duration_since(Instant::now());
            let wishes = state.lock();
            if !wishes.is_closed {
                let _ = state.changed.wait_timeout(wishes, wait);
            }
        }
    }

    /// Consegna il suono che serve, un poco prima.
    fn send(&mut self, ready: &mut reader::Ready, wishes: Wishes) {
        if self.is_deaf {
            let late = (self.position - ready.sound_start) * f64::from(RATE);
            ready.take_sound(late.max(0.0) as usize);
            return;
        }
        let waiting = self.sent.saturating_sub(self.speaker.heard()) as f64 / f64::from(RATE);
        let count = ((AHEAD - waiting) * f64::from(RATE)) as i64;
        // Mai a briciole.
        if count < i64::from(RATE / 100) {
            return;
        }
        let frames = if (self.rate - 1.0).abs() < 1e-9 {
            let frames = ready.take_sound(count as usize);
            self.recent.extend(&frames);
            let old = self.recent.len().saturating_sub(RATE as usize / 2);
            self.recent.drain(..old);
            frames
        } else {
            self.recent.clear();
            self.stretch(ready, count as usize)
        };
        if frames.is_empty() {
            return;
        }
        let frames: Vec<Frame> = frames
            .iter()
            .map(|frame| frame.map(|sample| sample * wishes.volume))
            .collect();
        self.sent += frames.len() as u64;
        self.speaker.play(&frames);
    }

    /// Più in fretta o più piano, come un nastro: cambia anche l'altezza.
    fn stretch(&mut self, ready: &mut reader::Ready, count: usize) -> Vec<Frame> {
        let mut output = Vec::with_capacity(count);
        while output.len() < count {
            let index = self.rest as usize;
            let Some(one) = ready.sound.get(index) else {
                break;
            };
            // Alla fine del file manca il campione dopo l'ultimo.
            let last = ready.is_ended.then_some(one);
            let Some(other) = ready.sound.get(index + 1).or(last) else {
                break;
            };
            let part = self.rest.fract() as f32;
            output.push([0, 1].map(|side| one[side] * (1.0 - part) + other[side] * part));
            self.rest += self.rate;
        }
        let used = (self.rest as usize).min(ready.sound.len());
        ready.take_sound(used);
        self.rest -= used as f64;
        output
    }

    /// Rimette in attesa il suono consegnato e non uscito. Se non lo si ha più è silenzio: immagini e suono restano insieme.
    fn rewind(&mut self, ready: &mut reader::Ready) {
        if !self.info.has_sound || self.sent <= self.heard {
            return;
        }
        // Le immagini possono essere un poco avanti o indietro: conta il suono.
        let heard = self.speaker.heard().clamp(self.heard, self.sent);
        let gap = ((self.sent - heard) as f64 * self.rate).round() as usize;
        for _ in 0..gap.min(RATE as usize) {
            ready
                .sound
                .push_front(self.recent.pop_back().unwrap_or_default());
            ready.sound_start -= 1.0 / f64::from(RATE);
        }
    }
}
