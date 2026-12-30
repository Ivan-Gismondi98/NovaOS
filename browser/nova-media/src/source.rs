//! Un film che la pagina consegna a tratti, in qualunque ordine (Media Source Extensions).
//!
//! La pagina riempie i [`Source`], il lettore ne prende ciò che serve all'istante in cui è arrivato. Tra i due c'è solo un
//! nome segreto: chi lo conosce collega un lettore, e chi non lo conosce non può indovinarlo.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::ops::{Bound, Range};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::formats::{Contents, source_contents};
use crate::mp4;
use crate::reader::Shared;
use crate::webm::{self, Block, Codec, Piece, Start, Track};

/// Il file che la pagina dà al lettore comincia così, e poi ha il nome.
const MAGIC: &str = "NOVA-MEDIA-SOURCE:";
/// Lunghezza di [`Source::link`].
pub(crate) const LINK: usize = MAGIC.len() + 32;
/// Byte conservati per ogni consegna. Oltre, la pagina deve attendere o togliere qualcosa.
const VIDEO: usize = 60 << 20;
const SOUND: usize = 8 << 20;
/// Ciò che si è già visto da poco resta, per tornare indietro in fretta. In milionesimi di secondo, come tutti gli istanti.
const BEHIND: i64 = 10_000_000;
/// Consegne nello stesso film.
const MAX_BUFFERS: usize = 16;
/// Senza un'altra indicazione, 25 immagini al secondo.
const DURATION: i64 = 40_000;
const SECOND: f64 = 1e6;

static SOURCES: Mutex<Vec<(String, Weak<Inner>)>> = Mutex::new(Vec::new());

/// Perché un tratto non si è potuto aggiungere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Non c'è posto: ciò che è già arrivato resta.
    Full,
    /// Non è un film che si conosce.
    Damaged(String),
}

/// Come è finita la consegna.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    /// Può arrivare altro.
    #[default]
    Open,
    Complete,
    Failed,
}

pub(crate) struct Sample {
    pub(crate) data: Arc<[u8]>,
    pub(crate) duration: i64,
    is_key: bool,
    /// Le immagini che si capiscono a partire dalla stessa immagine chiave.
    group: u64,
    pub(crate) track: Arc<Track>,
}

/// Ciò che c'è di un contenuto, in ordine di tempo.
struct Store {
    track: Arc<Track>,
    samples: BTreeMap<i64, Sample>,
    size: usize,
    /// L'ultimo aggiunto: istante e durata.
    last: Option<(i64, i64)>,
    needs_key: bool,
    group: u64,
}

impl Store {
    fn new(track: Track) -> Self {
        Self {
            track: Arc::new(track),
            samples: BTreeMap::new(),
            size: 0,
            last: None,
            needs_key: true,
            group: 0,
        }
    }

    /// Distanza tra due contenuti che non si nota: gli istanti sono in millesimi, e una consegna può cominciare poco dopo l'altra.
    fn gap(sample: &Sample) -> i64 {
        (sample.duration * 2).clamp(20_000, 125_000)
    }

    fn remove(&mut self, range: Range<i64>) {
        if range.is_empty() {
            return;
        }
        let mut old: Vec<i64> = self
            .samples
            .range(range.clone())
            .map(|(time, _)| *time)
            .collect();
        // Quelle che seguono non si capiscono senza le tolte.
        if !old.is_empty() {
            let next = self.samples.range(range.end..);
            old.extend(
                next.take_while(|(_, sample)| !sample.is_key)
                    .map(|(time, _)| *time),
            );
        }
        for time in old {
            if let Some(sample) = self.samples.remove(&time) {
                self.size -= sample.data.len();
            }
        }
    }

