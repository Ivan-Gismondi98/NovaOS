//! Movimenti, pulsanti e rotellina di un mouse, o di un touchpad che si presenta come tale.

use core::time::Duration;

use nova_input::{Button, EventKind, NOTCH};

/// Oltre questa pausa i byte già arrivati appartengono a un gruppo mai finito.
const MAX_GAP: Duration = Duration::from_millis(500);
/// Bit sempre attivo nel primo byte di ogni gruppo.
const FIRST: u8 = 1 << 3;
/// Un movimento, una rotellina e cinque pulsanti.
const MAX_KINDS: usize = 2 + Button::ALL.len();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Plain,
    Wheel,
    /// Con la rotellina.
    FiveButtons,
}

impl Model {
    pub(crate) fn identifier(self) -> u8 {
        match self {
            Self::Plain => 0,
            Self::Wheel => 3,
            Self::FiveButtons => 4,
        }
    }

    /// Byte di ogni gruppo.
    fn length(self) -> usize {
        match self {
            Self::Plain => 3,
            Self::Wheel | Self::FiveButtons => 4,
        }
    }
}

pub struct Mouse {
    model: Model,
    data: [u8; 4],
    count: usize,
    /// Arrivo dell'ultimo byte.
    last: Duration,
    /// Un bit per pulsante, nell'ordine di [`Button::ALL`].
    pressed: u8,
    /// Premuti prima che qualcuno ricevesse gli eventi: anche il rilascio va taciuto.
    hidden: u8,
    kinds: [EventKind; MAX_KINDS],
}

impl Mouse {
    #[must_use]
    pub fn new(model: Model) -> Self {
        Self {
            model,
            data: [0; 4],
            count: 0,
            last: Duration::ZERO,
            pressed: 0,
            hidden: 0,
            kinds: [EventKind::Lost; MAX_KINDS],
        }
    }

    #[must_use]
    pub fn has_wheel(&self) -> bool {
        self.model != Model::Plain
    }

    /// Aggiunge un byte. Quando un gruppo è completo ne restituisce gli eventi, avvenuti insieme: prima i movimenti,
    /// così un clic vale nella nuova posizione.
    pub fn add(&mut self, byte: u8, time: Duration) -> &[EventKind] {
        if time.saturating_sub(self.last) > MAX_GAP {
            self.count = 0;
        }
        self.last = time;
        if self.count == 0 && byte & FIRST == 0 {
            return &[];
        }
        self.data[self.count] = byte;
        self.count += 1;
        if self.count < self.model.length() {
            return &[];
        }
        self.count = 0;
        self.read()
    }

    /// Chi riceve gli eventi è cambiato: per lui nessun pulsante è premuto.
    pub fn reset(&mut self) {
        self.hidden = self.pressed;
    }

    /// Un byte è andato perso: il gruppo in corso non ha più senso.
    pub fn lose(&mut self) {
        self.count = 0;
    }

    fn read(&mut self) -> &[EventKind] {
        let [flags, x, y, more] = self.data;
        let mut count = 0;
        let mut push = |kind| {
            self.kinds[count] = kind;
            count += 1;
        };
        // Il nono bit, quello del segno, è tra i pulsanti. Un valore troppo grande non è attendibile.
        let is_overflow = flags & 0b11 << 6 != 0;
        let x = i32::from(x) - i32::from(flags & 1 << 4) * 16;
        let y = i32::from(y) - i32::from(flags & 1 << 5) * 8;
        if !is_overflow && (x, y) != (0, 0) {
            // Per il mouse i valori positivi vanno verso l'alto.
            push(EventKind::Moved { x, y: -y });
        }
        let (wheel, others) = match self.model {
            Model::Plain => (0, 0),
            Model::Wheel => (more as i8, 0),
            // Quattro bit con segno, poi due pulsanti.
            Model::FiveButtons => ((more << 4) as i8 >> 4, more >> 4 & 0b11),
        };
        if wheel != 0 {
            let y = i32::from(wheel) * NOTCH;
            push(EventKind::Scrolled { x: 0, y });
        }
        let pressed = flags & 0b111 | others << 3;
        for (index, button) in Button::ALL.into_iter().enumerate() {
            let bit = 1 << index;
            if (pressed ^ self.pressed) & bit == 0 {
                continue;
            }
            if self.hidden & bit == 0 {
                push(EventKind::Button {
                    button,
                    is_pressed: pressed & bit != 0,
                });
            }
            self.hidden &= !bit;
        }
        self.pressed = pressed;
        &self.kinds[..count]
    }
}
