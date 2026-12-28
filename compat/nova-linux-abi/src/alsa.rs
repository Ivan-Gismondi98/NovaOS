//! Scelta del formato con l'interfaccia ALSA di Linux.
//!
//! Il programma invia, per ogni grandezza, l'intervallo dei valori che accetta. Il dispositivo lo riduce a quelli
//! possibili, anche in base alle altre grandezze: la durata, per esempio, dipende dal numero di campioni.

use crate::sound::{Samples, SoundFormat};

/// `struct snd_pcm_hw_params`.
pub const PARAMETERS_LENGTH: usize = 608;

/// Inizio e lunghezza degli insiemi: accesso, campioni e varianti. Ne servono solo i primi 32 valori.
const SETS: usize = 4;
const SET_LENGTH: usize = 32;
/// Inizio degli intervalli, dopo cinque insiemi riservati.
const INTERVALS: usize = SETS + 8 * SET_LENGTH;
const INTERVAL_LENGTH: usize = 12;
/// Inizio dei numeri che seguono gli intervalli e quelli riservati.
const NUMBERS: usize = INTERVALS + 21 * INTERVAL_LENGTH;

/// Campioni di tutti i canali uno accanto all'altro, trasferiti tramite una memoria condivisa o con letture e scritture.
const INTERLEAVED: u32 = 1 | 1 << 3;
/// Il dispositivo dichiara la memoria condivisa, l'ordine dei canali e il trasferimento a blocchi.
const ABILITIES: u32 = 0x3 | 0x100 | 0x1_0000;

/// Un campione dura al massimo quanto lo spazio del servizio audio: 160 ms.
const MAX_TIME: u32 = 160_000;
/// Con meno di quattro periodi del servizio il suono potrebbe interrompersi.
const MIN_TIME: u32 = 40_000;
/// Il servizio prende il suono ogni 10 ms.
const MIN_BLOCK_TIME: u32 = 10_000;

/// Grandezze descritte da un intervallo, nell'ordine di Linux.
#[derive(Clone, Copy)]
#[repr(usize)]
enum Value {
    SampleBits,
    FrameBits,
    Channels,
    Rate,
    BlockTime,
    BlockSize,
    BlockBytes,
    Blocks,
    Time,
    Size,
    Bytes,
}

const VALUES: usize = 11;

/// `(a, b, c, n)`: `a` per `n` è uguale a `b` per `c`.
const RELATIONS: [(Value, Value, Value, u32); 6] = [
    (Value::FrameBits, Value::SampleBits, Value::Channels, 1),
    (Value::BlockBytes, Value::BlockSize, Value::FrameBits, 8),
    (Value::Bytes, Value::Size, Value::FrameBits, 8),
    (Value::Size, Value::BlockSize, Value::Blocks, 1),
    (Value::BlockSize, Value::BlockTime, Value::Rate, 1_000_000),
    (Value::Size, Value::Time, Value::Rate, 1_000_000),
];

/// Un estremo escluso serve quando il valore esatto non è intero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Interval {
    min: u32,
    max: u32,
    excludes_min: bool,
    excludes_max: bool,
    is_integer: bool,
}

impl Interval {
    const ANY: Self = Self::new(0, u32::MAX);

    const fn new(min: u32, max: u32) -> Self {
        Self {
            min,
            max,
            excludes_min: false,
            excludes_max: false,
            is_integer: false,
        }
    }

    const fn integer(min: u32, max: u32) -> Self {
        let mut interval = Self::new(min, max);
        interval.is_integer = true;
        interval
    }

    /// Valori comuni ai due. `None` se non ce ne sono.
    fn and(self, other: Self) -> Option<Self> {
        let (mut min, excludes_min) =
            (self.min, self.excludes_min).max((other.min, other.excludes_min));
        // Con lo stesso estremo prevale chi lo esclude.
        let (mut max, includes_max) =
            (self.max, !self.excludes_max).min((other.max, !other.excludes_max));
        let mut excludes = (excludes_min, !includes_max);
        let is_integer = self.is_integer || other.is_integer;
        if is_integer {
            min = min.checked_add(excludes.0.into())?;
            max = max.checked_sub(excludes.1.into())?;
            excludes = (false, false);
        }
        let is_empty = min > max || min == max && (excludes.0 || excludes.1);
        (!is_empty).then_some(Self {
            min,
            max,
            excludes_min: excludes.0,
            excludes_max: excludes.1,
            is_integer: is_integer || min == max,
        })
    }