    fn add(&mut self, time: i64, block: Block, groups: &mut u64) {
        let length = block
            .duration
            .filter(|duration| *duration > 0)
            .or_else(|| {
                (self.track.codec == Codec::Opus)
                    .then(|| webm::opus_duration(&block.data))
                    .flatten()
            })
            .or(self.track.duration)
            .or_else(|| Some(self.last?.1))
            .unwrap_or(DURATION);
        // Un salto nel tempo comincia un altro tratto.
        if let Some((last, before)) = self.last
            && (time <= last || time > last + before * 2 + 100_000)
        {
            self.last = None;
            self.needs_key = true;
        }
        if self.needs_key && !block.is_key {
            return;
        }
        self.needs_key = false;
        if block.is_key {
            *groups += 1;
            self.group = *groups;
        }
        let start = self.last.map_or(time, |(last, _)| last + 1);
        if let Some((last, _)) = self.last
            && let Some(sample) = self.samples.get_mut(&last)
        {
            // Ora si sa quanto è durato davvero quello prima.
            sample.duration = time - last;
        }
        // Un poco meno della durata: gli istanti sono arrotondati, e non si deve togliere il contenuto dopo.
        self.remove(start..time + (length * 3 / 4).max(1));
        self.last = Some((time, length));
        self.size += block.data.len();
        let sample = Sample {
            data: block.data,
            duration: length,
            is_key: block.is_key,
            group: self.group,
            track: self.track.clone(),
        };
        self.samples.insert(time, sample);
    }

    fn ranges(&self) -> Vec<Range<i64>> {
        let mut ranges: Vec<Range<i64>> = Vec::new();
        let mut gap = 0;
        for (time, sample) in &self.samples {
            let end = time + sample.duration;
            match ranges.last_mut() {
                Some(last) if *time <= last.end + gap => last.end = last.end.max(end),
                _ => ranges.push(*time..end),
            }
            gap = Self::gap(sample);
        }
        ranges
    }

    fn end(&self) -> Option<i64> {
        let (time, sample) = self.samples.last_key_value()?;
        Some(time + sample.duration)
    }

    fn key_before(&self, time: i64) -> Option<(i64, &Sample)> {
        let mut before = self.samples.range(..=time).rev();
        before
            .find(|(_, sample)| sample.is_key)
            .map(|(time, sample)| (*time, sample))
    }

    /// Fa posto togliendo ciò che si è già visto.
    fn forget(&mut self, now: i64, wanted: usize, limit: usize) {
        while self.size + wanted > limit {
            let Some(first) = self.samples.keys().next().copied() else {
                return;
            };
            let after = self.samples.range(first + 1..);
            let Some(next) = after
                .filter(|(_, sample)| sample.is_key)
                .map(|(time, _)| *time)
                .next()
                .filter(|next| *next < now - BEHIND)
            else {
                return;
            };
            self.remove(first..next);
        }
    }
}

/// Legge i tratti, secondo il tipo detto dalla pagina.
enum Parser {
    Webm(webm::Parser),
    Mp4(mp4::Parser),
}

impl Parser {
    fn new(contents: &Contents) -> Self {
        if contents.is_mp4 {
            Self::Mp4(mp4::Parser::new())
        } else {
            Self::Webm(webm::Parser::new())
        }
    }

    fn push(&mut self, data: &[u8]) -> Result<Vec<Piece>, String> {
        match self {
            Self::Webm(parser) => parser.push(data),
            Self::Mp4(parser) => parser.push(data),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Webm(parser) => parser.reset(),
            Self::Mp4(parser) => parser.reset(),
        }
    }
}

struct Buffer {
    id: u32,
    parser: Parser,
    /// Che cosa contiene, secondo il tipo detto dalla pagina.
    has_video: bool,
    has_sound: bool,
    video: Option<Store>,
    sound: Option<Store>,
    offset: i64,
    window: Range<i64>,
    /// Ogni tratto comincia dove finisce il precedente, qualunque istante dica.
    is_sequence: bool,
    /// Dove comincia il prossimo tratto, in sequenza.
    begin: Option<i64>,
}

impl Buffer {
    fn stores(&mut self) -> impl Iterator<Item = &mut Store> {
        self.video.iter_mut().chain(&mut self.sound)
    }

    fn is_known(&self) -> bool {
        self.video.is_some() || self.sound.is_some()
    }

    fn start(&mut self, start: Start) -> Result<(), String> {
        let update = |own: &mut Option<Store>, track: Option<Track>, is_wanted| {
            let Some(track) = track.filter(|_| is_wanted) else {
                return own.is_none();
            };
            match own {
                None => *own = Some(Store::new(track)),
                Some(store) if *store.track != track => {
                    store.track = Arc::new(track);
                    store.needs_key = true;
                }
                Some(_) => {}
            }
            true
        };
        let is_first = !self.is_known();
        let is_good = update(&mut self.video, start.video, self.has_video)
            & update(&mut self.sound, start.sound, self.has_sound);
        if !is_good || is_first && !self.is_known() {
            return Err("l'inizio non ha i contenuti attesi".into());
        }
        Ok(())
    }

