//! Lettore dei tratti di MP4 che la pagina consegna: VP9 e Opus in frammenti.
//!
//! Le misure e i nomi delle parti sono quelli di ISO/IEC 14496-12, 23003-5 e delle regole per VP9 e Opus in MP4.

use crate::webm::{Block, Codec, Piece, Start, Track};

/// Parte più grande che si conserva.
const MAX_PART: u64 = 32 << 20;
/// Contenuti di un solo frammento: più di un'ora di suono.
const MAX_SAMPLES: usize = 200_000;
/// Dove cominciano le parti interne nella descrizione delle immagini e in quella del suono.
const VIDEO_ENTRY: usize = 78;
const SOUND_ENTRY: usize = 28;
/// Nei segni di un contenuto: non si capisce da solo.
const NOT_KEY: u32 = 0x1_0000;

/// Una traccia, con ciò che serve per leggerne i frammenti.
struct Line {
    number: u32,
    /// Unità di tempo in un secondo.
    scale: u32,
    /// Unità da togliere a ogni istante.
    delay: i64,
    /// Durata, misura e segni di chi non li dice.
    defaults: [u32; 3],
}

/// Un contenuto annunciato, che arriva nella parte successiva.
struct Awaited {
    track: u32,
    time: i64,
    duration: i64,
    is_key: bool,
    /// Dall'inizio del frammento.
    start: u64,
    size: usize,
}

pub(crate) struct Parser {
    pending: Vec<u8>,
    /// Byte ancora da saltare.
    skip: u64,
    lines: Vec<Line>,
    awaited: Vec<Awaited>,
    /// Byte già passati dall'inizio del frammento.
    passed: u64,
}

impl Parser {
    pub(crate) fn new() -> Self {
        Self {
            pending: Vec::new(),
            skip: 0,
            lines: Vec::new(),
            awaited: Vec::new(),
            passed: 0,
        }
    }

    /// Dimentica la parte lasciata a metà. L'inizio già letto vale ancora.
    pub(crate) fn reset(&mut self) {
        self.pending = Vec::new();
        self.skip = 0;
        self.awaited = Vec::new();
    }

    pub(crate) fn push(&mut self, data: &[u8]) -> Result<Vec<Piece>, String> {
        let mut own = std::mem::take(&mut self.pending);
        own.extend_from_slice(data);
        let mut pieces = Vec::new();
        let mut rest = own.as_slice();
        loop {
            let skipped = self.skip.min(rest.len() as u64);
            rest = &rest[skipped as usize..];
            self.skip -= skipped;
            let Some((name, size, content)) = header(rest)? else {
                break;
            };
            let head = (rest.len() - content.len()) as u64;
            if !matches!(&name, b"moov" | b"moof" | b"mdat") {
                // Una parola qualunque all'inizio direbbe di saltare molto, e la pagina non saprebbe mai dell'errore.
                if !name.iter().all(u8::is_ascii_graphic) {
                    return Err("non è MP4".into());
                }
                rest = content;
                self.skip = size;
                self.passed = self.passed.saturating_add(head + size);
                continue;
            }
            if size > MAX_PART {
                return Err("parte troppo grande".into());
            }
            let Some(body) = content.get(..size as usize) else {
                break;
            };
            rest = &content[size as usize..];
            match &name {
                b"moov" => pieces.push(Piece::Start(self.film(body)?)),
                b"moof" => {
                    self.passed = 0;
                    self.fragment(body)?;
                }
                _ => self.contents(body, self.passed + head, &mut pieces)?,
            }
            self.passed = self.passed.saturating_add(head + size);
        }
        self.pending = rest.to_vec();
        Ok(pieces)
    }

    /// Consegna i contenuti annunciati che stanno in `body`, che comincia a `start` byte dal frammento.
    fn contents(&mut self, body: &[u8], start: u64, pieces: &mut Vec<Piece>) -> Result<(), String> {
        for awaited in std::mem::take(&mut self.awaited) {
            let place = awaited.start.checked_sub(start);
            let data = place
                .and_then(|place| body.get(usize::try_from(place).ok()?..))
                .and_then(|data| data.get(..awaited.size))
                .ok_or("contenuto fuori dalla sua parte")?;
            pieces.push(Piece::Block(Block {
                track: awaited.track.into(),
                time: awaited.time,
                duration: Some(awaited.duration),
                is_key: awaited.is_key,
                data: data.into(),
            }));
        }
        Ok(())
    }

