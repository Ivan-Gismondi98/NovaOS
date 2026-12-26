//! Immagini di cornici, che occupano poca memoria anche attorno a finestre molto grandi.

use alloc::vec::Vec;

use crate::Zone;
use crate::blend::PIXEL;

type Pixel = [u8; PIXEL];

/// Una riga: alcuni pixel, il primo dei successivi ripetuto più volte, gli ultimi.
#[derive(Clone, Copy, Debug, Default)]
struct Row {
    /// Posizione del primo pixel conservato.
    start: usize,
    /// Pixel che precedono la ripetizione.
    head: usize,
    /// Volte in cui il pixel successivo si ripete, almeno una.
    repeated: usize,
}

/// Parte di una cornice. Ombre e barre sono quasi ovunque uguali da una colonna all'altra, o da una riga
/// all'altra: ciò che si ripete si conserva una volta sola, senza cambiare nessun pixel.
#[derive(Debug)]
pub(crate) struct Strip {
    /// Posizione rispetto alla finestra.
    pub(crate) zone: Zone,
    rows: Vec<Row>,
    pixels: Vec<Pixel>,
}

impl Strip {
    /// `pixels` contiene ogni riga di `zone`, che non è vuota.
    pub(crate) fn new(zone: Zone, pixels: &[u8]) -> Self {
        let width = zone.width() as usize;
        let mut strip = Self {
            zone,
            rows: Vec::with_capacity(zone.height() as usize),
            pixels: Vec::new(),
        };
        let mut previous: Option<&[Pixel]> = None;
        for pixels in pixels.as_chunks::<PIXEL>().0.chunks_exact(width) {
            let row = match (previous, strip.rows.last()) {
                (Some(previous), Some(row)) if previous == pixels => *row,
                _ => {
                    let (head, repeated) = longest_run(pixels);
                    let start = strip.pixels.len();
                    strip.pixels.extend_from_slice(&pixels[..=head]);
                    strip.pixels.extend_from_slice(&pixels[head + repeated..]);
                    Row {
                        start,
                        head,
                        repeated,
                    }
                }
            };
            strip.rows.push(row);
            previous = Some(pixels);
        }
        strip.pixels.shrink_to_fit();
        strip
    }

    /// Copia i pixel della riga `y` a partire da `x`, tutti dentro a [`Self::zone`].
    pub(crate) fn read(&self, y: i32, x: i32, target: &mut [u8]) {
        let row = self.rows[(y - self.zone.top) as usize];
        let from = (x - self.zone.left) as usize;
        let (mut target, _) = target.as_chunks_mut::<PIXEL>();
        // Inizio e fine di ogni parte nella riga completa, e quanto spostarsi per trovarla qui.
        let run = (row.head, row.head + row.repeated);
        let mut position = from;
        while !target.is_empty() {
            let end = if position < run.0 {
                run.0
            } else if position < run.1 {
                run.1
            } else {
                usize::MAX
            };
            let count = target.len().min(end - position);
            let (part, rest) = target.split_at_mut(count);
            if position < run.0 {
                let start = row.start + position;
                part.copy_from_slice(&self.pixels[start..start + count]);
            } else if position < run.1 {
                part.fill(self.pixels[row.start + row.head]);
            } else {
                let start = row.start + position + 1 - row.repeated;
                part.copy_from_slice(&self.pixels[start..start + count]);
            }
            position += count;
            target = rest;
        }
    }

    /// Byte occupati.
    #[cfg(test)]
    pub(crate) fn size(&self) -> usize {
        self.pixels.len() * PIXEL + self.rows.len() * size_of::<Row>()
    }
}

/// Inizio e lunghezza della ripetizione più lunga di uno stesso pixel.
fn longest_run(pixels: &[Pixel]) -> (usize, usize) {
    let mut longest = (0, 1);
    let mut start = 0;
    for run in pixels.chunk_by(|first, second| first == second) {
        if run.len() > longest.1 {
            longest = (start, run.len());
        }
        start += run.len();
    }
    longest
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn every_part_of_a_row_is_unchanged() {
        // Senza ripetizioni, tutta uguale, ripetizioni all'inizio, in mezzo e alla fine.
        let rows = [
            [1, 2, 3, 4, 5, 6, 7, 8],
            [9, 9, 9, 9, 9, 9, 9, 9],
            [9, 9, 9, 9, 9, 9, 9, 9],
            [3, 3, 3, 1, 2, 2, 4, 5],
            [1, 2, 7, 7, 7, 7, 3, 4],
            [1, 1, 2, 3, 6, 6, 6, 6],
        ];
        let data: Vec<u8> = rows
            .iter()
            .flatten()
            .flat_map(|v| [*v, 0, 1, 255])
            .collect();
        let zone = Zone::new(-3, 10, 5, 16);
        let strip = Strip::new(zone, &data);
        let stride = 8 * PIXEL;
        for (index, y) in (zone.top..zone.bottom).enumerate() {
            for start in 0..8 {
                for end in start..=8 {
                    let mut found = vec![0; (end - start) * PIXEL];
                    strip.read(y, zone.left + start as i32, &mut found);
                    let row = &data[index * stride..(index + 1) * stride];
                    assert_eq!(found, row[start * PIXEL..end * PIXEL], "{y} {start} {end}");
                }
            }
        }
    }

    #[test]
    fn repeated_pixels_use_no_memory() {
        let zone = Zone::new(0, 0, 8192, 100);
        let strip = Strip::new(zone, &vec![7; 8192 * 100 * PIXEL]);
        assert!(strip.size() < 4096, "{}", strip.size());
    }
}
