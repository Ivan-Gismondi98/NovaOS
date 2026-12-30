//! Memoria di un programma, come la gestiscono `mmap`, `munmap` e `mprotect`.
//!
//! Linux accetta operazioni su parti qualsiasi, anche con spazi vuoti o permessi diversi. NOVA OS vuole
//! invece sapere che cosa c'è: qui ogni operazione diventa un elenco di azioni precise.

use alloc::vec::Vec;
use core::ops::Range;

use crate::{Access, PAGE};

/// Pagine vicine con gli stessi permessi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub range: Range<u64>,
    pub access: Access,
    /// Occupa memoria. Una parte senza permessi la riceve solo quando li ottiene.
    pub is_present: bool,
}

/// Che cosa chiedere a NOVA OS, nell'ordine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Remove(Range<u64>),
    /// Aggiunge memoria azzerata.
    Place(Range<u64>, Access),
    Protect(Range<u64>, Access),
}

/// Nessuno spazio libero abbastanza grande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSpace;

/// Tutte le parti in uso, in ordine e senza sovrapposizioni. Gli intervalli ricevuti devono essere multipli
/// di una pagina e non vuoti.
#[derive(Clone, Debug)]
pub struct Areas {
    limits: Range<u64>,
    areas: Vec<Area>,
}

impl Areas {
    #[must_use]
    pub const fn new(limits: Range<u64>) -> Self {
        Self {
            limits,
            areas: Vec::new(),
        }
    }

    /// Le stesse parti di un altro valore, vedere [`Self::all`]. `None` se non possono venire da lì.
    #[must_use]
    pub fn from_areas(limits: Range<u64>, areas: Vec<Area>) -> Option<Self> {
        let mut end = limits.start;
        for Area { range, .. } in &areas {
            let is_aligned = (range.start | range.end).is_multiple_of(PAGE);
            if range.start < end || range.end <= range.start || !is_aligned {
                return None;
            }
            end = range.end;
        }
        (end <= limits.end).then_some(Self { limits, areas })
    }

    #[must_use]
    pub fn limits(&self) -> &Range<u64> {
        &self.limits
    }

    /// Vero se le pagine si possono usare.
    #[must_use]
    pub fn contains(&self, range: &Range<u64>) -> bool {
        range.start >= self.limits.start && range.end <= self.limits.end
    }

    #[must_use]
    pub fn is_free(&self, range: &Range<u64>) -> bool {
        self.contains(range) && self.position(range.start) == self.position_end(range.end)
    }

    /// Prima parte che finisce dopo `address`.
    fn position(&self, address: u64) -> usize {
        self.areas.partition_point(|area| area.range.end <= address)
    }

    /// Prima parte che inizia da `address` in poi.
    fn position_end(&self, address: u64) -> usize {
        self.areas
            .partition_point(|area| area.range.start < address)
    }

    /// Spazio libero più in alto, come su Linux.
    pub fn find_free(&self, length: u64) -> Result<u64, NoSpace> {
        let mut end = self.limits.end;
        for area in self.areas.iter().rev() {
            if end - area.range.end >= length {
                break;
            }
            end = area.range.start;
        }
        let start = end.checked_sub(length).ok_or(NoSpace)?;
        // Con le parti finite il confronto è con l'inizio della memoria.
        let below = self.position(start);
        let is_free = self.position_end(end) == below && start >= self.limits.start;
        is_free.then_some(start).ok_or(NoSpace)
    }

    /// Divide la parte che contiene `address` al suo interno.
    fn split(&mut self, address: u64) {
        let index = self.position(address);
        if let Some(area) = self.areas.get_mut(index)
            && area.range.start < address
        {
            let mut rest = area.clone();
            area.range.end = address;
            rest.range.start = address;
            self.areas.insert(index + 1, rest);
        }
    }

    /// Divide ai confini e restituisce le posizioni delle parti interne.
    fn isolate(&mut self, range: &Range<u64>) -> Range<usize> {
        self.split(range.start);
        self.split(range.end);
        self.position(range.start)..self.position_end(range.end)
    }

    /// Riunisce le parti vicine uguali.
    fn merge(&mut self) {
        self.areas.dedup_by(|next, previous| {
            let is_same = previous.range.end == next.range.start
                && previous.access == next.access
                && previous.is_present == next.is_present;
            if is_same {
                previous.range.end = next.range.end;
            }
            is_same
        });
    }

    /// Toglie tutto ciò che c'è nell'intervallo.
    pub fn remove(&mut self, range: &Range<u64>) -> Vec<Action> {
        let inside = self.isolate(range);
        self.areas
            .drain(inside)
            .filter(|area| area.is_present)
            .map(|area| Action::Remove(area.range))
            .collect()
    }

    /// Aggiunge memoria azzerata, al posto di quella che c'era.
    pub fn insert(&mut self, range: Range<u64>, access: Access) -> Vec<Action> {
        let mut actions = self.remove(&range);
        let is_present = !access.is_none();
        if is_present {
            actions.push(Action::Place(range.clone(), access));
        }
        let index = self.position(range.start);
        self.areas.insert(
            index,
            Area {
                range,
                access,
                is_present,
            },
        );
        self.merge();
        actions
    }

    /// Registra memoria che chi chiama ha già aggiunto da sé, dove prima non c'era nulla.
    pub fn insert_present(&mut self, range: Range<u64>, access: Access) {
        debug_assert!(self.is_free(&range), "intervallo in uso");
        let index = self.position(range.start);
        self.areas.insert(
            index,
            Area {
                range,
                access,
                is_present: true,
            },
        );
        self.merge();
    }

