//! Punti di uno schermo che ha i colori in un altro ordine.

use crate::PIXEL;

/// Bit di un colore in un punto da 32 bit, e posizione del primo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bits {
    /// Da 1 a 32.
    pub size: u8,
    pub shift: u8,
}

/// Posizione di rosso, verde e blu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors(pub [Bits; 3]);

impl Colors {
    /// Lo stesso ordine del protocollo: basta copiare i punti.
    pub const COMMON: Self = Self([
        Bits { size: 8, shift: 16 },
        Bits { size: 8, shift: 8 },
        Bits { size: 8, shift: 0 },
    ]);

    /// Converte un punto del protocollo. L'ultimo byte si ignora.
    #[must_use]
    pub fn convert(&self, point: [u8; PIXEL]) -> u32 {
        let [blue, green, red, _] = point;
        let colors = self.0.iter().zip([red, green, blue]);
        colors.fold(0, |result, (bits, value)| {
            // I bit in più ripetono quelli alti, così il bianco resta bianco.
            let value = u32::from(value) * 0x0101_0101;
            result | value.unbounded_shr(32_u32.saturating_sub(bits.size.into())) << bits.shift
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINT: [u8; 4] = [0x12, 0x80, 0xff, 0x77];

    fn colors(bits: [(u8, u8); 3]) -> Colors {
        Colors(bits.map(|(size, shift)| Bits { size, shift }))
    }

    #[test]
    fn colors_are_moved_and_scaled() {
        assert_eq!(Colors::COMMON.convert(POINT), 0x00ff_8012);
        assert_eq!(
            colors([(8, 0), (8, 8), (8, 16)]).convert(POINT),
            0x0012_80ff
        );
        // Dieci bit per colore: i due in più ripetono quelli alti.
        let deep = colors([(10, 20), (10, 10), (10, 0)]);
        assert_eq!(
            deep.convert(POINT),
            0x3ff << 20 | 0b10_0000_0010 << 10 | 0b00_0100_1000
        );
        assert_eq!(deep.convert([0xff; 4]), 0x3fff_ffff);
        assert_eq!(
            colors([(5, 11), (6, 5), (5, 0)]).convert(POINT),
            31 << 11 | 32 << 5 | 2
        );
        assert_eq!(deep.convert([0, 0, 0, 0xff]), 0);
    }
}
