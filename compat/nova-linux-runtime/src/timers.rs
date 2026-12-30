//! Sveglie di `timerfd_create`: un file che si può leggere quando il tempo è passato.

use core::cell::Cell;
use core::time::Duration;

use nova_linux_abi::Errno;

use crate::files::INPUT;

pub(crate) struct Timer {
    /// Orologio delle scadenze indicate come un'ora.
    pub(crate) clock: u64,
    /// Prossima scadenza e intervallo dopo il quale si ripete.
    next: Cell<Option<(Duration, Option<Duration>)>>,
}

impl Timer {
    pub(crate) fn new(clock: u64) -> Self {
        Self {
            clock,
            next: Cell::new(None),
        }
    }

    /// Quando scatta, se è attiva.
    pub(crate) fn next(&self) -> Option<Duration> {
        self.next.get().map(|(next, _)| next)
    }

    /// Quanto manca, zero se è spenta, e l'intervallo.
    pub(crate) fn rest(&self) -> [Duration; 2] {
        let Some((next, interval)) = self.next.get() else {
            return [Duration::ZERO; 2];
        };
        // Zero direbbe che è spenta.
        let rest = next.saturating_sub(nova_rt::now());
        [
            rest.max(Duration::from_nanos(1)),
            interval.unwrap_or_default(),
        ]
    }

    pub(crate) fn set(&self, next: Option<Duration>, interval: Duration) {
        let interval = (!interval.is_zero()).then_some(interval);
        self.next.set(next.map(|next| (next, interval)));
    }

    pub(crate) fn events(&self) -> u16 {
        match self.next() {
            Some(next) if nova_rt::now() >= next => INPUT,
            _ => 0,
        }
    }

    /// Quante volte è scattata dall'ultima lettura.
    pub(crate) fn read(&self, target: &mut [u8]) -> Result<usize, Errno> {
        let target = target.first_chunk_mut::<8>().ok_or(Errno::Invalid)?;
        let (next, interval) = self.next.get().ok_or(Errno::TryAgain)?;
        let late = nova_rt::now().checked_sub(next).ok_or(Errno::TryAgain)?;
        let count = match interval {
            None => {
                self.next.set(None);
                1
            }
            Some(interval) => {
                let count = late.as_nanos() / interval.as_nanos() + 1;
                let count = u64::try_from(count).unwrap_or(u64::MAX);
                let passed = u128::from(count) * interval.as_nanos();
                let passed = Duration::from_nanos(u64::try_from(passed).unwrap_or(u64::MAX));
                let next = next.checked_add(passed);
                self.next.set(next.map(|next| (next, Some(interval))));
                count
            }
        };
        *target = count.to_le_bytes();
        Ok(8)
    }
}
