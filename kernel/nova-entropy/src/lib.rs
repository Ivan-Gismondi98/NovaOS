//! Numeri casuali per i computer il cui processore non ne offre.
//!
//! Il tempo di una stessa operazione varia ogni volta di qualche ciclo, per la cache, la memoria, gli interrupt e i
//! dispositivi. [`collect`] misura migliaia di operazioni e ne ricava un seme, oppure si rifiuta se le misure sono troppo
//! regolari. [`Generator`] lo trasforma in tutti i numeri che servono.

#![no_std]
#![forbid(unsafe_code)]

mod chacha;

use core::mem;

use chacha::{WORDS, block, permute};

const KEY_WORDS: usize = 8;

/// Byte di cui servono 256 bit imprevedibili.
pub type Seed = [u32; KEY_WORDS];

/// Misure accettate: per 256 bit basta che ognuna ne valga 1/32.
const SAMPLES: usize = 8192;
/// Misure provate prima di rinunciare.
const ATTEMPTS: usize = 4 * SAMPLES;
/// Misure in cui si contano le ripetizioni.
const WINDOW: usize = 512;
/// Oltre questo numero di ripetizioni una misura vale meno di quanto [`SAMPLES`] presuppone.
const MAX_REPEATED: usize = 410;
/// Misure precedenti con cui si confronta ognuna, per riconoscere una sequenza che si ripete.
const HISTORY: usize = 16;
/// Letture della memoria in ogni operazione misurata.
const READS: usize = 32;

/// Raccoglie un seme. `clock` è un contatore dei cicli, e `memory` una zona più grande della prima cache, il cui
/// contenuto non conta. `None` se il contatore è fermo, o varia sempre allo stesso modo.
pub fn collect(memory: &mut [u32], mut clock: impl FnMut() -> u64) -> Option<Seed> {
    if memory.is_empty() {
        return None;
    }
    let mut state = [0; WORDS];
    let mut health = Health::default();
    let mut last = clock();
    absorb(&mut state, last);
    for _ in 0..ATTEMPTS {
        disturb(&mut state, memory);
        let now = clock();
        let elapsed = now.wrapping_sub(last);
        last = now;
        // Anche una misura scartata si aggiunge: non può togliere nulla.
        absorb(&mut state, elapsed);
        if !health.add(elapsed)? {
            continue;
        }
        if health.accepted == SAMPLES {
            permute(&mut state);
            return state.first_chunk().copied();
        }
    }
    None
}

/// Unisce un valore a ciò che è già stato raccolto. La seconda metà dello stato non si legge mai dall'esterno.
fn absorb(state: &mut [u32; WORDS], value: u64) {
    state[0] ^= value as u32;
    state[1] ^= (value >> 32) as u32;
    permute(state);
}

/// Legge e modifica la memoria in posizioni che dipendono da ciò che è stato raccolto.
fn disturb(state: &mut [u32; WORDS], memory: &mut [u32]) {
    for index in 0..READS {
        let word = &mut state[index % WORDS];
        let place = *word as usize % memory.len();
        memory[place] = memory[place].wrapping_add(*word | 1);
        *word = word.rotate_left(7) ^ memory[place];
    }
}

/// Controlli sulle misure, durante la raccolta.
#[derive(Default)]
struct Health {
    accepted: usize,
    /// Ultima misura, sua variazione e variazione della variazione.
    last: [u64; 3],
    seen: usize,
    /// Prima misura del gruppo, e quante l'hanno ripetuta.
    first: (u64, usize),
    /// Misure precedenti, dalla più recente, e quante volte ognuna è stata uguale a quella nuova.
    history: [(u64, usize); HISTORY],
}

impl Health {
    /// Vero se la misura conta. `None` se tutte insieme sono troppo regolari.
    fn add(&mut self, elapsed: u64) -> Option<bool> {
        if self.seen == 0 {
            self.first = (elapsed, 0);
            self.history = self.history.map(|(value, _)| (value, 0));
        }
        self.seen = (self.seen + 1) % WINDOW;
        for (value, count) in self.history.iter_mut().chain([&mut self.first]) {
            *count += usize::from(*value == elapsed);
            if *count > MAX_REPEATED {
                return None;
            }
        }
        let mut newer = elapsed;
        for (value, _) in &mut self.history {
            newer = mem::replace(value, newer);
        }

        let change = elapsed.wrapping_sub(self.last[0]);
        let second = change.wrapping_sub(self.last[1]);
        let third = second.wrapping_sub(self.last[2]);
        self.last = [elapsed, change, second];
        // Un contatore tornato indietro dà un valore enorme: succede cambiando processore.
        let is_valid = elapsed.cast_signed() > 0;
        // Una misura uguale alla precedente, o che cresce sempre allo stesso modo, si poteva prevedere.
        let counts = is_valid && change != 0 && second != 0 && third != 0;
        self.accepted += usize::from(counts);
        Some(counts)
    }
}

/// Numeri casuali a partire da un seme, con ChaCha20. Dopo ogni uso la chiave cambia: chi la leggesse non potrebbe
/// ricostruire i numeri già consegnati.
pub struct Generator {
    key: Seed,
}

impl Generator {
    #[must_use]
    pub fn new(seed: Seed) -> Self {
        Self { key: seed }
    }

    /// Riempie `target`. `extra` può essere qualsiasi valore: rende diversa la sequenza, anche con la stessa chiave.
    pub fn fill(&mut self, target: &mut [u8], extra: u64) {
        let nonce = [0, extra as u32, (extra >> 32) as u32];
        let first = block(&self.key, 0, nonce);
        for (index, part) in target.chunks_mut(4 * WORDS).enumerate() {
            let words = block(&self.key, index as u32 + 1, nonce);
            let bytes = words.map(u32::to_le_bytes);
            part.copy_from_slice(&bytes.as_flattened()[..part.len()]);
        }
        self.key.copy_from_slice(&first[..KEY_WORDS]);
    }
}

#[cfg(test)]
mod tests;
