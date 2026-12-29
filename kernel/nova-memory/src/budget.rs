//! Pagine che un processo può usare.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::FrameAllocator;

/// Segnala, insieme al numero delle pagine in uso, che il processo è terminato.
const CLOSED: usize = 1 << (usize::BITS - 1);

/// Nessun limite proprio: valgono solo quelli di chi ha avviato il processo.
const UNLIMITED: usize = CLOSED - 1;

/// Vero quando almeno un [`Budget`] è uscito dai limiti di [`Budget::watch`]. Chi conta le pagine può tenere dei
/// blocchi: qui lascia solo un segno, e chi avvisa il processo lo fa più tardi.
pub static CROSSED: AtomicBool = AtomicBool::new(false);

/// Limite di pagine di un processo. Le pagine concesse a un altro processo restano sottratte finché
/// questo non termina; dopo, solo quelle ancora in uso, per esempio da un suo discendente o da chi
/// ha ricevuto la sua memoria condivisa.
///
/// Con [`Self::share`] invece non si sottrae nulla in anticipo: ogni pagina usata conta anche per chi lo ha
/// avviato, tranne una piccola parte del suo limite, che resta soltanto a lui: chi avvia le applicazioni deve
/// poterle gestire anche quando hanno finito la memoria.
#[derive(Debug)]
pub struct Budget {
    parent: Option<Arc<Self>>,
    /// Le pagine sono già state sottratte a `parent`.
    is_reserved: bool,
    limit: usize,
    used: AtomicUsize,
    watch: Watch,
}

/// Pagine in uso oltre le quali avvisare, una volta sola.
#[derive(Debug)]
struct Watch {
    low: AtomicUsize,
    high: AtomicUsize,
    is_armed: AtomicBool,
    is_crossed: AtomicBool,
}

/// Pagine che chi condivide le proprie tiene per sé, al massimo.
const MAX_MARGIN: usize = 1024;

impl Budget {
    #[must_use]
    pub fn new(limit: usize) -> Arc<Self> {
        Self::with_parent(None, true, limit)
    }

    fn with_parent(parent: Option<Arc<Self>>, is_reserved: bool, limit: usize) -> Arc<Self> {
        Arc::new(Self {
            parent,
            is_reserved,
            limit: limit.min(UNLIMITED),
            used: AtomicUsize::new(0),
            watch: Watch {
                low: AtomicUsize::new(0),
                high: AtomicUsize::new(usize::MAX),
                is_armed: AtomicBool::new(false),
                is_crossed: AtomicBool::new(false),
            },
        })
    }

    /// Cede una parte delle pagine a un nuovo processo.
    #[must_use]
    pub fn split(self: &Arc<Self>, limit: usize) -> Option<Arc<Self>> {
        self.take(limit)
            .then(|| Self::with_parent(Some(Arc::clone(self)), true, limit))
    }

    /// Permette a un nuovo processo di usare fino a `limit` pagine, insieme a questo.
    #[must_use]
    pub fn share(self: &Arc<Self>, limit: usize) -> Arc<Self> {
        Self::with_parent(Some(Arc::clone(self)), false, limit)
    }

    /// Chi conta ogni pagina insieme a questo.
    fn companion(&self) -> Option<&Arc<Self>> {
        self.parent.as_ref().filter(|_| !self.is_reserved)
    }

