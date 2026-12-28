//! File WAV non compressi.

use super::{Frame, RATE};

const INTEGER: u16 = 1;
const FLOAT: u16 = 3;
/// Il tipo vero è più avanti.
const EXTENSIBLE: u16 = 0xfffe;
const EXTENDED_KIND: usize = 24;

/// Byte prima dei campioni.
const HEADER: usize = 44;

/// Campioni e quanti al secondo. `None` se il file non è valido o contiene un altro formato.
pub(super) fn read(file: &[u8]) -> Option<(Vec<Frame>, u32)> {
    let rest = file.strip_prefix(b"RIFF")?.get(4..)?;
    let mut rest = rest.strip_prefix(b"WAVE")?;
    let mut format = None;
    loop {
        let (name, after) = rest.split_first_chunk::<4>()?;
        let (length, after) = after.split_first_chunk()?;
        let length = u32::from_le_bytes(*length) as usize;
        if name == b"data" {
            // Chi scrive un file mentre registra può non aver mai aggiornato la lunghezza.
            let data = &after[..length.min(after.len())];
            return Some((frames(data, format?)?, format?.rate));
        }
        if name == b"fmt " {
            format = Some(Format::read(after.get(..length)?)?);
        }
        // Una parte di lunghezza dispari è seguita da un byte.
        rest = after.get(length.checked_next_multiple_of(2)?..)?;
    }
}

#[derive(Clone, Copy)]
struct Format {
    kind: u16,
    channels: u16,
    rate: u32,
    bits: u16,
}

impl Format {
    fn read(data: &[u8]) -> Option<Self> {
        let short = |start: usize| {
            let bytes = data.get(start..)?.first_chunk()?;
            Some(u16::from_le_bytes(*bytes))
        };
        let kind = match short(0)? {
            EXTENSIBLE => short(EXTENDED_KIND)?,
            kind => kind,
        };
        Some(Self {
            kind,
            channels: short(2)?,
            rate: u32::from_le_bytes(*data.get(4..)?.first_chunk()?),
            bits: short(14)?,
        })
    }
}

fn frames(data: &[u8], format: Format) -> Option<Vec<Frame>> {
    // I due byte più significativi bastano.
    let sample: fn(&[u8]) -> i16 = match (format.kind, format.bits) {
        (INTEGER, 8) => |data| i16::from_le_bytes([0, data[0] ^ 0x80]),
        (INTEGER, 16) => |data| i16::from_le_bytes([data[0], data[1]]),
        (INTEGER, 24) => |data| i16::from_le_bytes([data[1], data[2]]),
        (INTEGER, 32) => |data| i16::from_le_bytes([data[2], data[3]]),
        (FLOAT, 32) => |data| {
            let value = f32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            // La conversione si ferma ai valori estremi.
            (value * 32_768.0).round() as i16
        },
        _ => return None,
    };
    let size = usize::from(format.bits / 8);
    let channels = usize::from(format.channels);
    if !(1..=2).contains(&channels) {
        return None;
    }
    // Un campione incompleto alla fine si ignora.
    let frames = data.chunks_exact(size * channels);
    Some(
        frames
            .map(|frame| [sample(frame), sample(&frame[size * (channels - 1)..])])
            .collect(),
    )
}

/// `None` se il suono è troppo lungo per un file.
pub(super) fn write(frames: &[Frame]) -> Option<Vec<u8>> {
    const FRAME: u16 = size_of::<Frame>() as u16;
    let length = frames.len().checked_mul(FRAME.into())?;
    let total = u32::try_from(length.checked_add(HEADER - 8)?).ok()?;
    let mut file = Vec::with_capacity(HEADER + length);
    file.extend(b"RIFF");
    file.extend(total.to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(INTEGER.to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * u32::from(FRAME)).to_le_bytes());
    file.extend(FRAME.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend((length as u32).to_le_bytes());
    file.extend(
        frames
            .iter()
            .flatten()
            .flat_map(|sample| sample.to_le_bytes()),
    );
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un file con questi campioni, preceduti da una parte sconosciuta di lunghezza dispari.
    fn file(kind: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVELIST\x01\0\0\0x\0fmt ".to_vec();
        let mut format = Vec::new();
        for value in [
            EXTENSIBLE, channels, 44_100, 0, 0, 0, 0, bits, 22, bits, 0, 0, kind,
        ] {
            format.extend(value.to_le_bytes());
        }
        file.extend((format.len() as u32).to_le_bytes());
        file.extend(format);
        file.extend(b"data");
        file.extend(u32::MAX.to_le_bytes());
        file.extend(data);
        file
    }

    #[test]
    fn every_format_is_read() {
        let floats: Vec<u8> = [-1.0_f32, 2.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        for (kind, bits, data) in [
            (INTEGER, 8, &[0, 0xff][..]),
            (INTEGER, 16, &[0, 0x80, 0xff, 0x7f]),
            (INTEGER, 24, &[9, 0, 0x80, 9, 0xff, 0x7f]),
            (INTEGER, 32, &[9, 9, 0, 0x80, 9, 9, 0xff, 0x7f]),
            (FLOAT, 32, &floats),
        ] {
            let high = if bits == 8 { 0x7f00 } else { i16::MAX };
            let stereo = read(&file(kind, 2, bits, data));
            assert_eq!(stereo, Some((vec![[i16::MIN, high]], 44_100)));
            let mono = read(&file(kind, 1, bits, data));
            assert_eq!(mono, Some((vec![[i16::MIN; 2], [high; 2]], 44_100)));
        }
    }

    #[test]
    fn other_files_are_refused() {
        for (kind, channels, bits) in [
            (2, 1, 16),
            (INTEGER, 3, 16),
            (INTEGER, 0, 16),
            (FLOAT, 1, 64),
        ] {
            assert_eq!(read(&file(kind, channels, bits, &[0; 64])), None);
        }
        // Un file interrotto in qualsiasi punto non ferma il programma.
        let whole = file(INTEGER, 2, 16, &[1, 2, 3, 4, 5]);
        for length in 0..whole.len() - 5 {
            assert_eq!(read(&whole[..length]), None, "{length}");
        }
        assert_eq!(read(&whole).unwrap().0, [[0x201, 0x403]]);
    }
}
