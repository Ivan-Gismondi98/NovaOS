//! Pagine fisiche.
//!
//! Due mappe di bit descrivono la memoria: `managed` indica le pagine affidate all'allocatore e
//! `free` quelle libere. La prima serve a rifiutare la restituzione di pagine mai assegnabili,
//! come quelle del firmware. Un numero per pagina dice quanti altri processi la usano.
//!
//! Se la memoria appartiene a nodi diversi si divide in zone, e una pagina si cerca prima vicino a chi la chiede.
//!
//! Le pagine già usate e restituite si riassegnano prima di quelle mai usate. Così un programma che prende e
//! restituisce sempre la stessa quantità di memoria non attraversa a poco a poco tutta quella del computer, che una
//! macchina virtuale dovrebbe chiedere davvero al sistema che la ospita.

use crate::PAGE_SIZE;

const BITS: usize = u64::BITS as usize;
/// Zone, al massimo. Un nodo ne occupa di solito una o due.
const MAX_ZONES: usize = 64;
/// Una pagina già usata si riassegna se nella parte già usata della zona ne è libera almeno una su queste. Con meno
/// pagine libere la ricerca attraverserebbe a lungo parole piene.
const REUSE: usize = 16;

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

/// Parole consecutive delle mappe, le cui pagine appartengono allo stesso nodo.
#[derive(Clone, Copy, Debug, Default)]
struct Zone {
    start: usize,
    end: usize,
    node: u32,
    free: usize,
    /// Parola da cui iniziare la ricerca: evita di ripartire sempre dall'inizio.
    next: usize,
    /// Parola da cui in poi non è mai stata assegnata una pagina con [`FrameAllocator::allocate`].
    used: usize,
    /// Pagine libere prima di `used`.
    returned: usize,
}

impl Zone {
    fn new(start: usize, end: usize, node: u32) -> Self {
        Self {
            start,
            end,
            node,
            free: 0,
            next: start,
            used: start,
            returned: 0,
        }
    }

    /// Conviene riassegnare una pagina già usata.
    fn has_enough_returned(&self) -> bool {
        self.returned * REUSE > (self.used - self.start) * BITS
    }

    /// Aggiunge una pagina libera.
    fn give(&mut self, word: usize) {
        self.free += 1;
        self.returned += usize::from(word < self.used);
    }
}

