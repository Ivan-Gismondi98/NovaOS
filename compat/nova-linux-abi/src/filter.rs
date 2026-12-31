//! Filtri con cui un programma limita le proprie chiamate per sempre, come con `seccomp`. Sono piccoli programmi per una
//! macchina con due registri, che esaminano numero e argomenti di ogni chiamata.
//!
//! Chi li esegue è nello stesso processo del programma: servono a comportarsi come Linux, non a proteggere. Protegge il
//! recinto del kernel di NOVA OS.

use alloc::vec::Vec;

use crate::Machine;

/// Istruzioni di un filtro, come su Linux.
pub const MAX_FILTER: usize = 4096;
/// Byte di un'istruzione.
pub const INSTRUCTION: usize = 8;
/// Parole esaminate: numero, macchina, posizione e sei argomenti.
const WORDS: usize = 16;
/// Memoria del filtro.
const PLACES: usize = 16;

/// Una chiamata del programma.
#[derive(Clone, Copy, Debug)]
pub struct FilteredCall {
    pub machine: Machine,
    /// Quello di questo processore.
    pub number: u64,
    /// L'istruzione che segue la chiamata.
    pub instruction: u64,
    pub arguments: [u64; 6],
}

impl FilteredCall {
    fn words(&self) -> [u32; WORDS] {
        let mut words = [0; WORDS];
        words[..2].copy_from_slice(&[self.number as u32, self.machine.audit()]);
        let long = [self.instruction].into_iter().chain(self.arguments);
        for (pair, value) in words[2..].as_chunks_mut::<2>().0.iter_mut().zip(long) {
            *pair = [value as u32, (value >> 32) as u32];
        }
        words
    }
}

/// Che cosa accade alla chiamata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Il programma finisce.
    End,
    /// Il programma riceve un segnale, con questo numero.
    Trap(u16),
    /// La chiamata non si esegue e dà questo errore, o zero.
    Error(u16),
    Allow,
}