    fn block(&mut self, block: Block, groups: &mut u64) {
        let is_of = |store: &&mut Store| store.track.number == block.track;
        let Some(store) = self.video.iter_mut().chain(&mut self.sound).find(is_of) else {
            return;
        };
        if self.is_sequence
            && let Some(begin) = self.begin.take()
        {
            self.offset = begin - block.time;
        }
        let time = block.time.saturating_add(self.offset);
        if !self.window.contains(&time) {
            store.needs_key = true;
            return;
        }
        store.add(time, block, groups);
    }

    /// Ciò che si può mostrare per intero: immagini e suono insieme. Alla fine il più corto vale fino in fondo.
    fn ranges(&self, end: Option<i64>) -> Vec<Range<i64>> {
        let parts = self.video.iter().chain(&self.sound).map(|store| {
            let mut ranges = store.ranges();
            if let (Some(end), Some(last)) = (end, ranges.last_mut()) {
                last.end = last.end.max(end);
            }
            ranges
        });
        parts
            .reduce(|one, other| both(&one, &other))
            .unwrap_or_default()
    }
}

/// Gli istanti che stanno in tutti e due gli elenchi.
fn both(one: &[Range<i64>], other: &[Range<i64>]) -> Vec<Range<i64>> {
    one.iter()
        .flat_map(|a| other.iter().map(|b| a.start.max(b.start)..a.end.min(b.end)))
        .filter(|range| !range.is_empty())
        .collect()
}

#[derive(Default)]
struct State {
    buffers: Vec<Buffer>,
    groups: u64,
    next: u32,
    /// In secondi. Senza fine è infinito, e finché non si sa è assente.
    duration: Option<f64>,
    end: End,
    /// Chi lo mostra.
    reader: Weak<Shared>,
}

impl State {
    fn end(&self) -> Option<i64> {
        self.buffers
            .iter()
            .flat_map(|buffer| buffer.video.iter().chain(&buffer.sound))
            .filter_map(Store::end)
            .max()
    }

    fn end_if_over(&self) -> Option<i64> {
        (self.end != End::Open).then(|| self.end()).flatten()
    }
}

#[derive(Default)]
struct Inner(Mutex<State>);

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Un film consegnato dalla pagina. Le copie sono lo stesso film.
#[derive(Clone)]
pub struct Source {
    inner: Arc<Inner>,
    name: String,
}

fn micros(time: f64) -> i64 {
    // Anche l'infinito ha un posto, e resta lontano dai limiti.
    (time * SECOND).clamp(-1e17, 1e17) as i64
}

impl Default for Source {
    fn default() -> Self {
        Self::new()
    }
}

impl Source {
    #[must_use]
    pub fn new() -> Self {
        // Le chiavi di `RandomState` vengono dal sistema, e il risultato non le fa capire.
        let part = || RandomState::new().hash_one(0);
        let name = format!("{:016x}{:016x}", part(), part());
        let inner = Arc::<Inner>::default();
        let mut sources = SOURCES.lock().unwrap_or_else(PoisonError::into_inner);
        sources.retain(|(_, source)| source.strong_count() > 0);
        sources.push((name.clone(), Arc::downgrade(&inner)));
        Self { inner, name }
    }

    /// Il contenuto del file da dare al lettore, perché mostri questo film.
    #[must_use]
    pub fn link(&self) -> String {
        format!("{MAGIC}{}", self.name)
    }

    pub(crate) fn find(link: &[u8]) -> Option<Self> {
        let name = link.strip_prefix(MAGIC.as_bytes())?;
        let sources = SOURCES.lock().unwrap_or_else(PoisonError::into_inner);
        let (name, source) = sources.iter().find(|(own, _)| own.as_bytes() == name)?;
        Some(Self {
            inner: source.upgrade()?,
            name: name.clone(),
        })
    }

