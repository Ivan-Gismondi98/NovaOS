//! Eventi dei dispositivi di input VirtIO, che usano i codici di Linux, tradotti in quelli di `nova-input`.
//!
//! Il dispositivo invia un cambiamento per volta e segna la fine di quelli avvenuti insieme. [`Translator`]
//! li raccoglie, e restituisce ogni gruppo completo.

#![no_std]
#![forbid(unsafe_code)]

mod keys;
pub use keys::usage;
mod touch;

use nova_input::{Button, Description, EventKind, MAX_FINGERS, MAX_POSITION, NOTCH};

use crate::touch::Touches;

/// Byte di un cambiamento, come lo scrive il dispositivo.
pub const RAW_LENGTH: usize = 8;
/// Byte di una risposta sulle caratteristiche del dispositivo.
pub const ANSWER_LENGTH: usize = 128;
/// Eventi di un gruppo, al massimo. Oltre, il gruppo va perso.
const MAX_KINDS: usize = 64;

/// Tipi di cambiamento.
mod kind {
    pub(crate) const END: u16 = 0;
    pub(crate) const KEY: u16 = 1;
    pub(crate) const RELATIVE: u16 = 2;
    pub(crate) const ABSOLUTE: u16 = 3;
}

/// Codici di [`kind::END`].
const REPORT: u16 = 0;
const DROPPED: u16 = 3;

/// Codici di [`kind::RELATIVE`].
mod relative {
    pub(crate) const X: u16 = 0;
    pub(crate) const Y: u16 = 1;
    pub(crate) const WHEEL_X: u16 = 6;
    pub(crate) const WHEEL_Y: u16 = 8;
    /// Come i precedenti, in parti di [`super::NOTCH`]. Chi li invia continua a inviare anche gli altri.
    pub(crate) const FINE_WHEEL_Y: u16 = 11;
    pub(crate) const FINE_WHEEL_X: u16 = 12;
}

/// Codici di [`kind::ABSOLUTE`].
mod absolute {
    pub(crate) const X: u16 = 0;
    pub(crate) const Y: u16 = 1;
    /// Dito a cui si riferiscono i cambiamenti successivi.
    pub(crate) const FINGER: u16 = 0x2f;
    pub(crate) const TOUCH_X: u16 = 0x35;
    pub(crate) const TOUCH_Y: u16 = 0x36;
    /// Numero del contatto, negativo quando finisce.
    pub(crate) const CONTACT: u16 = 0x39;
}

/// Domande sul dispositivo.
const CODES: u8 = 0x11;
const RANGE: u8 = 0x12;

/// Contatto con una superficie che riconosce un solo dito.
const SINGLE_TOUCH: u16 = 0x14a;

fn button(code: u16) -> Option<Button> {
    Some(match code {
        0x110 | SINGLE_TOUCH => Button::Left,
        0x111 => Button::Right,
        0x112 => Button::Middle,
        0x113 | 0x116 => Button::Back,
        0x114 | 0x115 => Button::Forward,
        _ => return None,
    })
}

/// Il dispositivo descrive un intervallo vuoto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyRange;

/// Valori possibili di una posizione.
#[derive(Clone, Copy, Debug)]
struct Range {
    minimum: i32,
    maximum: i32,
}

impl Range {
    fn read(axis: u16, ask: &mut Ask<'_>) -> Result<Self, EmptyRange> {
        let mut answer = [0; ANSWER_LENGTH];
        let length = ask(RANGE, axis as u8, &mut answer);
        let word =
            |start: usize| i32::from_le_bytes(*answer[start..].first_chunk().unwrap_or(&[0; 4]));
        let (minimum, maximum) = (word(0), word(4));
        if length < 8 || minimum >= maximum {
            return Err(EmptyRange);
        }
        Ok(Self { minimum, maximum })
    }

    /// Porta un valore tra zero e [`MAX_POSITION`], arrotondando.
    fn scale(self, value: i32) -> u16 {
        let [value, minimum, maximum] = [value, self.minimum, self.maximum].map(i64::from);
        let (offset, length) = (value.clamp(minimum, maximum) - minimum, maximum - minimum);
        ((offset * i64::from(MAX_POSITION) + length / 2) / length) as u16
    }
}

/// Fa una domanda al dispositivo, con un argomento, e restituisce la lunghezza della risposta.
type Ask<'a> = dyn FnMut(u8, u8, &mut [u8; ANSWER_LENGTH]) -> usize + 'a;

/// Codici di un tipo che il dispositivo può inviare.
struct Codes([u8; ANSWER_LENGTH]);