    fn film(&mut self, body: &[u8]) -> Result<Start, String> {
        let mut start = Start::default();
        self.lines = Vec::new();
        self.awaited = Vec::new();
        let mut scale = 0;
        for part in parts(body) {
            let (name, body) = part?;
            match &name {
                b"mvhd" => {
                    let place = if is_long(body)? { 20 } else { 12 };
                    scale = word(body, place)?;
                    let length = length(body, place + 4)?;
                    start.duration = seconds(length, scale).or(start.duration);
                }
                b"trak" => self.track(body, &mut start)?,
                _ => {}
            }
        }
        if let Some(extends) = find(body, b"mvex")? {
            for part in parts(extends) {
                let (name, body) = part?;
                match &name {
                    b"mehd" => {
                        start.duration = seconds(length(body, 4)?, scale).or(start.duration);
                    }
                    b"trex" => {
                        let number = word(body, 4)?;
                        let defaults = [word(body, 12)?, word(body, 16)?, word(body, 20)?];
                        let lines = self.lines.iter_mut();
                        for line in lines.filter(|line| line.number == number) {
                            line.defaults = defaults;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(start)
    }

    /// Una traccia, se si può riprodurre.
    fn track(&mut self, body: &[u8], start: &mut Start) -> Result<(), String> {
        let head = need(body, b"tkhd")?;
        let number = word(head, if is_long(head)? { 20 } else { 12 })?;
        let media = need(body, b"mdia")?;
        let head = need(media, b"mdhd")?;
        let scale = word(head, if is_long(head)? { 20 } else { 12 })?;
        if scale == 0 {
            return Err("traccia senza unità di tempo".into());
        }
        let table = need(need(media, b"minf")?, b"stbl")?;
        let entries = need(table, b"stsd")?.get(8..).ok_or(SHORT)?;
        let Some(entry) = parts(entries).next() else {
            return Err("traccia senza descrizione".into());
        };
        let (name, entry) = entry?;
        let mut track = Track {
            number: number.into(),
            codec: Codec::Opus,
            private: Vec::new(),
            size: (0, 0),
            rate: 48_000,
            channels: 0,
            duration: None,
        };
        let mut delay = 0;
        let place = match &name {
            b"vp09" => {
                track.codec = Codec::Vp9;
                track.size = (half(entry, 24)?.into(), half(entry, 26)?.into());
                delay = first_moment(body)?;
                &mut start.video
            }
            // L'attesa prima del suono è di pochi millesimi, e toglierla farebbe perdere il primo pacchetto.
            b"Opus" => {
                let inner = entry.get(SOUND_ENTRY..).ok_or(SHORT)?;
                track.private = opus_header(need(inner, b"dOps")?)?;
                track.channels = track.private[9].into();
                &mut start.sound
            }
            b"encv" | b"enca" => return Err("contenuto cifrato".into()),
            _ => return Ok(()),
        };
        if track.codec == Codec::Vp9 {
            let inner = entry.get(VIDEO_ENTRY..).ok_or(SHORT)?;
            need(inner, b"vpcC")?;
        }
        if place.is_none() {
            *place = Some(track);
            self.lines.push(Line {
                number,
                scale,
                delay,
                defaults: [0; 3],
            });
        }
        Ok(())
    }

    fn fragment(&mut self, body: &[u8]) -> Result<(), String> {
        self.awaited = Vec::new();
        // Dove finisce la parte precedente: vale per chi non dice dove comincia.
        let mut end = 0_u64;
        for part in parts(body) {
            let (name, body) = part?;
            if &name == b"traf" {
                self.run(body, &mut end)?;
            }
        }
        Ok(())
    }

    fn run(&mut self, body: &[u8], end: &mut u64) -> Result<(), String> {
        let mut head = Fields::new(need(body, b"tfhd")?)?;
        let number = head.word()?;
        let Some(line) = self.lines.iter().find(|line| line.number == number) else {
            return Ok(());
        };
        // Un posto contato dall'inizio del file non ha senso in un film consegnato a tratti.
        if head.has(0x1) {
            return Err("frammento con un posto assoluto".into());
        }
        if head.has(0x2) {
            head.word()?;
        }
        let mut defaults = line.defaults;
        for (value, flag) in defaults.iter_mut().zip([0x8, 0x10, 0x20]) {
            if head.has(flag) {
                *value = head.word()?;
            }
        }
        let begin = need(body, b"tfdt")?;
        let mut time = i64::try_from(length(begin, 4)?).map_err(|_| "istante impossibile")?;
        for part in parts(body) {
            let (name, body) = part?;
            if &name != b"trun" {
                continue;
            }
            let mut fields = Fields::new(body)?;
            let count = fields.word()?;
            if fields.has(0x1) {
                *end = u64::try_from(fields.word()?.cast_signed()).map_err(|_| "posto negativo")?;
            }
            let first = if fields.has(0x4) {
                Some(fields.word()?)
            } else {
                None
            };
            for index in 0..count {
                if self.awaited.len() >= MAX_SAMPLES {
                    return Err("troppi contenuti insieme".into());
                }
                let [mut duration, mut size, mut flags] = defaults;
                if fields.has(0x100) {
                    duration = fields.word()?;
                }
                if fields.has(0x200) {
                    size = fields.word()?;
                }
                if fields.has(0x400) {
                    flags = fields.word()?;
                } else if let (0, Some(first)) = (index, first) {
                    flags = first;
                }
                let shift = if fields.has(0x800) {
                    fields.word()?.cast_signed()
                } else {
                    0
                };
                let moment = time.saturating_add(shift.into()).saturating_sub(line.delay);
                self.awaited.push(Awaited {
                    track: number,
                    time: micros(moment, line.scale),
                    duration: micros(duration.into(), line.scale),
                    is_key: flags & NOT_KEY == 0,
                    start: *end,
                    size: size as usize,
                });
                *end = end.saturating_add(size.into());
                time = time.saturating_add(duration.into());
            }
        }
        Ok(())
    }
}

const SHORT: &str = "parte troppo corta";

/// Campi di una parte, uno dopo l'altro. I segni dicono quali ci sono.
struct Fields<'a> {
    flags: u32,
    rest: &'a [u8],
}

impl<'a> Fields<'a> {
    fn new(body: &'a [u8]) -> Result<Self, String> {
        Ok(Self {
            flags: word(body, 0)?,
            rest: &body[4..],
        })
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn word(&mut self) -> Result<u32, String> {
        let value = word(self.rest, 0)?;
        self.rest = &self.rest[4..];
        Ok(value)
    }
}

fn half(data: &[u8], place: usize) -> Result<u16, String> {
    let bytes = data.get(place..).and_then(<[u8]>::first_chunk);
    Ok(u16::from_be_bytes(*bytes.ok_or(SHORT)?))
}

fn word(data: &[u8], place: usize) -> Result<u32, String> {
    let bytes = data.get(place..).and_then(<[u8]>::first_chunk);
    Ok(u32::from_be_bytes(*bytes.ok_or(SHORT)?))
}

/// Vero se la parte ha numeri da 64 bit.
fn is_long(body: &[u8]) -> Result<bool, String> {
    Ok(*body.first().ok_or(SHORT)? == 1)
}

/// Un numero da 64 bit, o da 32 nelle parti brevi.
fn length(body: &[u8], place: usize) -> Result<u64, String> {
    if !is_long(body)? {
        return Ok(word(body, place)?.into());
    }
    let bytes = body.get(place..).and_then(<[u8]>::first_chunk);
    Ok(u64::from_be_bytes(*bytes.ok_or(SHORT)?))
}

/// Durata in secondi. Zero e tutti uno vogliono dire che non si sa.
fn seconds(units: u64, scale: u32) -> Option<f64> {
    let is_known = units != 0 && units < u32::MAX.into() || units > u32::MAX.into();
    (is_known && units != u64::MAX && scale != 0).then(|| units as f64 / f64::from(scale))
}

fn micros(units: i64, scale: u32) -> i64 {
    i64::try_from(i128::from(units) * 1_000_000 / i128::from(scale)).unwrap_or(i64::MAX / 4)
}

/// Istante delle immagini che vale zero, quando il file ne dice uno solo.
fn first_moment(track: &[u8]) -> Result<i64, String> {
    let Some(list) = find(track, b"edts")? else {
        return Ok(0);
    };
    let Some(list) = find(list, b"elst")? else {
        return Ok(0);
    };
    if word(list, 4)? != 1 {
        return Ok(0);
    }
    let moment = if is_long(list)? {
        length(list, 16)?.cast_signed()
    } else {
        word(list, 12)?.cast_signed().into()
    };
    Ok(moment.max(0))
}

/// La descrizione di Opus come nei file Ogg, che è quella che il decodificatore legge.
fn opus_header(body: &[u8]) -> Result<Vec<u8>, String> {
    let [0, channels, skip @ .., family] = body.get(..11).ok_or(SHORT)? else {
        return Err("versione di Opus sconosciuta".into());
    };
    let [skip0, skip1, rate0, rate1, rate2, rate3, gain0, gain1] = *skip else {
        return Err(SHORT.into());
    };
    let mut header = b"OpusHead\x01".to_vec();
    header.push(*channels);
    header.extend([skip1, skip0, rate3, rate2, rate1, rate0, gain1, gain0]);
    header.push(*family);
    header.extend(&body[11..]);
    Ok(header)
}

type Header<'a> = ([u8; 4], u64, &'a [u8]);

/// Nome, misura del contenuto e ciò che segue. Assente se non è ancora arrivato per intero.
fn header(data: &[u8]) -> Result<Option<Header<'_>>, String> {
    let Some((size, rest)) = data.split_first_chunk() else {
        return Ok(None);
    };
    let Some((name, rest)) = rest.split_first_chunk() else {
        return Ok(None);
    };
    let (size, head, rest) = match u32::from_be_bytes(*size) {
        // Fino alla fine del file, che qui non c'è.
        0 => return Err("parte senza misura".into()),
        1 => match rest.split_first_chunk() {
            Some((size, rest)) => (u64::from_be_bytes(*size), 16, rest),
            None => return Ok(None),
        },
        size => (size.into(), 8, rest),
    };
    let size = size.checked_sub(head).ok_or(SHORT)?;
    Ok(Some((*name, size, rest)))
}

/// Le parti dentro a un'altra, tutte già arrivate.
fn parts(mut data: &[u8]) -> impl Iterator<Item = Result<([u8; 4], &[u8]), String>> {
    std::iter::from_fn(move || {
        if data.is_empty() {
            return None;
        }
        let part = header(data).and_then(|found| {
            let (name, size, rest) = found.ok_or(SHORT)?;
            let size = usize::try_from(size).map_err(|_| SHORT)?;
            let (body, rest) = rest.split_at_checked(size).ok_or(SHORT)?;
            Ok((name, body, rest))
        });
        Some(match part {
            Ok((name, body, rest)) => {
                data = rest;
                Ok((name, body))
            }
            Err(error) => {
                data = &[];
                Err(error)
            }
        })
    })
}

fn find<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    for part in parts(data) {
        let (name, body) = part?;
        if &name == wanted {
            return Ok(Some(body));
        }
    }
    Ok(None)
}

fn need<'a>(data: &'a [u8], wanted: &[u8; 4]) -> Result<&'a [u8], String> {
    find(data, wanted)?.ok_or_else(|| {
        let name = String::from_utf8_lossy(wanted);
        format!("manca la parte {name}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &[u8] = include_bytes!("../tests/file/pezzi-piccolo.mp4");
    const TUNE: &[u8] = include_bytes!("../tests/file/pezzi-suono.mp4");

    /// I contenuti di un file, e la descrizione delle tracce.
    fn read(data: &[u8], step: usize) -> Result<(Vec<Start>, Vec<Block>), String> {
        let mut parser = Parser::new();
        let (mut starts, mut blocks) = (Vec::new(), Vec::new());
        for part in data.chunks(step) {
            for piece in parser.push(part)? {
                match piece {
                    Piece::Start(start) => starts.push(start),
                    Piece::Block(block) => blocks.push(block),
                }
            }
        }
        Ok((starts, blocks))
    }

    #[test]
    fn the_pieces_do_not_depend_on_how_they_arrive() {
        for data in [FILM, TUNE] {
            let whole = read(data, data.len()).unwrap();
            assert_eq!(whole.0.len(), 1);
            assert!(whole.1.is_sorted_by(|one, two| one.time < two.time));
            for step in [1, 7, 1000] {
                assert!(read(data, step).unwrap() == whole, "{step}");
            }
        }
    }

    #[test]
    fn the_description_is_right() {
        let (starts, blocks) = read(FILM, FILM.len()).unwrap();
        let video = starts[0].video.as_ref().unwrap();
        assert_eq!((video.codec, video.size), (Codec::Vp9, (320, 180)));
        let keys: Vec<_> = blocks.iter().filter(|block| block.is_key).collect();
        assert_eq!(keys.len(), 3);
        // Un secondo e mezzo tra un'immagine chiave e l'altra.
        assert!((keys[1].time - keys[0].time - 1_500_000).abs() < 2000);
        let (starts, blocks) = read(TUNE, TUNE.len()).unwrap();
        let sound = starts[0].sound.as_ref().unwrap();
        assert_eq!(sound.codec, Codec::Opus);
        assert!(sound.private.starts_with(b"OpusHead\x01"));
        assert_eq!(sound.private.len(), 19);
        assert!(blocks.iter().all(|block| block.is_key));
    }

    #[test]
    fn a_damaged_file_never_stops_the_program() {
        for data in [FILM, TUNE] {
            // L'inizio e il primo frammento, un byte alla volta.
            for place in 0..data.len().min(1800) {
                for value in [0, 1, 0x7F, 0xFF, data[place] ^ 0x80] {
                    let mut data = data.to_vec();
                    data[place] = value;
                    let _ = read(&data, data.len());
                }
                let _ = read(&data[place..], 997);
            }
        }
    }
}
