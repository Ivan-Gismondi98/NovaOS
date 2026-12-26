//! Clic, doppio clic, pressione prolungata e trascinamento con un solo puntatore.

use crate::{Button, HOLD_STAGES, Millis, Position, Thresholds};

/// Un tremolio della mano non deve trasformare due clic vicini in clic distinti.
const DOUBLE_CLICK_SLOP: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    /// Il primo clic arriva subito, senza attendere un eventuale secondo.
    Click {
        button: Button,
        count: u8,
        position: Position,
    },
    Hold {
        stage: u8,
        position: Position,
    },
    DragStarted {
        origin: Position,
        position: Position,
    },
    DragMoved(Position),
    DragEnded(Position),
    DragCancelled,
}

/// Pressione in corso, per disegnare l'indicatore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub position: Position,
    /// Grado che si otterrebbe rilasciando ora.
    pub stage: Option<u8>,
    /// Avanzamento verso l'ultimo grado, da 0 a 1.
    pub progress: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Pressed {
        button: Button,
        origin: Position,
        since: Millis,
        stages: [bool; HOLD_STAGES],
    },
    Dragging,
    /// L'azione è già partita o è stata annullata: si attende il rilascio.
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LastClick {
    button: Button,
    count: u8,
    position: Position,
    time: Millis,
}

#[derive(Clone, Copy, Debug)]
pub struct PointerRecognizer {
    thresholds: Thresholds,
    state: State,
    last_click: Option<LastClick>,
}

impl PointerRecognizer {
    pub fn new(thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            state: State::Idle,
            last_click: None,
        }
    }

    /// `stages` indica i gradi che hanno un'operazione sul componente premuto.
    pub fn press(
        &mut self,
        button: Button,
        position: Position,
        now: Millis,
        stages: [bool; HOLD_STAGES],
    ) -> Option<PointerEvent> {
        // Un secondo pulsante durante una pressione la annulla: l'intenzione non è chiara.
        if self.state != State::Idle {
            return self.cancel();
        }
        let stages = if button == Button::Left {
            stages
        } else {
            [false; HOLD_STAGES]
        };
        self.state = State::Pressed {
            button,
            origin: position,
            since: now,
            stages,
        };
        None
    }

    pub fn moved(&mut self, position: Position, now: Millis) -> Option<PointerEvent> {
        // Una soglia scaduta prima del movimento vale anche se nessuno ha chiamato `tick`.
        if let Some(event) = self.tick(now) {
            return Some(event);
        }
        match self.state {
            State::Pressed { button, origin, .. } => {
                let slop = f32::from(self.thresholds.movement);
                if position.distance_squared(origin) <= slop * slop {
                    return None;
                }
                self.last_click = None;
                if button == Button::Left {
                    self.state = State::Dragging;
                    Some(PointerEvent::DragStarted { origin, position })
                } else {
                    self.state = State::Finished;
                    None
                }
            }
            State::Dragging => Some(PointerEvent::DragMoved(position)),
            State::Idle | State::Finished => None,
        }
    }

    pub fn release(
        &mut self,
        button: Button,
        position: Position,
        now: Millis,
    ) -> Option<PointerEvent> {
        if let Some(event) = self.tick(now) {
            self.state = State::Idle;
            return Some(event);
        }
        let state = core::mem::replace(&mut self.state, State::Idle);
        match state {
            State::Pressed {
                button: pressed,
                since,
                stages,
                ..
            } if pressed == button => match self.stage(since, stages, now) {
                Some(stage) => {
                    self.last_click = None;
                    Some(PointerEvent::Hold { stage, position })
                }
                None => Some(self.click(button, position, now)),
            },
            State::Dragging => Some(PointerEvent::DragEnded(position)),
            _ => None,
        }
    }

    /// Esc, perdita del dispositivo o un secondo dito: nessuna azione deve partire.
    pub fn cancel(&mut self) -> Option<PointerEvent> {
        self.last_click = None;
        let state = core::mem::replace(&mut self.state, State::Idle);
        if state != State::Idle {
            self.state = State::Finished;
        }
        (state == State::Dragging).then_some(PointerEvent::DragCancelled)
    }

    /// Riporta allo stato iniziale quando non resta alcun pulsante premuto.
    pub fn reset(&mut self) {
        self.state = State::Idle;
        self.last_click = None;
    }

    /// Istante in cui chiamare [`Self::tick`], se serve.
    pub fn deadline(&self) -> Option<Millis> {
        let State::Pressed { since, stages, .. } = self.state else {
            return None;
        };
        let last = stages.iter().rposition(|active| *active)?;
        Some(since + Millis::from(self.thresholds.hold[last]))
    }

    /// L'ultimo grado configurato parte da solo: attendere oltre non cambierebbe nulla.
    pub fn tick(&mut self, now: Millis) -> Option<PointerEvent> {
        let State::Pressed {
            origin,
            since,
            stages,
            ..
        } = self.state
        else {
            return None;
        };
        if now < self.deadline()? {
            return None;
        }
        let stage = self.stage(since, stages, now)?;
        self.state = State::Finished;
        self.last_click = None;
        Some(PointerEvent::Hold {
            stage,
            position: origin,
        })
    }

    pub fn hold(&self, now: Millis) -> Option<Hold> {
        let State::Pressed {
            origin,
            since,
            stages,
            ..
        } = self.state
        else {
            return None;
        };
        let total = self.deadline()?.saturating_sub(since).max(1);
        let elapsed = now.saturating_sub(since).min(total);
        Some(Hold {
            position: origin,
            stage: self.stage(since, stages, now),
            progress: elapsed as f32 / total as f32,
        })
    }

    fn stage(&self, since: Millis, stages: [bool; HOLD_STAGES], now: Millis) -> Option<u8> {
        let elapsed = now.saturating_sub(since);
        let reached = self.thresholds.hold;
        (1..)
            .zip(stages.into_iter().zip(reached))
            .filter(|(_, (active, limit))| *active && elapsed >= Millis::from(*limit))
            .map(|(stage, _)| stage)
            .last()
    }

    fn click(&mut self, button: Button, position: Position, now: Millis) -> PointerEvent {
        let slop = f32::from(self.thresholds.movement) * DOUBLE_CLICK_SLOP;
        let count = match self.last_click {
            Some(last)
                if last.button == button
                    && now.saturating_sub(last.time)
                        <= Millis::from(self.thresholds.double_click)
                    && last.position.distance_squared(position) <= slop * slop =>
            {
                // Dopo il terzo si ricomincia, altrimenti clic rapidi continui non
                // produrrebbero più nulla.
                last.count % 3 + 1
            }
            _ => 1,
        };
        self.last_click = Some(LastClick {
            button,
            count,
            position,
            time: now,
        });
        PointerEvent::Click {
            button,
            count,
            position,
        }
    }
}
