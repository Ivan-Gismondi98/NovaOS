//! Libreria che Linux mette in ogni programma, il vDSO: legge l'ora senza passare dalla strada più lunga delle altre
//! chiamate. La cerca la libreria C, tra le voci dello stack iniziale.
//!
//! Occupa due pagine: la prima con il codice, la seconda con gli indirizzi delle funzioni vere. Separarli permette a
//! un processo copiato da un altro di indicare le proprie.

use alloc::vec;
use alloc::vec::Vec;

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

/// Le funzioni, nell'ordine dei loro indirizzi nella seconda pagina.
pub const CLOCK_FUNCTIONS: [&str; 3] =
    ["__vdso_clock_gettime", "__vdso_gettimeofday", "__vdso_time"];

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
pub fn clock_library() -> Vec<u8> {
    const NAME: &str = "linux-vdso.so.1";
    let mut page = vec![0; PAGE];

    let mut names = vec![0];
    let mut add_name = |name: &str| {
        let start = names.len() as u32;
        names.extend(name.as_bytes());
        names.push(0);
        start
    };
    let own = add_name(NAME);
    let functions = CLOCK_FUNCTIONS.map(add_name);
    put(&mut page, NAMES, &names);

    for (index, name) in functions.into_iter().enumerate() {
        // Funzione visibile a tutti, nella prima sezione.
        const KIND: u8 = 0x12;
        let position = SYMBOLS + SYMBOL * (index + 1);
        let code = CODE + STEP * index;
        put(&mut page, position, &name.to_le_bytes());
        put(&mut page, position + 4, &[KIND, 0, 1, 0]);
        put_words(&mut page, position + 8, &[code as u64, STEP as u64]);
        // `jmp [rip + distanza]`: l'indirizzo vero è nella stessa posizione della seconda pagina.
        let distance = (PAGE - CODE - 6) as u32;
        put(&mut page, code, &[0xff, 0x25]);
        put(&mut page, code + 2, &distance.to_le_bytes());
    }

    // Tabella per cercarle: un solo elenco, che le contiene tutte.
    let count = CLOCK_FUNCTIONS.len() as u32 + 1;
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

    // ELF a 64 bit per x86-64, libreria, versione 1.
    put(&mut page, 0, b"\x7fELF\x02\x01\x01");
    put(&mut page, 16, &[3, 0, 62, 0, 1, 0, 0, 0]);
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

    fn word(page: &[u8], position: usize) -> u32 {
        u32::from_le_bytes(*page[position..].first_chunk().unwrap())
    }

    #[test]
    fn a_c_library_finds_every_function() {
        let page = clock_library();
        assert_eq!(page.len(), PAGE);
        // Come fa la libreria C: dall'elenco dei nomi al codice.
        let mut found = Vec::new();
        let mut index = word(&page, TABLE + 8);
        while index != 0 {
            let symbol = SYMBOLS + SYMBOL * index as usize;
            let name = &page[NAMES + word(&page, symbol) as usize..];
            let end = name.iter().position(|byte| *byte == 0).unwrap();
            let code = word(&page, symbol + 8) as usize;
            assert_eq!(page[code..code + 2], [0xff, 0x25]);
            let target = code + 6 + word(&page, code + 2) as usize;
            assert_eq!(target, PAGE + 8 * found.len());
            found.push(core::str::from_utf8(&name[..end]).unwrap().to_owned());
            index = word(&page, TABLE + 12 + 4 * index as usize);
        }
        assert_eq!(found, CLOCK_FUNCTIONS);
    }
}
