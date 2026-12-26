//! Regole delle password di `RustyVault`: a quale sito appartengono, come se ne crea una, quando avvisare e
//! quando chiudere tutto.
//!
//! Qui non si cifra e non si conserva nulla.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod generator;
mod origin;
mod warnings;

use core::time::Duration;

pub use generator::{MAX_LENGTH, MIN_LENGTH, Rules, generate};
pub use origin::Origin;
pub use warnings::{Warning, check, reused};

/// Tempo senza utilizzo dopo cui serve di nuovo la password principale (specifica, cap. 23).
pub const LOCK_AFTER: Duration = Duration::from_secs(5 * 60);

/// Blocco automatico. Gli istanti sono il tempo dall'avvio, che nessuno può cambiare.
#[derive(Debug)]
pub struct Lock {
    /// Ultimo utilizzo, se è aperto.
    used: Option<Duration>,
}

impl Lock {
    #[must_use]
    pub fn closed() -> Self {
        Self { used: None }
    }

    /// Dopo una password principale corretta.
    pub fn open(&mut self, now: Duration) {
        self.used = Some(now);
    }

    pub fn close(&mut self) {
        self.used = None;
    }

    /// Registra un utilizzo chiesto dall'utente. Falso se è chiuso, o se nel frattempo il tempo è scaduto.
    pub fn touch(&mut self, now: Duration) -> bool {
        self.used = self.remaining(now).map(|_| now);
        self.used.is_some()
    }

    /// Quanto manca alla chiusura. `None` se è chiuso.
    #[must_use]
    pub fn remaining(&self, now: Duration) -> Option<Duration> {
        let idle = now.saturating_sub(self.used?);
        LOCK_AFTER.checked_sub(idle).filter(|left| !left.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_closes_after_five_minutes() {
        let at = Duration::from_secs;
        let mut lock = Lock::closed();
        assert!(!lock.touch(at(0)));
        lock.open(at(10));
        assert_eq!(lock.remaining(at(70)), Some(at(240)));
        assert!(lock.touch(at(309)));
        assert!(lock.touch(at(608)));
        // Allo scadere si chiude, e un utilizzo successivo non lo riapre.
        assert_eq!(lock.remaining(at(908)), None);
        assert!(!lock.touch(at(908)));
        assert!(!lock.touch(at(609)));
        lock.open(at(1000));
        lock.close();
        assert_eq!(lock.remaining(at(1000)), None);
    }
}