impl Codes {
    fn read(kind: u16, ask: &mut Ask<'_>) -> Self {
        let mut answer = [0; ANSWER_LENGTH];
        let length = ask(CODES, kind as u8, &mut answer);
        answer[length.min(ANSWER_LENGTH)..].fill(0);
        Self(answer)
    }

    fn has(&self, code: u16) -> bool {
        let byte = self.0.get(usize::from(code / 8));
        byte.is_some_and(|byte| byte >> (code % 8) & 1 != 0)
    }

    fn any(&self, mut accepts: impl FnMut(u16) -> bool) -> bool {
        (0..(ANSWER_LENGTH * 8) as u16).any(|code| self.has(code) && accepts(code))
    }
}

/// Eventi di un gruppo.
struct Group {
    kinds: [EventKind; MAX_KINDS],
    count: usize,
    is_full: bool,
}

impl Group {
    const EMPTY: Self = Self {
        kinds: [EventKind::Lost; MAX_KINDS],
        count: 0,
        is_full: false,
    };

    fn push(&mut self, kind: EventKind) {
        match self.kinds.get_mut(self.count) {
            Some(target) => {
                *target = kind;
                self.count += 1;
            }
            None => self.is_full = true,
        }
    }
}

/// Ciò che è cambiato alla fine di un gruppo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output<'a> {
    /// Nulla da comunicare: gruppo incompleto, oppure cambiamenti che non riguardano nessuno.
    Nothing,
    /// Il dispositivo o il traduttore ha perso alcuni cambiamenti.
    Lost,
    /// Eventi avvenuti insieme. Prima i movimenti, così un clic vale nella nuova posizione.
    Events(&'a [EventKind]),
}

/// Raccoglie i cambiamenti di un dispositivo.
pub struct Translator {
    description: Description,
    /// Orizzontale e verticale.
    position: Option<[Range; 2]>,
    has_fine_wheel: [bool; 2],
    /// Tasti e pulsanti che risultano premuti a chi riceve gli eventi.
    keys: [bool; 256],
    buttons: [bool; Button::ALL.len()],
    movement: [i32; 2],
    wheel: [i32; 2],
    /// Ultima posizione, in unità del dispositivo, e se è cambiata in questo gruppo.
    point: [i32; 2],
    has_moved: bool,
    touches: Option<Touches>,
    /// Tasti e pulsanti del gruppo in corso.
    pressed: Group,
    /// Gruppo completo.
    group: Group,
}

impl Translator {
    /// Legge le caratteristiche del dispositivo. `ask` riceve domanda e argomento, e restituisce la lunghezza
    /// della risposta.
    pub fn new(
        mut ask: impl FnMut(u8, u8, &mut [u8; ANSWER_LENGTH]) -> usize,
    ) -> Result<Self, EmptyRange> {
        let ask: &mut Ask<'_> = &mut ask;
        let keys = Codes::read(kind::KEY, ask);
        let moves = Codes::read(kind::RELATIVE, ask);
        let positions = Codes::read(kind::ABSOLUTE, ask);
        let mut ranges = |axes: [u16; 2]| -> Result<_, EmptyRange> {
            if !axes.iter().all(|axis| positions.has(*axis)) {
                return Ok(None);
            }
            Ok(Some([
                Range::read(axes[0], ask)?,
                Range::read(axes[1], ask)?,
            ]))
        };
        let touch = ranges([absolute::TOUCH_X, absolute::TOUCH_Y])?;
        // Uno schermo tattile può inviare anche la posizione del primo dito, per i sistemi che non riconoscono
        // le altre.
        let position = match touch {
            Some(_) => None,
            None => ranges([absolute::X, absolute::Y])?,
        };
        let has_touch = touch.is_some() && positions.has(absolute::FINGER);
        let touches = touch.filter(|_| has_touch).map(Touches::new);
        let fingers = match &touches {
            Some(_) => Range::read(absolute::FINGER, ask)?
                .maximum
                .saturating_add(1),
            None => 0,
        };
        let description = Description {
            has_keys: keys.any(|code| keys::usage(code).is_some()),
            has_motion: moves.has(relative::X) && moves.has(relative::Y),
            has_position: position.is_some(),
            has_buttons: touches.is_none() && keys.any(|code| button(code).is_some()),
            has_wheel: moves.has(relative::WHEEL_X) || moves.has(relative::WHEEL_Y),
            fingers: fingers.clamp(0, MAX_FINGERS as i32) as u8,
        };
        Ok(Self {
            description,
            position,
            has_fine_wheel: [relative::FINE_WHEEL_X, relative::FINE_WHEEL_Y]
                .map(|code| moves.has(code)),
            keys: [false; 256],
            buttons: [false; Button::ALL.len()],
            movement: [0; 2],
            wheel: [0; 2],
            point: [0; 2],
            has_moved: false,
            touches,
            pressed: Group::EMPTY,
            group: Group::EMPTY,
        })
    }