    /// `self * other / divisor`.
    fn times(self, other: Self, divisor: u32) -> Self {
        let divide = |value: u64| {
            (
                value / u64::from(divisor),
                !value.is_multiple_of(divisor.into()),
            )
        };
        let (min, min_rest) = divide(u64::from(self.min) * u64::from(other.min));
        let (max, max_rest) = divide(u64::from(self.max) * u64::from(other.max));
        Self::from_exact(
            (min, min_rest || self.excludes_min || other.excludes_min),
            (max, max_rest, self.excludes_max || other.excludes_max),
        )
    }

    /// `self * factor / divisor`.
    fn over(self, divisor: Self, factor: u32) -> Self {
        let product = |value: u32| u64::from(value) * u64::from(factor);
        let (min, min_rest) = match u64::from(divisor.max) {
            0 => (0, false),
            other => (product(self.min) / other, product(self.min) % other != 0),
        };
        let (max, max_rest) = match u64::from(divisor.min) {
            0 => (u64::MAX, false),
            other => (product(self.max) / other, product(self.max) % other != 0),
        };
        Self::from_exact(
            (min, min_rest || self.excludes_min || divisor.excludes_max),
            (max, max_rest, self.excludes_max || divisor.excludes_min),
        )
    }

    /// Estremi già divisi. Il secondo valore dice se l'estremo è escluso o, per il massimo, se resta qualcosa.
    fn from_exact(min: (u64, bool), max: (u64, bool, bool)) -> Self {
        let mut result = Self::ANY;
        match u32::try_from(min.0) {
            Ok(value) => (result.min, result.excludes_min) = (value, min.1),
            Err(_) => result.min = u32::MAX,
        }
        // Con un resto il massimo sale all'intero successivo, che è escluso.
        if let Ok(value) = u32::try_from(max.0.saturating_add(max.1.into())) {
            (result.max, result.excludes_max) = (value, max.1 || max.2);
        }
        result
    }
}

/// Valori accettati dal programma e possibili per il dispositivo.
#[derive(Clone, PartialEq, Eq)]
struct Parameters {
    accesses: u32,
    samples: u32,
    variants: u32,
    values: [Interval; VALUES],
}

/// Formato e spazio scelti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundPlan {
    pub format: SoundFormat,
    /// Campioni che possono attendere.
    pub size: u32,
}

/// Numero del formato in ALSA.
fn code(samples: Samples) -> u32 {
    match samples {
        Samples::Byte => 1,
        Samples::Short => 2,
        Samples::Long => 10,
        Samples::Padded => 6,
        Samples::Float => 14,
        Samples::Packed => 32,
    }
}

impl Parameters {
    fn read(data: &[u8; PARAMETERS_LENGTH]) -> Self {
        let set = |index: usize| number(data, SETS + index * SET_LENGTH);
        let mut values = [Interval::ANY; VALUES];
        for (index, value) in values.iter_mut().enumerate() {
            let start = INTERVALS + index * INTERVAL_LENGTH;
            let bits = number(data, start + 8);
            *value = Interval {
                min: number(data, start),
                max: number(data, start + 4),
                excludes_min: bits & 1 != 0,
                excludes_max: bits & 2 != 0,
                is_integer: bits & 4 != 0,
            };
        }
        Self {
            accesses: set(0),
            samples: set(1),
            variants: set(2),
            values,
        }
    }

    fn write(&self, data: &mut [u8; PARAMETERS_LENGTH]) {
        let old = Self::read(data);
        let mut changed = 0;
        let sets = [
            (self.accesses, old.accesses),
            (self.samples, old.samples),
            (self.variants, old.variants),
        ];
        for (index, (new, old)) in sets.into_iter().enumerate() {
            changed |= u32::from(new != old) << index;
            let set = &mut data[SETS + index * SET_LENGTH..][..SET_LENGTH];
            set.fill(0);
            set[..4].copy_from_slice(&new.to_le_bytes());
        }
        for (index, (new, old)) in self.values.iter().zip(&old.values).enumerate() {
            changed |= u32::from(new != old) << (8 + index);
            let bits = u32::from(new.excludes_min)
                | u32::from(new.excludes_max) << 1
                | u32::from(new.is_integer) << 2;
            let start = INTERVALS + index * INTERVAL_LENGTH;
            for (index, value) in [new.min, new.max, bits].into_iter().enumerate() {
                put(data, start + index * 4, value);
            }
        }
        let bits = self.values[Value::SampleBits as usize].max;
        let rate = self.values[Value::Rate as usize].max;
        // Nessuna richiesta in sospeso, che cosa è cambiato, che cosa sa fare il dispositivo, bit che contano, campioni
        // al secondo come frazione.
        for (index, value) in [0, changed, ABILITIES, bits, rate, 1]
            .into_iter()
            .enumerate()
        {
            put(data, NUMBERS + index * 4, value);
        }
    }

