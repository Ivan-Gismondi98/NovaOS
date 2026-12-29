//! WebM a pezzi, per i siti che consegnano un film un tratto alla volta.
//!
//! La libreria per i file vuole un file intero, con un inizio e una fine. Qui i tratti arrivano in qualunque ordine e un pezzo può
//! finire a metà di un'immagine. Si legge solo ciò che serve: l'inizio, gli istanti e i contenuti. Il resto si salta.

use std::sync::Arc;

/// Un elemento tenuto intero non può essere più grande: un'immagine in 4K sta sotto i 5 MB.
const MAX_ELEMENT: u64 = 32 << 20;

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CLUSTER_TIME: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codec {
    Vp9,
    Opus,
    Vorbis,
}

/// Come si decodifica una traccia.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub(crate) number: u64,
    pub(crate) codec: Codec,
    pub(crate) private: Vec<u8>,
    pub(crate) size: (u32, u32),
    pub(crate) rate: u32,
    pub(crate) channels: u16,
    /// Durata di ogni contenuto in milionesimi di secondo, se il file la dice.
    pub(crate) duration: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Start {
    /// In secondi.
    pub(crate) duration: Option<f64>,
    pub(crate) video: Option<Track>,
    pub(crate) sound: Option<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    pub(crate) track: u64,
    /// In milionesimi di secondo.
    pub(crate) time: i64,
    pub(crate) duration: Option<i64>,
    pub(crate) is_key: bool,
    pub(crate) data: Arc<[u8]>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Piece {
    Start(Start),
    Block(Block),
}

pub(crate) struct Parser {
    pending: Vec<u8>,
    /// Byte ancora da saltare.
    skip: u64,
    /// Nanosecondi di un'unità di tempo.
    scale: u64,
    duration: Option<f64>,
    cluster: Option<u64>,
    /// Prima di tutto deve arrivare l'intestazione.
    is_new: bool,
}

impl Parser {
    pub(crate) fn new() -> Self {
        Self {
            pending: Vec::new(),
            skip: 0,
            scale: 1_000_000,
            duration: None,
            cluster: None,
            is_new: true,
        }
    }

    /// Dimentica l'elemento lasciato a metà. L'inizio già letto vale ancora.
    pub(crate) fn reset(&mut self) {
        self.pending = Vec::new();
        self.skip = 0;
        self.cluster = None;
    }

    pub(crate) fn push(&mut self, data: &[u8]) -> Result<Vec<Piece>, String> {
        let mut own = std::mem::take(&mut self.pending);
        own.extend_from_slice(data);
        let expected = EBML.to_be_bytes();
        let length = own.len().min(4);
        if self.is_new && own[..length] != expected[..length] {
            return Err("non è WebM".into());
        }
        self.is_new &= length < 4;
        let mut pieces = Vec::new();
        let mut rest = own.as_slice();
        loop {
            let skipped = self.skip.min(rest.len() as u64);
            rest = &rest[skipped as usize..];
            self.skip -= skipped;
            let Some((id, size, content)) = header(rest)? else {
                break;
            };
            match id {
                SEGMENT | CLUSTER => {
                    self.cluster = None;
                    rest = content;
                    continue;
                }
                INFO | TRACKS | CLUSTER_TIME | SIMPLE_BLOCK | BLOCK_GROUP => {}
                EBML => self.scale = 1_000_000,
                _ => {
                    rest = content;
                    self.skip = size.ok_or("elemento senza misura")?;
                    continue;
                }
            }
            let size = size
                .filter(|size| *size <= MAX_ELEMENT)
                .ok_or("elemento troppo grande")? as usize;
            let Some(body) = content.get(..size) else {
                break;
            };
            rest = &content[size..];
            match id {
                INFO => {
                    self.scale = child(body, 0x2A_D7B1)?.map_or(1_000_000, number).max(1);
                    self.duration = child(body, 0x4489)?
                        .and_then(real)
                        .map(|units| units * self.scale as f64 / 1e9)
                        .filter(|time| time.is_finite() && *time > 0.0);
                }
                TRACKS => pieces.push(Piece::Start(self.tracks(body)?)),
                CLUSTER_TIME => self.cluster = Some(number(body)),
                SIMPLE_BLOCK => pieces.push(Piece::Block(self.block(body, None, None)?)),
                BLOCK_GROUP => {
                    let block = child(body, 0xA1)?.ok_or("gruppo senza contenuto")?;
                    let duration = child(body, 0x9B)?.map(|value| self.time(number(value) as i64));
                    let is_key = child(body, 0xFB)?.is_none();
                    pieces.push(Piece::Block(self.block(block, Some(is_key), duration)?));
                }
                _ => {}
            }
        }
        self.pending = rest.to_vec();
        Ok(pieces)
    }

    /// Da unità del file a milionesimi di secondo.
    fn time(&self, units: i64) -> i64 {
        i64::try_from(i128::from(units) * i128::from(self.scale) / 1000).unwrap_or(i64::MAX / 4)
    }

    fn block(
        &self,
        body: &[u8],
        is_key: Option<bool>,
        duration: Option<i64>,
    ) -> Result<Block, String> {
        let (track, length) = vint(body, false).ok_or("contenuto rovinato")?;
        let [high, low, flags, data @ ..] = &body[length..] else {
            return Err("contenuto rovinato".into());
        };
        if flags & 0b110 != 0 {
            return Err("più contenuti insieme".into());
        }
        let cluster = self.cluster.ok_or("contenuto senza un istante")?;
        let offset = i64::from(i16::from_be_bytes([*high, *low]));
        let units = i64::try_from(cluster)
            .ok()
            .and_then(|cluster| cluster.checked_add(offset))
            .ok_or("istante impossibile")?;
        Ok(Block {
            track,
            time: self.time(units),
            duration,
            is_key: is_key.unwrap_or(flags & 0x80 != 0),
            data: data.into(),
        })
    }

    fn tracks(&self, body: &[u8]) -> Result<Start, String> {
        let mut start = Start {
            duration: self.duration,
            ..Start::default()
        };
        for entry in children(body) {
            let (id, entry) = entry?;
            if id != 0xAE {
                continue;
            }
            // Contenuti cifrati o compressi un'altra volta.
            if child(entry, 0x6D80)?.is_some() {
                return Err("contenuto cifrato".into());
            }
            let text = child(entry, 0x86)?.unwrap_or_default();
            let codec = match text.trim_ascii_end() {
                b"V_VP9" => Codec::Vp9,
                b"A_OPUS" => Codec::Opus,
                b"A_VORBIS" => Codec::Vorbis,
                _ => continue,
            };
            let video = child(entry, 0xE0)?.unwrap_or_default();
            let sound = child(entry, 0xE1)?.unwrap_or_default();
            let whole =
                |parent, id| -> Result<Option<u64>, String> { Ok(child(parent, id)?.map(number)) };
            let track = Track {
                number: whole(entry, 0xD7)?.unwrap_or(1),
                codec,
                private: child(entry, 0x63A2)?.unwrap_or_default().to_vec(),
                size: (
                    whole(video, 0xB0)?.unwrap_or(0) as u32,
                    whole(video, 0xBA)?.unwrap_or(0) as u32,
                ),
                rate: child(sound, 0xB5)?.and_then(real).unwrap_or(48_000.0) as u32,
                channels: whole(sound, 0x9F)?.unwrap_or(1).min(255) as u16,
                duration: whole(entry, 0x23_E383)?
                    .map(|nanoseconds| (nanoseconds / 1000).min(10_000_000) as i64)
                    .filter(|duration| *duration > 0),
            };
            let place = if codec == Codec::Vp9 {
                &mut start.video
            } else {
                &mut start.sound
            };
            place.get_or_insert(track);
        }
        Ok(start)
    }
}

/// Un numero di lunghezza variabile, e quanti byte occupa. `keep` conserva il bit che dice la lunghezza, come negli identificatori.
fn vint(data: &[u8], keep: bool) -> Option<(u64, usize)> {
    let first = *data.first()?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let bytes = data.get(..length)?;
    let start = if keep {
        u64::from(first)
    } else {
        u64::from(first) & ((1 << (8 - length)) - 1)
    };
    let value = bytes[1..]
        .iter()
        .fold(start, |value, byte| value << 8 | u64::from(*byte));
    Some((value, length))
}

type Header<'a> = (u32, Option<u64>, &'a [u8]);

