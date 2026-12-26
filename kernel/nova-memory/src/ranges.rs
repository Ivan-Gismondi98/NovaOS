//! Intervalli di indirizzi virtuali.
//!
//! L'elenco degli intervalli liberi ha dimensione fissa. Quello del kernel serve anche a creare lo
//! heap e quindi non può dipenderne; quelli dei processi, più lunghi, sono nello heap.

use alloc::boxed::Box;
use alloc::vec;

use crate::PAGE_SIZE;

/// Intervalli separati quando l'elenco non è nello heap.
pub const MAX_FREE_RANGES: usize = 128;

type FreeRange = (u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    /// Nessun intervallo libero abbastanza grande.
    Exhausted,
    /// Dimensione nulla, non allineata o fuori dall'area gestita.
    Invalid,
    /// L'intervallo restituito è già libero, almeno in parte.
    AlreadyFree,
    /// Troppi intervalli separati.
    TooFragmented,
}

/// Assegna intervalli di indirizzi a pagine intere, scegliendo il primo spazio sufficiente.
pub struct RangeAllocator<L = [FreeRange; MAX_FREE_RANGES]> {
    start: u64,
    end: u64,
    /// Intervalli liberi `(inizio, fine)`, in ordine, separati tra loro.
    free: L,
    count: usize,
}

impl RangeAllocator {
    /// # Panics
    ///
    /// Se l'area è vuota o non allineata alla pagina.
    #[must_use]
    pub const fn new(start: u64, end: u64) -> Self {
        assert!(
            start < end && start.is_multiple_of(PAGE_SIZE) && end.is_multiple_of(PAGE_SIZE),
            "area virtuale non valida"
        );
        let mut free = [(0, 0); MAX_FREE_RANGES];
        free[0] = (start, end);
        Self {
            start,
            end,
            free,
            count: 1,
        }
    }
}

impl RangeAllocator<Box<[FreeRange]>> {
    /// Come [`RangeAllocator::new`], con l'elenco nello heap e posto per `capacity` intervalli liberi.
    ///
    /// # Panics
    ///
    /// Se l'area è vuota o non allineata alla pagina, o se `capacity` è zero.
    #[must_use]
    pub fn in_heap(start: u64, end: u64, capacity: usize) -> Self {
        let small = RangeAllocator::new(start, end);
        let mut free = vec![(0, 0); capacity].into_boxed_slice();
        free[0] = small.free[0];
        Self {
            start,
            end,
            free,
            count: small.count,
        }
    }
}

impl<L: AsRef<[FreeRange]> + AsMut<[FreeRange]>> RangeAllocator<L> {
    /// Riserva `length` byte e ne restituisce l'inizio.
    pub fn allocate(&mut self, length: u64) -> Result<u64, RangeError> {
        self.allocate_aligned(length, PAGE_SIZE)
    }

    /// Come [`Self::allocate`], con l'inizio multiplo di `align`, che è una potenza di due.
    pub fn allocate_aligned(&mut self, length: u64, align: u64) -> Result<u64, RangeError> {
        if length == 0
            || !length.is_multiple_of(PAGE_SIZE)
            || !align.is_power_of_two()
            || align < PAGE_SIZE
        {
            return Err(RangeError::Invalid);
        }
        let fit = |(start, end): (u64, u64)| {
            let start = start.checked_next_multiple_of(align)?;
            (start.checked_add(length)? <= end).then_some(start)
        };
        let ranges = self.ranges().iter().enumerate();
        let (index, start) = ranges
            .filter_map(|(index, range)| Some((index, fit(*range)?)))
            .next()
            .ok_or(RangeError::Exhausted)?;
        let (first, last) = self.free.as_ref()[index];
        let end = start + length;
        match (first < start, end < last) {
            (false, false) => self.remove(index),
            (false, true) => self.free.as_mut()[index].0 = end,
            (true, false) => self.free.as_mut()[index].1 = start,
            (true, true) => {
                self.insert(index + 1, (end, last))?;
                self.free.as_mut()[index].1 = start;
            }
        }
        Ok(start)
    }

    /// Restituisce un intervallo e lo unisce a quelli liberi vicini.
    pub fn free(&mut self, start: u64, length: u64) -> Result<(), RangeError> {
        let end = start.checked_add(length).ok_or(RangeError::Invalid)?;
        if length == 0
            || !start.is_multiple_of(PAGE_SIZE)
            || !length.is_multiple_of(PAGE_SIZE)
            || start < self.start
            || end > self.end
        {
            return Err(RangeError::Invalid);
        }

        // Primo intervallo libero che termina dopo l'inizio di quello restituito.
        let index = self
            .ranges()
            .partition_point(|(_, free_end)| *free_end <= start);
        let next = self.ranges().get(index).copied();
        if next.is_some_and(|(next_start, _)| next_start < end) {
            return Err(RangeError::AlreadyFree);
        }
        let touches_previous = index > 0 && self.free.as_ref()[index - 1].1 == start;
        let touches_next = next.is_some_and(|(next_start, _)| next_start == end);
        match (touches_previous, touches_next) {
            (true, true) => {
                self.free.as_mut()[index - 1].1 = self.free.as_ref()[index].1;
                self.remove(index);
            }
            (true, false) => self.free.as_mut()[index - 1].1 = end,
            (false, true) => self.free.as_mut()[index].0 = start,
            (false, false) => self.insert(index, (start, end))?,
        }
        Ok(())
    }

