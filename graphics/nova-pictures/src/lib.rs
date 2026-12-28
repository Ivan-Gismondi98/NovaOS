//! Immagini JPEG e PNG ridotte alla dimensione richiesta, poche righe alla volta: la finestra continua a rispondere e la
//! memoria non dipende dalla grandezza della foto.
//!
//! Un'immagine può venire da chiunque. Tutto ciò che dichiara passa dai limiti qui sotto prima di riservare memoria.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::mem;
use std::path::Path;

use nova_ui::core::Bitmap;
use png::{BitDepth, ColorType, Transformations};
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, ScanlineReadStatus};

/// Lato massimo di un'immagine.
const MAX_SIDE: usize = 1 << 15;
/// Byte di un file JPEG, che si legge per intero.
const MAX_FILE: u64 = 32 << 20;
/// Pixel di un'immagine che non si può leggere una riga alla volta.
const MAX_WHOLE: usize = 8_000_000;
/// Memoria per i dati accessori di un PNG.
const MAX_EXTRA: usize = 1 << 20;
/// Pixel letti in un passo.
const STEP: usize = 1 << 18;

const DAMAGED: &str = "L'immagine è danneggiata o di un tipo non previsto.";
const LARGE: &str = "L'immagine è troppo grande per mostrarla.";

/// Quanto può essere grande l'immagine ridotta, che non viene mai ingrandita.
#[derive(Clone, Copy, Debug)]
pub enum Limit {
    /// Pixel del lato più lungo.
    Side(usize),
    /// Pixel in tutto.
    Pixels(usize),
}

impl Limit {
    fn fit(self, width: usize, height: usize) -> (usize, usize) {
        let longest = width.max(height);
        let side = match self {
            Self::Side(side) => side,
            Self::Pixels(pixels) => {
                let factor = (pixels as f64 / (width * height) as f64).sqrt();
                (longest as f64 * factor) as usize
            }
        };
        let reduce = |length: usize| {
            if longest <= side {
                length
            } else {
                (length * side / longest).max(1)
            }
        };
        (reduce(width), reduce(height))
    }
}

/// Immagine in preparazione.
pub struct Loading {
    source: Source,
    reduced: Reduced,
    /// Righe di origine ancora da leggere.
    rows: usize,
}

enum Source {
    Jpeg {
        decoder: Box<JpegDecoder<ZCursor<Vec<u8>>>>,
        rows: Vec<u8>,
    },
    Png(Box<png::Reader<BufReader<File>>>),
    /// Già letta per intero, con quattro byte per pixel.
    Whole(Vec<u8>),
}

/// Media dei pixel di origine che finiscono in ognuno di quelli mostrati, una riga alla volta.
struct Reduced {
    from: (usize, usize),
    to: (usize, usize),
    /// Come va girata, secondo la fotocamera: da 1 a 8.
    orientation: u8,
    /// Somme dei colori premoltiplicati e dell'opacità della riga in corso, poi numero dei pixel.
    sums: Vec<[u32; 5]>,
    /// Righe di origine già lette.
    next: usize,
    /// Pixel dell'immagine, già girata.
    data: Vec<u8>,
}

impl Reduced {
    fn new((width, height): (usize, usize), limit: Limit, orientation: u8) -> Self {
        let to = limit.fit(width, height);
        Self {
            from: (width, height),
            to,
            orientation,
            sums: vec![[0; 5]; to.0],
            next: 0,
            data: vec![0; to.0 * to.1 * 4],
        }
    }

    /// Aggiunge la riga successiva, con `size` byte per pixel: grigio, grigio e opacità, colori, colori e opacità.
    fn add(&mut self, row: &[u8], size: usize) {
        for (x, pixel) in row.chunks_exact(size).take(self.from.0).enumerate() {
            let (color, alpha) = match *pixel {
                [gray] => ([gray; 3], 255),
                [gray, alpha] => ([gray; 3], alpha),
                [r, g, b] => ([r, g, b], 255),
                [r, g, b, alpha, ..] => ([r, g, b], alpha),
                [] => continue,
            };
            let sum = &mut self.sums[x * self.to.0 / self.from.0];
            for (sum, value) in sum.iter_mut().zip(color) {
                // Al massimo 255 * 255 * 64 * 64, che entra in 32 bit.
                *sum += u32::from(value) * u32::from(alpha);
            }
            sum[3] += u32::from(alpha);
            sum[4] += 1;
        }
        let y = self.next * self.to.1 / self.from.1;
        self.next += 1;
        if self.next == self.from.1 || self.next * self.to.1 / self.from.1 > y {
            self.finish_row(y);
        }
    }

