//! Libreria che Linux mette in ogni programma, il vDSO: legge l'ora senza passare dalla strada più lunga delle altre
//! chiamate. La cerca la libreria C, tra le voci dello stack iniziale.
//!
//! Occupa due pagine: la prima con il codice, la seconda con gli indirizzi delle funzioni vere. Separarli permette a
//! un processo copiato da un altro di indicare le proprie.

use alloc::vec;
use alloc::vec::Vec;

use crate::Machine;

/// Dimensione di ognuna delle due pagine.
const PAGE: usize = 4096;
const HEADER: usize = 64;
const PROGRAM_HEADER: usize = 56;
const NAMES: usize = 0x100;
const SYMBOLS: usize = 0x180;
const SYMBOL: usize = 24;
const TABLE: usize = 0x200;
const DYNAMIC: usize = 0x240;
const CODE: usize = 0x400;
/// Byte per ogni funzione.
const STEP: usize = 8;

/// Indirizzi nella seconda pagina: `clock_gettime`, `gettimeofday`, `time` e `clock_getres`.
pub const CLOCK_ADDRESSES: usize = 4;
/// Su ARM64, posizione nella prima pagina della funzione a cui torna quella che ha ricevuto un segnale: le librerie C
/// non ne indicano una propria.
pub const SIGNAL_RETURN: u64 = (CODE + 3 * STEP) as u64;

/// Che cosa fa una funzione.
#[derive(Clone, Copy)]
enum Code {
    /// Salta all'indirizzo con questa posizione nella seconda pagina.
    Jump(usize),
    /// Chiama `rt_sigreturn`.
    Return,
}

const X86_64: [(&str, Code); 3] = [
    ("__vdso_clock_gettime", Code::Jump(0)),
    ("__vdso_gettimeofday", Code::Jump(1)),
    ("__vdso_time", Code::Jump(2)),
];
const ARM64: [(&str, Code); 4] = [
    ("__kernel_clock_gettime", Code::Jump(0)),
    ("__kernel_gettimeofday", Code::Jump(1)),
    ("__kernel_clock_getres", Code::Jump(3)),
    ("__kernel_rt_sigreturn", Code::Return),
];

fn functions(machine: Machine) -> &'static [(&'static str, Code)] {
    match machine {
        Machine::X86_64 => &X86_64,
        Machine::Arm64 => &ARM64,
    }
}

/// Istruzioni di una funzione, che inizia nella posizione indicata.
fn instructions(machine: Machine, position: usize, code: Code) -> [u8; STEP] {
    let mut bytes = [0; STEP];
    match (machine, code) {
        (Machine::X86_64, Code::Jump(index)) => {
            // `jmp [rip + distanza]`: l'istruzione è lunga sei byte.
            let distance = (PAGE + 8 * index - position - 6) as u32;
            put(&mut bytes, 0, &[0xff, 0x25]);
            put(&mut bytes, 2, &distance.to_le_bytes());
        }
        (Machine::Arm64, Code::Jump(index)) => {
            // `ldr x16, distanza` e `br x16`, il registro che una funzione può sempre modificare.
            let words = (PAGE + 8 * index - position) as u32 / 4;
            put(&mut bytes, 0, &(0x5800_0010 | words << 5).to_le_bytes());
            put(&mut bytes, 4, &0xd61f_0200_u32.to_le_bytes());
        }
        // `mov x8, #139` e `svc #0`: chi ricostruisce le funzioni in corso riconosce proprio queste.
        (_, Code::Return) => {
            put(&mut bytes, 0, &0xd280_1168_u32.to_le_bytes());
            put(&mut bytes, 4, &0xd400_0001_u32.to_le_bytes());
        }
    }
    bytes
}

fn put(page: &mut [u8], position: usize, bytes: &[u8]) {
    page[position..position + bytes.len()].copy_from_slice(bytes);
}

fn put_words(page: &mut [u8], position: usize, words: &[u64]) {
    for (index, word) in words.iter().enumerate() {
        put(page, position + 8 * index, &word.to_le_bytes());
    }
}

