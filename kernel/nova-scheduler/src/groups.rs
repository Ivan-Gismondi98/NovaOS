//! Gruppi di thread, uno dentro l'altro.

use crate::policy::Weights;
use crate::{Full, WINDOW};

/// Gruppi che si possono contenere.
pub const MAX_DEPTH: usize = 8;
/// Con questo divisore un thread riceve già così poco tempo che dividere ancora non serve.
const MAX_DIVISOR: u64 = 1024;
/// Un divisore di uno, in [`Groups::scale`]: chi pesa di più ne ha uno più piccolo.
const UNIT: u64 = 1024;
/// Un turno più breve costerebbe più del lavoro svolto.
const MIN_TURN: u64 = 100_000;

/// Identifica un gruppo. Vale finché vi appartiene un thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupId(usize);

/// Limiti di un gruppo, compresi quelli interni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Thread esistenti nello stesso momento.
    pub threads: usize,
    /// Nanosecondi di processore in ogni [`WINDOW`], sommando tutti i processori.
    pub time: Option<u64>,
}

/// Come un thread partecipa al proprio gruppo.
#[derive(Clone, Copy)]
pub(crate) struct Member {
    /// È di un processo avviato da quello che ha aperto il gruppo, non di quest'ultimo.
    pub(crate) is_descendant: bool,
    /// Fa parte del lavoro dell'applicazione: non di quello in secondo piano, né di quello urgente.
    pub(crate) is_ordinary: bool,
}

#[derive(Clone, Copy)]
struct Group {
    parent: Option<GroupId>,
    limits: Limits,
    /// Thread non terminati, anche nei gruppi interni.
    threads: usize,
    /// Thread da rimuovere e gruppi interni: senza nessuno il gruppo sparisce.
    members: usize,
    /// Thread pronti o in esecuzione del processo che ha aperto il gruppo.
    own: u64,
    /// Lo stesso, per i processi che ha avviato e che restano nel gruppo.
    descendants: u64,
    /// Quanti, tra tutti questi, sono ordinari.
    ordinary: u64,
    /// Peso dei gruppi interni che hanno thread pronti o in esecuzione.
    inner: u64,
    /// Peso contato nel gruppo che lo contiene. Zero se nessuno può usare il processore.
    weight: u64,
    /// È l'applicazione che l'utente sta usando.
    is_foreground: bool,
    /// Tempo usato nella finestra. Ciò che supera il limite si sconta nelle successive.
    used: u64,
    /// Tempo usato da quando esiste.
    total: u64,
}

impl Group {
    /// Parti in cui si divide il tempo del gruppo.
    fn parts(&self, weights: &Weights) -> u64 {
        self.own * weights.own + self.descendants + self.inner
    }

    /// Parti che spettano al gruppo in quello che lo contiene, se ha qualcuno da eseguire.
    fn weight(&self, weights: &Weights) -> u64 {
        let threads = self.ordinary.clamp(1, weights.threads);
        if self.is_foreground {
            threads * weights.foreground
        } else {
            threads
        }
    }

    /// Conta un thread attivo.
    fn count(&mut self, member: Member) {
        let Member {
            is_descendant,
            is_ordinary,
        } = member;
        self.own += u64::from(!is_descendant);
        self.descendants += u64::from(is_descendant);
        self.ordinary += u64::from(is_ordinary);
    }

    fn discount(&mut self, member: Member) {
        let Member {
            is_descendant,
            is_ordinary,
        } = member;
        self.own -= u64::from(!is_descendant);
        self.descendants -= u64::from(is_descendant);
        self.ordinary -= u64::from(is_ordinary);
    }

    fn is_exhausted(&self) -> bool {
        self.limits.time.is_some_and(|limit| self.used >= limit)
    }
}

pub(crate) struct Groups<const COUNT: usize> {
    groups: [Option<Group>; COUNT],
    weights: Weights,
    window_end: u64,
}

impl<const COUNT: usize> Groups<COUNT> {
    pub(crate) const fn new() -> Self {
        Self {
            groups: [None; COUNT],
            weights: Weights::EQUAL,
            window_end: 0,
        }
    }

    /// Il gruppo e quelli che lo contengono, dal più interno.
    fn chain(&self, group: Option<GroupId>) -> impl Iterator<Item = &Group> {
        let find = |id: Option<GroupId>| self.groups[id?.0].as_ref();
        core::iter::successors(find(group), move |group| find(group.parent))
    }

    /// Esegue un'operazione sugli stessi gruppi, finché restituisce vero.
    fn climb(&mut self, mut group: Option<GroupId>, mut operation: impl FnMut(&mut Group) -> bool) {
        while let Some(current) = group.and_then(|id| self.groups[id.0].as_mut()) {
            if !operation(current) {
                return;
            }
            group = current.parent;
        }
    }

    /// Conta un thread nel gruppo, o in uno nuovo al suo interno.
    pub(crate) fn enter(
        &mut self,
        parent: Option<GroupId>,
        limits: Option<Limits>,
    ) -> Result<Option<GroupId>, Full> {
        let is_full = |group: &Group| group.threads >= group.limits.threads;
        if self.chain(parent).any(is_full) {
            return Err(Full);
        }
        let group = match limits {
            None => parent,
            Some(limits) => {
                if limits.threads == 0 || self.chain(parent).count() == MAX_DEPTH {
                    return Err(Full);
                }
                let slot = self.groups.iter().position(Option::is_none).ok_or(Full)?;
                self.groups[slot] = Some(Group {
                    parent,
                    limits,
                    threads: 0,
                    members: 0,
                    own: 0,
                    descendants: 0,
                    ordinary: 0,
                    inner: 0,
                    weight: 0,
                    is_foreground: false,
                    used: 0,
                    total: 0,
                });
                if let Some(parent) = self.get(parent) {
                    parent.members += 1;
                }
                Some(GroupId(slot))
            }
        };
        if let Some(group) = self.get(group) {
            group.members += 1;
        }
        self.climb(group, |group| {
            group.threads += 1;
            true
        });
        Ok(group)
    }

