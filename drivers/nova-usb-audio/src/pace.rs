use nova_sound::RATE;

/// Quanti campioni inviare in ogni pacchetto.
///
/// Il dispositivo può avere un orologio proprio, che non coincide con quello del computer. In quel caso comunica quanti
/// campioni consuma, e i pacchetti si adeguano: altrimenti ogni tanto si sentirebbe uno scatto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// Campioni per pacchetto, con 16 bit di parte decimale.
    nominal: u32,
    current: u32,
    /// Parte decimale non ancora inviata.
    rest: u32,
    is_full_speed: bool,
}

impl Pace {
    /// `packets` sono i pacchetti al secondo.
    ///
    /// # Panics
    ///
    /// Se `packets` è zero.
    #[must_use]
    pub fn new(packets: u32, is_full_speed: bool) -> Self {
        let nominal = ((u64::from(RATE) << 16) / u64::from(packets)) as u32;
        Self {
            nominal,
            current: nominal,
            rest: 0,
            is_full_speed,
        }
    }

    /// Campioni del prossimo pacchetto.
    pub fn next_packet(&mut self) -> usize {
        self.rest += self.current;
        let count = self.rest >> 16;
        self.rest &= 0xffff;
        count as usize
    }

    /// Campioni di un pacchetto, al massimo.
    #[must_use]
    pub fn largest(&self) -> usize {
        (self.nominal >> 16) as usize + 1
    }

    /// Il dispositivo comunica quanti campioni consuma. Un valore impossibile viene ignorato.
    pub fn adjust(&mut self, data: &[u8]) {
        let value = match (self.is_full_speed, data) {
            // 10 bit interi e 14 decimali, per ogni millisecondo.
            (true, [a, b, c]) => u32::from_le_bytes([*a, *b, *c, 0]) << 2,
            // 16 bit interi e 16 decimali, per ogni microframe: un pacchetto ne può coprire più di uno.
            (_, [a, b, c, d]) => {
                let value = u64::from(u32::from_le_bytes([*a, *b, *c, *d]));
                let microframe = (u64::from(RATE) << 16) / 8000;
                let packets = if self.is_full_speed {
                    1
                } else {
                    u64::from(self.nominal).div_ceil(microframe)
                };
                u32::try_from(value * packets).unwrap_or(u32::MAX)
            }
            _ => return,
        };
        // Un orologio vero sbaglia molto meno dell'1%.
        if value.abs_diff(self.nominal) <= self.nominal / 100 {
            self.current = value;
        }
    }
}