    /// Riduce una grandezza. `Some(true)` se è cambiata, `None` se non resta alcun valore.
    fn limit(&mut self, value: Value, limit: Interval) -> Option<bool> {
        let old = &mut self.values[value as usize];
        let new = old.and(limit)?;
        Some(core::mem::replace(old, new) != new)
    }

    /// Toglie i valori impossibili. `None` se non ne resta alcuno.
    fn refine(&mut self) -> Option<()> {
        self.accesses &= INTERLEAVED;
        self.variants &= 1;
        let (first, last) = SoundFormat::RATES.into_inner();
        for (value, limit) in [
            (Value::Channels, Interval::integer(1, 2)),
            (Value::Rate, Interval::integer(first, last)),
            (Value::BlockTime, Interval::new(MIN_BLOCK_TIME, u32::MAX)),
            (Value::Blocks, Interval::integer(2, u32::MAX)),
            (Value::Time, Interval::new(MIN_TIME, MAX_TIME)),
            (Value::BlockSize, Interval::integer(1, u32::MAX)),
            (Value::Size, Interval::integer(1, u32::MAX)),
        ] {
            self.limit(value, limit)?;
        }
        loop {
            let bits = self.values[Value::SampleBits as usize];
            let possible = Samples::ALL.into_iter().filter(|samples| {
                let own = samples.size() as u32 * 8;
                self.samples & 1 << code(*samples) != 0
                    && bits.and(Interval::integer(own, own)).is_some()
            });
            let (mut set, mut range) = (0, None);
            for samples in possible {
                set |= 1 << code(samples);
                let own = samples.size() as u32 * 8;
                let (min, _) = range.unwrap_or((own, own));
                range = Some((min, own));
            }
            self.samples = set;
            let (min, max) = range?;
            let mut has_changed = self.limit(Value::SampleBits, Interval::integer(min, max))?;
            for (product, first, second, factor) in RELATIONS {
                let value = |value: Value| self.values[value as usize];
                let (a, b, c) = (value(product), value(first), value(second));
                has_changed |= self.limit(product, b.times(c, factor))?;
                has_changed |= self.limit(first, a.over(c, factor))?;
                has_changed |= self.limit(second, a.over(b, factor))?;
            }
            if !has_changed {
                break;
            }
        }
        (self.accesses != 0 && self.variants != 0).then_some(())
    }

    /// Sceglie un solo valore per ogni grandezza: il minimo per tutte, il massimo per lo spazio.
    fn choose(&mut self) -> Option<SoundPlan> {
        self.refine()?;
        self.accesses = 1 << self.accesses.trailing_zeros();
        self.samples = 1 << self.samples.trailing_zeros();
        self.refine()?;
        for value in [Value::Channels, Value::Rate, Value::BlockTime] {
            let Interval {
                min, excludes_min, ..
            } = self.values[value as usize];
            // Un estremo escluso resta tale: basta l'intervallo che contiene solo il primo valore possibile.
            let mut only = Interval::new(min, min + u32::from(excludes_min));
            only.excludes_min = excludes_min;
            self.limit(value, only)?;
            self.refine()?;
        }
        let size = self.values[Value::Size as usize].max;
        self.limit(Value::Size, Interval::integer(size, size))?;
        self.refine()?;
        let samples = Samples::ALL
            .into_iter()
            .find(|samples| self.samples == 1 << code(*samples))?;
        Some(SoundPlan {
            format: SoundFormat {
                samples,
                is_stereo: self.values[Value::Channels as usize].min == 2,
                rate: self.values[Value::Rate as usize].min,
            },
            size,
        })
    }
}

/// Riduce i parametri di un programma a quelli possibili. `None` se non ce ne sono.
#[must_use]
pub fn refine_parameters(data: &mut [u8; PARAMETERS_LENGTH]) -> Option<()> {
    let mut parameters = Parameters::read(data);
    parameters.refine()?;
    parameters.write(data);
    Some(())
}

/// Come [`refine_parameters`], e sceglie quelli da usare.
#[must_use]
pub fn choose_parameters(data: &mut [u8; PARAMETERS_LENGTH]) -> Option<SoundPlan> {
    let mut parameters = Parameters::read(data);
    let plan = parameters.choose()?;
    parameters.write(data);
    Some(plan)
}

fn number(data: &[u8], start: usize) -> u32 {
    let bytes = data[start..].first_chunk();
    bytes.map_or(0, |bytes| u32::from_le_bytes(*bytes))
}

