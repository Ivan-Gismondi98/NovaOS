//! ChaCha20, RFC 8439, cap. 2.3.

/// Numeri da 32 bit in un blocco.
pub(crate) const WORDS: usize = 16;

const CONSTANTS: [u32; 4] = [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574];

pub(crate) fn block(key: &[u32; 8], counter: u32, nonce: [u32; 3]) -> [u32; WORDS] {
    let mut start = [0; WORDS];
    start[..4].copy_from_slice(&CONSTANTS);
    start[4..12].copy_from_slice(key);
    start[12] = counter;
    start[13..].copy_from_slice(&nonce);
    let mut state = start;
    permute(&mut state);
    for (word, start) in state.iter_mut().zip(start) {
        *word = word.wrapping_add(start);
    }
    state
}

/// I venti giri, senza la somma finale.
pub(crate) fn permute(state: &mut [u32; WORDS]) {
    for _ in 0..10 {
        for column in 0..4 {
            quarter(state, [0, 4, 8, 12].map(|row| row + column));
        }
        for diagonal in 0..4 {
            let place = |row: usize| 4 * row + (diagonal + row) % 4;
            quarter(state, [place(0), place(1), place(2), place(3)]);
        }
    }
}

fn quarter(state: &mut [u32; WORDS], [a, b, c, d]: [usize; 4]) {
    for (first, second, third, bits) in [(a, b, d, 16), (c, d, b, 12), (a, b, d, 8), (c, d, b, 7)] {
        state[first] = state[first].wrapping_add(state[second]);
        state[third] = (state[third] ^ state[first]).rotate_left(bits);
    }
}