    /// Tutte le pagine concesse, comprese quelle in uso.
    #[must_use]
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Pagine in uso, comprese quelle cedute ad altri processi.
    #[must_use]
    pub fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed) & !CLOSED
    }

    /// Avvisa con [`CROSSED`] e [`Self::take_crossed`] appena le pagine in uso sono meno di `low` o più di `high`: anche
    /// subito, se lo sono già. Vale una volta sola, e prende il posto della richiesta precedente.
    pub fn watch(&self, low: usize, high: usize) {
        let watch = &self.watch;
        watch.is_armed.store(false, Ordering::SeqCst);
        watch.is_crossed.store(false, Ordering::SeqCst);
        watch.low.store(low, Ordering::SeqCst);
        watch.high.store(high, Ordering::SeqCst);
        watch.is_armed.store(true, Ordering::SeqCst);
        // Chi conta le pagine prima le aggiunge e poi guarda se c'è una richiesta: uno dei due se ne accorge.
        self.check(self.used.load(Ordering::SeqCst));
    }

    /// Vero, una volta sola, se i limiti di [`Self::watch`] sono stati superati.
    #[must_use]
    pub fn take_crossed(&self) -> bool {
        self.watch.is_crossed.swap(false, Ordering::SeqCst)
    }

    fn check(&self, used: usize) {
        let watch = &self.watch;
        if !watch.is_armed.load(Ordering::SeqCst) {
            return;
        }
        let used = used & !CLOSED;
        let is_inside =
            used >= watch.low.load(Ordering::SeqCst) && used <= watch.high.load(Ordering::SeqCst);
        if !is_inside && watch.is_armed.swap(false, Ordering::SeqCst) {
            watch.is_crossed.store(true, Ordering::SeqCst);
            CROSSED.store(true, Ordering::SeqCst);
        }
    }

    /// Conta altre pagine, se il limite lo consente e il processo non è terminato.
    #[must_use]
    pub fn take(&self, pages: usize) -> bool {
        self.take_up_to(self.limit, pages, true)
    }

    /// Conta pagine usate da chi condivide quelle di questo processo. Se è terminato le rifiuta solo se aveva un limite
    /// proprio, come un'applicazione. Senza, era soltanto un passaggio: chi ha avviato può vivere più a lungo, entro i
    /// limiti di chi viene prima.
    fn take_for_other(&self, pages: usize) -> bool {
        // Chi a sua volta le condivide non ne ha di proprie.
        let margin = match self.companion() {
            Some(_) => 0,
            None => (self.limit / 16).min(MAX_MARGIN),
        };
        self.take_up_to(self.limit - margin, pages, self.limit != UNLIMITED)
    }

    /// Con `must_be_open` rifiuta se il processo è terminato.
    fn take_up_to(&self, limit: usize, pages: usize, must_be_open: bool) -> bool {
        if let Some(companion) = self.companion()
            && !companion.take_for_other(pages)
        {
            return false;
        }
        let before = self
            .used
            .try_update(Ordering::SeqCst, Ordering::Relaxed, |used| {
                let closed = used & CLOSED;
                if closed != 0 && must_be_open {
                    return None;
                }
                let used = (used & !CLOSED).checked_add(pages)?;
                (used <= limit).then_some(used | closed)
            });
        if let Ok(before) = before {
            self.check(before + pages);
        }
        let is_taken = before.is_ok();
        if let Some(companion) = self.companion()
            && !is_taken
        {
            companion.give_back(pages);
        }
        is_taken
    }

    /// Assegna una pagina fisica e la conta.
    pub fn allocate(&self, frames: &mut FrameAllocator<'_>) -> Option<u64> {
        if !self.take(1) {
            return None;
        }
        let frame = frames.allocate();
        if frame.is_none() {
            self.give_back(1);
        }
        frame
    }

    pub fn give_back(&self, pages: usize) {
        let before = self.used.fetch_sub(pages, Ordering::SeqCst);
        self.check(before - pages);
        if (before & CLOSED != 0 || !self.is_reserved)
            && let Some(parent) = &self.parent
        {
            parent.give_back(pages);
        }
    }

    /// Il processo è terminato: le pagine inutilizzate tornano subito a chi le ha cedute, le altre
    /// appena non servono più.
    pub fn close(&self) {
        let before = self.used.fetch_or(CLOSED, Ordering::Relaxed);
        if before & CLOSED == 0
            && self.is_reserved
            && let Some(parent) = &self.parent
        {
            parent.give_back(self.limit - before);
        }
    }
}

