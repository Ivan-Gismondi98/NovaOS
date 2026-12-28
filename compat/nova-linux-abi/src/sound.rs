//! Conversione del suono tra il formato scelto da un programma e quello di NOVA OS.

use alloc::vec::Vec;
use core::ops::RangeInclusive;

/// Un campione per ciascuno dei due canali.
pub type Frame = [i16; 2];

/// Campioni al secondo di NOVA OS.
const RATE: u32 = 48_000;
/// Byte di un campione per tutti i canali, al massimo.
const MAX_SIZE: usize = 8;
/// Il campione più alto. Quello più basso supera di poco -1, e torna uguale.
const LOUDEST: f32 = 32_767.0;

/// Campioni che i programmi possono usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Samples {
    /// Senza segno, su 8 bit.
    Byte,
    /// Con segno, dal byte meno significativo.
    Short,
    Long,
    /// 24 bit in 3 byte.
    Packed,
    /// 24 bit in 4 byte, con quello più significativo da ignorare.
    Padded,
    /// Con la virgola, da -1 a 1.
    Float,
}

impl Samples {
    /// Quelli che i dispositivi OSS e ALSA dichiarano.
    pub const ALL: [Self; 3] = [Self::Byte, Self::Short, Self::Long];

    /// Numero dell'interfaccia OSS: un bit per formato.
    #[must_use]
    pub fn code(self) -> u32 {
        match self {
            Self::Byte => 0x8,
            Self::Short => 0x10,
            Self::Long => 0x1000,
            Self::Float => 0x4000,
            Self::Padded => 0x8000,
            Self::Packed => 0x4_0000,
        }
    }

