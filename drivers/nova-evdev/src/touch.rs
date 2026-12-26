use nova_input::{EventKind, MAX_FINGERS, Phase};

use crate::{Range, absolute};

/// Un dito secondo il dispositivo e secondo chi riceve gli eventi.
#[derive(Clone, Copy, Default)]
struct Finger {
    /// Numero del contatto, se il dito tocca la superficie.
    contact: Option<i32>,
    /// Contatto già comunicato, vero anche per quelli da ignorare.
    known: Option<i32>,
    /// Chi riceve gli eventi non sa di questo contatto.
    is_ignored: bool,
    point: [i32; 2],
    /// Ultima posizione comunicata.
    known_point: [i32; 2],
}

/// Dita di uno schermo tattile.
pub(crate) struct Touches {
    ranges: [Range; 2],
    fingers: [Finger; MAX_FINGERS],
    /// Dito a cui si riferiscono i cambiamenti. Quelli in più si ignorano.
    current: usize,
}

impl Touches {
    pub(crate) fn new(ranges: [Range; 2]) -> Self {
        Self {
            ranges,
            fingers: [Finger::default(); MAX_FINGERS],
            current: 0,
        }
    }

    /// I contatti in corso si ignorano fino alla loro fine.
    pub(crate) fn reset(&mut self) {
        for finger in &mut self.fingers {
            finger.known = finger.contact;
            finger.is_ignored = true;
        }
    }

    pub(crate) fn change(&mut self, code: u16, value: i32) {
        if code == absolute::FINGER {
            self.current = usize::try_from(value).unwrap_or(usize::MAX);
            return;
        }
        let Some(finger) = self.fingers.get_mut(self.current) else {
            return;
        };
        match code {
            absolute::CONTACT => finger.contact = (value >= 0).then_some(value),
            absolute::TOUCH_X => finger.point[0] = value,
            absolute::TOUCH_Y => finger.point[1] = value,
            _ => {}
        }
    }

    /// Comunica le differenze rispetto al gruppo precedente.
    pub(crate) fn finish(&mut self, mut push: impl FnMut(EventKind)) {
        let [horizontal, vertical] = self.ranges;
        for (index, finger) in self.fingers.iter_mut().enumerate() {
            let mut send = |phase, [x, y]: [i32; 2]| {
                push(EventKind::Touch {
                    finger: index as u8,
                    phase,
                    x: horizontal.scale(x),
                    y: vertical.scale(y),
                });
            };
            if finger.known != finger.contact {
                if finger.known.is_some() && !finger.is_ignored {
                    send(Phase::Up, finger.known_point);
                }
                if finger.contact.is_some() {
                    send(Phase::Down, finger.point);
                }
                finger.known = finger.contact;
                finger.is_ignored = false;
            } else if finger.contact.is_some()
                && !finger.is_ignored
                && finger.point != finger.known_point
            {
                send(Phase::Moved, finger.point);
            }
            finger.known_point = finger.point;
        }
    }
}
