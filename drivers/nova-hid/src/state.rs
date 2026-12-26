//! Traduzione dei rapporti in eventi.

use nova_input::{Button, EventKind, MAX_POSITION, NOTCH};

use crate::Error;
use crate::description::{Axis, Field, Layout, MAX_GROUPS, Meaning};

/// Eventi di un rapporto, al massimo. Oltre, il gruppo va perso.
const MAX_KINDS: usize = 64;
/// Primo codice di un vero tasto. Quelli inferiori indicano che nessun tasto è premuto, oppure un errore.
const FIRST_KEY: u8 = 4;
/// Troppi tasti premuti insieme: il dispositivo non sa quali.
const TOO_MANY: u8 = 1;

/// Un bit per ogni tasto.
type Keys = [u64; 4];

/// Ciò che è cambiato con un rapporto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output<'a> {
    Nothing,
    /// È cambiato troppo, e chi riceve gli eventi deve ricominciare.
    Lost,
    /// Eventi avvenuti insieme. Prima i movimenti, così un clic vale nella nuova posizione.
    Events(&'a [EventKind]),
}

/// Tasti e pulsanti premuti: per il dispositivo, divisi per rapporto, e per chi riceve gli eventi.
#[derive(Default)]
struct Pressed {
    keys: [Keys; MAX_GROUPS],
    buttons: [u8; MAX_GROUPS],
    known_keys: Keys,
    known_buttons: u8,
    /// Premuti prima che qualcuno ricevesse gli eventi: anche il rilascio va taciuto.
    hidden_keys: Keys,
    hidden_buttons: u8,
}

/// Una tastiera, un mouse o entrambi.
pub struct Device {
    layout: Layout,
    pressed: Pressed,
    /// Ultima posizione, già adattata.
    position: Option<[u16; 2]>,
    kinds: [EventKind; MAX_KINDS],
    count: usize,
    is_full: bool,
}