    pub(crate) fn size(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Short => 2,
            Self::Packed => 3,
            Self::Long | Self::Padded | Self::Float => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundFormat {
    pub samples: Samples,
    pub is_stereo: bool,
    /// In [`Self::RATES`].
    pub rate: u32,
}

impl SoundFormat {
    pub const RATES: RangeInclusive<u32> = 4000..=192_000;
    /// Quello di un dispositivo OSS appena aperto.
    pub const INITIAL: Self = Self {
        samples: Samples::Byte,
        is_stereo: false,
        rate: 8000,
    };

    #[must_use]
    pub fn channels(self) -> usize {
        1 + usize::from(self.is_stereo)
    }

    /// Byte di un campione per tutti i canali.
    #[must_use]
    pub fn frame_size(self) -> usize {
        self.samples.size() * self.channels()
    }

    /// Byte che durano quanto `frames` campioni di NOVA OS, senza dividere un campione.
    #[must_use]
    pub fn size_of(self, frames: usize) -> usize {
        let own = frames as u64 * u64::from(self.rate) / u64::from(RATE);
        own as usize * self.frame_size()
    }

    /// Byte che, ripetuto, non si sente.
    #[must_use]
    pub fn silence(self) -> u8 {
        match self.samples {
            Samples::Byte => 0x80,
            _ => 0,
        }
    }

    fn read(self, data: &[u8]) -> Frame {
        let size = self.samples.size();
        let read = |channel: usize| match data[channel * size..][..size] {
            [a, b, c, d] if self.samples == Samples::Float => {
                let value = f32::from_le_bytes([a, b, c, d]) * LOUDEST;
                // La conversione toglie la parte dopo la virgola, e limita i valori troppo grandi.
                (value + 0.5_f32.copysign(value)) as i16
            }
            [_, low, high, _] if self.samples == Samples::Padded => i16::from_le_bytes([low, high]),
            [value] => i16::from_le_bytes([0, value ^ 0x80]),
            // I due byte più significativi.
            [.., low, high] => i16::from_le_bytes([low, high]),
            [] => 0,
        };
        [read(0), read(self.channels() - 1)]
    }

    fn write(self, frame: Frame, target: &mut Vec<u8>) {
        let [left, right] = frame;
        let middle = i32::midpoint(left.into(), right.into()) as i16;
        let channels = if self.is_stereo { frame } else { [middle; 2] };
        for value in &channels[..self.channels()] {
            match self.samples {
                Samples::Byte => target.push((value >> 8) as u8 ^ 0x80),
                Samples::Short => target.extend(value.to_le_bytes()),
                Samples::Long => target.extend((i32::from(*value) << 16).to_le_bytes()),
                Samples::Packed => {
                    let [low, high] = value.to_le_bytes();
                    target.extend([0, low, high]);
                }
                Samples::Padded => target.extend((i32::from(*value) << 8).to_le_bytes()),
                Samples::Float => target.extend((f32::from(*value) / LOUDEST).to_le_bytes()),
            }
        }
    }
}

/// Cambia il numero di campioni al secondo, con una curva che passa per tutti quelli ricevuti.
struct Resampler {
    /// Campioni ricevuti per ognuno prodotto, con 32 bit dopo la virgola.
    step: u64,
    /// Posizione del prossimo tra i due campioni centrali di `known`.
    position: u64,
    known: [Frame; 4],
}

impl Resampler {
    const ONE: u64 = 1 << 32;

    /// `None` se non serve.
    fn new(from: u32, to: u32) -> Option<Self> {
        (from != to).then(|| Self {
            step: u64::from(from) * Self::ONE / u64::from(to),
            // Il primo campione prodotto è il primo ricevuto.
            position: 3 * Self::ONE,
            known: [[0; 2]; 4],
        })
    }

    fn push(&mut self, frame: Frame, target: &mut impl FnMut(Frame)) {
        let [_, a, b, c] = self.known;
        self.known = [a, b, c, frame];
        // Alla prima posizione utile mancano i campioni che la seguono.
        if self.position >= Self::ONE {
            self.position -= Self::ONE;
        }
        while self.position < Self::ONE {
            target(self.interpolate());
            self.position += self.step;
        }
    }

    fn interpolate(&self) -> Frame {
        const BITS: u32 = 15;
        let t = (self.position >> (32 - BITS)) as i64;
        core::array::from_fn(|channel| {
            let [a, b, c, d] = self.known.map(|frame| i64::from(frame[channel]));
            // Curva di Catmull-Rom, raddoppiata per usare solo interi.
            let cubic = -a + 3 * b - 3 * c + d;
            let square = 2 * a - 5 * b + 4 * c - d;
            let scale = |value: i64| (value * t) >> BITS;
            let sum = scale(scale(scale(cubic) + square) + c - a);
            (b + (sum >> 1)).clamp(i16::MIN.into(), i16::MAX.into()) as i16
        })
    }
}

/// Dal formato di un programma a quello di NOVA OS.
pub struct SoundReader {
    format: SoundFormat,
    resampler: Option<Resampler>,
    /// Inizio di un campione di cui manca il resto.
    partial: [u8; MAX_SIZE],
    length: usize,
}

impl SoundReader {
    #[must_use]
    pub fn new(format: SoundFormat) -> Self {
        Self {
            format,
            resampler: Resampler::new(format.rate, RATE),
            partial: [0; MAX_SIZE],
            length: 0,
        }
    }

    /// Converte `source`, che può finire in qualsiasi punto.
    pub fn read(&mut self, mut source: &[u8], target: &mut Vec<Frame>) {
        let size = self.format.frame_size();
        while self.length + source.len() >= size {
            let (first, rest) = source.split_at(size - self.length);
            self.partial[self.length..size].copy_from_slice(first);
            (source, self.length) = (rest, 0);
            let frame = self.format.read(&self.partial[..size]);
            self.push(frame, target);
        }
        self.partial[self.length..][..source.len()].copy_from_slice(source);
        self.length += source.len();
    }

    /// Aggiunge i campioni che aspettavano i successivi.
    pub fn finish(&mut self, target: &mut Vec<Frame>) {
        if self.resampler.is_some() {
            for _ in 0..2 {
                self.push([0; 2], target);
            }
        }
        *self = Self::new(self.format);
    }

    fn push(&mut self, frame: Frame, target: &mut Vec<Frame>) {
        match &mut self.resampler {
            Some(resampler) => resampler.push(frame, &mut |frame| target.push(frame)),
            None => target.push(frame),
        }
    }
}

/// Dal formato di NOVA OS a quello di un programma.
pub struct SoundWriter {
    format: SoundFormat,
    resampler: Option<Resampler>,
}

impl SoundWriter {
    #[must_use]
    pub fn new(format: SoundFormat) -> Self {
        Self {
            format,
            resampler: Resampler::new(RATE, format.rate),
        }
    }

    pub fn write(&mut self, source: &[Frame], target: &mut Vec<u8>) {
        for frame in source {
            match &mut self.resampler {
                Some(resampler) => {
                    resampler.push(*frame, &mut |frame| self.format.write(frame, target));
                }
                None => self.format.write(*frame, target),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn formats() -> impl Iterator<Item = SoundFormat> {
        let others = [Samples::Packed, Samples::Padded, Samples::Float];
        let all = Samples::ALL.into_iter().chain(others);
        all.flat_map(|samples| {
            [false, true].into_iter().flat_map(move |is_stereo| {
                [4000, 8000, 44_100, 48_000, 192_000].map(|rate| SoundFormat {
                    samples,
                    is_stereo,
                    rate,
                })
            })
        })
    }

    #[test]
    fn the_same_format_changes_nothing() {
        let format = SoundFormat {
            samples: Samples::Short,
            is_stereo: true,
            rate: 48_000,
        };
        let sound = [[1, -1], [i16::MAX, i16::MIN], [300, 7]];
        let (mut data, mut result) = (Vec::new(), Vec::new());
        SoundWriter::new(format).write(&sound, &mut data);
        assert_eq!(data[4..8], [0xff, 0x7f, 0, 0x80]);
        let mut reader = SoundReader::new(format);
        // Anche un byte alla volta.
        for byte in &data {
            reader.read(core::slice::from_ref(byte), &mut result);
        }
        reader.finish(&mut result);
        assert_eq!(result, sound);
    }

    #[test]
    fn samples_keep_their_value() {
        for (samples, data) in [
            (Samples::Byte, &[0, 0xff][..]),
            (Samples::Short, &[0, 0x80, 0, 0x7f]),
            (Samples::Long, &[9, 9, 0, 0x80, 9, 9, 0, 0x7f]),
        ] {
            let mut format = SoundFormat {
                samples,
                is_stereo: true,
                rate: 48_000,
            };
            let mut result = Vec::new();
            SoundReader::new(format).read(data, &mut result);
            assert_eq!(result, [[i16::MIN, 0x7f00]]);
            format.is_stereo = false;
            result.clear();
            SoundReader::new(format).read(data, &mut result);
            assert_eq!(result, [[i16::MIN; 2], [0x7f00; 2]]);
            let mut written = Vec::new();
            SoundWriter::new(format).write(&[[100 << 8, 50 << 8]], &mut written);
            let mut result = Vec::new();
            SoundReader::new(format).read(&written, &mut result);
            assert_eq!(result, [[75 << 8; 2]]);
        }
    }

    #[test]
    fn every_sample_survives_the_wider_formats() {
        for samples in [
            Samples::Long,
            Samples::Packed,
            Samples::Padded,
            Samples::Float,
        ] {
            let format = SoundFormat {
                samples,
                is_stereo: false,
                rate: RATE,
            };
            let all = (i16::MIN..=i16::MAX)
                .map(|value| [value; 2])
                .collect::<Vec<_>>();
            let (mut data, mut result) = (Vec::new(), Vec::new());
            SoundWriter::new(format).write(&all, &mut data);
            SoundReader::new(format).read(&data, &mut result);
            assert!(result == all, "{samples:?}");
        }
        // Fuori dai limiti, o senza senso.
        let format = SoundFormat {
            samples: Samples::Float,
            is_stereo: false,
            rate: RATE,
        };
        let data = [9.0, -9.0, f32::INFINITY, f32::NAN].map(f32::to_le_bytes);
        let mut result = Vec::new();
        SoundReader::new(format).read(data.as_flattened(), &mut result);
        let expected = [i16::MAX, i16::MIN, i16::MAX, 0].map(|value| [value; 2]);
        assert_eq!(result, expected);
    }

    #[test]
    fn duration_and_shape_survive_every_rate() {
        for format in formats() {
            // Un secondo di una nota da 200 oscillazioni.
            let wave = |index: usize, rate: u32| {
                let angle = index as f64 * 200.0 / f64::from(rate) * core::f64::consts::TAU;
                (angle.sin() * 20_000.0) as i16
            };
            let mut data = Vec::new();
            for index in 0..format.rate as usize {
                format.write([wave(index, format.rate); 2], &mut data);
            }
            assert_eq!(data.len(), format.size_of(RATE as usize));
            let mut result = Vec::new();
            let mut reader = SoundReader::new(format);
            for part in data.chunks(777) {
                reader.read(part, &mut result);
            }
            reader.finish(&mut result);
            let length = result.len() as i64 - i64::from(RATE);
            assert!(length.abs() <= 24, "{format:?}: {length}");
            // Con 20 campioni per oscillazione la curva si discosta poco. All'inizio manca ciò che precede, alla fine il seguito.
            for (index, [left, right]) in result.iter().enumerate().take(47_900).skip(48) {
                let error = i32::from(wave(index, RATE)) - i32::from(*left);
                assert!(
                    left == right && error.abs() < 500,
                    "{format:?} {index}: {error}"
                );
            }
            // E viceversa.
            let mut again = Vec::new();
            SoundWriter::new(format).write(&result, &mut again);
            let length = again.len() as i64 - data.len() as i64;
            assert!(length.unsigned_abs() as usize <= 200 * format.frame_size());
        }
    }

    #[test]
    fn loud_sounds_do_not_wrap() {
        let format = SoundFormat {
            samples: Samples::Short,
            is_stereo: false,
            rate: 11_025,
        };
        let mut data = Vec::new();
        for index in 0..400 {
            let value = if index / 4 % 2 == 0 {
                i16::MAX
            } else {
                i16::MIN
            };
            data.extend(value.to_le_bytes());
        }
        let mut result = Vec::new();
        SoundReader::new(format).read(&data, &mut result);
        let steps = result.windows(2);
        let largest = steps.map(|pair| i32::from(pair[0][0]).abs_diff(pair[1][0].into()));
        assert!(largest.max() < Some(40_000));
    }
}
