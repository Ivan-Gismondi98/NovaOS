//! Dai pixel dello schermo al file PNG e all'anteprima.

use nova_ui::core::Bitmap;
use png::{BitDepth, ColorType, Compression};

/// Lato più lungo dell'anteprima, in pixel.
const SIDE: usize = 1280;

/// Immagine di uno schermo, già compressa: quella di uno schermo 4K occupa altrimenti 33 MB.
#[derive(Debug)]
pub struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) file: Vec<u8>,
    pub(crate) preview: Bitmap,
}

impl Picture {
    /// `read` scrive la riga indicata: rosso, verde, blu e un quarto byte che non conta.
    pub fn new(
        width: u32,
        height: u32,
        mut read: impl FnMut(u32, &mut [u8]),
    ) -> Result<Self, png::EncodingError> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::Fast);
        let mut writer = encoder.write_header()?;
        let mut stream = writer.stream_writer()?;
        let mut row = vec![0; width as usize * 4];
        let mut line = Vec::with_capacity(width as usize * 3);
        let mut reduced = Reduced::new(width as usize, height as usize);
        for y in 0..height {
            read(y, &mut row);
            line.clear();
            line.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|&[r, g, b, _]| [r, g, b]),
            );
            std::io::Write::write_all(&mut stream, &line)?;
            reduced.add(y as usize, &row);
        }
        stream.finish()?;
        writer.finish()?;
        let preview = reduced.finish().ok_or(png::EncodingError::LimitsExceeded)?;
        Ok(Self {
            width,
            height,
            file,
            preview,
        })
    }

    /// Il file PNG.
    #[must_use]
    pub fn file(&self) -> &[u8] {
        &self.file
    }
}

/// Media dei pixel che finiscono in ognuno di quelli dell'anteprima.
struct Reduced {
    from: (usize, usize),
    to: (usize, usize),
    /// Somme dei colori della riga in corso, poi numero dei pixel.
    sums: Vec<[u32; 4]>,
    row: usize,
    pixels: Vec<u8>,
}

impl Reduced {
    fn new(width: usize, height: usize) -> Self {
        let longest = width.max(height).max(SIDE);
        let reduce = |side: usize| (side * SIDE / longest).max(1);
        let to = (reduce(width), reduce(height));
        Self {
            from: (width, height),
            to,
            sums: vec![[0; 4]; to.0],
            row: 0,
            pixels: Vec::with_capacity(to.0 * to.1 * 4),
        }
    }

    fn add(&mut self, y: usize, row: &[u8]) {
        let y = y * self.to.1 / self.from.1;
        if y != self.row {
            self.end_row();
            self.row = y;
        }
        for (x, &[r, g, b, _]) in row.as_chunks::<4>().0.iter().enumerate() {
            let sum = &mut self.sums[x * self.to.0 / self.from.0];
            for (sum, value) in sum.iter_mut().zip([r, g, b, 1]) {
                *sum += u32::from(value);
            }
        }
    }

    fn end_row(&mut self) {
        self.pixels
            .extend(self.sums.iter().flat_map(|&[r, g, b, count]| {
                let color = |sum: u32| (sum / count.max(1)) as u8;
                [color(r), color(g), color(b), u8::MAX]
            }));
        self.sums.fill([0; 4]);
    }

    fn finish(mut self) -> Option<Bitmap> {
        self.end_row();
        let (width, height) = self.to;
        Bitmap::new(width as u16, height as u16, self.pixels)
    }
}
