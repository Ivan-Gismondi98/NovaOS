//! Lettura dei file WAV. Si accetta solo il formato del servizio audio, quindi non serve convertire
//! nulla: 48000 campioni al secondo, due canali, 16 bit.

use nova_sound::{CHANNELS, Frame, PERIOD, Period, RATE, SILENCE};

/// Durata di un suono, in secondi.
pub const MAX_SECONDS: u32 = 10;
const FRAME_LENGTH: usize = CHANNELS * size_of::<i16>();
const MAX_DATA: usize = MAX_SECONDS as usize * RATE as usize * FRAME_LENGTH;
/// Byte di un file, compresi titoli e altre informazioni, che si ignorano.
pub const MAX_FILE: usize = MAX_DATA + (64 << 10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Non è un file WAV, oppure è danneggiato o incompleto.
    Damaged,
    /// Il formato del suono non è quello previsto.
    Format,
    Empty,
    /// File troppo grande o suono troppo lungo.
    TooLong,
}

/// Suono contenuto in un file.
#[derive(Clone, Copy, Debug)]
pub struct Wave<'a> {
    frames: &'a [[u8; FRAME_LENGTH]],
}

impl<'a> Wave<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Self, Error> {
        if file.len() > MAX_FILE {
            return Err(Error::TooLong);
        }
        let (kind, body, rest) = chunk(file).ok_or(Error::Damaged)?;
        let mut left = body.strip_prefix(b"WAVE").ok_or(Error::Damaged)?;
        if kind != b"RIFF" || !rest.is_empty() {
            return Err(Error::Damaged);
        }
        let mut has_format = false;
        let mut data = None;
        while !left.is_empty() {
            let (kind, body, rest) = chunk(left).ok_or(Error::Damaged)?;
            match kind {
                b"fmt " if has_format => return Err(Error::Damaged),
                b"fmt " => {
                    check_format(body)?;
                    has_format = true;
                }
                // Il formato deve precedere il suono, e il suono è uno solo.
                b"data" if !has_format || data.is_some() => return Err(Error::Damaged),
                b"data" => data = Some(body),
                _ => {}
            }
            left = rest;
        }
        let data = data.ok_or(Error::Damaged)?;
        let (frames, incomplete) = data.as_chunks();
        if !incomplete.is_empty() {
            return Err(Error::Damaged);
        }
        if frames.is_empty() {
            return Err(Error::Empty);
        }
        if data.len() > MAX_DATA {
            return Err(Error::TooLong);
        }
        Ok(Self { frames })
    }

    /// Campioni per canale.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// Il suono diviso in periodi, l'ultimo completato con il silenzio.
    pub fn periods(&self) -> impl Iterator<Item = Period> {
        (0..).map_while(|index| self.period(index))
    }

    /// Un solo periodo, o `None` dopo la fine.
    #[must_use]
    pub fn period(&self, index: usize) -> Option<Period> {
        let frames = self.frames.chunks(PERIOD).nth(index)?;
        let mut period = SILENCE;
        for (target, frame) in period.iter_mut().zip(frames) {
            *target = decode(*frame);
        }
        Some(period)
    }
}

fn decode([a, b, c, d]: [u8; FRAME_LENGTH]) -> Frame {
    [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])]
}

/// Tipo e contenuto della prima parte, e ciò che segue. Una parte di lunghezza dispari è seguita da un
/// byte di riempimento.
fn chunk(data: &[u8]) -> Option<(&[u8; 4], &[u8], &[u8])> {
    let (kind, rest) = data.split_first_chunk()?;
    let (length, rest) = rest.split_first_chunk()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    let (body, rest) = rest.split_at_checked(length)?;
    let rest = if length.is_multiple_of(2) {
        rest
    } else {
        rest.get(1..)?
    };
    Some((kind, body, rest))
}