/// L'inizio di un elemento e ciò che segue. `None` se non è arrivato tutto, e senza misura se non la dice.
fn header(data: &[u8]) -> Result<Option<Header<'_>>, String> {
    let Some(first) = data.first() else {
        return Ok(None);
    };
    if first.leading_zeros() > 3 {
        return Err("non è WebM".into());
    }
    let Some((id, length)) = vint(data, true) else {
        return Ok(None);
    };
    let Some(first) = data.get(length) else {
        return Ok(None);
    };
    if *first == 0 {
        return Err("misura impossibile".into());
    }
    let Some((size, more)) = vint(&data[length..], false) else {
        return Ok(None);
    };
    let is_unknown = size == (1 << (7 * more)) - 1;
    Ok(Some((
        id as u32,
        (!is_unknown).then_some(size),
        &data[length + more..],
    )))
}

fn children(mut data: &[u8]) -> impl Iterator<Item = Result<(u32, &[u8]), String>> {
    std::iter::from_fn(move || {
        if data.is_empty() {
            return None;
        }
        let next = header(data).and_then(|found| {
            let (id, size, content) = found.ok_or("elemento interrotto")?;
            let size = size
                .filter(|size| *size <= content.len() as u64)
                .ok_or("elemento interrotto")? as usize;
            data = &content[size..];
            Ok((id, &content[..size]))
        });
        if next.is_err() {
            data = &[];
        }
        Some(next)
    })
}

