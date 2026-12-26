use core::time::Duration;

use nova_display_protocol::{Phase, Point};
use nova_interaction::{
    Interaction, Millis, Operation, Position, Thresholds, TouchEvent, TouchRecognizer,
};

/// Con meno dita il gesto è dell'applicazione.
const SYSTEM_FINGERS: u8 = 3;

/// Gesto in corso sullo schermo tattile.
pub(crate) struct Gesture {
    recognizer: TouchRecognizer,
    thresholds: Thresholds,
    /// Un dito è cambiato dall'ultimo [`Self::frame`].
    is_changed: bool,
    /// Operazione da eseguire se il gesto arriva alla fine.
    claimed: Option<Operation>,
    is_finished: bool,
}

impl Gesture {
    pub(crate) fn new(thresholds: Thresholds) -> Self {
        Self {
            recognizer: TouchRecognizer::new(thresholds),
            thresholds,
            is_changed: false,
            claimed: None,
            is_finished: false,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new(self.thresholds);
    }

    /// Il profilo può essere cambiato.
    pub(crate) fn adapt(&mut self, thresholds: Thresholds) {
        if self.thresholds != thresholds {
            *self = Self::new(thresholds);
        }
    }

    pub(crate) fn is_changed(&self) -> bool {
        self.is_changed
    }

    pub(crate) fn change(
        &mut self,
        finger: u16,
        phase: Phase,
        position: Point,
        time: Duration,
    ) -> Option<Interaction> {
        self.is_changed = true;
        let (finger, now) = (u32::from(finger), millis(time));
        let place = |value: i32| value as f32 / Point::UNIT as f32;
        let position = Position::new(place(position.x), place(position.y));
        let event = match phase {
            Phase::Down => self.recognizer.down(finger, position, now),
            Phase::Moved => {
                self.recognizer.moved(finger, position);
                None
            }
            Phase::Up => self.recognizer.up(finger, now),
            Phase::Cancelled => self.recognizer.cancel(),
        };
        self.follow(event)
    }

    /// Dopo i cambiamenti di uno stesso istante.
    pub(crate) fn frame(&mut self, time: Duration) -> Option<Interaction> {
        self.is_changed = false;
        let event = self.recognizer.frame(millis(time));
        self.follow(event)
    }

    fn follow(&mut self, event: Option<TouchEvent>) -> Option<Interaction> {
        match event? {
            TouchEvent::SwipeStarted {
                fingers, direction, ..
            } if fingers >= SYSTEM_FINGERS => Some(Interaction::Swipe { fingers, direction }),
            TouchEvent::Ended => {
                self.is_finished = true;
                None
            }
            TouchEvent::Cancelled => {
                self.claimed = None;
                None
            }
            _ => None,
        }
    }

    pub(crate) fn claim(&mut self, operation: Operation) {
        self.is_finished = false;
        self.claimed = Some(operation);
    }

    pub(crate) fn take_finished(&mut self) -> Option<Operation> {
        core::mem::take(&mut self.is_finished)
            .then(|| self.claimed.take())
            .flatten()
    }
}

fn millis(time: Duration) -> Millis {
    Millis::try_from(time.as_millis()).unwrap_or(Millis::MAX)
}
