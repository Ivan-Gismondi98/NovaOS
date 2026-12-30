//! Dalle immagini VP9 ai colori dello schermo.

use rusty_vp9::{BitReader, DecodedFrame, Vp9Decoder};

/// Un'immagine più grande non serve a una pagina, e può esaurire la memoria.
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u32 = 4096 * 2304;

/// Un'immagine pronta: blu, verde, rosso e trasparenza, riga per riga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Coefficienti in sedicesimi di 1024 per passare ai colori dello schermo.
#[derive(Clone, Copy)]
struct Matrix {
    black: i32,
    light: i32,
    red: i32,
    green: [i32; 2],
    blue: i32,
}

impl Matrix {
    /// Quale usa un'immagine lo dice il file: `space` 2 è la televisione ad alta definizione, 5 quella ancora più ampia.
    /// Se non lo dice, vale la prima per le immagini grandi e quella di una volta per le altre.
    const fn new(space: u32, is_full: bool, height: u32) -> Self {
        let (red, green, blue) = match space {
            0 if height >= 720 => (1.5748, [0.187_324, 0.468_124], 1.8556),
            2 => (1.5748, [0.187_324, 0.468_124], 1.8556),
            5 => (1.4746, [0.164_553, 0.571_353], 1.8814),
            _ => (1.402, [0.344_136, 0.714_136], 1.772),
        };
        let (black, light, color) = if is_full {
            (0, 1.0, 1.0)
        } else {
            (16, 255.0 / 219.0, 255.0 / 224.0)
        };
        let scale = 16384.0;
        Self {
            black,
            light: (light * scale) as i32,
            red: (red * color * scale) as i32,
            green: [
                (green[0] * color * scale) as i32,
                (green[1] * color * scale) as i32,
            ],
            blue: (blue * color * scale) as i32,
        }
    }
}

/// Spazio dei colori e intervallo scritti nell'intestazione di un'immagine chiave.
fn read_color(data: &[u8]) -> Option<(u32, bool)> {
    let bits = |start: usize, count: usize| {
        (start..start + count).try_fold(0, |value, bit| {
            let byte = data.get(bit / 8)?;
            Some(value << 1 | u32::from(byte >> (7 - bit % 8) & 1))
        })
    };
    if bits(0, 2)? != 2 {
        return None;
    }
    let profile = bits(2, 1)? | bits(3, 1)? << 1;
    let start = if profile == 3 { 5 } else { 4 };
    // Un'immagine già mostrata non ha altro. Le altre hanno: non chiave, mostrata, senza errori.
    if bits(start, 1)? == 1 || bits(start + 1, 1)? == 1 {
        return None;
    }
    let mut next = start + 4;
    if bits(next, 24)? != 0x49_83_42 {
        return None;
    }
    next += 24;
    if profile >= 2 {
        next += 1;
    }
    let space = bits(next, 3)?;
    Some((space, space == 7 || bits(next + 3, 1)? == 1))
}

pub(crate) struct Decoder {
    decoder: Vp9Decoder,
    color: (u32, bool),
}

impl Decoder {
    pub(crate) fn new() -> Self {
        Self {
            decoder: Vp9Decoder::new(),
            color: (0, false),
        }
    }

    /// Decodifica un pacchetto. I colori si calcolano solo se l'immagine è voluta: dopo un salto le prime non si mostrano.
    pub(crate) fn decode(
        &mut self,
        data: &[u8],
        is_wanted: bool,
    ) -> Result<Option<Picture>, String> {
        // Le misure si leggono prima, perché il decodificatore riserva subito la memoria.
        if let Ok(header) =
            rusty_vp9::parse_uncompressed_header(&mut BitReader::new(data), &[(0, 0); 8])
            && (header.width > MAX_SIDE
                || header.height > MAX_SIDE
                || header.width * header.height > MAX_PIXELS)
        {
            return Err(format!(
                "immagine troppo grande: {}x{}",
                header.width, header.height
            ));
        }
        self.color = read_color(data).unwrap_or(self.color);
        self.decoder
            .push(data, None)
            .map_err(|error| error.to_string())?;
        let mut last = None;
        while let Ok(frame) = self.decoder.next_frame() {
            last = Some(frame);
        }
        Ok(last.filter(|_| is_wanted).and_then(|frame| {
            paint(
                &frame,
                Matrix::new(self.color.0, self.color.1, frame.height),
            )
        }))
    }
}

fn paint(frame: &DecodedFrame, matrix: Matrix) -> Option<Picture> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let [light, blue, red] = frame.planes.as_slice() else {
        return None;
    };
    let mut pixels = vec![0; width * height * 4];
    // Un campione in otto bit, da qualunque profondità.
    let row = |plane: &[u8], stride: usize, row: usize, length: usize| -> Option<Vec<u8>> {
        let start = row * stride;
        if frame.bit_depth == 8 {
            return Some(plane.get(start..start + length)?.to_vec());
        }
        let samples = plane.get(start..start + length * 2)?.as_chunks::<2>().0;
        Some(
            samples
                .iter()
                .map(|sample| (u16::from_le_bytes(*sample) >> (frame.bit_depth - 8)) as u8)
                .collect(),
        )
    };
    let color_width = width.div_ceil(1 << frame.subsampling_x);
    for (y, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let color_row = y >> frame.subsampling_y;
        let light = row(light, frame.strides[0], y, width)?;
        let mut blue = row(blue, frame.strides[1], color_row, color_width)?;
        let mut red = row(red, frame.strides[2], color_row, color_width)?;
        if frame.subsampling_x == 1 {
            blue = blue.iter().flat_map(|sample| [*sample; 2]).collect();
            red = red.iter().flat_map(|sample| [*sample; 2]).collect();
        }
        paint_line(line, &light, &blue, &red, matrix);
    }
    Some(Picture {
        width: frame.width,
        height: frame.height,
        pixels,
    })
}

/// Senza condizioni: il compilatore ne calcola molti insieme.
fn paint_line(line: &mut [u8], light: &[u8], blue: &[u8], red: &[u8], matrix: Matrix) {
    let pixels = line.as_chunks_mut::<4>().0;
    for (((pixel, light), blue), red) in pixels.iter_mut().zip(light).zip(blue).zip(red) {
        let light = (i32::from(*light) - matrix.black) * matrix.light + 8192;
        let (blue, red) = (i32::from(*blue) - 128, i32::from(*red) - 128);
        let color = |value: i32| (value >> 14).clamp(0, 255) as u8;
        *pixel = [
            color(light + blue * matrix.blue),
            color(light - blue * matrix.green[0] - red * matrix.green[1]),
            color(light + red * matrix.red),
            255,
        ];
    }
}

/// Se un'immagine VP9 si mostra senza conoscere le precedenti.
pub(crate) fn is_key(data: &[u8]) -> bool {
    let Some(first) = data.first() else {
        return false;
    };
    let bit = |index: u8| first >> (7 - index) & 1;
    // Due bit fissi, due del profilo, e uno in più nel profilo 3. Poi: ripetizione di una vecchia, e tipo.
    let place = if bit(2) == 1 && bit(3) == 1 { 5 } else { 4 };
    first >> 6 == 2 && bit(place) == 0 && bit(place + 1) == 0
}
