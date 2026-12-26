//! Dati che uno schermo fornisce su sé stesso, nel formato EDID.

use crate::Size;

/// Byte della parte usata.
const LENGTH: usize = 128;
const HEADER: [u8; 8] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
/// Posizione della modalità consigliata.
const TIMING: usize = 54;

/// Modalità consigliata da uno schermo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edid {
    pub size: Size,
    /// Immagini al secondo, in millesimi.
    pub refresh: u32,
    /// Dimensione fisica in millimetri. Zero se non si conosce.
    pub width_mm: u32,
    pub height_mm: u32,
}

impl Edid {
    /// `None` se i dati sono errati o non indicano una modalità consigliata.
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let data: &[u8; LENGTH] = data.first_chunk()?;
        let sum = data.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
        if data[..HEADER.len()] != HEADER || sum != 0 {
            return None;
        }
        let byte = |index: usize| u32::from(data[TIMING + index]);
        // I bit alti di due valori stanno in un solo byte.
        let pair = |low: usize, high: usize| {
            let shared = byte(high);
            [
                byte(low) | (shared & 0xf0) << 4,
                byte(low + 1) | (shared & 0xf) << 8,
            ]
        };
        // Decine di migliaia di punti al secondo.
        let clock = u64::from(byte(0) | byte(1) << 8);
        let ([width, blank_width], [height, blank_height]) = (pair(2, 4), pair(5, 7));
        let [width_mm, height_mm] = pair(12, 14);
        if clock == 0 || width == 0 || height == 0 {
            return None;
        }
        let total = u64::from(width + blank_width) * u64::from(height + blank_height);
        Some(Self {
            size: Size { width, height },
            refresh: u32::try_from(clock * 10_000_000 / total).ok()?,
            width_mm,
            height_mm,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> [u8; LENGTH] {
        let mut data = [0; LENGTH];
        data[..8].copy_from_slice(&HEADER);
        // 1920x1080 a 60 Hz, 148,5 MHz, 280 e 45 di spazio, 531x299 mm.
        data[TIMING..TIMING + 15].copy_from_slice(&[
            0x02, 0x3a, 0x80, 0x18, 0x71, 0x38, 0x2d, 0x40, 0, 0, 0, 0, 0x13, 0x2b, 0x21,
        ]);
        close(&mut data);
        data
    }

    /// Corregge la somma di controllo.
    fn close(data: &mut [u8; LENGTH]) {
        data[LENGTH - 1] = 0;
        let sum = data.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
        data[LENGTH - 1] = sum.wrapping_neg();
    }

    #[test]
    fn the_preferred_mode_is_read() {
        let expected = Edid {
            size: Size {
                width: 1920,
                height: 1080,
            },
            refresh: 60_000,
            width_mm: 531,
            height_mm: 299,
        };
        assert_eq!(Edid::decode(&example()), Some(expected));
        // Le parti successive si ignorano.
        let mut long = [0xaa; 256];
        long[..LENGTH].copy_from_slice(&example());
        assert_eq!(Edid::decode(&long), Some(expected));
    }

    #[test]
    fn wrong_data_are_refused() {
        assert_eq!(Edid::decode(&[]), None);
        assert_eq!(Edid::decode(&example()[..127]), None);
        for index in [0, 7, TIMING, LENGTH - 1] {
            let mut data = example();
            data[index] ^= 1;
            assert_eq!(Edid::decode(&data), None, "{index}");
        }
        // Somma corretta, ma nessuna modalità.
        let mut data = example();
        data[TIMING..TIMING + 2].fill(0);
        close(&mut data);
        assert_eq!(Edid::decode(&data), None);
    }
}