pub struct FrameAllocator<'a> {
    managed: &'a mut [u64],
    free: &'a mut [u64],
    /// Per ogni pagina, chi la usa oltre al primo.
    sharers: &'a mut [u16],
    managed_count: usize,
    free_count: usize,
    /// Insieme comprendono tutte le parole, una volta sola. Quelle in più sono vuote.
    zones: [Zone; MAX_ZONES],
    /// Nodo in cui cercare per primo.
    near: u32,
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
        let mut zones = [Zone::default(); MAX_ZONES];
        zones[0] = Zone::new(0, free.len(), 0);
        Self {
            managed,
            free,
            sharers,
            managed_count: 0,
            free_count: 0,
            zones,
            near: 0,
        }
    }

    /// Indica a quale nodo appartengono le pagine di un'area. Quelle mai indicate sono del nodo zero. Un confine che
    /// divide un gruppo di 64 pagine si sposta all'inizio del gruppo. Falso se le aree sono troppe: resta quanto
    /// indicato prima.
    #[must_use]
    pub fn set_node(&mut self, start: u64, end: u64, node: u32) -> bool {
        let limit = self.free.len();
        let word = |address: u64| {
            let word = address / PAGE_SIZE / BITS as u64;
            usize::try_from(word).unwrap_or(limit).min(limit)
        };
        let (start, end) = (word(start), word(end));
        if start >= end {
            return true;
        }
        let mut zones = [Zone::default(); MAX_ZONES];
        let mut free = zones.iter_mut();
        let old = self.zones.iter().flat_map(|zone| {
            let before = Zone::new(zone.start, zone.end.min(start), zone.node);
            let after = Zone::new(zone.start.max(end), zone.end, zone.node);
            [before, after]
        });
        for zone in old.chain([Zone::new(start, end, node)]) {
            if zone.start >= zone.end {
                continue;
            }
            let Some(place) = free.next() else {
                return false;
            };
            let words = &self.free[zone.start..zone.end];
            let count = words.iter().map(|word| word.count_ones() as usize).sum();
            *place = Zone {
                free: count,
                ..zone
            };
        }
        self.zones = zones;
        true
    }

    /// Da ora le pagine si cercano prima in questo nodo.
    pub fn prefer(&mut self, node: u32) {
        self.near = node;
    }

    /// Nodo di una pagina.
    #[must_use]
    pub fn node_of(&self, address: u64) -> Option<u32> {
        let (word, _) = position(address / PAGE_SIZE);
        let mut zones = self.zones.iter();
        let zone = zones.find(|zone| (zone.start..zone.end).contains(&word));
        zone.map(|zone| zone.node)
    }

    /// Zona di una parola.
    fn zone(&mut self, word: usize) -> &mut Zone {
        let mut zones = self.zones.iter();
        let index = zones.position(|zone| (zone.start..zone.end).contains(&word));
        // Le zone comprendono ogni parola.
        &mut self.zones[index.unwrap_or(0)]
    }

    /// Segna come occupata una pagina libera.
    fn take(&mut self, word: usize, bit: u64) {
        self.free[word] &= !bit;
        self.free_count -= 1;
        let zone = self.zone(word);
        zone.free -= 1;
        zone.returned -= usize::from(word < zone.used);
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
                self.zone(word).give(word);
                added += 1;
            }
        }
        self.managed_count += added;
        self.free_count += added;
        added
    }

    /// Assegna una pagina e ne restituisce l'indirizzo fisico. Il contenuto non è azzerato. Se il nodo preferito non ne
    /// ha più, la prende dalla zona che ne ha di più. Preferisce le pagine già usate.
    pub fn allocate(&mut self) -> Option<u64> {
        let mut zones = self.zones.iter().filter(|zone| zone.free > 0);
        let near = zones.clone().find(|zone| zone.node == self.near);
        let zone = match near {
            Some(zone) => zone,
            None => zones.by_ref().max_by_key(|zone| zone.free)?,
        };
        let has_free = |word: &usize| self.free[*word] != 0;
        let mut returned = (zone.next..zone.used).chain(zone.start..zone.next);
        let mut fresh = zone.used..zone.end;
        let word = if zone.has_enough_returned() {
            returned.find(has_free)?
        } else {
            fresh.find(has_free).or_else(|| returned.find(has_free))?
        };
        if word >= zone.used {
            // Le parole saltate non hanno pagine libere.
            let free = self.free[word].count_ones() as usize;
            let zone = self.zone(word);
            zone.used = word + 1;
            zone.returned += free;
        }
        let bit = self.free[word].trailing_zeros();
        self.take(word, 1 << bit);
        self.zone(word).next = word;
        Some((word * BITS) as u64 * PAGE_SIZE + u64::from(bit) * PAGE_SIZE)
    }

    /// Assegna `count` pagine consecutive, a partire da un indirizzo multiplo di `align` pagine.
    /// Serve ai dispositivi e alle pagine grandi: è una ricerca lineare, più lenta di [`Self::allocate`], e non guarda il
    /// nodo. Parte dagli indirizzi più bassi, che ogni dispositivo sa raggiungere.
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
                    self.take(word, bit);
                }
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
        self.zone(word).give(word);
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
    fn pages_come_from_the_nearest_node() {
        const GROUP: u64 = BITS as u64 * PAGE_SIZE;
        with_allocator(|allocator| {
            allocator.add(PAGE_SIZE, 4 * GROUP);
            // La seconda area è divisa in due dalla terza, che comprende solo un gruppo intero.
            assert!(allocator.set_node(0, GROUP, 7));
            assert!(allocator.set_node(GROUP, u64::MAX, 3));
            assert!(allocator.set_node(2 * GROUP + 1, 3 * GROUP + 5, 7));
            assert!(allocator.set_node(5, 6, 9), "area vuota");
            let nodes = [0, 1, 2, 3].map(|group| allocator.node_of(group * GROUP));
            assert_eq!(nodes, [Some(7), Some(3), Some(7), Some(3)]);
            assert_eq!(allocator.node_of(4 * GROUP), None);

            allocator.prefer(3);
            let near: Vec<u64> = (0..128).filter_map(|_| allocator.allocate()).collect();
            assert!(near.iter().all(|page| allocator.node_of(*page) == Some(3)));
            // Il gruppo intero ha una pagina libera in più del primo.
            assert_eq!(allocator.allocate(), Some(2 * GROUP));
            allocator.free(near[70]).unwrap();
            assert_eq!(allocator.allocate(), Some(near[70]));

            assert_eq!(allocator.free_count(), 126);
            assert_eq!(allocator.allocate_contiguous(3, 1), Some(PAGE_SIZE));
            let rest = core::iter::from_fn(|| allocator.allocate()).count();
            assert_eq!((rest, allocator.free_count()), (123, 0));
        });
    }

    #[test]
    fn too_many_areas_are_refused() {
        let words = 3 * MAX_ZONES;
        let (mut managed, mut free) = (std::vec![0; words], std::vec![0; words]);
        let mut sharers = std::vec![0; words * BITS];
        let mut allocator = FrameAllocator::new(&mut managed, &mut free, &mut sharers);
        allocator.add(0, u64::MAX);
        let group = |index: usize| (index * BITS) as u64 * PAGE_SIZE;
        // Ogni area isolata ne aggiunge due.
        let accepted = (0..MAX_ZONES)
            .take_while(|index| allocator.set_node(group(2 * index + 1), group(2 * index + 2), 1))
            .count();
        assert_eq!(accepted, MAX_ZONES / 2 - 1);
        let last = group(2 * accepted + 1);
        assert_eq!(allocator.node_of(last), Some(0));
        let pages = core::iter::from_fn(|| allocator.allocate()).count();
        assert_eq!(pages, words * BITS);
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
    fn returned_pages_come_before_the_never_used_ones() {
        const WORDS: usize = 64;
        let mut managed = [0; WORDS];
        let mut free = [0; WORDS];
        let mut sharers = [0; WORDS * BITS];
        let mut allocator = FrameAllocator::new(&mut managed, &mut free, &mut sharers);
        assert_eq!(allocator.add(0, 4096 * PAGE_SIZE), 4096);
        let kept: Vec<u64> = (0..100).filter_map(|_| allocator.allocate()).collect();
        let mut seen = BTreeSet::new();
        for _ in 0..100 {
            let some: Vec<u64> = (0..300).filter_map(|_| allocator.allocate()).collect();
            assert_eq!(some.len(), 300);
            assert!(some.iter().all(|page| !kept.contains(page)));
            seen.extend(some.iter().copied());
            for page in some {
                allocator.free(page).unwrap();
            }
        }
        assert!(seen.len() < 400, "pagine diverse: {}", seen.len());

        // Quelle mai usate restano disponibili.
        let rest = core::iter::from_fn(|| allocator.allocate()).count();
        assert_eq!((rest, allocator.free_count()), (3996, 0));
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
