//! Tocchi, swipe, pinch e rotazione con più dita.
//!
//! Con un dito solo serve [`crate::PointerRecognizer`]: chi riceve i contatti lo annulla
//! all'arrivo del secondo.

use crate::{Direction, Millis, Position, Thresholds};

/// Contatti seguiti insieme; quelli in più annullano il gesto.
const MAX_CONTACTS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TouchEvent {
    Tap {
        fingers: u8,
        position: Position,
    },
    SwipeStarted {
        fingers: u8,
        direction: Direction,
        /// Distanza dal punto iniziale.
        offset: Position,
    },
    SwipeMoved(Position),
    PinchStarted {
        fingers: u8,
        scale: f32,
    },
    PinchMoved(f32),
    /// Gradi in senso orario.
    RotateStarted(f32),
    RotateMoved(f32),
    /// Il gesto è concluso: solo ora parte un'operazione che avviene una volta sola.
    Ended,
    /// Il gesto è stato annullato: chi lo seguiva deve tornare allo stato iniziale.
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Contact {
    id: u32,
    start: Position,
    position: Position,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// Il gesto non è ancora riconoscibile.
    Undecided,
    Swipe(Direction),
    Pinch,
    Rotate,
    /// Si attende che tutte le dita si sollevino.
    Finished,
}

#[derive(Clone, Copy, Debug)]
pub struct TouchRecognizer {
    thresholds: Thresholds,
    contacts: [Option<Contact>; MAX_CONTACTS],
    phase: Phase,
    /// Numero massimo di dita appoggiate insieme.
    fingers: u8,
    first_contact: Millis,
    last_contact: Millis,
    /// Almeno un dito si è già sollevato.
    lifting: bool,
    rotation: f32,
}

impl TouchRecognizer {
    pub fn new(thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            contacts: [None; MAX_CONTACTS],
            phase: Phase::Undecided,
            fingers: 0,
            first_contact: 0,
            last_contact: 0,
            lifting: false,
            rotation: 0.0,
        }
    }

    pub fn down(&mut self, id: u32, position: Position, now: Millis) -> Option<TouchEvent> {
        if self.active().next().is_none() {
            *self = Self {
                first_contact: now,
                ..Self::new(self.thresholds)
            };
        }
        if self.phase != Phase::Undecided {
            // Un gesto iniziato non cambia numero di dita: quelle nuove si ignorano.
            return None;
        }
        if self.lifting {
            self.phase = Phase::Finished;
            return None;
        }
        let Some(free) = self.contacts.iter_mut().find(|slot| slot.is_none()) else {
            // Probabilmente è il palmo della mano.
            return self.cancel();
        };
        *free = Some(Contact {
            id,
            start: position,
            position,
        });
        self.fingers += 1;
        self.last_contact = now;
        self.rotation = 0.0;
        // Il dito nuovo sposta il centro: le distanze ripartono da qui.
        for contact in self.contacts.iter_mut().flatten() {
            contact.start = contact.position;
        }
        None
    }

    /// Aggiorna un dito. Il gesto si valuta in [`Self::frame`], quando si conoscono tutti:
    /// a metà di un aggiornamento uno swipe sembrerebbe un pinch.
    pub fn moved(&mut self, id: u32, position: Position) {
        let before = self.pair();
        let mut contacts = self.contacts.iter_mut().flatten();
        let Some(contact) = contacts.find(|contact| contact.id == id) else {
            return;
        };
        contact.position = position;
        if let (Some(before), Some(after)) = (before, self.pair()) {
            self.rotation += turn(before, after);
        }
    }

    /// Da chiamare dopo gli spostamenti di uno stesso istante.
    pub fn frame(&mut self, now: Millis) -> Option<TouchEvent> {
        match self.phase {
            Phase::Undecided => self.decide(now),
            Phase::Swipe(_) => Some(TouchEvent::SwipeMoved(self.offset())),
            Phase::Pinch => Some(TouchEvent::PinchMoved(self.scale())),
            Phase::Rotate => Some(TouchEvent::RotateMoved(self.rotation)),
            Phase::Finished => None,
        }
    }

    pub fn up(&mut self, id: u32, now: Millis) -> Option<TouchEvent> {
        let index = self
            .contacts
            .iter()
            .position(|slot| slot.is_some_and(|contact| contact.id == id))?;
        // Il gesto termina al primo dito sollevato, quando le distanze sono ancora complete.
        let event = match self.phase {
            Phase::Swipe(direction) => Some(if self.is_beyond(direction) {
                TouchEvent::Ended
            } else {
                TouchEvent::Cancelled
            }),
            Phase::Pinch | Phase::Rotate => Some(TouchEvent::Ended),
            Phase::Undecided | Phase::Finished => None,
        };
        let position = self.center();
        self.contacts[index] = None;
        self.lifting = true;
        if event.is_some() {
            self.phase = Phase::Finished;
            return event;
        }
        let duration = now.saturating_sub(self.first_contact);
        (self.phase == Phase::Undecided
            && self.active().next().is_none()
            && self.fingers >= 2
            && duration <= Millis::from(self.thresholds.tap))
        .then_some(TouchEvent::Tap {
            fingers: self.fingers,
            position,
        })
    }

    pub fn cancel(&mut self) -> Option<TouchEvent> {
        let running = !matches!(self.phase, Phase::Undecided | Phase::Finished);
        self.phase = Phase::Finished;
        running.then_some(TouchEvent::Cancelled)
    }

    /// Il dispositivo è stato scollegato: nessun contatto riceverà un rilascio.
    pub fn reset(&mut self) -> Option<TouchEvent> {
        let event = self.cancel();
        *self = Self::new(self.thresholds);
        event
    }

    fn decide(&mut self, now: Millis) -> Option<TouchEvent> {
        // Le dita non si appoggiano nello stesso istante: prima si fissa il loro numero.
        let settled = now.saturating_sub(self.last_contact) >= Millis::from(self.thresholds.settle);
        if self.fingers < 2 || self.lifting || !settled {
            return None;
        }
        // Ogni misura è una frazione della propria soglia: vince la più avanzata.
        let offset = self.offset();
        let scale = self.scale();
        let swipe = offset.x.abs().max(offset.y.abs()) / f32::from(self.thresholds.swipe);
        let change = if scale >= 1.0 {
            scale - 1.0
        } else {
            1.0 / scale - 1.0
        };
        let pinch = change * 100.0 / f32::from(self.thresholds.pinch);
        let rotate = self.rotation.abs() / f32::from(self.thresholds.rotation);
        if swipe.max(pinch).max(rotate) < 1.0 {
            return None;
        }
        if swipe >= pinch && swipe >= rotate {
            let direction = direction_of(offset);
            self.phase = Phase::Swipe(direction);
            Some(TouchEvent::SwipeStarted {
                fingers: self.fingers,
                direction,
                offset,
            })
        } else if pinch >= rotate {
            self.phase = Phase::Pinch;
            Some(TouchEvent::PinchStarted {
                fingers: self.fingers,
                scale,
            })
        } else {
            self.phase = Phase::Rotate;
            Some(TouchEvent::RotateStarted(self.rotation))
        }
    }

    fn active(&self) -> impl Iterator<Item = Contact> + '_ {
        self.contacts.iter().flatten().copied()
    }

    /// La rotazione si misura solo con due dita.
    fn pair(&self) -> Option<Position> {
        let mut contacts = self.active();
        let (first, second) = (contacts.next()?, contacts.next()?);
        contacts
            .next()
            .is_none()
            .then(|| second.position.minus(first.position))
    }

    fn is_beyond(&self, direction: Direction) -> bool {
        let offset = self.offset();
        let distance = match direction {
            Direction::Up => -offset.y,
            Direction::Down => offset.y,
            Direction::Left => -offset.x,
            Direction::Right => offset.x,
        };
        distance >= f32::from(self.thresholds.swipe)
    }

    fn offset(&self) -> Position {
        self.center()
            .minus(mean(self.active().map(|contact| contact.start)))
    }

    fn center(&self) -> Position {
        mean(self.active().map(|contact| contact.position))
    }

    fn scale(&self) -> f32 {
        let spread = |position: fn(Contact) -> Position| {
            let center = mean(self.active().map(position));
            self.active()
                .map(|contact| position(contact).distance_squared(center))
                .sum::<f32>()
        };
        let start = spread(|contact| contact.start);
        let now = spread(|contact| contact.position);
        // Dita quasi sovrapposte non danno una misura affidabile.
        if start < 1.0 || now < 1.0 {
            return 1.0;
        }
        square_root(now / start)
    }
}

