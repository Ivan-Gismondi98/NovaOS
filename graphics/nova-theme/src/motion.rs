/// Durata in millisecondi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Milliseconds(pub u16);

/// Tipo di effetto: con il movimento ridotto restano solo le dissolvenze.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Movement,
    Fade,
}

/// Preferenza dell'utente sulle animazioni.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Full,
    Reduced,
    Off,
}

impl Motion {
    pub fn duration(self, requested: Milliseconds, effect: Effect) -> Milliseconds {
        match (self, effect) {
            (Self::Full, _) => requested,
            (Self::Reduced, Effect::Fade) => requested.min(crate::base::MOTION_REDUCED),
            (Self::Reduced, Effect::Movement) | (Self::Off, _) => Milliseconds(0),
        }
    }
}

/// Curva di animazione da (0, 0) a (1, 1), con la stessa definizione dei CSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl CubicBezier {
    /// `x1` e `x2` devono stare fra 0 e 1, altrimenti la curva non è una funzione del tempo.
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        assert!(x1 >= 0.0 && x1 <= 1.0 && x2 >= 0.0 && x2 <= 1.0);
        Self { x1, y1, x2, y2 }
    }

    /// Avanzamento visibile quando è trascorsa la frazione `time` della durata.
    pub fn progress(self, time: f32) -> f32 {
        if time <= 0.0 {
            return 0.0;
        }
        if time >= 1.0 {
            return 1.0;
        }
        // x(t) è crescente: 20 dimezzamenti bastano per la precisione di f32.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            if axis(self.x1, self.x2, middle) < time {
                low = middle;
            } else {
                high = middle;
            }
        }
        axis(self.y1, self.y2, (low + high) / 2.0)
    }
}

fn axis(first: f32, second: f32, t: f32) -> f32 {
    let rest = 1.0 - t;
    3.0 * rest * rest * t * first + 3.0 * rest * t * t * second + t * t * t
}