    /// Cambia qualcosa, e lo dice al lettore.
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.inner.lock();
        let result = change(&mut state);
        let reader = state.reader.upgrade();
        drop(state);
        if let Some(reader) = reader {
            reader.lock().changes += 1;
            reader.changed.notify_all();
        }
        result
    }

    fn change_buffer<T>(&self, id: u32, change: impl FnOnce(&mut Buffer) -> T) -> Option<T> {
        self.change(|state| {
            let buffer = state.buffers.iter_mut().find(|buffer| buffer.id == id)?;
            Some(change(buffer))
        })
    }

    /// Prepara una consegna di questo tipo. Assente se non si può riprodurre, o se ce ne sono troppe.
    #[must_use]
    pub fn add_buffer(&self, kind: &str) -> Option<u32> {
        let contents = source_contents(kind)?;
        self.change(|state| {
            if state.buffers.len() >= MAX_BUFFERS {
                return None;
            }
            state.next += 1;
            state.buffers.push(Buffer {
                id: state.next,
                parser: Parser::new(&contents),
                has_video: contents.has_video,
                has_sound: contents.has_sound,
                video: None,
                sound: None,
                offset: 0,
                window: 0..i64::MAX,
                is_sequence: false,
                begin: None,
            });
            Some(state.next)
        })
    }

    /// La stessa consegna continua con un altro tipo. `false` se non si può riprodurre.
    #[must_use]
    pub fn change_type(&self, id: u32, kind: &str) -> bool {
        let Some(contents) = source_contents(kind) else {
            return false;
        };
        let (has_video, has_sound) = (contents.has_video, contents.has_sound);
        self.abort(id);
        self.change_buffer(id, |buffer| {
            buffer.parser = Parser::new(&contents);
            // Ciò che è già arrivato resta, e quindi anche ciò che deve arrivare è dello stesso genere.
            let is_same = (!buffer.is_known())
                || (has_video, has_sound) == (buffer.video.is_some(), buffer.sound.is_some());
            if is_same {
                (buffer.has_video, buffer.has_sound) = (has_video, has_sound);
            }
            is_same
        })
        .unwrap_or(false)
    }

    /// Toglie tutto: la pagina non consegna più nulla.
    pub fn clear(&self) {
        self.change(|state| {
            state.buffers = Vec::new();
            state.duration = None;
            state.end = End::Open;
        });
    }

    pub fn remove_buffer(&self, id: u32) {
        self.change(|state| state.buffers.retain(|buffer| buffer.id != id));
    }

    /// Aggiunge un tratto.
    ///
    /// # Errors
    ///
    /// [`Refusal::Full`] se non c'è posto, e allora non si aggiunge nulla.
    pub fn append(&self, id: u32, data: &[u8]) -> Result<(), Refusal> {
        let reader = self.inner.lock().reader.upgrade();
        let now = micros(reader.map_or(0.0, |reader| reader.lock().now));
        self.change(|state| {
            let State {
                buffers,
                groups,
                duration,
                ..
            } = state;
            let Some(buffer) = buffers.iter_mut().find(|buffer| buffer.id == id) else {
                return Ok(());
            };
            let limit = if buffer.has_video { VIDEO } else { SOUND };
            let mut size = data.len();
            for store in buffer.stores() {
                store.forget(now, size, limit);
                size += store.size;
            }
            if size > limit && size > data.len() {
                return Err(Refusal::Full);
            }
            let pieces = buffer.parser.push(data).map_err(Refusal::Damaged)?;
            for piece in pieces {
                match piece {
                    Piece::Start(start) => {
                        let length = start.duration.unwrap_or(f64::INFINITY);
                        duration.get_or_insert(length);
                        buffer.start(start).map_err(Refusal::Damaged)?;
                    }
                    Piece::Block(_) if !buffer.is_known() => {
                        return Err(Refusal::Damaged("contenuto senza inizio".into()));
                    }
                    Piece::Block(block) => buffer.block(block, groups),
                }
            }
            Ok(())
        })
    }

    /// Dimentica ciò che è arrivato a metà.
    pub fn abort(&self, id: u32) {
        self.change_buffer(id, |buffer| {
            buffer.parser.reset();
            if buffer.is_sequence {
                buffer.begin = buffer
                    .stores()
                    .filter_map(|store| store.last)
                    .map(|last| last.0 + last.1)
                    .max();
            }
            for store in buffer.stores() {
                store.last = None;
                store.needs_key = true;
            }
        });
    }

    /// Toglie un tratto, in secondi.
    pub fn remove(&self, id: u32, range: Range<f64>) {
        self.change_buffer(id, |buffer| {
            for store in buffer.stores() {
                store.remove(micros(range.start)..micros(range.end));
                // Ciò che arriva dopo non può appoggiarsi a ciò che non c'è più.
                if store
                    .last
                    .is_some_and(|(last, _)| !store.samples.contains_key(&last))
                {
                    store.last = None;
                    store.needs_key = true;
                }
            }
        });
    }

    pub fn set_offset(&self, id: u32, offset: f64) {
        self.change_buffer(id, |buffer| {
            buffer.offset = micros(offset);
            if buffer.is_sequence {
                buffer.begin = Some(buffer.offset);
            }
        });
    }

    #[must_use]
    pub fn offset(&self, id: u32) -> f64 {
        self.change_buffer(id, |buffer| buffer.offset as f64 / SECOND)
            .unwrap_or(0.0)
    }

    /// Ciò che sta fuori da questi istanti non si aggiunge.
    pub fn set_window(&self, id: u32, window: Range<f64>) {
        self.change_buffer(id, |buffer| {
            buffer.window = micros(window.start)..micros(window.end);
        });
    }

    pub fn set_sequence(&self, id: u32, is_sequence: bool) {
        self.change_buffer(id, |buffer| {
            buffer.is_sequence = is_sequence;
            buffer.begin = is_sequence.then(|| {
                let last = buffer.stores().filter_map(|store| store.last);
                last.map(|last| last.0 + last.1).max().unwrap_or(0)
            });
        });
    }

    /// Gli istanti già arrivati di una consegna, in secondi.
    #[must_use]
    pub fn buffered(&self, id: u32) -> Vec<Range<f64>> {
        let state = self.inner.lock();
        let end = state.end_if_over();
        let buffer = state.buffers.iter().find(|buffer| buffer.id == id);
        seconds(&buffer.map_or_else(Vec::new, |buffer| buffer.ranges(end)))
    }

    /// Gli istanti che si possono mostrare: quelli arrivati in tutte le consegne.
    #[must_use]
    pub fn whole_buffered(&self) -> Vec<Range<f64>> {
        let state = self.inner.lock();
        let end = state.end_if_over();
        let parts = state
            .buffers
            .iter()
            .filter(|buffer| buffer.is_known())
            .map(|buffer| buffer.ranges(end));
        seconds(
            &parts
                .reduce(|one, other| both(&one, &other))
                .unwrap_or_default(),
        )
    }

    /// Durata in secondi: infinita se non si conosce la fine, assente finché non è arrivato nulla.
    #[must_use]
    pub fn duration(&self) -> Option<f64> {
        self.inner.lock().duration
    }

    pub fn set_duration(&self, duration: f64) {
        self.change(|state| state.duration = Some(duration.max(0.0)));
    }

    /// Dice se arriva altro. Alla fine la durata è quella di ciò che è arrivato.
    pub fn set_end(&self, end: End) {
        self.change(|state| {
            state.end = end;
            if end == End::Complete
                && let Some(last) = state.end()
            {
                state.duration = Some(last as f64 / SECOND);
            }
        });
    }

    #[must_use]
    pub fn end(&self) -> End {
        self.inner.lock().end
    }

    /// Quanti pesano i contenuti conservati.
    #[must_use]
    pub fn size(&self) -> usize {
        let state = self.inner.lock();
        let stores = |buffer: &Buffer| -> usize {
            let stores = buffer.video.iter().chain(&buffer.sound);
            stores.map(|store| store.size).sum()
        };
        state.buffers.iter().map(stores).sum()
    }

    pub(crate) fn attach(&self, reader: &Arc<Shared>) {
        self.inner.lock().reader = Arc::downgrade(reader);
    }

    /// Le immagini e il suono che ci sono, quando ogni consegna ha avuto il suo inizio.
    pub(crate) fn tracks(&self) -> Option<[Option<Arc<Track>>; 2]> {
        let state = self.inner.lock();
        if state.buffers.is_empty() || !state.buffers.iter().all(Buffer::is_known) {
            return None;
        }
        let find = |get: fn(&Buffer) -> &Option<Store>| {
            let mut stores = state
                .buffers
                .iter()
                .filter_map(|buffer| get(buffer).as_ref());
            stores.next().map(|store| store.track.clone())
        };
        Some([find(|buffer| &buffer.video), find(|buffer| &buffer.sound)])
    }

    /// Il prossimo contenuto da decodificare. `now` è dove si è arrivati: se si è in ritardo si riparte dall'immagine chiave dopo.
    pub(crate) fn next(&self, is_video: bool, place: &mut Place, now: f64) -> Next {
        let state = self.inner.lock();
        let is_over = state.end != End::Open;
        let mut stores = state.buffers.iter().filter_map(|buffer| {
            if is_video {
                buffer.video.as_ref()
            } else {
                buffer.sound.as_ref()
            }
        });
        match stores.next() {
            Some(store) => place.next(store, is_over, micros(now)),
            None if is_over => Next::Over,
            None => Next::Missing,
        }
    }
}

