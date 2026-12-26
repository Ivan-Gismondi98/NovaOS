//! Intervalli di indirizzi virtuali.
//!
//! L'elenco degli intervalli liberi ha dimensione fissa, perché serve anche a creare lo heap e
//! quindi non può dipenderne.

use crate::PAGE_SIZE;

pub const MAX_FREE_RANGES: usize = 128;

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
pub struct RangeAllocator {
    start: u64,
    end: u64,
    /// Intervalli liberi `(inizio, fine)`, in ordine, separati tra loro.
    free: [(u64, u64); MAX_FREE_RANGES],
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

    /// Riserva `length` byte e ne restituisce l'inizio.
    pub fn allocate(&mut self, length: u64) -> Result<u64, RangeError> {
        if length == 0 || !length.is_multiple_of(PAGE_SIZE) {
            return Err(RangeError::Invalid);
        }
        let index = self.free[..self.count]
            .iter()
            .position(|(start, end)| end - start >= length)
            .ok_or(RangeError::Exhausted)?;
        let (start, end) = self.free[index];
        if end - start == length {
            self.remove(index);
        } else {
            self.free[index].0 = start + length;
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
        let index = self.free[..self.count].partition_point(|(_, free_end)| *free_end <= start);
        let next = self.free[..self.count].get(index).copied();
        if next.is_some_and(|(next_start, _)| next_start < end) {
            return Err(RangeError::AlreadyFree);
        }
        let touches_previous = index > 0 && self.free[index - 1].1 == start;
        let touches_next = next.is_some_and(|(next_start, _)| next_start == end);
        match (touches_previous, touches_next) {
            (true, true) => {
                self.free[index - 1].1 = self.free[index].1;
                self.remove(index);
            }
            (true, false) => self.free[index - 1].1 = end,
            (false, true) => self.free[index].0 = start,
            (false, false) => {
                if self.count == MAX_FREE_RANGES {
                    return Err(RangeError::TooFragmented);
                }
                self.free.copy_within(index..self.count, index + 1);
                self.free[index] = (start, end);
                self.count += 1;
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn free_bytes(&self) -> u64 {
        self.free[..self.count]
            .iter()
            .map(|(start, end)| end - start)
            .sum()
    }

    fn remove(&mut self, index: usize) {
        self.free.copy_within(index + 1..self.count, index);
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