    #[must_use]
    pub fn free_bytes(&self) -> u64 {
        self.ranges().iter().map(|(start, end)| end - start).sum()
    }

    fn ranges(&self) -> &[FreeRange] {
        &self.free.as_ref()[..self.count]
    }

    fn insert(&mut self, index: usize, range: (u64, u64)) -> Result<(), RangeError> {
        if self.count == self.free.as_ref().len() {
            return Err(RangeError::TooFragmented);
        }
        self.free.as_mut().copy_within(index..self.count, index + 1);
        self.free.as_mut()[index] = range;
        self.count += 1;
        Ok(())
    }

    fn remove(&mut self, index: usize) {
        self.free.as_mut().copy_within(index + 1..self.count, index);
        self.count -= 1;
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    const START: u64 = 0xffff_c000_0000_0000;
    const PAGES: u64 = 1024;

    fn allocator() -> RangeAllocator {
        RangeAllocator::new(START, START + PAGES * PAGE_SIZE)
    }

    #[test]
    fn freed_ranges_are_merged_in_any_order() {
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut ranges = allocator();
            let taken: Vec<u64> = (0..3)
                .map(|_| ranges.allocate(2 * PAGE_SIZE).unwrap())
                .collect();
            assert_eq!(taken[2], START + 4 * PAGE_SIZE);
            for index in order {
                ranges.free(taken[index], 2 * PAGE_SIZE).unwrap();
            }
            assert_eq!(ranges.allocate(PAGES * PAGE_SIZE), Ok(START), "{order:?}");
            assert_eq!(ranges.allocate(PAGE_SIZE), Err(RangeError::Exhausted));
        }
    }

    #[test]
    fn aligned_ranges_leave_the_rest_free() {
        const ALIGN: u64 = 16 * PAGE_SIZE;
        let mut ranges = RangeAllocator::in_heap(START, START + PAGES * PAGE_SIZE, 3);
        assert_eq!(ranges.allocate(PAGE_SIZE), Ok(START));
        let aligned = ranges.allocate_aligned(2 * PAGE_SIZE, ALIGN);
        assert_eq!(aligned, Ok(START + ALIGN));
        assert_eq!(ranges.free_bytes(), (PAGES - 3) * PAGE_SIZE);
        // Lo spazio saltato si usa ancora.
        assert_eq!(ranges.allocate(PAGE_SIZE), Ok(START + PAGE_SIZE));
        let aligned = ranges.allocate_aligned(PAGE_SIZE, ALIGN);
        assert_eq!(aligned, Ok(START + 2 * ALIGN));
        // Non c'è più posto nell'elenco: nulla cambia.
        let free = ranges.free_bytes();
        let refused = ranges.allocate_aligned(PAGE_SIZE, ALIGN);
        assert_eq!(refused, Err(RangeError::TooFragmented));
        assert_eq!(ranges.free_bytes(), free);

        for align in [0, 1, 3 * PAGE_SIZE] {
            let result = ranges.allocate_aligned(PAGE_SIZE, align);
            assert_eq!(result, Err(RangeError::Invalid));
        }
        let end = ranges.allocate_aligned(PAGES * PAGE_SIZE, PAGE_SIZE);
        assert_eq!(end, Err(RangeError::Exhausted));
    }

    #[test]
    fn invalid_requests_are_rejected() {
        let mut ranges = allocator();
        assert_eq!(ranges.allocate(0), Err(RangeError::Invalid));
        assert_eq!(ranges.allocate(1), Err(RangeError::Invalid));
        let start = ranges.allocate(4 * PAGE_SIZE).unwrap();
        for (start, length) in [
            (start, 0),
            (start + 1, PAGE_SIZE),
            (start, PAGE_SIZE + 1),
            (start - PAGE_SIZE, PAGE_SIZE),
            (START + PAGES * PAGE_SIZE, PAGE_SIZE),
            (u64::MAX - PAGE_SIZE + 1, PAGE_SIZE),
        ] {
            assert_eq!(ranges.free(start, length), Err(RangeError::Invalid));
        }
        assert_eq!(
            ranges.free(start, 5 * PAGE_SIZE),
            Err(RangeError::AlreadyFree)
        );
        ranges.free(start + PAGE_SIZE, PAGE_SIZE).unwrap();
        assert_eq!(
            ranges.free(start, 4 * PAGE_SIZE),
            Err(RangeError::AlreadyFree)
        );
        assert_eq!(ranges.free_bytes(), (PAGES - 3) * PAGE_SIZE);
    }

    #[test]
    fn fragmentation_limit_is_reported_without_losing_ranges() {
        let mut ranges = allocator();
        for _ in 0..PAGES {
            ranges.allocate(PAGE_SIZE).unwrap();
        }
        let page = |index: u64| START + index * 2 * PAGE_SIZE;
        for index in 0..MAX_FREE_RANGES as u64 {
            ranges.free(page(index), PAGE_SIZE).unwrap();
        }
        let extra = page(MAX_FREE_RANGES as u64);
        assert_eq!(
            ranges.free(extra, PAGE_SIZE),
            Err(RangeError::TooFragmented)
        );
        // Dopo aver unito due intervalli c'è di nuovo posto.
        ranges.free(page(0) + PAGE_SIZE, PAGE_SIZE).unwrap();
        ranges.free(extra, PAGE_SIZE).unwrap();
        assert_eq!(
            ranges.free_bytes(),
            (MAX_FREE_RANGES as u64 + 2) * PAGE_SIZE
        );
    }
}