    /// Scrive la riga `y`, girata.
    fn finish_row(&mut self, y: usize) {
        let (width, height) = self.to;
        let stride = turned(self.to, self.orientation).0;
        for (x, sum) in self.sums.iter_mut().enumerate() {
            let [r, g, b, alpha, count] = mem::take(sum);
            let count = count.max(1);
            let color = |sum: u32| (sum / (count * 255)) as u8;
            let pixel = [color(r), color(g), color(b), (alpha / count) as u8];
            let (right, bottom) = (width - 1 - x, height - 1 - y);
            // Dove va mostrato, nell'immagine girata.
            let (x, y) = match self.orientation {
                2 => (right, y),
                3 => (right, bottom),
                4 => (x, bottom),
                5 => (y, x),
                6 => (bottom, x),
                7 => (bottom, right),
                8 => (y, right),
                _ => (x, y),
            };
            self.data[(y * stride + x) * 4..][..4].copy_from_slice(&pixel);
        }
    }

    fn finish(self) -> Option<Bitmap> {
        let (width, height) = turned(self.to, self.orientation);
        Bitmap::new(width as u16, height as u16, self.data)
    }
}

/// Larghezza e altezza dopo aver girato l'immagine.
fn turned((width, height): (usize, usize), orientation: u8) -> (usize, usize) {
    if orientation >= 5 {
        (height, width)
    } else {
        (width, height)
    }
}

/// Riduce un'immagine già letta.
#[must_use]
pub fn shrink(picture: &Bitmap, limit: Limit) -> Option<Bitmap> {
    let (width, height) = (usize::from(picture.width()), usize::from(picture.height()));
    let mut reduced = Reduced::new((width, height), limit, 1);
    for row in picture.pixels().chunks_exact(width * 4) {
        reduced.add(row, 4);
    }
    reduced.finish()
}

/// Comincia a leggere un'immagine. `None` se il file non inizia come una di un tipo noto.
///
/// # Errors
///
/// Il motivo, da mostrare a chi usa il computer.
#[must_use]
pub fn open(path: &Path, limit: Limit) -> Option<Result<Loading, &'static str>> {
    let mut file = File::open(path).ok()?;
    let mut start = Vec::new();
    (&mut file).take(8).read_to_end(&mut start).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    match &start[..] {
        b"\x89PNG\r\n\x1a\n" => Some(Loading::png(file, limit)),
        [0xff, 0xd8, 0xff, ..] => Some(Loading::jpeg(file, limit)),
        _ => None,
    }
}

fn check(width: usize, height: usize) -> Result<(), &'static str> {
    if width == 0 || height == 0 {
        Err(DAMAGED)
    } else if width > MAX_SIDE || height > MAX_SIDE {
        Err(LARGE)
    } else {
        Ok(())
    }
}

impl Loading {
    fn new(source: Source, size: (usize, usize), limit: Limit, orientation: u8) -> Self {
        Self {
            source,
            reduced: Reduced::new(size, limit, orientation),
            rows: size.1,
        }
    }