impl Verdict {
    fn decode(value: u32) -> Self {
        /// Il massimo che Linux restituisce.
        const LAST_ERROR: u16 = 4095;
        /// Funzione non presente: è ciò che riceve chi chiede a un altro programma che non c'è.
        const NO_CALL: u16 = 38;
        let data = value as u16;
        match value & 0xffff_0000 {
            0x0003_0000 => Self::Trap(data),
            0x0005_0000 => Self::Error(data.min(LAST_ERROR)),
            // Dovrebbe decidere un altro programma, che qui non esiste.
            0x7fc0_0000 | 0x7ff0_0000 => Self::Error(NO_CALL),
            0x7ffc_0000 | 0x7fff_0000 => Self::Allow,
            _ => Self::End,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Operand {
    Constant(u32),
    Index,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// Carica in uno dei registri: il primo se `false`.
    Load(bool, u32),
    LoadWord(usize),
    LoadPlace(bool, usize),
    Store(bool, usize),
    /// Copia tra i registri. Vero se verso il secondo.
    Copy(bool),
    Compute(u16, Operand),
    Negate,
    Jump(usize),
    /// Condizione, valore e istruzioni da saltare se è vera o falsa.
    Compare(u16, Operand, [usize; 2]),
    Return(Option<u32>),
}

/// Un filtro controllato: ogni salto va avanti e resta al suo interno, quindi finisce sempre.
#[derive(Clone, Debug)]
pub struct Filter {
    steps: Vec<Step>,
}

impl Filter {
    /// `None` se il contenuto non è un filtro valido.
    #[must_use]
    pub fn parse(content: &[u8]) -> Option<Self> {
        let (instructions, rest) = content.as_chunks::<INSTRUCTION>();
        if !rest.is_empty() || !(1..=MAX_FILTER).contains(&instructions.len()) {
            return None;
        }
        let steps = instructions.iter().enumerate().map(|(index, bytes)| {
            let code = u16::from_le_bytes([bytes[0], bytes[1]]);
            let value = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            let left = instructions.len() - index - 1;
            Step::parse(code, [bytes[2], bytes[3]], value, left)
        });
        let steps = steps.collect::<Option<Vec<_>>>()?;
        matches!(steps.last(), Some(Step::Return(_))).then_some(Self { steps })
    }

    fn run(&self, words: &[u32; WORDS]) -> u32 {
        let (mut first, mut second) = (0_u32, 0_u32);
        let mut places = [0_u32; PLACES];
        let mut next = 0;
        while let Some(step) = self.steps.get(next) {
            next += 1;
            let value = |operand, second| match operand {
                Operand::Constant(value) => value,
                Operand::Index => second,
            };
            match *step {
                Step::Load(false, value) => first = value,
                Step::Load(true, value) => second = value,
                Step::LoadWord(word) => first = words[word],
                Step::LoadPlace(false, place) => first = places[place],
                Step::LoadPlace(true, place) => second = places[place],
                Step::Store(false, place) => places[place] = first,
                Step::Store(true, place) => places[place] = second,
                Step::Copy(false) => first = second,
                Step::Copy(true) => second = first,
                Step::Negate => first = first.wrapping_neg(),
                Step::Compute(operation, operand) => {
                    let value = value(operand, second);
                    first = match operation {
                        0x00 => first.wrapping_add(value),
                        0x10 => first.wrapping_sub(value),
                        0x20 => first.wrapping_mul(value),
                        0x30 => match first.checked_div(value) {
                            Some(result) => result,
                            // Come su Linux, il filtro finisce qui.
                            None => return 0,
                        },
                        0x40 => first | value,
                        0x50 => first & value,
                        0x60 => first.wrapping_shl(value),
                        0x70 => first.wrapping_shr(value),
                        _ => first ^ value,
                    };
                }
                Step::Jump(count) => next += count,
                Step::Compare(condition, operand, counts) => {
                    let value = value(operand, second);
                    let is_true = match condition {
                        0x10 => first == value,
                        0x20 => first > value,
                        0x30 => first >= value,
                        _ => first & value != 0,
                    };
                    next += counts[usize::from(!is_true)];
                }
                Step::Return(value) => return value.unwrap_or(first),
            }
        }
        0
    }
}

impl Step {
    /// `left` sono le istruzioni che seguono questa.
    fn parse(code: u16, jumps: [u8; 2], value: u32, left: usize) -> Option<Self> {
        let place = || usize::try_from(value).ok().filter(|place| *place < PLACES);
        let operand = || match code & 0x08 {
            0 => Operand::Constant(value),
            _ => Operand::Index,
        };
        let length = (4 * WORDS) as u32;
        Some(match code {
            0x00 => Self::Load(false, value),
            0x01 => Self::Load(true, value),
            0x20 if value < length && value.is_multiple_of(4) => {
                Self::LoadWord((value / 4) as usize)
            }
            0x80 => Self::Load(false, length),
            0x81 => Self::Load(true, length),
            0x60 => Self::LoadPlace(false, place()?),
            0x61 => Self::LoadPlace(true, place()?),
            0x02 => Self::Store(false, place()?),
            0x03 => Self::Store(true, place()?),
            0x07 => Self::Copy(true),
            0x87 => Self::Copy(false),
            0x84 => Self::Negate,
            // Divisione per zero, o spostamento oltre la parola.
            0x34 if value == 0 => return None,
            0x64 | 0x74 if value > 31 => return None,
            _ if code & 0x07 == 0x04 && code <= 0xac && !(0x80..0xa0).contains(&code) => {
                Self::Compute(code & 0xf0, operand())
            }
            0x05 => {
                let count = usize::try_from(value).ok()?;
                (count < left).then_some(Self::Jump(count))?
            }
            _ if code & 0x07 == 0x05 && (0x15..=0x4d).contains(&code) => {
                let counts = jumps.map(usize::from);
                let is_inside = counts.iter().all(|count| *count < left);
                is_inside.then_some(Self::Compare(code & 0xf0, operand(), counts))?
            }
            0x06 => Self::Return(Some(value)),
            0x16 => Self::Return(None),
            _ => return None,
        })
    }
}

/// Verdetto di tutti i filtri: vale il più severo.
#[must_use]
pub fn judge<'a>(filters: impl IntoIterator<Item = &'a Filter>, call: &FilteredCall) -> Verdict {
    let words = call.words();
    let results = filters.into_iter().map(|filter| filter.run(&words));
    // Linux confronta la parte alta come un numero con segno. A parità vale l'ultimo filtro aggiunto.
    let strictest = results.reduce(|old, new| {
        let severity = |value: u32| (value & 0xffff_0000).cast_signed();
        if severity(new) <= severity(old) {
            new
        } else {
            old
        }
    });
    strictest.map_or(Verdict::Allow, Verdict::decode)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOW: u32 = 0x7fff_0000;
    const ERROR: u32 = 0x0005_0000;

    fn build(steps: &[(u16, u8, u8, u32)]) -> Vec<u8> {
        let mut content = Vec::new();
        for (code, yes, no, value) in steps {
            content.extend(code.to_le_bytes());
            content.extend([*yes, *no]);
            content.extend(value.to_le_bytes());
        }
        content
    }

    fn call(number: u64, first: u64) -> FilteredCall {
        FilteredCall {
            machine: Machine::X86_64,
            number,
            instruction: 0x1234_5678_9abc,
            arguments: [first, 0, 0, 0, 0, u64::MAX],
        }
    }

    /// Vieta `openat` con EPERM, `kill` con un segnale, e il resto lo permette.
    fn example() -> Filter {
        let steps = [
            (0x20, 0, 0, 4),
            (0x15, 1, 0, Machine::X86_64.audit()),
            (0x06, 0, 0, 0x8000_0000),
            (0x20, 0, 0, 0),
            (0x15, 0, 1, 257),
            (0x06, 0, 0, ERROR | 1),
            (0x15, 0, 1, 62),
            (0x06, 0, 0, 0x0003_0007),
            (0x06, 0, 0, ALLOW),
        ];
        Filter::parse(&build(&steps)).unwrap()
    }

    #[test]
    fn a_filter_decides_by_call_number() {
        let filter = example();
        let verdict = |number| judge([&filter], &call(number, 0));
        assert_eq!(verdict(257), Verdict::Error(1));
        assert_eq!(verdict(62), Verdict::Trap(7));
        assert_eq!(verdict(0), Verdict::Allow);
        assert_eq!(judge([], &call(257, 0)), Verdict::Allow);
        let foreign = FilteredCall {
            machine: Machine::Arm64,
            ..call(0, 0)
        };
        assert_eq!(judge([&filter], &foreign), Verdict::End);
    }

    #[test]
    fn arguments_and_arithmetic_are_seen() {
        // Permette solo se ((parte alta del primo argomento | 1) << 4) - 16 == 0x20 e la parte bassa è maggiore di 7.
        let steps = [
            (0x20, 0, 0, 20),
            (0x44, 0, 0, 1),
            (0x64, 0, 0, 4),
            (0x14, 0, 0, 16),
            (0x02, 0, 0, 3),
            (0x01, 0, 0, 0x20),
            (0x60, 0, 0, 3),
            (0x1d, 0, 3, 0),
            (0x20, 0, 0, 16),
            (0x25, 0, 1, 7),
            (0x06, 0, 0, ALLOW),
            (0x06, 0, 0, ERROR | 13),
        ];
        let filter = Filter::parse(&build(&steps)).unwrap();
        let verdict = |first| judge([&filter], &call(1, first));
        assert_eq!(verdict(3 << 32 | 8), Verdict::Allow);
        assert_eq!(verdict(3 << 32 | 7), Verdict::Error(13));
        assert_eq!(verdict(4 << 32 | 8), Verdict::Error(13));
    }

    #[test]
    fn the_strictest_filter_wins() {
        let only = |value| Filter::parse(&build(&[(0x06, 0, 0, value)])).unwrap();
        let [allow, error, end, thread] = [ALLOW, ERROR | 2, 0x8000_0000, 0].map(only);
        let verdict = |filters: &[&Filter]| judge(filters.iter().copied(), &call(1, 0));
        assert_eq!(verdict(&[&allow, &error]), Verdict::Error(2));
        assert_eq!(verdict(&[&error, &allow]), Verdict::Error(2));
        assert_eq!(verdict(&[&error, &end, &allow]), Verdict::End);
        assert_eq!(verdict(&[&thread, &error]), Verdict::End);
        assert_eq!(verdict(&[&only(ERROR | 3), &error]), Verdict::Error(2));
    }

    #[test]
    fn division_by_a_zero_register_ends_the_program() {
        let steps = [(0x00, 0, 0, 9), (0x3c, 0, 0, 0), (0x06, 0, 0, ALLOW)];
        let filter = Filter::parse(&build(&steps)).unwrap();
        assert_eq!(judge([&filter], &call(1, 0)), Verdict::End);
    }

    #[test]
    fn wrong_filters_are_refused() {
        let end = (0x06, 0, 0, ALLOW);
        let wrong: [&[(u16, u8, u8, u32)]; 14] = [
            &[],
            // Non finisce con un risultato.
            &[(0x00, 0, 0, 1)],
            // Salti oltre la fine.
            &[(0x05, 0, 0, 1), end],
            &[(0x05, 0, 0, u32::MAX), end],
            &[(0x15, 1, 0, 0), end],
            &[(0x15, 0, 1, 0), end],
            // Letture oltre i dati, non allineate o di altre dimensioni.
            &[(0x20, 0, 0, 64), end],
            &[(0x20, 0, 0, 2), end],
            &[(0x28, 0, 0, 0), end],
            &[(0x40, 0, 0, 0), end],
            // Memoria che non c'è.
            &[(0x02, 0, 0, 16), end],
            &[(0x34, 0, 0, 0), end],
            &[(0x64, 0, 0, 32), end],
            // Resto di una divisione, che Linux qui non accetta.
            &[(0x94, 0, 0, 3), end],
        ];
        for steps in wrong {
            assert!(Filter::parse(&build(steps)).is_none(), "{steps:x?}");
        }
        let mut cut = build(&[end]);
        cut.pop();
        assert!(Filter::parse(&cut).is_none());
        let long = alloc::vec![end; MAX_FILTER + 1];
        assert!(Filter::parse(&build(&long)).is_none());
        assert!(Filter::parse(&build(&long[1..])).is_some());
    }

    /// Codici a caso non causano mai un errore di chi li esegue, e ogni filtro accettato finisce.
    #[test]
    fn random_filters_are_harmless() {
        let mut state = 0x9e37_79b9_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut accepted = 0;
        for _ in 0..200_000 {
            let count = 1 + random() % 6;
            let mut steps: Vec<_> = (0..count)
                .map(|_| {
                    let value = (random() % 40) as u32;
                    (
                        random() as u16 & 0xff,
                        random() as u8 % 4,
                        random() as u8 % 4,
                        value,
                    )
                })
                .collect();
            steps.push((0x16, 0, 0, 0));
            if let Some(filter) = Filter::parse(&build(&steps)) {
                accepted += 1;
                let _ = judge([&filter], &call(random(), random()));
            }
        }
        assert!(accepted > 1000, "{accepted}");
    }
}
