use nova_sound::{CHANNELS, Frame, PERIOD, PERIOD_LENGTH, Period, SILENCE, decode, encode};

/// Forma di un campione nei pacchetti: numeri interi, dal byte meno significativo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub channels: u8,
    /// Byte di ogni canale, da 2 a 4. Il suono occupa i più significativi.
    pub width: u8,
}

impl Format {
    /// Byte di un campione per tutti i canali.
    #[must_use]
    pub fn frame_length(self) -> usize {
        usize::from(self.channels) * usize::from(self.width)
    }

    /// Scrive un campione. Un dispositivo con un solo canale riceve la media dei due; i canali oltre il secondo tacciono.
    fn write(self, frame: Frame, target: &mut [u8]) {
        let width = usize::from(self.width);
        let [left, right] = frame;
        let single = i16::midpoint(left, right);
        for (channel, target) in target.chunks_exact_mut(width).enumerate() {
            let sample = match (self.channels, channel) {
                (1, _) => single,
                (_, 0..CHANNELS) => frame[channel],
                _ => 0,
            };
            target.fill(0);
            target[width - 2..].copy_from_slice(&sample.to_le_bytes());
        }
    }

    /// Legge un campione. Quello di un solo canale vale per entrambi.
    fn read(self, source: &[u8]) -> Frame {
        let width = usize::from(self.width);
        let sample = |channel: usize| {
            let end = (channel + 1) * width;
            i16::from_le_bytes([source[end - 2], source[end - 1]])
        };
        [sample(0), sample(usize::from(self.channels > 1))]
    }
}

/// Divide i periodi in pacchetti, che possono contenere un numero diverso di campioni.
#[derive(Clone, Debug)]
pub struct Packer {
    format: Format,
    period: Period,
    /// Campioni di `period` già usati.
    used: usize,
    /// Il periodo è di un programma, e chi lo ha inviato aspetta di sapere quando è uscito.
    is_awaited: bool,
    /// Campioni del pacchetto in preparazione, e periodi che vi finiscono.
    filled: usize,
    ended: u8,
}

impl Packer {
    #[must_use]
    pub fn new(format: Format) -> Self {
        Self {
            format,
            period: SILENCE,
            used: PERIOD,
            is_awaited: false,
            filled: 0,
            ended: 0,
        }
    }

    /// Per proseguire serve [`Self::add`] o [`Self::add_silence`].
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.used == PERIOD
    }

    pub fn add(&mut self, data: &[u8; PERIOD_LENGTH]) {
        debug_assert!(self.is_empty());
        self.period = decode(data);
        (self.used, self.is_awaited) = (0, true);
    }

    pub fn add_silence(&mut self) {
        debug_assert!(self.is_empty());
        self.period = SILENCE;
        (self.used, self.is_awaited) = (0, false);
    }

    /// Continua a scrivere in `packet`, che deve contenere `count` campioni. Alla fine restituisce quanti periodi di un
    /// programma terminano nel pacchetto. `None` se serve un altro periodo: poi si richiama con gli stessi valori.
    pub fn fill(&mut self, packet: &mut [u8], count: usize) -> Option<u8> {
        let length = self.format.frame_length();
        while self.filled < count {
            let frame = *self.period.get(self.used)?;
            let start = self.filled * length;
            self.format.write(frame, &mut packet[start..start + length]);
            (self.used, self.filled) = (self.used + 1, self.filled + 1);
            if self.used == PERIOD {
                self.ended += u8::from(self.is_awaited);
            }
        }
        self.filled = 0;
        Some(core::mem::take(&mut self.ended))
    }
}

/// Ricompone i periodi dai pacchetti di un microfono, che possono avere qualunque lunghezza.
#[derive(Clone, Debug)]
pub struct Assembler {
    format: Format,
    period: Period,
    filled: usize,
}

impl Assembler {
    #[must_use]
    pub fn new(format: Format) -> Self {
        Self {
            format,
            period: SILENCE,
            filled: 0,
        }
    }

    /// Aggiunge un pacchetto e passa a `deliver` i periodi completi. Un campione incompleto va perso.
    pub fn add<E>(
        &mut self,
        packet: &[u8],
        mut deliver: impl FnMut(&[u8; PERIOD_LENGTH]) -> Result<(), E>,
    ) -> Result<(), E> {
        for source in packet.chunks_exact(self.format.frame_length()) {
            self.period[self.filled] = self.format.read(source);
            self.filled += 1;
            if self.filled == PERIOD {
                self.filled = 0;
                deliver(&encode(&self.period))?;
            }
        }
        Ok(())
    }
}