    /// Larghezza e altezza dell'immagine nel file, dopo averla girata.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        turned(self.reduced.from, self.reduced.orientation)
    }

    fn jpeg(file: File, limit: Limit) -> Result<Self, &'static str> {
        let mut data = Vec::new();
        let read = file.take(MAX_FILE + 1).read_to_end(&mut data);
        read.map_err(|_| "Il file non si può leggere.")?;
        if data.len() as u64 > MAX_FILE {
            return Err(LARGE);
        }
        let options = DecoderOptions::default()
            .set_max_width(MAX_SIDE)
            .set_max_height(MAX_SIDE)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = Box::new(JpegDecoder::new_with_options(ZCursor::new(data), options));
        decoder.decode_headers().map_err(|_| DAMAGED)?;
        let (width, height) = decoder.dimensions().ok_or(DAMAGED)?;
        check(width, height)?;
        // Quelle progressive restano per intero in memoria fino all'ultimo passaggio.
        if decoder.buffers_all_coefficients() != Some(false) && width * height > MAX_WHOLE {
            return Err(LARGE);
        }
        let orientation = decoder.exif().map_or(1, |data| orientation(data));
        let rows = vec![0; (STEP / width).clamp(1, height) * width * 3];
        Ok(Self::new(
            Source::Jpeg { decoder, rows },
            (width, height),
            limit,
            orientation,
        ))
    }

    fn png(file: File, limit: Limit) -> Result<Self, &'static str> {
        let limits = png::Limits { bytes: MAX_EXTRA };
        let mut decoder = png::Decoder::new_with_limits(BufReader::new(file), limits);
        decoder.set_transformations(Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|_| DAMAGED)?;
        let (width, height) = reader.info().size();
        let (width, height) = (width as usize, height as usize);
        check(width, height)?;
        if !reader.info().interlaced {
            return Ok(Self::new(
                Source::Png(Box::new(reader)),
                (width, height),
                limit,
                1,
            ));
        }
        // Le righe arrivano in più passaggi.
        if width * height > MAX_WHOLE {
            return Err(LARGE);
        }
        let length = reader.output_buffer_size().ok_or(LARGE)?;
        let mut data = vec![0; length];
        reader.next_frame(&mut data).map_err(|_| DAMAGED)?;
        let size = pixel_size(&reader)?;
        if size != 4 {
            data = data.chunks_exact(size).flat_map(widen).collect();
        }
        Ok(Self::new(Source::Whole(data), (width, height), limit, 1))
    }

    /// Legge altre righe. Restituisce l'immagine quando è completa.
    ///
    /// # Errors
    ///
    /// Il motivo per cui non si può mostrare.
    pub fn step(mut self) -> Result<Step, &'static str> {
        let width = self.reduced.from.0;
        let count = (STEP / width).clamp(1, self.rows);
        match &mut self.source {
            Source::Jpeg { decoder, rows } => {
                let read = decoder.scanline_output().read_scanlines(rows, width * 3);
                let Ok(ScanlineReadStatus::RowsProcessed { rows: count @ 1.. }) = read else {
                    return Err(DAMAGED);
                };
                for row in rows.chunks_exact(width * 3).take(count.min(self.rows)) {
                    self.reduced.add(row, 3);
                    self.rows -= 1;
                }
            }
            Source::Png(reader) => {
                let size = pixel_size(reader)?;
                for _ in 0..count {
                    let row = reader.next_row().map_err(|_| DAMAGED)?.ok_or(DAMAGED)?;
                    self.reduced.add(row.data(), size);
                    self.rows -= 1;
                }
            }
            Source::Whole(data) => {
                for row in data.chunks_exact(width * 4) {
                    self.reduced.add(row, 4);
                }
                self.rows = 0;
            }
        }
        if self.rows > 0 {
            return Ok(Step::More(self));
        }
        let bitmap = self.reduced.finish();
        bitmap.map(Step::Done).ok_or(DAMAGED)
    }
}

pub enum Step {
    More(Loading),
    Done(Bitmap),
}

fn pixel_size(reader: &png::Reader<BufReader<File>>) -> Result<usize, &'static str> {
    match reader.output_color_type() {
        (ColorType::Grayscale, BitDepth::Eight) => Ok(1),
        (ColorType::GrayscaleAlpha, BitDepth::Eight) => Ok(2),
        (ColorType::Rgb, BitDepth::Eight) => Ok(3),
        (ColorType::Rgba, BitDepth::Eight) => Ok(4),
        _ => Err(DAMAGED),
    }
}

fn widen(pixel: &[u8]) -> [u8; 4] {
    match *pixel {
        [gray] => [gray, gray, gray, 255],
        [gray, alpha] => [gray, gray, gray, alpha],
        [r, g, b] => [r, g, b, 255],
        _ => [0; 4],
    }
}

/// Come va girata una foto, dai dati della fotocamera. 1, cioè così com'è, se non è indicato o non è valido.
fn orientation(data: &[u8]) -> u8 {
    read_orientation(data).unwrap_or(1)
}

