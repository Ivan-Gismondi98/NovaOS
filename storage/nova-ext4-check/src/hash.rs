//! Valore di un nome nell'indice di una cartella grande.

/// Funzione scelta per una cartella, con il seme del filesystem.
#[derive(Clone, Copy)]
pub(crate) struct Hasher {
    pub(crate) kind: u8,
    pub(crate) seed: [u32; 4],
    /// I byte oltre 127 valgono come positivi. Dipende dal computer che ha creato il filesystem.
    pub(crate) is_unsigned: bool,
}

impl Hasher {
    /// `None` se la funzione non è prevista.
    pub(crate) fn hash(&self, name: &[u8]) -> Option<u32> {
        let mut state = match self.seed {
            [0, 0, 0, 0] => [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            seed => seed,
        };
        let value = match self.kind {
            0 => self.old(name),
            1 => {
                for start in (0..name.len()).step_by(32) {
                    half_md4(&mut state, &self.words(&name[start..]));
                }
                state[1]
            }
            2 => {
                for start in (0..name.len()).step_by(16) {
                    tea(&mut state, &self.words(&name[start..]));
                }
                state[0]
            }
            _ => return None,
        };
        // L'ultimo valore indica la fine della cartella.
        Some((value & !1).min(0xffff_fffc))
    }

    fn number(&self, byte: u8) -> u32 {
        if self.is_unsigned {
            byte.into()
        } else {
            i32::from(byte.cast_signed()).cast_unsigned()
        }
    }

    /// Primi byte del nome, quattro per numero. Dove il nome finisce si ripete la sua lunghezza.
    fn words<const N: usize>(&self, name: &[u8]) -> [u32; N] {
        let padding = (name.len() as u32 & 0xff) * 0x0101_0101;
        let mut chunks = name.chunks(4);
        core::array::from_fn(|_| {
            let chunk = chunks.next().unwrap_or(&[]);
            chunk.iter().fold(padding, |value, byte| {
                (value << 8).wrapping_add(self.number(*byte))
            })
        })
    }

    fn old(&self, name: &[u8]) -> u32 {
        let (mut last, mut previous) = (0x12a3_fe2d_u32, 0x37ab_e8f9_u32);
        for byte in name {
            let next = previous.wrapping_add(last ^ self.number(*byte).wrapping_mul(7_152_373));
            previous = last;
            last = match next >> 31 {
                0 => next,
                _ => next.wrapping_sub(0x7fff_ffff),
            };
        }
        last << 1
    }
}

fn tea(state: &mut [u32; 4], [a, b, c, d]: &[u32; 4]) {
    let [mut left, mut right, ..] = *state;
    let mut total = 0_u32;
    for _ in 0..16 {
        total = total.wrapping_add(0x9e37_79b9);
        let mix = |value: u32, first: u32, second: u32| {
            (value << 4).wrapping_add(first)
                ^ value.wrapping_add(total)
                ^ (value >> 5).wrapping_add(second)
        };
        left = left.wrapping_add(mix(right, *a, *b));
        right = right.wrapping_add(mix(left, *c, *d));
    }
    state[0] = state[0].wrapping_add(left);
    state[1] = state[1].wrapping_add(right);
}

/// MD4 ridotto: metà dei passaggi, su metà dei dati.
fn half_md4(state: &mut [u32; 4], input: &[u32; 8]) {
    type Mix = fn(u32, u32, u32) -> u32;
    const ROUNDS: [(Mix, u32, [usize; 8], [u32; 4]); 3] = [
        (
            |x, y, z| z ^ x & (y ^ z),
            0,
            [0, 1, 2, 3, 4, 5, 6, 7],
            [3, 7, 11, 19],
        ),
        (
            |x, y, z| (x & y).wrapping_add((x ^ y) & z),
            0x5a82_7999,
            [1, 3, 5, 7, 0, 2, 4, 6],
            [3, 5, 9, 13],
        ),
        (
            |x, y, z| x ^ y ^ z,
            0x6ed9_eba1,
            [3, 7, 2, 6, 1, 5, 0, 4],
            [3, 9, 11, 15],
        ),
    ];
    let [mut a, mut b, mut c, mut d] = *state;
    for (mix, constant, order, shifts) in ROUNDS {
        for (step, index) in order.into_iter().enumerate() {
            let value = a
                .wrapping_add(mix(b, c, d))
                .wrapping_add(input[index])
                .wrapping_add(constant)
                .rotate_left(shifts[step % 4]);
            (a, b, c, d) = (d, value, b, c);
        }
    }
    for (state, value) in state.iter_mut().zip([a, b, c, d]) {
        *state = state.wrapping_add(value);
    }
}