    /// Un thread è terminato.
    pub(crate) fn leave(&mut self, group: Option<GroupId>) {
        self.climb(group, |group| {
            group.threads -= 1;
            true
        });
    }

    /// Un thread è stato rimosso.
    pub(crate) fn release(&mut self, mut group: Option<GroupId>) {
        while let Some(id) = group
            && let Some(current) = self.get(group)
        {
            current.members -= 1;
            if current.members > 0 {
                return;
            }
            group = current.parent;
            self.groups[id.0] = None;
        }
    }

    /// Un thread può usare il processore.
    pub(crate) fn activate(&mut self, group: Option<GroupId>, member: Member) {
        if let Some(group) = self.get(group) {
            group.count(member);
        }
        self.refresh(group);
    }

    /// Un thread non può più usare il processore.
    pub(crate) fn deactivate(&mut self, group: Option<GroupId>, member: Member) {
        if let Some(group) = self.get(group) {
            group.discount(member);
        }
        self.refresh(group);
    }

    /// Conta di nuovo il peso di un gruppo in quello che lo contiene, e così via finché qualcosa cambia.
    fn refresh(&mut self, mut group: Option<GroupId>) {
        let weights = self.weights;
        while let Some(current) = self.get(group) {
            let weight = match current.parts(&weights) {
                0 => 0,
                _ => current.weight(&weights),
            };
            let previous = core::mem::replace(&mut current.weight, weight);
            if previous == weight {
                return;
            }
            group = current.parent;
            if let Some(parent) = self.get(group) {
                parent.inner = parent.inner + weight - previous;
            }
        }
    }

    pub(crate) fn set_weights(&mut self, weights: Weights) {
        self.weights = weights;
        for index in 0..COUNT {
            self.refresh(Some(GroupId(index)));
        }
    }

    /// Indica il gruppo dell'applicazione in uso, al posto del precedente.
    pub(crate) fn set_foreground(&mut self, group: Option<GroupId>) {
        for id in (0..COUNT).map(GroupId) {
            let is_foreground = group == Some(id);
            if let Some(current) = self.get(Some(id))
                && current.is_foreground != is_foreground
            {
                current.is_foreground = is_foreground;
                self.refresh(Some(id));
            }
        }
    }

    /// Moltiplica del tempo per quanto si divide quello di un thread attivo: ogni gruppo ha la quota di un solo
    /// thread, più grande se pesa di più.
    pub(crate) fn scale(&self, time: u64, group: Option<GroupId>, member: Member) -> u64 {
        let own = if member.is_descendant {
            1
        } else {
            self.weights.own
        };
        // Peso di chi si divide il tempo di ogni gruppo: prima il thread, poi il gruppo più interno e così via.
        let (divisor, weight) = self
            .chain(group)
            .fold((UNIT, own), |(divisor, weight), group| {
                let parts = group.parts(&self.weights).max(1);
                let divisor = (divisor.saturating_mul(parts) / weight).min(MAX_DIVISOR * UNIT);
                (divisor.max(1), group.weight.max(1))
            });
        // Chi non ha un gruppo si confronta con i gruppi più esterni, e vale uno.
        let divisor = match group {
            Some(_) => (divisor / weight).max(1),
            None => UNIT,
        };
        // Separa il resto, perché il prodotto non superi mai il massimo.
        (time / UNIT)
            .saturating_mul(divisor)
            .saturating_add(time % UNIT * divisor / UNIT)
    }

    pub(crate) fn charge(&mut self, group: Option<GroupId>, elapsed: u64) {
        self.climb(group, |group| {
            group.used += elapsed;
            group.total += elapsed;
            true
        });
    }

    pub(crate) fn total(&self, group: GroupId) -> Option<u64> {
        self.groups[group.0].as_ref().map(|group| group.total)
    }

    pub(crate) fn is_exhausted(&self, group: Option<GroupId>) -> bool {
        self.chain(group).any(Group::is_exhausted)
    }

    /// Tempo che resta prima di un limite, senza scendere sotto il turno minimo.
    pub(crate) fn available(&self, group: Option<GroupId>) -> u64 {
        self.chain(group)
            .filter_map(|group| Some(group.limits.time?.saturating_sub(group.used)))
            .min()
            .map_or(u64::MAX, |time| time.max(MIN_TURN))
    }

    /// Passa alla finestra che contiene `now`.
    pub(crate) fn update(&mut self, now: u64) {
        if now < self.window_end {
            return;
        }
        let windows = (now - self.window_end) / WINDOW + 1;
        self.window_end += windows * WINDOW;
        for group in self.groups.iter_mut().flatten() {
            let restored = group.limits.time.map(|limit| limit.saturating_mul(windows));
            group.used = restored.map_or(0, |time| group.used.saturating_sub(time));
        }
    }

    /// Fine della finestra, se qualcuno la attende.
    pub(crate) fn next_window(&self) -> Option<u64> {
        let mut groups = self.groups.iter().flatten();
        groups.any(Group::is_exhausted).then_some(self.window_end)
    }

    fn get(&mut self, group: Option<GroupId>) -> Option<&mut Group> {
        self.groups[group?.0].as_mut()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.groups.iter().all(Option::is_none)
    }
}