    /// Cambia i permessi. `None` se manca una parte dell'intervallo: in quel caso non cambia nulla.
    pub fn protect(&mut self, range: &Range<u64>, access: Access) -> Option<Vec<Action>> {
        if !self.is_covered(range, |_| true) {
            return None;
        }
        let inside = self.isolate(range);
        let mut actions = Vec::new();
        for area in &mut self.areas[inside] {
            if area.access == access {
                continue;
            }
            area.access = access;
            actions.push(if area.is_present {
                Action::Protect(area.range.clone(), access)
            } else {
                area.is_present = true;
                Action::Place(area.range.clone(), access)
            });
        }
        self.merge();
        Some(actions)
    }

    /// Vero se tutto l'intervallo è in uso e ogni sua parte rispetta la condizione.
    #[must_use]
    pub fn is_covered(&self, range: &Range<u64>, accept: impl Fn(&Area) -> bool) -> bool {
        let mut next = range.start;
        for area in &self.areas[self.position(range.start)..] {
            if next >= range.end {
                break;
            }
            if area.range.start > next || !accept(area) {
                return false;
            }
            next = area.range.end;
        }
        next >= range.end
    }

    /// Parti in uso.
    #[must_use]
    pub fn all(&self) -> &[Area] {
        &self.areas
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::PAGE;

    const COUNT: u64 = 24;
    const START: u64 = 0x1_0000;

    fn pages(range: Range<u64>) -> Range<u64> {
        START + range.start * PAGE..START + range.end * PAGE
    }

    fn access(bits: u64) -> Access {
        Access::from_protection(bits).unwrap()
    }

    /// Permessi di ogni pagina: per il programma e per NOVA OS, che li conosce solo dalle azioni.
    struct Model {
        wanted: Vec<Option<Access>>,
        system: Vec<Option<Access>>,
    }

    impl Model {
        fn apply(&mut self, actions: Vec<Action>) {
            let indexes = |range: &Range<u64>| {
                let index = |address: u64| ((address - START) / PAGE) as usize;
                index(range.start)..index(range.end)
            };
            for action in actions {
                match action {
                    Action::Remove(range) => {
                        for page in &mut self.system[indexes(&range)] {
                            assert!(page.take().is_some(), "tolta una pagina assente");
                        }
                    }
                    Action::Place(range, access) => {
                        for page in &mut self.system[indexes(&range)] {
                            assert!(page.replace(access).is_none(), "pagina già presente");
                        }
                    }
                    Action::Protect(range, access) => {
                        for page in &mut self.system[indexes(&range)] {
                            assert!(
                                page.replace(access).is_some(),
                                "protetta una pagina assente"
                            );
                        }
                    }
                }
            }
        }

        fn check(&self, areas: &Areas) {
            for (index, (wanted, system)) in self.wanted.iter().zip(&self.system).enumerate() {
                let page = pages(index as u64..index as u64 + 1);
                assert_eq!(areas.is_free(&page), wanted.is_none());
                let expected = wanted.filter(|access| !access.is_none());
                // Una pagina senza permessi può esserci o no.
                assert_eq!(system.filter(|access| !access.is_none()), expected);
            }
            let mut end = 0;
            for area in areas.all() {
                assert!(area.range.start >= end && !area.range.is_empty());
                end = area.range.end;
            }
        }
    }

    #[test]
    fn operations_match_a_page_by_page_model() {
        let mut areas = Areas::new(pages(0..COUNT));
        let mut model = Model {
            wanted: vec![None; COUNT as usize],
            system: vec![None; COUNT as usize],
        };
        let mut state = 1_u64;
        let mut random = |limit: u64| {
            state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
            (state >> 33) % limit
        };
        for _ in 0..20_000 {
            let start = random(COUNT);
            let end = start + 1 + random(COUNT - start);
            let (range, inside) = (pages(start..end), start as usize..end as usize);
            let new = access([0, 1, 3, 5][random(4) as usize]);
            match random(4) {
                0 => {
                    model.apply(areas.remove(&range));
                    model.wanted[inside].fill(None);
                }
                1 => {
                    model.apply(areas.insert(range, new));
                    model.wanted[inside].fill(Some(new));
                }
                2 => {
                    let is_complete = model.wanted[inside.clone()].iter().all(Option::is_some);
                    let actions = areas.protect(&range, new);
                    assert_eq!(actions.is_some(), is_complete);
                    if let Some(actions) = actions {
                        model.apply(actions);
                        model.wanted[inside].fill(Some(new));
                    }
                }
                _ => {
                    let length = end - start;
                    let is_free = |start: &u64| {
                        let part = *start as usize..(start + length) as usize;
                        model.wanted[part].iter().all(Option::is_none)
                    };
                    let expected = (0..=COUNT - length).rev().find(is_free);
                    let expected = expected.map(|start| START + start * PAGE);
                    assert_eq!(areas.find_free(length * PAGE).ok(), expected);
                }
            }
            model.check(&areas);
        }
    }

    #[test]
    fn neighbours_with_the_same_access_are_merged() {
        let mut areas = Areas::new(pages(0..COUNT));
        for page in 0..COUNT {
            areas.insert(pages(page..page + 1), access(3));
        }
        assert_eq!(areas.all().len(), 1);
        assert_eq!(areas.find_free(PAGE), Err(NoSpace));
        assert_eq!(areas.find_free(u64::MAX), Err(NoSpace));
        assert!(areas.is_covered(&pages(3..9), |area| area.access.write));
        assert!(!areas.contains(&(0..PAGE)));
    }
}
