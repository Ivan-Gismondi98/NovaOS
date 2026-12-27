//! Posizione di un processore: con chi condivide il core e la cache, e se consuma meno.
//!
//! I valori vengono dal processore stesso, che in una macchina virtuale può descriversi in qualsiasi
//! modo: servono solo a scegliere dove eseguire i thread, mai alla sicurezza.

use core::arch::x86_64::__cpuid_count;

use crate::Topology;

/// Risposta del processore: `eax`, `ebx`, `ecx` ed `edx`.
type Leaf = [u32; 4];

/// Descrizione dei livelli, in ordine di preferenza.
const LEVELS: [u32; 2] = [0x1f, 0x0b];
/// Livelli che un processore può elencare: il limite interrompe una risposta senza fine.
const MAX_LEVELS: u32 = 8;
const HYBRID: u32 = 0x1a;
const FIRST_AMD: u32 = 0x8000_0000;
const AMD_FEATURES: u32 = 0x8000_0001;
const AMD_CACHES: u32 = 0x8000_001d;
const AMD_CORE: u32 = 0x8000_001e;
const AMD_LEVELS: u32 = 0x8000_0026;

/// Legge la posizione del processore corrente.
#[must_use]
pub fn topology() -> Topology {
    read(|leaf, part| {
        let answer = __cpuid_count(leaf, part);
        [answer.eax, answer.ebx, answer.ecx, answer.edx]
    })
}

fn has(value: u32, bit: u32) -> bool {
    value >> bit & 1 != 0
}

fn read(ask: impl Fn(u32, u32) -> Leaf) -> Topology {
    let last = ask(0, 0)[0];
    let last_amd = ask(FIRST_AMD, 0)[0];
    let version = ask(1, 0);
    let is_amd = last_amd >= AMD_CORE && has(ask(AMD_FEATURES, 0)[2], 22);

    let levels = LEVELS
        .into_iter()
        .filter(|leaf| *leaf <= last)
        .find_map(|leaf| read_levels(&ask, leaf));
    let (id, thread_bits, package_bits) = levels.unwrap_or_else(|| {
        // Processori precedenti: l'identificativo ha 8 bit.
        let logical = if has(version[3], 28) {
            version[1] >> 16 & 0xff
        } else {
            1
        };
        let threads = if is_amd {
            (ask(AMD_CORE, 0)[1] >> 8 & 0xff) + 1
        } else if last >= 4 && last_amd < AMD_CORE {
            logical / ((ask(4, 0)[0] >> 26) + 1)
        } else {
            1
        };
        (version[1] >> 24, bits(threads), bits(logical))
    });

    let caches = if is_amd { AMD_CACHES } else { 4 };
    let cache_bits = if is_amd || last >= 4 {
        last_cache(&ask, caches)
    } else {
        None
    };
    Topology {
        core: id >> thread_bits,
        cache: id >> cache_bits.unwrap_or(package_bits),
        is_efficient: is_efficient(&ask, last, last_amd),
    }
}

/// Identificativo del processore e bit che distinguono i processori di un core e di una CPU.
fn read_levels(ask: impl Fn(u32, u32) -> Leaf, leaf: u32) -> Option<(u32, u32, u32)> {
    const THREADS: u32 = 1;
    let mut result = None;
    for part in 0..MAX_LEVELS {
        let [shift, count, kind, id] = ask(leaf, part);
        let kind = kind >> 8 & 0xff;
        if count & 0xffff == 0 || kind == 0 {
            break;
        }
        let shift = shift & 0x1f;
        let threads = match result {
            Some((_, threads, _)) => threads,
            None if kind == THREADS => shift,
            None => 0,
        };
        result = Some((id, threads, shift));
    }
    result
}

/// Bit che distinguono i processori con la stessa cache, per la più grande.
fn last_cache(ask: impl Fn(u32, u32) -> Leaf, leaf: u32) -> Option<u32> {
    (0..MAX_LEVELS)
        .map(|part| ask(leaf, part)[0])
        .take_while(|cache| cache & 0x1f != 0)
        .max_by_key(|cache| cache >> 5 & 0x7)
        .map(|cache| bits((cache >> 14 & 0xfff) + 1))
}

/// Indica se il processore, in un computer con core di tipo diverso, è tra quelli che consumano meno.
fn is_efficient(ask: impl Fn(u32, u32) -> Leaf, last: u32, last_amd: u32) -> bool {
    const INTEL_EFFICIENT: u32 = 0x20;
    const AMD_EFFICIENT: u32 = 1;
    if last >= HYBRID && has(ask(7, 0)[3], 15) {
        return ask(HYBRID, 0)[0] >> 24 == INTEL_EFFICIENT;
    }
    if last_amd >= AMD_LEVELS {
        let [features, kind, ..] = ask(AMD_LEVELS, 0);
        return has(features, 30) && kind >> 28 == AMD_EFFICIENT;
    }
    false
}

