use core::time::Duration;

/// Un cambiamento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Istante misurato dall'orologio monotono del sistema.
    pub time: Duration,
    /// Gli eventi avvenuti insieme arrivano di seguito, e solo l'ultimo ha questo valore.
    pub is_last: bool,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// Il client ha letto troppo tardi e alcuni eventi mancano. Tasti e pulsanti vanno considerati
    /// rilasciati e le dita alzate; la prossima pressione arriva comunque.
    Lost,
    /// Tasto fisico, con il codice della pagina 7 delle tabelle USB HID.
    Key {
        code: u16,
        is_pressed: bool,
    },
    Button {
        button: Button,
        is_pressed: bool,
    },
    /// Il dispositivo si è mosso, verso destra e verso il basso, in unità proprie.
    Moved {
        x: i32,
        y: i32,
    },
    /// Posizione sull'intera superficie, da zero a [`crate::MAX_POSITION`].
    Position {
        x: u16,
        y: u16,
    },
    /// Rotellina, in parti di [`crate::NOTCH`]. Valori positivi mostrano ciò che sta a destra e in basso.
    Scrolled {
        x: i32,
        y: i32,
    },
    /// Un dito, nella posizione indicata come in [`Self::Position`].
    Touch {
        /// Inferiore a [`crate::MAX_FINGERS`]. Torna libero dopo [`Phase::Up`].
        finger: u8,
        phase: Phase,
        x: u16,
        y: u16,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl Button {
    pub const ALL: [Self; 5] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Moved,
    Up,
}

impl Phase {
    pub const ALL: [Self; 3] = [Self::Down, Self::Moved, Self::Up];
}

impl Event {
    /// Byte di un evento: istante, tipo, ultimo, due valori brevi e due lunghi.
    pub const LENGTH: usize = 24;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let position = |value: u16| i32::from(value);
        let (kind, first, second, x, y) = match self.kind {
            EventKind::Lost => (0, 0, 0, 0, 0),
            EventKind::Key { code, is_pressed } => (1, code, is_pressed.into(), 0, 0),
            EventKind::Button { button, is_pressed } => (2, button as u16, is_pressed.into(), 0, 0),
            EventKind::Moved { x, y } => (3, 0, 0, x, y),
            EventKind::Position { x, y } => (4, 0, 0, position(x), position(y)),
            EventKind::Scrolled { x, y } => (5, 0, 0, x, y),
            EventKind::Touch {
                finger,
                phase,
                x,
                y,
            } => (6, finger.into(), phase as u16, position(x), position(y)),
        };
        let mut data = [0; Self::LENGTH];
        // Bastano per 584 anni.
        data[..8].copy_from_slice(&(self.time.as_nanos() as u64).to_le_bytes());
        data[8] = kind;
        data[9] = self.is_last.into();
        data[10..12].copy_from_slice(&first.to_le_bytes());
        data[12..14].copy_from_slice(&second.to_le_bytes());
        data[16..20].copy_from_slice(&x.to_le_bytes());
        data[20..].copy_from_slice(&y.to_le_bytes());
        data
    }

    /// Rifiuta ogni valore che non conosce.
    #[must_use]
    pub fn decode(data: &[u8; Self::LENGTH]) -> Option<Self> {
        let short = |start: usize| u16::from_le_bytes([data[start], data[start + 1]]);
        let long =
            |start: usize| i32::from_le_bytes(*data[start..].first_chunk().unwrap_or(&[0; 4]));
        let flag = |value: u16| (value < 2).then_some(value == 1);
        let (first, second, x, y) = (short(10), short(12), long(16), long(20));
        let position = |value: i32| u16::try_from(value).ok();
        let kind = match data[8] {
            0 => EventKind::Lost,
            1 => EventKind::Key {
                code: first,
                is_pressed: flag(second)?,
            },
            2 => EventKind::Button {
                button: *Button::ALL.get(usize::from(first))?,
                is_pressed: flag(second)?,
            },
            3 => EventKind::Moved { x, y },
            4 => EventKind::Position {
                x: position(x)?,
                y: position(y)?,
            },
            5 => EventKind::Scrolled { x, y },
            6 => EventKind::Touch {
                finger: u8::try_from(first)
                    .ok()
                    .filter(|finger| usize::from(*finger) < crate::MAX_FINGERS)?,
                phase: *Phase::ALL.get(usize::from(second))?,
                x: position(x)?,
                y: position(y)?,
            },
            _ => return None,
        };
        let time = u64::from_le_bytes(*data.first_chunk()?);
        let event = Self {
            time: Duration::from_nanos(time),
            is_last: flag(data[9].into())?,
            kind,
        };
        // Ogni byte ha un solo significato, compresi quelli che il tipo non usa.
        (event.encode() == *data).then_some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_survive_the_round_trip() {
        let kinds = [
            EventKind::Lost,
            EventKind::Key {
                code: 0xe7,
                is_pressed: true,
            },
            EventKind::Button {
                button: Button::Forward,
                is_pressed: false,
            },
            EventKind::Moved {
                x: i32::MIN,
                y: i32::MAX,
            },
            EventKind::Position { x: 0, y: u16::MAX },
            EventKind::Scrolled { x: -120, y: 15 },
            EventKind::Touch {
                finger: 15,
                phase: Phase::Up,
                x: 1,
                y: 65_000,
            },
        ];
        for (kind, is_last) in kinds.into_iter().zip([true, false].into_iter().cycle()) {
            let event = Event {
                time: Duration::from_nanos(123_456_789_012),
                is_last,
                kind,
            };
            let data = event.encode();
            assert_eq!(Event::decode(&data), Some(event));
            // Valori inutilizzati, tipi e parti impossibili.
            for (index, value) in [(8, 7), (9, 2), (12, 9), (14, 1), (15, 1)] {
                let mut data = data;
                data[index] = value;
                assert_eq!(Event::decode(&data), None, "{kind:?} {index}");
            }
        }
        let touch = Event {
            time: Duration::ZERO,
            is_last: true,
            kind: kinds[6],
        };
        for (index, value) in [(10, 16), (18, 1), (23, 0x80)] {
            let mut data = touch.encode();
            data[index] = value;
            assert_eq!(Event::decode(&data), None);
        }
    }
}