fn read_orientation(data: &[u8]) -> Option<u8> {
    const ORIENTATION: u16 = 0x0112;
    let is_little = match data.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let bytes = data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if is_little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let long = |at: usize| {
        let (first, second) = (short(at)?, short(at + 2)?);
        let (high, low) = if is_little {
            (second, first)
        } else {
            (first, second)
        };
        Some(usize::from(high) << 16 | usize::from(low))
    };
    let start = long(4)?;
    let count = usize::from(short(start)?);
    let entry = (0..count)
        .map(|index| start + 2 + index * 12)
        .find(|&entry| short(entry) == Some(ORIENTATION))?;
    let value = short(entry + 8)?;
    (1..=8).contains(&value).then_some(value as u8)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 160, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    /// Tre colori: rosso in alto a sinistra, verde in alto a destra, blu sotto.
    fn sample(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/immagini");
        folder.join(name)
    }

    fn load(path: &Path) -> Result<Bitmap, &'static str> {
        let mut loading = open(path, Limit::Side(512)).unwrap()?;
        loop {
            match loading.step()? {
                Step::More(next) => loading = next,
                Step::Done(bitmap) => return Ok(bitmap),
            }
        }
    }

    /// Colori vicini ai quattro angoli: in alto a sinistra e a destra, poi in basso.
    fn assert_corners(bitmap: &Bitmap, expected: [[u8; 3]; 4]) {
        let (width, height) = (usize::from(bitmap.width()), usize::from(bitmap.height()));
        let places = [
            (2, 2),
            (width - 3, 2),
            (2, height - 3),
            (width - 3, height - 3),
        ];
        for ((x, y), expected) in places.into_iter().zip(expected) {
            let pixel = &bitmap.pixels()[(y * width + x) * 4..][..4];
            let is_near = pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 12);
            assert!(is_near && pixel[3] == 255, "{x},{y}: {pixel:?}");
        }
    }

    /// Un PNG con i pixel dati, in una cartella provvisoria.
    fn write_png(name: &str, size: (u32, u32), color: ColorType, data: &[u8]) -> PathBuf {
        let name = format!("nova-anteprima-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), size.0, size.1);
        encoder.set_color(color);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        path
    }

    #[test]
    fn photos_are_shown_upright() {
        let turned = load(&sample("girata.jpg")).unwrap();
        assert_eq!((turned.width(), turned.height()), (32, 48));
        assert_corners(&turned, [BLUE, RED, BLUE, GREEN]);
        for name in ["progressiva.jpg", "colori.png", "a-passaggi.png"] {
            let picture = load(&sample(name)).unwrap();
            assert_eq!((picture.width(), picture.height()), (48, 32));
            assert_corners(&picture, [RED, GREEN, BLUE, BLUE]);
        }
    }

    #[test]
    fn large_pictures_are_averaged() {
        let row = [0_u8, 255].repeat(1500);
        let path = write_png(
            "grande.png",
            (3000, 1000),
            ColorType::Grayscale,
            &row.repeat(1000),
        );
        let picture = load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!((picture.width(), picture.height()), (512, 170));
        let mut colors = picture.pixels().as_chunks::<4>().0.iter();
        assert!(colors.all(|pixel| pixel[0].abs_diff(127) < 30 && pixel[3] == 255));
    }

    #[test]
    fn transparency_is_premultiplied() {
        let path = write_png(
            "trasparente.png",
            (1, 2),
            ColorType::Rgba,
            &[200, 100, 0, 128, 9, 9, 9, 0],
        );
        let picture = load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(picture.pixels(), [100, 50, 0, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn damaged_pictures_are_refused() {
        let path = std::env::temp_dir().join(format!("nova-danni-{}", std::process::id()));
        for name in [
            "girata.jpg",
            "progressiva.jpg",
            "colori.png",
            "a-passaggi.png",
        ] {
            let data = fs::read(sample(name)).unwrap();
            for length in (8..data.len()).step_by(7) {
                fs::write(&path, &data[..length]).unwrap();
                // Un JPEG troncato si può mostrare in parte: conta che non si interrompa il programma.
                let _ = load(&path);
                let mut changed = data.clone();
                for byte in &mut changed[length..data.len().min(length + 3)] {
                    *byte ^= 0x5a;
                }
                fs::write(&path, changed).unwrap();
                let _ = load(&path);
            }
        }
        // Dimensioni dichiarate enormi, con pochi dati.
        let mut huge = fs::read(sample("girata.jpg")).unwrap();
        let start = huge.windows(2).position(|pair| pair == [0xff, 0xc0]);
        huge[start.unwrap() + 5..][..4].fill(0xff);
        fs::write(&path, huge).unwrap();
        assert!(load(&path).is_err());
        fs::write(&path, "\u{feff}testo").unwrap();
        assert!(open(&path, Limit::Side(512)).is_none());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_wrong_orientation_is_ignored() {
        let mut data = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x03\0\0".to_vec();
        assert_eq!(orientation(&data), 3);
        data[19] = 9;
        assert_eq!(orientation(&data), 1);
        for length in 0..data.len() {
            orientation(&data[..length]);
        }
        data[4..8].fill(0xff);
        assert_eq!(orientation(&data), 1);
    }
}