/// Bit necessari per distinguere `count` elementi.
fn bits(count: u32) -> u32 {
    count.max(1).next_power_of_two().trailing_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Processore che risponde con le voci elencate, e con zeri a ogni altra domanda.
    fn position(answers: &[(u32, u32, Leaf)]) -> (u32, u32, bool) {
        let topology = read(|leaf, part| {
            answers
                .iter()
                .find(|answer| (answer.0, answer.1) == (leaf, part))
                .map_or([0; 4], |answer| answer.2)
        });
        (topology.core, topology.cache, topology.is_efficient)
    }

    #[test]
    fn hybrid_processors_are_told_apart() {
        // Otto core veloci con due processori ciascuno e otto efficienti, con la stessa cache.
        let hybrid = |id, kind: u32| {
            position(&[
                (0, 0, [0x20, 0, 0, 0]),
                (4, 0, [0x21, 0, 0, 0]),
                (4, 1, [0x43 | 7 << 14, 0, 0, 0]),
                (4, 2, [0x63 | 127 << 14, 0, 0, 0]),
                (7, 0, [0, 0, 0, 1 << 15]),
                (0x1a, 0, [kind << 24, 0, 0, 0]),
                (0x1f, 0, [1, 2, 1 << 8, id]),
                (0x1f, 1, [7, 24, 2 << 8 | 1, id]),
                (0x1f, 2, [0, 0, 2, id]),
            ])
        };
        assert_eq!(hybrid(2, 0x40), (1, 0, false));
        assert_eq!(hybrid(3, 0x40), (1, 0, false));
        assert_eq!(hybrid(72, 0x20), (36, 0, true));
        // Senza la dichiarazione di core diversi il tipo non conta.
        let plain = [(0, 0, [0x20, 0, 0, 0]), (0x1a, 0, [0x20 << 24, 0, 0, 0])];
        assert!(!position(&plain).2);
    }

    #[test]
    fn amd_caches_divide_the_package() {
        // Sedici core in due gruppi, ciascuno con la propria cache.
        let amd = |id, different: u32| {
            position(&[
                (0, 0, [0x10, 0, 0, 0]),
                (0x0b, 0, [1, 2, 1 << 8, id]),
                (0x0b, 1, [5, 32, 2 << 8 | 1, id]),
                (0x8000_0000, 0, [0x8000_0026, 0, 0, 0]),
                (0x8000_0001, 0, [0, 0, 1 << 22, 0]),
                (0x8000_001d, 0, [0x4121, 0, 0, 0]),
                (0x8000_001d, 1, [0x63 | 15 << 14, 0, 0, 0]),
                (0x8000_0026, 0, [different << 30, 1 << 28, 0, 0]),
            ])
        };
        assert_eq!(amd(15, 0), (7, 0, false));
        assert_eq!(amd(16, 0), (8, 1, false));
        assert_eq!(amd(17, 1), (8, 1, true));
    }

    #[test]
    fn older_processors_use_the_short_identifier() {
        // Due core con due processori ciascuno.
        let old = [
            (0, 0, [4, 0, 0, 0]),
            (1, 0, [0, 3 << 24 | 4 << 16, 0, 1 << 28]),
            (4, 0, [0x43 | 3 << 14 | 1 << 26, 0, 0, 0]),
        ];
        assert_eq!(position(&old), (1, 0, false));
        // Zen di prima generazione.
        let zen = [
            (0, 0, [0x0d, 0, 0, 0]),
            (1, 0, [0, 9 << 24 | 16 << 16, 0, 1 << 28]),
            (0x8000_0000, 0, [0x8000_001f, 0, 0, 0]),
            (0x8000_0001, 0, [0, 0, 1 << 22, 0]),
            (0x8000_001d, 0, [0x63 | 7 << 14, 0, 0, 0]),
            (0x8000_001e, 0, [9, 1 << 8, 0, 0]),
        ];
        assert_eq!(position(&zen), (4, 1, false));
        assert_eq!(position(&[(1, 0, [0, 5 << 24, 0, 0])]), (5, 5, false));
    }

    #[test]
    fn senseless_answers_are_harmless() {
        for value in [0, 1, 0x1f, 0x8000_0000, 0xffff_ffff, 0x5555_5555] {
            let _ = read(|_, _| [value; 4]);
            let _ = read(|leaf, part| [value ^ leaf, value, part << 8, value]);
        }
    }
}