impl Device {
    /// Legge la descrizione inviata dal dispositivo.
    pub fn new(description: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            layout: Layout::read(description)?,
            pressed: Pressed::default(),
            position: None,
            kinds: [EventKind::Lost; MAX_KINDS],
            count: 0,
            is_full: false,
        })
    }

    /// Byte del rapporto più lungo, al massimo [`crate::MAX_REPORT`].
    #[must_use]
    pub fn report_length(&self) -> u16 {
        self.layout.longest.div_ceil(8) + u16::from(self.layout.has_numbers)
    }

    #[must_use]
    pub fn has_keys(&self) -> bool {
        self.has(|meaning| matches!(meaning, Meaning::Keys { .. } | Meaning::PressedKeys { .. }))
    }

    #[must_use]
    pub fn has_motion(&self) -> bool {
        self.has(|meaning| matches!(meaning, Meaning::Movement(Axis::X | Axis::Y)))
    }

    #[must_use]
    pub fn has_position(&self) -> bool {
        self.has(|meaning| matches!(meaning, Meaning::Position(_)))
    }

    fn has(&self, accepts: impl Fn(Meaning) -> bool) -> bool {
        let mut fields = self.layout.fields.iter().flatten();
        fields.any(|field| accepts(field.meaning))
    }

    /// Chi riceve gli eventi è cambiato, o ne ha persi: nulla gli risulta premuto. Ciò che lo è già non
    /// produce eventi finché non viene rilasciato e premuto di nuovo.
    pub fn reset(&mut self) {
        let pressed = &mut self.pressed;
        for (hidden, known) in pressed.hidden_keys.iter_mut().zip(&mut pressed.known_keys) {
            *hidden |= core::mem::take(known);
        }
        pressed.hidden_buttons |= core::mem::take(&mut pressed.known_buttons);
        self.position = None;
    }

    /// Il dispositivo non c'è più: ciò che era premuto risulta rilasciato.
    pub fn release(&mut self) -> Output<'_> {
        self.start();
        self.pressed.keys = Default::default();
        self.pressed.buttons = Default::default();
        self.compare();
        self.finish()
    }

    /// Traduce un rapporto. Quelli sconosciuti o troppo corti non hanno effetto.
    pub fn add(&mut self, report: &[u8]) -> Output<'_> {
        self.start();
        let (number, data) = match report {
            [number, data @ ..] if self.layout.has_numbers => (*number, data),
            _ if self.layout.has_numbers => return Output::Nothing,
            data => (0, data),
        };
        let fields = self.layout.fields;
        let fields = || {
            let fields = fields.iter().flatten();
            fields.filter(|field| field.report == number)
        };
        if fields().any(|field| !fits(field, data) || is_confused(field, data)) {
            return Output::Nothing;
        }

        let (mut movement, mut wheel, mut position) = ([0_i32; 2], [0_i32; 2], self.position);
        for field in fields() {
            match field.meaning {
                Meaning::Movement(axis) => {
                    let value = value(field, data, 0);
                    let (target, value) = match axis {
                        Axis::X => (&mut movement[0], value),
                        Axis::Y => (&mut movement[1], value),
                        Axis::WheelX => (&mut wheel[0], value.saturating_mul(NOTCH)),
                        // Per lo standard il verso positivo mostra ciò che sta in alto.
                        Axis::WheelY => (&mut wheel[1], value.saturating_mul(-NOTCH)),
                    };
                    *target = target.saturating_add(value);
                }
                Meaning::Position(axis) => {
                    let index = usize::from(axis == Axis::Y);
                    position.get_or_insert_default()[index] = scale(field, value(field, data, 0));
                }
                _ => {
                    // Svuota tutto prima che `press` aggiunga ciò che è premuto ora.
                    self.pressed.keys[usize::from(field.group)] = Keys::default();
                    self.pressed.buttons[usize::from(field.group)] = 0;
                }
            }
        }
        for field in fields() {
            self.press(field, data);
        }

        if movement != [0; 2] {
            let [x, y] = movement;
            self.push(EventKind::Moved { x, y });
        }
        if position != self.position
            && let Some([x, y]) = position
        {
            self.position = position;
            self.push(EventKind::Position { x, y });
        }
        self.compare();
        if wheel != [0; 2] {
            let [x, y] = wheel;
            self.push(EventKind::Scrolled { x, y });
        }
        self.finish()
    }

    /// Ricorda ciò che risulta premuto in una parte del rapporto.
    fn press(&mut self, field: &Field, data: &[u8]) {
        let group = usize::from(field.group);
        let keys = &mut self.pressed.keys[group];
        let mut press = |code: i64| {
            if let Ok(code) = u8::try_from(code)
                && code >= FIRST_KEY
            {
                keys[usize::from(code / 64)] |= 1 << (code % 64);
            }
        };
        for index in 0..field.count {
            let value = value(field, data, index);
            match field.meaning {
                Meaning::Keys { first } if value != 0 => press(i64::from(first) + i64::from(index)),
                // Un valore fuori dai limiti significa che non c'è nulla da comunicare.
                Meaning::PressedKeys { first }
                    if (field.minimum..=field.maximum).contains(&value) =>
                {
                    press(i64::from(first) + i64::from(value) - i64::from(field.minimum));
                }
                Meaning::Buttons { first } if value != 0 => {
                    let number = u16::from(first - 1) + index;
                    if usize::from(number) < Button::ALL.len() {
                        self.pressed.buttons[group] |= 1 << number;
                    }
                }
                _ => {}
            }
        }
    }

    /// Aggiunge gli eventi di ciò che ora è premuto o rilasciato.
    fn compare(&mut self) {
        // I pulsanti dello standard hanno lo stesso ordine di `Button::ALL`.
        let now = self
            .pressed
            .buttons
            .iter()
            .fold(0, |all, group| all | group);
        self.pressed.hidden_buttons &= now;
        let visible = now & !self.pressed.hidden_buttons;
        let changed = visible ^ core::mem::replace(&mut self.pressed.known_buttons, visible);
        for (index, button) in Button::ALL.into_iter().enumerate() {
            if changed >> index & 1 != 0 {
                let is_pressed = visible >> index & 1 != 0;
                self.push(EventKind::Button { button, is_pressed });
            }
        }
        for word in 0..Keys::default().len() {
            let groups = self.pressed.keys.iter();
            let now = groups.fold(0, |all, group| all | group[word]);
            self.pressed.hidden_keys[word] &= now;
            let visible = now & !self.pressed.hidden_keys[word];
            let known = core::mem::replace(&mut self.pressed.known_keys[word], visible);
            let mut changed = visible ^ known;
            while changed != 0 {
                let bit = changed.trailing_zeros();
                changed &= changed - 1;
                self.push(EventKind::Key {
                    code: (word as u32 * 64 + bit) as u16,
                    is_pressed: visible >> bit & 1 != 0,
                });
            }
        }
    }

    fn start(&mut self) {
        (self.count, self.is_full) = (0, false);
    }

    fn push(&mut self, kind: EventKind) {
        match self.kinds.get_mut(self.count) {
            Some(target) => {
                *target = kind;
                self.count += 1;
            }
            None => self.is_full = true,
        }
    }

    fn finish(&self) -> Output<'_> {
        if self.is_full {
            Output::Lost
        } else if self.count == 0 {
            Output::Nothing
        } else {
            Output::Events(&self.kinds[..self.count])
        }
    }
}

fn fits(field: &Field, data: &[u8]) -> bool {
    let end = usize::from(field.start) + usize::from(field.size) * usize::from(field.count);
    end <= data.len() * 8
}

/// La tastiera non distingue i tasti premuti: ciò che era noto resta valido.
fn is_confused(field: &Field, data: &[u8]) -> bool {
    let Meaning::PressedKeys { first } = field.meaning else {
        return false;
    };
    let code = i64::from(TOO_MANY) - i64::from(first) + i64::from(field.minimum);
    (0..field.count).any(|index| i64::from(value(field, data, index)) == code)
}

/// Legge un valore, con segno se il suo minimo è negativo.
fn value(field: &Field, data: &[u8], index: u16) -> i32 {
    let size = usize::from(field.size);
    let start = usize::from(field.start) + size * usize::from(index);
    // Un valore di 32 bit può occupare parte di 5 byte.
    let bytes = data[start / 8..].iter().take(5);
    let bits = bytes.zip(0..).fold(0, |bits, (byte, index)| {
        bits | u64::from(*byte) << (8 * index)
    });
    let unused = 64 - size as u32;
    let bits = bits >> (start % 8) << unused;
    if field.minimum < 0 {
        (bits as i64 >> unused) as i32
    } else {
        i32::try_from(bits >> unused).unwrap_or(i32::MAX)
    }
}

/// Porta una posizione tra zero e [`MAX_POSITION`], arrotondando.
fn scale(field: &Field, value: i32) -> u16 {
    let [value, minimum, maximum] = [value, field.minimum, field.maximum].map(i64::from);
    let (offset, length) = (value.clamp(minimum, maximum) - minimum, maximum - minimum);
    ((offset * i64::from(MAX_POSITION) + length / 2) / length) as u16
}
