//! Ingrandimento delle icone del dock vicine al puntatore, vedere la ADR 0254.
//!
//! Dipende solo dal posto del puntatore e dal tempo trascorso: un'immagine in ritardo non cambia il movimento. Il dock
//! non cambia dimensioni, quindi il servizio grafico non ricalcola il suo vetro.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use nova_display_protocol::{EventKind, Phase, Point};
use nova_ui::core::ZoomFrom;
use nova_ui::theme::{DockPlacement, base};

use crate::State;

/// Quanto cresce al massimo un'icona, in parti del suo lato. In un dock laterale il segno di un'applicazione aperta sta
/// tra due icone, e deve restare visibile.
const GROWTH_BOTTOM: f32 = 0.7;
const GROWTH_SIDE: f32 = 0.4;
/// Fin dove crescono le icone vicine, in passi del dock.
const REACH: f32 = 2.5;
/// Valori diversi dell'ingrandimento tra 1 e 2.
const STEPS: f32 = 1024.0;
/// Tra due immagini. Se il servizio grafico non ha finito con le precedenti si attende lui.
const FRAME: Duration = Duration::from_millis(8);

#[derive(Debug, Default)]
pub(crate) struct Zoom {
    /// Posto del puntatore lungo il dock, in punti interi della sua superficie: il mouse di una macchina virtuale
    /// arriva con frazioni che cambiano da una volta all'altra.
    at: f32,
    /// Forza dell'effetto quando è cominciato il movimento, e se cresce.
    before: f32,
    is_inside: bool,
    start: Duration,
    /// Un dito sta usando il dock: non passa sopra alle icone, le copre.
    is_touched: bool,
}

impl Zoom {
    fn duration() -> Duration {
        Duration::from_millis(base::MOTION_BASE.0.into())
    }

    fn turn(&mut self, is_inside: bool, now: Duration) {
        if self.is_inside != is_inside {
            self.before = self.strength(now);
            self.start = now;
            self.is_inside = is_inside;
        }
    }

    /// Da 0, a riposo, a 1.
    fn strength(&self, now: Duration) -> f32 {
        let time = now.saturating_sub(self.start).as_secs_f32();
        let share = base::MOTION_ENTER.progress(time / Self::duration().as_secs_f32());
        let target = f32::from(u8::from(self.is_inside));
        self.before + (target - self.before) * share
    }

    fn is_moving(&self, now: Duration) -> bool {
        self.before != f32::from(u8::from(self.is_inside)) && now < self.start + Self::duration()
    }

    /// Quanto cresce l'icona al centro di un posto del dock, in parti di `growth`.
    fn share(&self, center: f32, pitch: f32, now: Duration) -> f32 {
        let distance = (self.at - center).abs() / (pitch * REACH);
        if distance >= 1.0 {
            return 0.0;
        }
        self.strength(now) * (distance * FRAC_PI_2).cos().powi(2)
    }
}

/// Quanto cresce al massimo un'icona del dock, e da dove.
pub(crate) fn growth(placement: DockPlacement) -> (f32, ZoomFrom) {
    match placement {
        DockPlacement::Bottom => (GROWTH_BOTTOM, ZoomFrom::Bottom),
        DockPlacement::Side => (GROWTH_SIDE, ZoomFrom::Center),
    }
}

impl State {
    /// Le icone crescono al passaggio del puntatore: non se l'utente ha chiesto meno movimento, né mentre modifica il
    /// dock.
    pub(crate) fn zooms(&self) -> bool {
        self.shown.is_some_and(|shown| shown.has_motion()) && !self.is_editing()
    }

    pub(crate) fn is_pointer_in_dock(&self) -> bool {
        self.zoom.is_inside
    }

    /// Il mouse è sul dock, e le icone sono o saranno più grandi.
    pub(crate) fn is_zoomed(&self) -> bool {
        self.zooms() && self.zoom.is_inside
    }

    /// Ingrandimento dell'icona al centro di un posto del dock.
    pub(crate) fn zoom_at(&self, placement: DockPlacement, center: f32, pitch: f32) -> f32 {
        let factor = 1.0 + growth(placement).0 * self.zoom.share(center, pitch, self.now);
        // Lo stesso valore su ogni computer, anche se le funzioni matematiche differiscono nell'ultima cifra.
        (factor * STEPS).round() / STEPS
    }

    /// Un evento del dock.
    pub(crate) fn zoom_event(&mut self, event: EventKind) {
        let Some(placement) = self.shown.map(|shown| shown.placement()) else {
            return;
        };
        let now = self.now;
        match event {
            EventKind::PointerMoved { position, .. } if !self.zoom.is_touched => {
                let length = match placement {
                    DockPlacement::Bottom => position.x,
                    DockPlacement::Side => position.y,
                };
                self.zoom.at = (length as f32 / Point::UNIT as f32).round();
                self.zoom.turn(true, now);
            }
            EventKind::PointerLeft => self.zoom.turn(false, now),
            EventKind::Touch { phase, .. } => {
                self.zoom.is_touched = matches!(phase, Phase::Down | Phase::Moved);
                self.zoom.turn(false, now);
            }
            _ => {}
        }
    }

    /// Quando mostrare la prossima immagine del movimento.
    pub(crate) fn zoom_frame(&self) -> Option<Duration> {
        (self.zooms() && self.zoom.is_moving(self.now)).then(|| self.now + FRAME)
    }

    /// Il dock non è più sullo schermo, e quello nuovo riceverà i propri eventi.
    pub fn forget_zoom(&mut self) {
        self.zoom = Zoom::default();
        self.forget_peek();
    }

    /// Porta il movimento alla fine: serve a chi confronta le immagini.
    pub fn end_zoom(&mut self) {
        self.zoom.before = f32::from(u8::from(self.zoom.is_inside));
    }
}
