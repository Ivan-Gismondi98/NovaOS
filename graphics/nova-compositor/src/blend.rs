//! Operazioni su righe di pixel: rosso, verde, blu e opacità, premoltiplicati.

pub(crate) const PIXEL: usize = 4;

/// Prodotto di due valori da 0 a 255, diviso per 255 e arrotondato.
fn scaled(value: u8, factor: u8) -> u8 {
    let product = u16::from(value) * u16::from(factor) + 128;
    ((product + (product >> 8)) >> 8) as u8
}

/// Aggiunge `behind` sotto a ciò che la riga contiene già.
///
/// I colori dei programmi possono superare la propria opacità: la somma si ferma al massimo.
pub(crate) fn under(row: &mut [u8], behind: &[u8]) {
    let behind = behind.as_chunks::<PIXEL>().0;
    for (pixel, behind) in row.as_chunks_mut::<PIXEL>().0.iter_mut().zip(behind) {
        let free = 255 - pixel[3];
        for (value, behind) in pixel.iter_mut().zip(behind) {
            *value = value.saturating_add(scaled(*behind, free));
        }
    }
}

/// Rende opaca una riga, con `color` sotto a ciò che è trasparente.
pub(crate) fn make_opaque(row: &mut [u8], [r, g, b]: [u8; 3]) {
    let pixels = row.as_chunks_mut::<PIXEL>().0;
    if pixels.iter().fold(255, |all, pixel| all & pixel[3]) == 255 {
        return;
    }
    let color = [r, g, b, 255];
    for pixel in pixels {
        let free = 255 - pixel[3];
        for (value, behind) in pixel.iter_mut().zip(color) {
            *value = value.saturating_add(scaled(behind, free));
        }
    }
}

/// Aggiunge `color` sotto a ogni pixel, fino all'opacità indicata da `coverage`.
pub(crate) fn put_behind(row: &mut [u8], [r, g, b]: [u8; 3], coverage: impl Iterator<Item = u8>) {
    for (pixel, coverage) in row.as_chunks_mut::<PIXEL>().0.iter_mut().zip(coverage) {
        let free = coverage.saturating_sub(pixel[3]);
        for (value, behind) in pixel.iter_mut().zip([r, g, b, 255]) {
            *value = value.saturating_add(scaled(behind, free));
        }
    }
}

/// Riduce l'opacità di ogni pixel secondo `coverage`.
pub(crate) fn mask(row: &mut [u8], coverage: impl Iterator<Item = u8>) {
    for (pixel, coverage) in row.as_chunks_mut::<PIXEL>().0.iter_mut().zip(coverage) {
        for value in pixel {
            *value = scaled(*value, coverage);
        }
    }
}

/// Riduce l'opacità di tutta la riga nello stesso modo.
pub(crate) fn fade(row: &mut [u8], opacity: u8) {
    if opacity == 255 {
        return;
    }
    for value in row {
        *value = scaled(*value, opacity);
    }
}

/// Porta ogni pixel verso `other`, secondo `opacity`. Due pixel uguali restano uguali.
pub(crate) fn mix(row: &mut [u8], other: &[u8], opacity: u8) {
    let (more, less) = (u16::from(opacity), u16::from(255 - opacity));
    for (value, other) in row.iter_mut().zip(other) {
        let sum = u16::from(*value) * less + u16::from(*other) * more + 128;
        *value = ((sum + (sum >> 8)) >> 8) as u8;
    }
}

/// Scambia rosso e blu: gli schermi vogliono prima il blu.
pub(crate) fn swap_red_and_blue(row: &mut [u8]) {
    for pixel in row.as_chunks_mut::<PIXEL>().0 {
        pixel.swap(0, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn products_are_exactly_rounded() {
        for value in 0..=255_u8 {
            for factor in 0..=255_u8 {
                let exact = (u32::from(value) * u32::from(factor) * 2 + 255) / 510;
                assert_eq!(u32::from(scaled(value, factor)), exact);
            }
        }
    }

    #[test]
    fn mixed_pixels_stay_between_the_two() {
        for opacity in 0..=255_u8 {
            for value in 0..=255_u8 {
                let mut row = [value, value, 0, 255];
                mix(&mut row, &[value, 0, 255, 255], opacity);
                assert_eq!((row[0], row[3]), (value, 255));
                assert_eq!(row[1], scaled(value, 255 - opacity));
                assert_eq!(row[2], opacity);
            }
        }
    }

    #[test]
    fn opaque_pixels_hide_what_is_behind() {
        let mut row = [1, 2, 3, 255, 0, 0, 0, 0, 100, 0, 0, 100];
        under(&mut row, &[9; 12]);
        assert_eq!(row[..8], [1, 2, 3, 255, 9, 9, 9, 9]);
        under(&mut row, &[255; 12]);
        assert!(row.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn wrong_colors_do_not_overflow() {
        let mut row = [255, 255, 255, 0, 255, 0, 0, 128];
        make_opaque(&mut row, [200, 100, 50]);
        assert_eq!(row, [255, 255, 255, 255, 255, 50, 25, 255]);
    }
}
