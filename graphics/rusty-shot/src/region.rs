//! La parte dell'immagine da conservare.

/// Lato più corto che si può scegliere, in pixel.
const SHORTEST: u32 = 16;
/// Un tasto freccia sposta il riquadro di questa parte del lato dell'immagine.
const STEPS: u32 = 64;

/// Riquadro in pixel, sempre dentro all'immagine a cui si riferisce.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Inizio e lunghezza tra due punti di un lato, da 0 a 1 e in qualsiasi ordine.
fn span(from: f32, to: f32, side: u32) -> (u32, u32) {
    let pixel = |at: f32| (at.clamp(0.0, 1.0) * side as f32).round() as u32;
    let (first, last) = (pixel(from.min(to)), pixel(from.max(to)));
    let length = (last - first).max(SHORTEST).min(side);
    (first.min(side - length), length)
}

/// `value` più `steps` passi di un lato.
fn shift(value: u32, steps: i32, side: u32) -> u32 {
    let step = (side / STEPS).max(1);
    value.saturating_add_signed(steps.saturating_mul(step as i32))
}

impl Region {
    /// La parte centrale, da cui si comincia.
    #[must_use]
    pub fn central((width, height): (u32, u32)) -> Self {
        Self::between((0.25, 0.25), (0.75, 0.75), (width, height))
    }

    /// Tra due angoli opposti, che valgono da 0 a 1 sui due lati dell'immagine. Fuori dall'immagine si ferma al bordo.
    #[must_use]
    pub fn between(from: (f32, f32), to: (f32, f32), size: (u32, u32)) -> Self {
        let (x, width) = span(from.0, to.0, size.0);
        let (y, height) = span(from.1, to.1, size.1);
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    #[must_use]
    pub fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// Spostato di alcuni passi, senza cambiare dimensioni.
    #[must_use]
    pub fn moved(self, (right, down): (i32, i32), (width, height): (u32, u32)) -> Self {
        Self {
            x: shift(self.x, right, width).min(width - self.width),
            y: shift(self.y, down, height).min(height - self.height),
            ..self
        }
    }

    /// Più largo e più alto di alcuni passi: si spostano il lato destro e quello inferiore.
    #[must_use]
    pub fn resized(self, (right, down): (i32, i32), (width, height): (u32, u32)) -> Self {
        let length = |now, steps, side, start| {
            let most = side - start;
            shift(now, steps, side).max(SHORTEST).min(most)
        };
        Self {
            width: length(self.width, right, width, self.x),
            height: length(self.height, down, height, self.y),
            ..self
        }
    }
}