fn put(data: &mut [u8], start: usize, value: u32) {
    data[start..start + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// Tutto ciò che un programma può chiedere, come lo prepara la libreria di ALSA.
    fn any() -> [u8; PARAMETERS_LENGTH] {
        let mut data = [0; PARAMETERS_LENGTH];
        data[SETS..INTERVALS].fill(0xff);
        for index in 0..VALUES {
            put(&mut data, INTERVALS + index * INTERVAL_LENGTH + 4, u32::MAX);
        }
        data
    }

    fn set(data: &mut [u8; PARAMETERS_LENGTH], value: Value, min: u32, max: u32) {
        let start = INTERVALS + value as usize * INTERVAL_LENGTH;
        put(data, start, min);
        put(data, start + 4, max);
    }

    fn range(data: &[u8; PARAMETERS_LENGTH], value: Value) -> (u32, u32) {
        let value = Parameters::read(data).values[value as usize];
        (value.min, value.max)
    }

    #[test]
    fn everything_becomes_what_is_possible() {
        let mut data = any();
        refine_parameters(&mut data).unwrap();
        let parameters = Parameters::read(&data);
        assert_eq!((parameters.accesses, parameters.variants), (9, 1));
        assert_eq!(parameters.samples, 1 << 1 | 1 << 2 | 1 << 10);
        assert_eq!(range(&data, Value::SampleBits), (8, 32));
        assert_eq!(range(&data, Value::FrameBits), (8, 64));
        assert_eq!(range(&data, Value::Rate), (4000, 192_000));
        assert_eq!(range(&data, Value::Time), (40_000, 160_000));
        assert_eq!(range(&data, Value::Size), (160, 30_720));
        assert_eq!(range(&data, Value::Blocks).0, 2);
        // Una seconda volta non cambia nulla.
        let before = data;
        refine_parameters(&mut data).unwrap();
        assert_eq!(number(&data, NUMBERS + 4), 0);
        assert_eq!(before[..NUMBERS], data[..NUMBERS]);
    }

    #[test]
    fn a_usual_request_is_respected() {
        let mut data = any();
        put(&mut data, SETS + SET_LENGTH, 1 << 2);
        set(&mut data, Value::Channels, 2, 2);
        set(&mut data, Value::Rate, 44_100, 44_100);
        set(&mut data, Value::BlockSize, 1024, 1024);
        set(&mut data, Value::Blocks, 4, 4);
        let plan = choose_parameters(&mut data).unwrap();
        let format = SoundFormat {
            samples: Samples::Short,
            is_stereo: true,
            rate: 44_100,
        };
        assert_eq!(plan, SoundPlan { format, size: 4096 });
        assert_eq!(range(&data, Value::Bytes), (16_384, 16_384));
        // 23,2 ms: il valore esatto non è intero.
        assert_eq!(range(&data, Value::BlockTime), (23_219, 23_220));
    }

    #[test]
    fn the_choice_is_always_consistent() {
        for rate in [4000, 8000, 11_025, 22_050, 44_100, 48_000, 96_000, 192_000] {
            let mut data = any();
            set(&mut data, Value::Rate, rate, rate);
            let plan = choose_parameters(&mut data).unwrap();
            assert_eq!(plan.format.rate, rate);
            let (size, block) = (range(&data, Value::Size), range(&data, Value::BlockSize));
            let blocks = range(&data, Value::Blocks);
            assert!(size.0 == size.1 && block.0 == block.1 && blocks.0 == blocks.1);
            assert_eq!(block.0 * blocks.0, size.0);
            // Chi rimanda ciò che ha ricevuto ottiene lo stesso.
            assert_eq!(choose_parameters(&mut data), Some(plan));
        }
    }

    #[test]
    fn impossible_requests_are_refused() {
        for (value, min, max) in [
            (Value::Channels, 3, 8),
            (Value::Rate, 1, 3999),
            (Value::Time, 1, 39_999),
            (Value::SampleBits, 17, 31),
            (Value::Rate, 48_000, 44_100),
            (Value::Bytes, 0, 0),
        ] {
            let mut data = any();
            set(&mut data, value, min, max);
            assert_eq!(refine_parameters(&mut data), None, "{}", value as usize);
        }
        // Canali separati, o un formato che non c'è.
        for (set, bits) in [(0, 0x12), (1, 1 << 6), (2, 2)] {
            let mut data = any();
            put(&mut data, SETS + set * SET_LENGTH, bits);
            assert_eq!(refine_parameters(&mut data), None);
        }
    }

    #[test]
    fn hostile_requests_end() {
        let mut state = 1_u32;
        for _ in 0..20_000 {
            let mut data = any();
            for _ in 0..6 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let index = state as usize % (VALUES * 3);
                let value = state >> (state >> 27);
                put(&mut data, INTERVALS + index * 4, value);
            }
            if let Some(plan) = choose_parameters(&mut data) {
                assert!(SoundFormat::RATES.contains(&plan.format.rate));
                assert!((160..=30_720).contains(&plan.size));
            }
        }
    }
}