    #[must_use]
    pub fn description(&self) -> Description {
        self.description
    }

    /// Chi riceve gli eventi è cambiato, o ne ha persi: nulla gli risulta premuto. Ciò che lo è già non
    /// produce eventi finché non viene rilasciato e premuto di nuovo.
    pub fn reset(&mut self) {
        self.keys = [false; 256];
        self.buttons = [false; Button::ALL.len()];
        if let Some(touches) = &mut self.touches {
            touches.reset();
        }
        self.discard();
    }

    /// Dimentica il gruppo in corso.
    fn discard(&mut self) {
        (self.movement, self.wheel) = ([0; 2], [0; 2]);
        self.has_moved = false;
        (self.pressed.count, self.pressed.is_full) = (0, false);
    }

    /// Aggiunge un cambiamento.
    pub fn add(&mut self, raw: [u8; RAW_LENGTH]) -> Output<'_> {
        let [kind_low, kind_high, code_low, code_high, value @ ..] = raw;
        let code = u16::from_le_bytes([code_low, code_high]);
        let value = i32::from_le_bytes(value);
        match u16::from_le_bytes([kind_low, kind_high]) {
            kind::END if code == REPORT => return self.finish(),
            kind::END if code == DROPPED => {
                self.discard();
                return Output::Lost;
            }
            kind::KEY => self.press(code, value),
            kind::RELATIVE => self.slide(code, value),
            kind::ABSOLUTE => self.place(code, value),
            _ => {}
        }
        Output::Nothing
    }

    fn press(&mut self, code: u16, value: i32) {
        // Un altro valore indica la ripetizione, che spetta a chi riceve gli eventi.
        let is_pressed = match value {
            0 => false,
            1 => true,
            _ => return,
        };
        let (known, kind) = if let Some(usage) = keys::usage(code) {
            let code = usage.into();
            let kind = EventKind::Key { code, is_pressed };
            (&mut self.keys[usize::from(usage)], kind)
        } else if let Some(button) = button(code).filter(|_| self.touches.is_none()) {
            let kind = EventKind::Button { button, is_pressed };
            (&mut self.buttons[button as usize], kind)
        } else {
            return;
        };
        if *known != is_pressed {
            *known = is_pressed;
            self.pressed.push(kind);
        }
    }

    fn slide(&mut self, code: u16, value: i32) {
        let [has_fine_x, has_fine_y] = self.has_fine_wheel;
        let (target, value) = match code {
            relative::X => (&mut self.movement[0], value),
            relative::Y => (&mut self.movement[1], value),
            relative::WHEEL_X if !has_fine_x => (&mut self.wheel[0], value.saturating_mul(NOTCH)),
            relative::FINE_WHEEL_X => (&mut self.wheel[0], value),
            // Per Linux il verso positivo mostra ciò che sta in alto.
            relative::WHEEL_Y if !has_fine_y => (&mut self.wheel[1], value.saturating_mul(-NOTCH)),
            relative::FINE_WHEEL_Y => (&mut self.wheel[1], value.saturating_neg()),
            _ => return,
        };
        *target = target.saturating_add(value);
    }

    fn place(&mut self, code: u16, value: i32) {
        if let Some(touches) = &mut self.touches {
            touches.change(code, value);
            return;
        }
        let axis = match code {
            absolute::X => 0,
            absolute::Y => 1,
            _ => return,
        };
        self.has_moved |= self.point[axis] != value;
        self.point[axis] = value;
    }

    /// I cambiamenti raccolti sono avvenuti insieme.
    fn finish(&mut self) -> Output<'_> {
        self.group.count = 0;
        self.group.is_full = self.pressed.is_full;
        if let [x, y] = self.movement
            && (x, y) != (0, 0)
        {
            self.group.push(EventKind::Moved { x, y });
        }
        if let Some([horizontal, vertical]) = self.position
            && self.has_moved
        {
            self.group.push(EventKind::Position {
                x: horizontal.scale(self.point[0]),
                y: vertical.scale(self.point[1]),
            });
        }
        for kind in &self.pressed.kinds[..self.pressed.count] {
            self.group.push(*kind);
        }
        if let [x, y] = self.wheel
            && (x, y) != (0, 0)
        {
            self.group.push(EventKind::Scrolled { x, y });
        }
        if let Some(touches) = &mut self.touches {
            touches.finish(|kind| self.group.push(kind));
        }
        self.discard();
        if self.group.is_full {
            Output::Lost
        } else if self.group.count == 0 {
            Output::Nothing
        } else {
            Output::Events(&self.group.kinds[..self.group.count])
        }
    }
}

#[cfg(test)]
mod tests;