impl Drop for Budget {
    fn drop(&mut self) {
        // Per un processo mai partito. Nessuno usa più pagine: ognuno conserva un riferimento.
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(budget: &Budget) -> usize {
        budget.used()
    }

    #[test]
    fn limit_is_respected() {
        let budget = Budget::new(10);
        assert!(budget.take(10));
        assert!(!budget.take(1));
        assert!(!budget.take(usize::MAX));
        budget.give_back(4);
        assert!(budget.split(5).is_none());
        assert!(budget.take(4));
    }

    #[test]
    fn unused_pages_return_when_the_process_ends() {
        let parent = Budget::new(100);
        let Some(child) = parent.split(80) else {
            panic!("pagine non cedute");
        };
        assert!(child.take(30));
        assert_eq!(used(&parent), 80);
        child.close();
        // Ne restano 30, per esempio di memoria condivisa.
        assert_eq!(used(&parent), 30);
        assert!(!child.take(1));
        child.give_back(10);
        assert_eq!(used(&parent), 20);
        child.close();
        child.give_back(20);
        drop(child);
        assert_eq!(used(&parent), 0);
    }

    #[test]
    fn pages_of_descendants_stay_counted() {
        let first = Budget::new(100);
        let second = first.split(50);
        let third = second.as_ref().and_then(|second| second.split(20));
        let (Some(second), Some(third)) = (second, third) else {
            panic!("pagine non cedute");
        };
        assert!(third.take(5));
        second.close();
        drop(second);
        assert_eq!(used(&first), 20);
        third.close();
        assert_eq!(used(&first), 5);
        third.give_back(5);
        drop(third);
        assert_eq!(used(&first), 0);
    }

    #[test]
    fn shared_pages_count_for_both() {
        let parent = Budget::new(100);
        let child = parent.share(60);
        let other = child.share(usize::MAX);
        assert_eq!(used(&parent), 0);
        assert!(child.take(30) && other.take(20) && parent.take(40));
        assert_eq!((used(&parent), used(&child), used(&other)), (90, 50, 20));
        // Prima manca al padre, poi al figlio. Un rifiuto non lascia nulla in conto.
        assert!(!other.take(11));
        parent.give_back(40);
        assert!(!other.take(11));
        assert_eq!((used(&parent), used(&child), used(&other)), (50, 50, 20));
        child.close();
        assert!(!other.take(1) && !child.take(1));
        assert_eq!(used(&parent), 50);
        other.close();
        other.give_back(20);
        child.give_back(30);
        drop((other, child));
        assert_eq!(used(&parent), 0);
    }

    #[test]
    fn a_program_outlives_who_started_it() {
        let session = Budget::new(100);
        let application = session.share(50);
        let shell = application.share(usize::MAX);
        let copy = shell.share(usize::MAX);
        let program = copy.share(usize::MAX);
        assert!(shell.take(10) && program.take(10));
        shell.close();
        copy.close();
        assert!(!shell.take(1) && !copy.take(1));
        // Chi ha avviato continua, entro i limiti di chi viene prima.
        assert!(program.take(30) && !program.take(1));
        assert_eq!((used(&shell), used(&application)), (50, 50));
        // Anche l'ultima pagina restituita si conta, e chi attende un avviso lo riceve.
        session.watch(1, usize::MAX);
        shell.give_back(10);
        assert!(!session.take_crossed());
        program.give_back(40);
        assert!(session.take_crossed());
        assert_eq!((used(&copy), used(&shell), used(&session)), (0, 0, 0));

        // Quando termina l'applicazione, che ha un limite proprio, nessuno ne riceve altre.
        let program = application.share(usize::MAX);
        assert!(program.take(5));
        application.close();
        assert!(!program.take(1));
        program.give_back(5);
        assert_eq!(used(&session), 0);
    }

    #[test]
    fn who_shares_keeps_a_margin() {
        let parent = Budget::new(160);
        let child = parent.share(160);
        let other = child.share(160);
        assert!(!child.take(151) && !other.take(151));
        assert!(other.take(150) && !child.take(1));
        assert!(parent.take(10) && !parent.take(1));
        assert_eq!((used(&parent), used(&child)), (160, 150));

        let large = Budget::new(1 << 20);
        let child = large.share(usize::MAX);
        assert!(child.take((1 << 20) - MAX_MARGIN) && !child.take(1));
    }

    #[test]
    fn crossing_a_limit_is_told_once() {
        let parent = Budget::new(100);
        let child = parent.share(100);
        parent.watch(0, 50);
        assert!(child.take(50) && !parent.take_crossed());
        assert!(child.take(1));
        assert!(CROSSED.load(Ordering::SeqCst));
        assert!(parent.take_crossed() && !parent.take_crossed());
        // Finché non si chiede di nuovo non si sa altro.
        assert!(child.take(10) && !parent.take_crossed());
        parent.watch(40, 80);
        child.give_back(21);
        assert!(!parent.take_crossed());
        child.give_back(1);
        assert!(parent.take_crossed());
        // I limiti possono essere già superati.
        parent.watch(0, 38);
        assert!(parent.take_crossed());
        // Un tentativo rifiutato non conta.
        parent.watch(0, 60);
        assert!(!child.take(80) && !parent.take_crossed());
        parent.watch(0, usize::MAX);
        child.give_back(39);
        assert!(!parent.take_crossed());
    }

    #[test]
    fn a_process_that_never_started_returns_everything() {
        let parent = Budget::new(10);
        drop(parent.split(10));
        assert_eq!(used(&parent), 0);
    }
}
