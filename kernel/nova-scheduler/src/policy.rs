//! Profilo di sistema: quanto spazio ha il lavoro in secondo piano, che comprende le classi
//! [`Class::Background`](crate::Class::Background) e [`Class::Idle`](crate::Class::Idle).

use crate::WINDOW;

/// Un turno più breve costerebbe più del lavoro svolto.
const MIN_TURN: u64 = 100_000;

/// Regole che un profilo può cambiare. Le classi prioritarie e quella interattiva non cambiano mai, e nessuna classe
/// può restare senza tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Quante volte meno tempo di un thread interattivo riceve uno di classe Background, se il processore è conteso.
    background_divisor: u64,
    /// Lo stesso per la classe Idle.
    idle_divisor: u64,
    /// Nanosecondi di ogni [`WINDOW`], per ciascun processore, che il lavoro in secondo piano può usare in tutto, anche se
    /// nessun altro ne ha bisogno. Il resto del tempo il processore può riposare.
    background_limit: Option<u64>,
}

impl Policy {
    pub const BALANCED: Self = Self {
        background_divisor: 8,
        idle_divisor: 64,
        background_limit: None,
    };
    /// Il secondo piano cede quasi tutto alle applicazioni in uso.
    pub const PERFORMANCE: Self = Self {
        background_divisor: 32,
        idle_divisor: 256,
        background_limit: None,
    };
    /// Il secondo piano usa al massimo un quarto dei processori.
    pub const EFFICIENCY: Self = Self {
        background_limit: Some(WINDOW / 4),
        ..Self::BALANCED
    };

    pub(crate) fn background_divisor(&self) -> u64 {
        self.background_divisor
    }

    pub(crate) fn idle_divisor(&self) -> u64 {
        self.idle_divisor
    }
}

/// Tempo usato dal lavoro in secondo piano, su tutti i processori.
pub(crate) struct Throttle {
    /// Tempo concesso in ogni finestra. `None` se il profilo non lo limita.
    limit: Option<u64>,
    /// Ciò che supera il limite si sconta nelle finestre successive.
    used: u64,
    window_end: u64,
}

impl Throttle {
    pub(crate) const fn new() -> Self {
        Self {
            limit: None,
            used: 0,
            window_end: 0,
        }
    }

    pub(crate) fn set(&mut self, policy: &Policy, processors: u64) {
        self.limit = policy
            .background_limit
            .map(|limit| limit * processors.max(1));
        if self.limit.is_none() {
            self.used = 0;
        }
    }

    pub(crate) fn charge(&mut self, elapsed: u64) {
        if self.limit.is_some() {
            self.used += elapsed;
        }
    }

    pub(crate) fn is_exhausted(&self) -> bool {
        self.limit.is_some_and(|limit| self.used >= limit)
    }

    /// Tempo che resta prima del limite, senza scendere sotto il turno minimo.
    pub(crate) fn available(&self) -> u64 {
        self.limit.map_or(u64::MAX, |limit| {
            limit.saturating_sub(self.used).max(MIN_TURN)
        })
    }

    /// Passa alla finestra che contiene `now`. Vero se il lavoro in secondo piano era fermo e ora può riprendere.
    pub(crate) fn update(&mut self, now: u64) -> bool {
        if now < self.window_end {
            return false;
        }
        let was_exhausted = self.is_exhausted();
        let windows = (now - self.window_end) / WINDOW + 1;
        self.window_end += windows * WINDOW;
        let restored = self.limit.map(|limit| limit.saturating_mul(windows));
        self.used = restored.map_or(0, |time| self.used.saturating_sub(time));
        was_exhausted && !self.is_exhausted()
    }

    /// Fine della finestra, se il lavoro in secondo piano la attende.
    pub(crate) fn next_window(&self) -> Option<u64> {
        self.is_exhausted().then_some(self.window_end)
    }
}