fn child(data: &[u8], wanted: u32) -> Result<Option<&[u8]>, String> {
    for entry in children(data) {
        let (id, content) = entry?;
        if id == wanted {
            return Ok(Some(content));
        }
    }
    Ok(None)
}

fn number(data: &[u8]) -> u64 {
    data.iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn real(data: &[u8]) -> Option<f64> {
    if let Ok(bytes) = data.try_into() {
        return Some(f64::from_be_bytes(bytes));
    }
    Some(f32::from_be_bytes(data.try_into().ok()?).into())
}

/// Quanto dura un pacchetto di Opus, in milionesimi di secondo: lo dice il suo primo byte.
pub(crate) fn opus_duration(data: &[u8]) -> Option<i64> {
    let first = *data.first()?;
    let frame = match first >> 3 {
        mode @ 0..=11 => [10_000, 20_000, 40_000, 60_000][usize::from(mode & 3)],
        mode @ 12..=15 => [10_000, 20_000][usize::from(mode & 1)],
        mode => [2_500, 5_000, 10_000, 20_000][usize::from(mode & 3)],
    };
    let count = match first & 3 {
        0 => 1,
        3 => i64::from(data.get(1)? & 0x3F),
        _ => 2,
    };
    Some(frame * count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &[u8] = include_bytes!("../tests/file/colori.webm");

    #[test]
    fn any_cut_gives_the_same_pieces() {
        let whole = Parser::new().push(FILM).unwrap();
        let Some(Piece::Start(start)) = whole.first() else {
            panic!("senza inizio");
        };
        assert_eq!(start.video.as_ref().unwrap().codec, Codec::Vp9);
        assert!(start.sound.is_some() && start.duration.unwrap() > 3.9);
        let blocks = |pieces: &[Piece]| {
            pieces
                .iter()
                .filter(|piece| matches!(piece, Piece::Block(_)))
                .count()
        };
        assert!(blocks(&whole) > 200, "{}", blocks(&whole));
        for size in [1, 7, 1000, 30_000] {
            let mut parser = Parser::new();
            let pieces: Vec<_> = FILM
                .chunks(size)
                .flat_map(|part| parser.push(part).unwrap())
                .collect();
            assert!(pieces == whole, "{size}");
        }
    }

    #[test]
    fn a_damaged_piece_never_stops_the_program() {
        let mut seed = 1_u64;
        for _ in 0..3000 {
            let mut data = FILM[..4000].to_vec();
            for _ in 0..4 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let place = (seed >> 33) as usize % 700;
                data[place] = (seed >> 24) as u8;
            }
            let _ = Parser::new().push(&data);
        }
        assert!(Parser::new().push(b"<html>").is_err());
    }
}