fn check_format(format: &[u8]) -> Result<(), Error> {
    let fields: &[u8; 16] = format.first_chunk().ok_or(Error::Damaged)?;
    let mut expected = [0; 16];
    let frame = FRAME_LENGTH as u32;
    // Codifica PCM, canali, campioni e byte al secondo, byte per istante, bit per campione.
    expected[0] = 1;
    expected[2] = CHANNELS as u8;
    expected[4..8].copy_from_slice(&RATE.to_le_bytes());
    expected[8..12].copy_from_slice(&(RATE * frame).to_le_bytes());
    expected[12] = FRAME_LENGTH as u8;
    expected[14] = i16::BITS as u8;
    if *fields == expected {
        Ok(())
    } else {
        Err(Error::Format)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    const FORMAT: [u8; 16] = [1, 0, 2, 0, 0x80, 0xbb, 0, 0, 0, 0xee, 2, 0, 4, 0, 16, 0];

    fn part(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut part = kind.to_vec();
        part.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
        part.extend(body);
        part.resize(part.len().next_multiple_of(2), 0);
        part
    }

    fn file(parts: &[Vec<u8>]) -> Vec<u8> {
        part(b"RIFF", &[b"WAVE".to_vec(), parts.concat()].concat())
    }

    fn sound(data: &[u8]) -> Vec<u8> {
        file(&[part(b"fmt ", &FORMAT), part(b"data", data)])
    }

    fn error(file: &[u8]) -> Option<Error> {
        Wave::parse(file).err()
    }

    #[test]
    fn samples_come_out_in_periods() {
        let data: Vec<u8> = (0..=PERIOD as i16)
            .flat_map(|index| [index, -index])
            .flat_map(i16::to_le_bytes)
            .collect();
        let file = sound(&data);
        let wave = Wave::parse(&file).unwrap();
        assert_eq!(wave.frames(), PERIOD + 1);
        let periods: Vec<_> = wave.periods().collect();
        assert_eq!(periods.len(), 2);
        assert_eq!(periods[0][3], [3, -3]);
        assert_eq!(periods[1][0], [240, -240]);
        assert_eq!(periods[1][1..], SILENCE[1..]);
    }

    #[test]
    fn other_parts_are_ignored() {
        let file = file(&[
            part(b"LIST", b"dispari"),
            part(b"fmt ", &[&FORMAT[..], &[0, 0]].concat()),
            part(b"data", &[1; 8]),
            part(b"id3 ", b""),
        ]);
        assert_eq!(Wave::parse(&file).unwrap().frames(), 2);
    }

    #[test]
    fn other_formats_are_refused() {
        // Codifica, canali, frequenza e bit diversi.
        for (index, value) in [(0, 3), (2, 1), (4, 0x44), (14, 24)] {
            let mut format = FORMAT;
            format[index] = value;
            let file = file(&[part(b"fmt ", &format), part(b"data", &[0; 4])]);
            assert_eq!(error(&file), Some(Error::Format));
        }
    }

    #[test]
    fn damaged_files_are_refused() {
        let format = || part(b"fmt ", &FORMAT);
        let data = || part(b"data", &[0; 4]);
        for parts in [
            vec![],
            vec![format()],
            vec![data(), format()],
            vec![format(), format(), data()],
            vec![format(), data(), data()],
            vec![format(), part(b"data", &[0; 6])],
            vec![part(b"fmt ", &FORMAT[..14]), data()],
        ] {
            assert_eq!(error(&file(&parts)), Some(Error::Damaged), "{parts:?}");
        }
        let right = sound(&[1; 16]);
        for length in 0..right.len() {
            assert_eq!(error(&right[..length]), Some(Error::Damaged));
        }
        assert_eq!(error(&[&right[..], &[0]].concat()), Some(Error::Damaged));
        assert_eq!(error(&sound(&[])), Some(Error::Empty));
    }

    #[test]
    fn length_is_limited() {
        assert!(Wave::parse(&sound(&vec![0; MAX_DATA])).is_ok());
        let longer = sound(&vec![0; MAX_DATA + FRAME_LENGTH]);
        assert_eq!(error(&longer), Some(Error::TooLong));
        assert_eq!(error(&vec![0; MAX_FILE + 1]), Some(Error::TooLong));
    }

    /// Nessun file fa fallire la lettura, e ciò che viene accettato si può suonare.
    #[test]
    fn random_changes_never_break_the_reader() {
        let right = file(&[
            part(b"LIST", b"dispari"),
            part(b"fmt ", &FORMAT),
            part(b"data", &[7; 64]),
        ]);
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % limit as u64) as usize
        };
        let mut accepted = 0;
        for _ in 0..200_000 {
            let mut file = right.clone();
            for _ in 0..=random(3) {
                let index = random(file.len());
                file[index] = random(256) as u8;
            }
            file.truncate(right.len() - random(4) * random(8));
            if let Ok(wave) = Wave::parse(&file) {
                accepted += 1;
                assert_eq!(wave.periods().count(), wave.frames().div_ceil(PERIOD));
            }
        }
        assert!(accepted > 0);
    }
}