fn mean(positions: impl Iterator<Item = Position>) -> Position {
    let mut sum = Position::default();
    let mut count = 0.0_f32;
    for position in positions {
        sum.x += position.x;
        sum.y += position.y;
        count += 1.0;
    }
    let count = count.max(1.0);
    Position::new(sum.x / count, sum.y / count)
}

fn direction_of(offset: Position) -> Direction {
    if offset.x.abs() > offset.y.abs() {
        if offset.x > 0.0 {
            Direction::Right
        } else {
            Direction::Left
        }
    } else if offset.y > 0.0 {
        Direction::Down
    } else {
        Direction::Up
    }
}

/// Gradi fra due vettori successivi. Fra un evento e l'altro l'angolo è piccolo, quindi
/// bastano due termini della serie dell'arcoseno.
fn turn(before: Position, after: Position) -> f32 {
    let length = square_root(
        (before.x * before.x + before.y * before.y) * (after.x * after.x + after.y * after.y),
    );
    if length < 1.0 {
        return 0.0;
    }
    let sine = (before.x * after.y - before.y * after.x) / length;
    (sine + sine * sine * sine / 6.0).to_degrees()
}

/// Metodo di Newton: `core` non offre la radice quadrata in Rust stabile.
fn square_root(value: f32) -> f32 {
    if value <= 0.0 {
        return 0.0;
    }
    let mut root = f32::from_bits((value.to_bits() >> 1) + 0x1fc0_0000);
    for _ in 0..3 {
        root = (root + value / root) / 2.0;
    }
    root
}