/// La prima pagina: una libreria ELF completa, da qualsiasi indirizzo.
#[must_use]
pub fn clock_library(machine: Machine) -> Vec<u8> {
    const NAME: &str = "linux-vdso.so.1";
    let functions = functions(machine);
    let mut page = vec![0; PAGE];

    let mut names = vec![0];
    let mut add_name = |name: &str| {
        let start = names.len() as u32;
        names.extend(name.as_bytes());
        names.push(0);
        start
    };
    let own = add_name(NAME);
    let starts: Vec<u32> = functions.iter().map(|(name, _)| add_name(name)).collect();
    put(&mut page, NAMES, &names);

    for (index, (name, (_, action))) in starts.into_iter().zip(functions).enumerate() {
        // Funzione visibile a tutti, nella prima sezione.
        const KIND: u8 = 0x12;
        let position = SYMBOLS + SYMBOL * (index + 1);
        let code = CODE + STEP * index;
        put(&mut page, position, &name.to_le_bytes());
        put(&mut page, position + 4, &[KIND, 0, 1, 0]);
        put_words(&mut page, position + 8, &[code as u64, STEP as u64]);
        put(&mut page, code, &instructions(machine, code, *action));
    }

    // Tabella per cercarle: un solo elenco, che le contiene tutte.
    let count = functions.len() as u32 + 1;
    let next = (0..count).map(|index| if index == 0 { 0 } else { (index + 1) % count });
    for (index, word) in [1, count, 1].into_iter().chain(next).enumerate() {
        put(&mut page, TABLE + 4 * index, &word.to_le_bytes());
    }

    let dynamic = [
        [14, own.into()],
        [4, TABLE as u64],
        [5, NAMES as u64],
        [6, SYMBOLS as u64],
        [10, names.len() as u64],
        [11, SYMBOL as u64],
        [0, 0],
    ];
    put_words(&mut page, DYNAMIC, dynamic.as_flattened());

    // ELF a 64 bit, libreria, versione 1.
    put(&mut page, 0, b"\x7fELF\x02\x01\x01");
    let [low, high] = machine.elf().to_le_bytes();
    put(&mut page, 16, &[3, 0, low, high, 1, 0, 0, 0]);
    put_words(&mut page, 32, &[HEADER as u64]);
    let sizes = [HEADER, PROGRAM_HEADER, 2, 64, 0, 0].map(|size| (size as u16).to_le_bytes());
    put(&mut page, 52, sizes.as_flattened());

    // Tutta la pagina, leggibile ed eseguibile, poi la descrizione.
    let length = PAGE as u64;
    let whole = [1 | 5 << 32, 0, 0, 0, length, length, length];
    put_words(&mut page, HEADER, &whole);
    let (start, length) = (DYNAMIC as u64, size_of_val(&dynamic) as u64);
    let description = [2 | 4 << 32, start, start, start, length, length, 8];
    put_words(&mut page, HEADER + PROGRAM_HEADER, &description);
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::ToOwned;
    use alloc::string::String;

    fn word(page: &[u8], position: usize) -> u32 {
        u32::from_le_bytes(*page[position..].first_chunk().unwrap())
    }

    /// Nome e istruzioni di ogni funzione. Come fa la libreria C: dall'elenco dei nomi al codice.
    fn find(machine: Machine) -> Vec<(String, usize, [u8; STEP])> {
        let page = clock_library(machine);
        assert_eq!(page.len(), PAGE);
        let mut found = Vec::new();
        let mut index = word(&page, TABLE + 8);
        while index != 0 {
            let symbol = SYMBOLS + SYMBOL * index as usize;
            let name = &page[NAMES + word(&page, symbol) as usize..];
            let end = name.iter().position(|byte| *byte == 0).unwrap();
            let code = word(&page, symbol + 8) as usize;
            let name = core::str::from_utf8(&name[..end]).unwrap().to_owned();
            found.push((name, code, *page[code..].first_chunk().unwrap()));
            index = word(&page, TABLE + 12 + 4 * index as usize);
        }
        found
    }

    #[test]
    fn a_c_library_finds_every_function() {
        for (index, (name, code, bytes)) in find(Machine::X86_64).into_iter().enumerate() {
            assert_eq!(name, X86_64[index].0);
            assert_eq!(bytes[..2], [0xff, 0x25]);
            assert_eq!(code + 6 + word(&bytes, 2) as usize, PAGE + 8 * index);
        }

        let found = find(Machine::Arm64);
        assert_eq!(found.len(), ARM64.len());
        for ((name, code, bytes), index) in found.iter().zip([0, 1, 3]) {
            assert!(ARM64.iter().any(|(expected, _)| expected == name));
            let load = word(bytes, 0);
            assert_eq!(load & 0xff00_001f, 0x5800_0010);
            assert_eq!(code + 4 * (load >> 5 & 0x7_ffff) as usize, PAGE + 8 * index);
        }
        let (name, code, bytes) = found.last().unwrap();
        assert_eq!(name, "__kernel_rt_sigreturn");
        assert_eq!(*code as u64, SIGNAL_RETURN);
        assert_eq!(bytes[4..], [0x01, 0, 0, 0xd4]);
    }
}
