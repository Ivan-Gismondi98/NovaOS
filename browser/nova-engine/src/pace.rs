//! Quanto sono fluidi i film: una riga ogni tanto nel registro, senza dire quali siano.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Ogni quanto scrivere, mentre un film va.
const EVERY: Duration = Duration::from_secs(20);

/// Immagini di film consegnate alla pagina.
static SHOWN: AtomicU32 = AtomicU32::new(0);

pub(crate) fn picture() {
    SHOWN.fetch_add(1, Ordering::Relaxed);
}

/// I tempi delle immagini della pagina.
#[derive(Default)]
struct Times {
    pages: u32,
    painting: Duration,
    copying: Duration,
    /// Dalla consegna di un'immagine a quando il browser la riceve.
    waiting: Duration,
    longest: Duration,
}

pub(crate) struct Pace {
    since: Cell<Instant>,
    /// Quando è stata consegnata l'ultima immagine.
    given: Cell<Option<Instant>>,
    times: RefCell<Times>,
}

impl Pace {
    pub(crate) fn new() -> Self {
        Self {
            since: Cell::new(Instant::now()),
            given: Cell::new(None),
            times: RefCell::default(),
        }
    }

    /// La pagina è stata disegnata e copiata da `begin`.
    pub(crate) fn drawn(&self, begin: Instant, painted: Instant) {
        let now = Instant::now();
        let mut times = self.times.borrow_mut();
        if let Some(given) = self.given.replace(Some(now)) {
            times.longest = times.longest.max(now - given);
        }
        times.pages += 1;
        times.painting += painted - begin;
        times.copying += now - painted;
    }

    pub(crate) fn taken(&self) {
        if let Some(given) = self.given.get() {
            self.times.borrow_mut().waiting += given.elapsed();
        }
        let length = self.since.get().elapsed();
        if length < EVERY {
            return;
        }
        self.since.set(Instant::now());
        let times = self.times.take();
        let shown = SHOWN.swap(0, Ordering::Relaxed);
        if shown > 0 {
            eprintln!("{}", line(length, shown, &times));
        }
    }
}

fn line(length: Duration, shown: u32, times: &Times) -> String {
    let each = |count: u32| f64::from(count) / length.as_secs_f64();
    let part = |time: Duration| time.as_secs_f64() * 1000.0 / f64::from(times.pages.max(1));
    format!(
        "Film: {:.1} immagini al secondo, pagina {:.1}; ms per pagina: disegno {:.1}, copia {:.1}, finestra {:.1}; \
         attesa più lunga {} ms",
        each(shown),
        each(times.pages),
        part(times.painting),
        part(times.copying),
        part(times.waiting),
        times.longest.as_millis()
    )
}