fn seconds(ranges: &[Range<i64>]) -> Vec<Range<f64>> {
    ranges
        .iter()
        .map(|range| range.start as f64 / SECOND..range.end as f64 / SECOND)
        .collect()
}

pub(crate) struct Taken {
    /// In secondi.
    pub(crate) time: f64,
    pub(crate) duration: f64,
    pub(crate) data: Arc<[u8]>,
    pub(crate) track: Arc<Track>,
    /// Comincia da un'altra parte: il decodificatore del suono si azzera.
    pub(crate) is_jump: bool,
}

pub(crate) enum Next {
    Taken(Taken),
    /// Deve ancora arrivare.
    Missing,
    Over,
}

/// Dove è arrivato chi decodifica.
pub(crate) struct Place {
    /// Ciò che finisce prima non si mostra.
    pub(crate) from: i64,
    last: Option<Last>,
}

struct Last {
    time: i64,
    end: i64,
    gap: i64,
    group: u64,
}

impl Place {
    pub(crate) fn new(time: f64) -> Self {
        Self {
            from: micros(time),
            last: None,
        }
    }

    pub(crate) fn from(&self) -> f64 {
        self.from as f64 / SECOND
    }

    fn next(&mut self, store: &Store, is_over: bool, now: i64) -> Next {
        let missing = if is_over && store.end().is_none_or(|end| end <= self.from + 1000) {
            Next::Over
        } else {
            Next::Missing
        };
        let (time, sample, is_jump) = match &self.last {
            None => {
                let Some((time, sample)) = find_start(store, self.from) else {
                    return missing;
                };
                (time, sample, true)
            }
            Some(last) => {
                // In ritardo: ciò che sta prima della prossima immagine chiave non si vedrebbe comunque.
                let key = store
                    .key_before(now)
                    .filter(|(time, _)| *time > last.time && store.track.codec == Codec::Vp9);
                let mut after = store
                    .samples
                    .range((Bound::Excluded(last.time), Bound::Unbounded));
                if let Some((time, sample)) = key {
                    (time, sample, true)
                } else {
                    let Some((time, sample)) = after.next() else {
                        return if is_over { Next::Over } else { Next::Missing };
                    };
                    if *time > last.end + last.gap {
                        return Next::Missing;
                    }
                    if sample.is_key || sample.group == last.group {
                        (*time, sample, false)
                    } else {
                        // La pagina ha sostituito il film da qui in poi: si riparte dalla sua immagine chiave, senza rivedere nulla.
                        let Some((time, sample)) = store.key_before(*time) else {
                            return Next::Missing;
                        };
                        self.from = self.from.max(last.end);
                        (time, sample, true)
                    }
                }
            }
        };
        self.last = Some(Last {
            time,
            end: time + sample.duration,
            gap: Store::gap(sample),
            group: sample.group,
        });
        Next::Taken(Taken {
            time: time as f64 / SECOND,
            duration: sample.duration as f64 / SECOND,
            data: sample.data.clone(),
            track: sample.track.clone(),
            is_jump,
        })
    }
}

/// Da dove decodificare per mostrare `time`.
fn find_start(store: &Store, time: i64) -> Option<(i64, &Sample)> {
    let ranges = store.ranges();
    // Un film comincia spesso un poco dopo lo zero.
    let range = ranges
        .iter()
        .find(|range| time < range.end && time >= range.start - 500_000)?;
    // Il suono di prima serve al decodificatore per tornare a posto.
    let early = if store.track.codec == Codec::Vp9 {
        time
    } else {
        time - 80_000
    };
    store
        .key_before(early)
        .filter(|(key, _)| *key >= range.start)
        .or_else(|| {
            let mut after = store.samples.range(range.start..range.end);
            after
                .find(|(_, sample)| sample.is_key)
                .map(|(time, sample)| (*time, sample))
        })
}
