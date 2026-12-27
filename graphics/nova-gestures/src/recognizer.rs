use core::time::Duration;

use nova_display_protocol::{Phase, Point};
use nova_interaction::{
    Assistance, Engine, Interaction, Millis, Operation, Position, Preset, Problem, Target,
    TouchEvent, TouchRecognizer,
};

use crate::{Frame, Outcome, Request};

/// Con meno dita il gesto è dell'applicazione.
const SYSTEM_FINGERS: u8 = 3;

/// Riconosce i gesti che il profilo assegna al sistema.
pub struct Gestures {
    engine: Engine,
    recognizer: TouchRecognizer,
    /// Operazione da eseguire se il gesto arriva alla fine.
    claimed: Option<Operation>,
}

impl Gestures {
    /// Con il profilo Standard.
    pub fn new() -> Result<Self, Problem> {
        let engine = Engine::new(Preset::Standard.profile(), Assistance::default())?;
        Ok(Self {
            recognizer: TouchRecognizer::new(engine.thresholds()),
            engine,
            claimed: None,
        })
    }

    pub fn handle(&mut self, request: &Request) -> Outcome {
        match request {
            Request::Frame(frame) => return self.frame(frame),
            Request::Reset => self.reset(),
            Request::Restore => {
                // Il profilo Standard è sempre valido: in caso contrario resta quello in uso.
                if let Ok(gestures) = Self::new() {
                    *self = gestures;
                }
            }
        }
        Outcome::default()
    }

    fn reset(&mut self) {
        self.recognizer = TouchRecognizer::new(self.engine.thresholds());
        self.claimed = None;
    }

    fn frame(&mut self, frame: &Frame) -> Outcome {
        let now = millis(frame.time);
        let mut outcome = Outcome::default();
        for change in &frame.changes {
            let finger = u32::from(change.finger);
            let place = |value: i32| value as f32 / Point::UNIT as f32;
            let position = Position::new(place(change.position.x), place(change.position.y));
            let event = match change.phase {
                Phase::Down => self.recognizer.down(finger, position, now),
                Phase::Moved => {
                    self.recognizer.moved(finger, position);
                    None
                }
                Phase::Up => self.recognizer.up(finger, now),
                Phase::Cancelled => self.recognizer.cancel(),
            };
            self.follow(event, &mut outcome);
        }
        let event = self.recognizer.frame(now);
        self.follow(event, &mut outcome);
        outcome
    }

    /// Un gesto con tre o più dita appartiene al sistema, se il profilo gli assegna un'operazione.
    fn follow(&mut self, event: Option<TouchEvent>, outcome: &mut Outcome) {
        match event {
            Some(TouchEvent::SwipeStarted {
                fingers, direction, ..
            }) if fingers >= SYSTEM_FINGERS => {
                let interaction = Interaction::Swipe { fingers, direction };
                if let Some(resolution) = self.engine.resolve(Target::default(), interaction) {
                    self.claimed = Some(resolution.operation);
                    outcome.is_claimed = true;
                }
            }
            // L'operazione parte solo quando il gesto si conclude.
            Some(TouchEvent::Ended) => outcome.finished = self.claimed.take(),
            Some(TouchEvent::Cancelled) => self.claimed = None,
            _ => {}
        }
    }
}

fn millis(time: Duration) -> Millis {
    Millis::try_from(time.as_millis()).unwrap_or(Millis::MAX)
}
