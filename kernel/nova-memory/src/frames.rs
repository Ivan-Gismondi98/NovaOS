//! Pagine fisiche.
//!
//! Due mappe di bit descrivono la memoria: `managed` indica le pagine affidate all'allocatore e
//! `free` quelle libere. La prima serve a rifiutare la restituzione di pagine mai assegnabili,
//! come quelle del firmware. Un numero per pagina dice quanti altri processi la usano.

use crate::PAGE_SIZE;

const BITS: usize = u64::BITS as usize;

/// Parole di 64 bit che servono a ciascuna delle due mappe per descrivere `frames` pagine.
#[must_use]
pub const fn bitmap_words(frames: usize) -> usize {
    frames.div_ceil(BITS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeError {
    /// Indirizzo non allineato o pagina non affidata all'allocatore.
    NotManaged,
    /// Pagina già libera.
    AlreadyFree,
}

pub struct FrameAllocator<'a> {
    managed: &'a mut [u64],
    free: &'a mut [u64],
    /// Per ogni pagina, chi la usa oltre al primo.
    sharers: &'a mut [u16],
    managed_count: usize,
    free_count: usize,
    /// Parola da cui iniziare la ricerca: evita di ripartire sempre dall'inizio.
    next: usize,
}

impl<'a> FrameAllocator<'a> {
    /// Parte senza alcuna pagina. Le due mappe devono essere lunghe uguali, e `sharers` avere un numero per
    /// ogni loro bit. Tutto viene azzerato.
    ///
    /// # Panics
    ///
    /// Se le lunghezze non corrispondono.
    pub fn new(managed: &'a mut [u64], free: &'a mut [u64], sharers: &'a mut [u16]) -> Self {
        assert_eq!(managed.len(), free.len(), "mappe di lunghezza diversa");
        assert_eq!(
            sharers.len(),
            free.len() * BITS,
            "numeri di lunghezza diversa"
        );
        sharers.fill(0);
        managed.fill(0);
        free.fill(0);
        Self {
            managed,
            free,
            sharers,
            managed_count: 0,
            free_count: 0,
            next: 0,
        }
    }

    /// Affida all'allocatore le pagine contenute per intero in `start..end`. Ignora quelle già
    /// affidate e quelle oltre la capienza delle mappe. Restituisce il numero di pagine aggiunte.
    pub fn add(&mut self, start: u64, end: u64) -> usize {
        let first = start.div_ceil(PAGE_SIZE);
        let last = (end / PAGE_SIZE).min((self.managed.len() * BITS) as u64);
        let mut added = 0;
        for frame in first..last {
            let (word, bit) = position(frame);
            if self.managed[word] & bit == 0 {
                self.managed[word] |= bit;
                self.free[word] |= bit;
                added += 1;
            }
        }
        self.managed_count += added;
        self.free_count += added;
        added
    }

    /// Assegna una pagina e ne restituisce l'indirizzo fisico. Il contenuto non è azzerato.
    pub fn allocate(&mut self) -> Option<u64> {
        let words = self.free.len();
        let word = (self.next..words)
            .chain(0..self.next)
            .find(|word| self.free[*word] != 0)?;
        let bit = self.free[word].trailing_zeros();
        self.free[word] &= !(1 << bit);
        self.free_count -= 1;
        self.next = word;
        Some((word * BITS) as u64 * PAGE_SIZE + u64::from(bit) * PAGE_SIZE)
    }

    /// Assegna `count` pagine consecutive, a partire da un indirizzo multiplo di `align` pagine.
    /// Serve ai dispositivi e alle pagine grandi: è una ricerca lineare, più lenta di
    /// [`Self::allocate`].
    pub fn allocate_contiguous(&mut self, count: usize, align: usize) -> Option<u64> {
        if count == 0 || !align.is_power_of_two() {
            return None;
        }
        let total = self.free.len() * BITS;
        let mut start: usize = 0;
        while start.checked_add(count)? <= total {
            let used = (start..start + count).rev().find(|frame| {
                let (word, bit) = position(*frame as u64);
                self.free[word] & bit == 0
            });
            let Some(used) = used else {
                for frame in start..start + count {
                    let (word, bit) = position(frame as u64);
                    self.free[word] &= !bit;
                }
                self.free_count -= count;
                return Some(start as u64 * PAGE_SIZE);
            };
            start = (used + 1).checked_next_multiple_of(align)?;
        }
        None
    }

    /// Indica se una pagina appartiene all'allocatore, libera o assegnata.
    #[must_use]
    pub fn manages(&self, address: u64) -> bool {
        let (word, bit) = position(address / PAGE_SIZE);
        self.managed.get(word).is_some_and(|bits| bits & bit != 0)
    }

    /// Permette a un altro di usare una pagina assegnata: torna libera quando tutti l'hanno restituita. Falso
    /// se non è assegnata o se la usano già in troppi.
    #[must_use]
    pub fn share(&mut self, address: u64) -> bool {
        let (word, bit) = position(address / PAGE_SIZE);
        if !self.manages(address) || self.free[word] & bit != 0 {
            return false;
        }
        let sharers = &mut self.sharers[(address / PAGE_SIZE) as usize];
        let more = sharers.checked_add(1);
        *sharers = more.unwrap_or(*sharers);
        more.is_some()
    }

    /// Indica se una pagina assegnata è usata da più di uno.
    #[must_use]
    pub fn is_shared(&self, address: u64) -> bool {
        self.manages(address) && self.sharers[(address / PAGE_SIZE) as usize] != 0
    }

    /// Restituisce una pagina. Chi la restituisce non deve più usarla né averla mappata.
    pub fn free(&mut self, address: u64) -> Result<(), FreeError> {
        if !address.is_multiple_of(PAGE_SIZE) {
            return Err(FreeError::NotManaged);
        }
        let (word, bit) = position(address / PAGE_SIZE);
        if !self.manages(address) {
            return Err(FreeError::NotManaged);
        }
        if self.free[word] & bit != 0 {
            return Err(FreeError::AlreadyFree);
        }
        let sharers = &mut self.sharers[(address / PAGE_SIZE) as usize];
        if *sharers != 0 {
            *sharers -= 1;
            return Ok(());
        }
        self.free[word] |= bit;
        self.free_count += 1;
        Ok(())
    }

    #[must_use]
    pub fn free_count(&self) -> usize {
        self.free_count
    }

    #[must_use]
    pub fn managed_count(&self) -> usize {
        self.managed_count
    }
}

/// Parola e bit che descrivono una pagina. Un indice enorme resta fuori dalle mappe.
fn position(frame: u64) -> (usize, u64) {
    let word = usize::try_from(frame / BITS as u64).unwrap_or(usize::MAX);
    (word, 1 << (frame % BITS as u64))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::collections::BTreeSet;
    use std::vec::Vec;

    use super::*;

    const FRAMES: usize = 200;

    fn with_allocator(test: impl FnOnce(&mut FrameAllocator<'_>)) {
        // Contenuto iniziale casuale: `new` deve ignorarlo.
        let mut managed = [u64::MAX; bitmap_words(FRAMES)];
        let mut free = [0xa5; bitmap_words(FRAMES)];
        let mut sharers = [7; bitmap_words(FRAMES) * BITS];
        test(&mut FrameAllocator::new(
            &mut managed,
            &mut free,
            &mut sharers,
        ));
    }

    #[test]
    fn a_shared_page_is_free_when_everyone_returns_it() {
        with_allocator(|allocator| {
            allocator.add(PAGE_SIZE, 3 * PAGE_SIZE);
            assert!(!allocator.share(PAGE_SIZE), "pagina libera");
            assert!(!allocator.share(0) && !allocator.is_shared(u64::MAX));
            let page = allocator.allocate().unwrap();
            assert!(!allocator.is_shared(page));
            assert!(allocator.share(page) && allocator.share(page));
            for _ in 0..2 {
                assert!(allocator.is_shared(page));
                assert_eq!(allocator.free(page), Ok(()));
                assert_eq!(allocator.free_count(), 1);
            }
            assert!(!allocator.is_shared(page));
            assert_eq!(allocator.free(page), Ok(()));
            assert_eq!(allocator.free(page), Err(FreeError::AlreadyFree));
            assert_eq!(allocator.free_count(), 2);

            let page = allocator.allocate().unwrap();
            let accepted = (0..=u16::MAX).filter(|_| allocator.share(page)).count();
            assert_eq!(accepted, usize::from(u16::MAX));
        });
    }

    #[test]
    fn only_whole_pages_are_added_once() {
        with_allocator(|allocator| {
            assert_eq!(allocator.allocate(), None);
            assert_eq!(allocator.add(1, 3 * PAGE_SIZE + 1), 2);
            assert_eq!(allocator.add(0, 4 * PAGE_SIZE), 2);
            assert_eq!(allocator.add(5 * PAGE_SIZE + 1, 6 * PAGE_SIZE - 1), 0);
            assert_eq!(allocator.add(4 * PAGE_SIZE, 0), 0);
            assert_eq!(allocator.managed_count(), 4);
            // La capienza è arrotondata a un numero intero di parole.
            assert_eq!(allocator.add(0, u64::MAX), 256 - 4);
        });
    }

    #[test]
    fn every_page_is_assigned_once_and_can_be_reused() {
        with_allocator(|allocator| {
            allocator.add(3 * PAGE_SIZE, 150 * PAGE_SIZE);
            let pages: Vec<u64> = core::iter::from_fn(|| allocator.allocate()).collect();
            let unique: BTreeSet<u64> = pages.iter().copied().collect();
            assert_eq!((pages.len(), unique.len()), (147, 147));
            assert_eq!(unique.first(), Some(&(3 * PAGE_SIZE)));
            assert_eq!(unique.last(), Some(&(149 * PAGE_SIZE)));
            assert_eq!(allocator.free_count(), 0);

            // La pagina restituita si trova anche se precede il punto di ricerca.
            allocator.free(3 * PAGE_SIZE).unwrap();
            assert_eq!(allocator.allocate(), Some(3 * PAGE_SIZE));
            assert_eq!(allocator.allocate(), None);
        });
    }

    #[test]
    fn invalid_frees_are_rejected() {
        with_allocator(|allocator| {
            allocator.add(PAGE_SIZE, 3 * PAGE_SIZE);
            let page = allocator.allocate().unwrap();
            assert_eq!(allocator.free(page + 1), Err(FreeError::NotManaged));
            assert_eq!(allocator.free(0), Err(FreeError::NotManaged));
            assert_eq!(allocator.free(!(PAGE_SIZE - 1)), Err(FreeError::NotManaged));
            assert_eq!(allocator.free(page), Ok(()));
            assert_eq!(allocator.free(page), Err(FreeError::AlreadyFree));
            assert_eq!(allocator.free_count(), 2);
        });
    }

    #[test]
    fn contiguous_pages_skip_holes_and_respect_alignment() {
        with_allocator(|allocator| {
            allocator.add(PAGE_SIZE, 6 * PAGE_SIZE);
            allocator.add(7 * PAGE_SIZE, 100 * PAGE_SIZE);
            assert_eq!(allocator.allocate_contiguous(6, 1), Some(7 * PAGE_SIZE));
            assert_eq!(allocator.allocate_contiguous(4, 4), Some(16 * PAGE_SIZE));
            assert_eq!(allocator.allocate_contiguous(5, 1), Some(PAGE_SIZE));
            assert_eq!(allocator.free_count(), 5 + 93 - 15);
            for (count, align) in [(0, 1), (1, 0), (1, 3), (93, 1), (usize::MAX, 1)] {
                assert_eq!(allocator.allocate_contiguous(count, align), None);
            }
            assert_eq!(allocator.free_count(), 5 + 93 - 15);
        });
    }
}
