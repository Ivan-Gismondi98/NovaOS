//! Memoria del programma. Ogni indirizzo che arriva da lui si controlla prima dell'uso: uno sbagliato
//! diventa un errore, come su Linux.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use core::sync::atomic::{AtomicU32, Ordering};
use core::{ptr, slice};

use crate::clocks;
use crate::shared::{PROGRAM_END, View};
use nova_linux_abi::{
    Access, Action, Area, Areas, Errno, MAX_PATH, Machine, PAGE, clock_library, round_up,
};
use nova_rt::placed::{place, protect, remove};
use nova_rt::{PLACED_START, PlacedAccess};

pub(crate) const FIXED: u64 = 0x10;
pub(crate) const ANONYMOUS: u64 = 0x20;
pub(crate) const FIXED_NO_REPLACE: u64 = 0x10_0000;
pub(crate) const SHARING: u64 = 3;

/// Richiesta di `madvise`: il contenuto non serve più, e torna a zero.
pub(crate) const DISCARD: u64 = 4;
pub(crate) const READ_WRITE: Access = Access {
    read: true,
    write: true,
    execute: false,
};

pub(crate) const READ: Access = Access {
    write: false,
    ..READ_WRITE
};

pub(crate) struct Memory {
    pub(crate) areas: Areas,
    /// Memoria che cresce con `brk`, subito dopo il programma.
    heap: Range<u64>,
    /// Parti in cui vede un file in memoria. Le altre sono solo di questo processo.
    pub(crate) views: Vec<View>,
    /// Prima delle due pagine della libreria che legge l'ora, vedere [`Self::add_clock`].
    clock: u64,
}

pub(crate) fn encode(access: Access) -> PlacedAccess {
    PlacedAccess {
        read: access.read,
        write: access.write,
        execute: access.execute,
    }
}

/// Pagine che contengono i byte indicati. L'inizio dev'essere già allineato.
fn pages(address: u64, length: u64) -> Result<Range<u64>, Errno> {
    let end = round_up(length).and_then(|length| address.checked_add(length));
    match end {
        Some(end) if address.is_multiple_of(PAGE) => Ok(address..end),
        _ => Err(Errno::Invalid),
    }
}

/// Le parti di `range` fuori da `other`.
pub(crate) fn outside(
    range: &Range<u64>,
    other: &Range<u64>,
) -> impl Iterator<Item = Range<u64>> + use<> {
    let before = range.start..range.end.min(other.start);
    let after = range.start.max(other.end)..range.end;
    [before, after].into_iter().filter(|part| !part.is_empty())
}

pub(crate) fn overlap(first: &Range<u64>, second: &Range<u64>) -> bool {
    first.start < second.end && second.start < first.end
}

impl Memory {
    /// `end` è la fine degli indirizzi disponibili.
    pub(crate) fn new(end: u64) -> Self {
        Self {
            areas: Areas::new(PLACED_START..end),
            heap: 0..0,
            views: Vec::new(),
            clock: 0,
        }
    }

    /// Descrizione della memoria, per un processo che ne ha una copia. La legge [`Self::from_words`].
    pub(crate) fn to_words(&self) -> Vec<u64> {
        let limits = self.areas.limits();
        let count = self.views.len() as u64;
        let mut words = vec![
            limits.end,
            self.heap.start,
            self.heap.end,
            self.clock,
            count,
        ];
        for view in &self.views {
            words.extend([view.range.start, view.range.end | u64::from(view.is_fixed)]);
        }
        for area in self.areas.all() {
            let access = area.access.protection() | u64::from(area.is_present) << 3;
            words.extend([area.range.start, area.range.end, access]);
        }
        words
    }

    pub(crate) fn from_words(words: &[u64]) -> Option<Self> {
        let (&[end, heap_start, heap_end, clock, count], rest) = words.split_first_chunk()?;
        let count = usize::try_from(count).ok()?.checked_mul(2)?;
        let (views, areas) = rest.split_at_checked(count)?;
        let views = views.as_chunks().0.iter();
        let areas = areas.as_chunks().0.iter().map(|&[start, end, access]| {
            Some(Area {
                range: start..end,
                access: Access::from_protection(access & !8)?,
                is_present: access & 8 != 0,
            })
        });
        Some(Self {
            areas: Areas::from_areas(PLACED_START..end, areas.collect::<Option<_>>()?)?,
            heap: heap_start..heap_end,
            clock,
            // Continua a vedere ciò che vedeva l'altro.
            views: views
                .map(|&[start, end]| View::copied(start..end & !1, end & 1 != 0))
                .collect(),
        })
    }

    /// Aggiunge la libreria che legge l'ora, e ne restituisce l'indirizzo.
    pub(crate) fn add_clock(&mut self) -> Result<u64, Errno> {
        let start = self.areas.find_free(2 * PAGE);
        let start = start.map_err(|_| Errno::NoMemory)?;
        let code = start..start + PAGE;
        self.add(code.start..code.end + PAGE, READ_WRITE)?;
        self.write(start, PAGE)?
            .copy_from_slice(&clock_library(Machine::OWN));
        let access = Access {
            execute: true,
            ..READ
        };
        self.protect(&code, access)?;
        self.clock = start;
        self.connect_clock()?;
        Ok(start)
    }

    /// Indirizzo della libreria, zero se manca.
    #[cfg(target_arch = "aarch64")]
    pub(crate) fn clock(&self) -> u64 {
        self.clock
    }

    /// Indica alla libreria le funzioni di questo processo. Quelle di un altro, di cui questo è una copia, sono altrove.
    pub(crate) fn connect_clock(&mut self) -> Result<(), Errno> {
        if self.clock == 0 {
            return Ok(());
        }
        let page = self.clock + PAGE..self.clock + 2 * PAGE;
        self.protect(&page, READ_WRITE)?;
        self.write_words(page.start, &clocks::addresses())?;
        self.protect(&page, READ)
    }

    pub(crate) fn start_heap(&mut self, address: u64) {
        self.heap = address..address;
    }

    /// Esegue le azioni. Le parti per cui manca la memoria restano senza permessi.
    fn apply(&mut self, actions: Vec<Action>) -> Result<(), Errno> {
        let mut result = Ok(());
        for action in actions {
            let (range, outcome) = match action {
                Action::Remove(range) => {
                    let length = (range.end - range.start) as usize;
                    // SAFETY: è memoria del programma, che ha chiesto di toglierla. Qui nessun
                    // riferimento dura più della chiamata che lo usa.
                    let outcome = unsafe { remove(range.start as usize, length) };
                    (range, outcome)
                }
                Action::Protect(range, access) => {
                    let length = (range.end - range.start) as usize;
                    // SAFETY: come sopra.
                    let outcome = unsafe { protect(range.start as usize, length, encode(access)) };
                    (range, outcome)
                }
                Action::Place(range, access) => {
                    let length = (range.end - range.start) as usize;
                    let outcome = place(range.start as usize, length, encode(access));
                    if outcome.is_err() {
                        // Il kernel non ha aggiunto nulla: non c'è nulla da togliere.
                        self.areas.insert(range, Access::default());
                        result = Err(Errno::NoMemory);
                        continue;
                    }
                    (range, outcome)
                }
            };
            if let Err(error) = outcome {
                panic!("memoria del programma non coerente: {range:x?}, {error:?}");
            }
        }
        result
    }

    /// Aggiunge memoria azzerata, o niente se manca.
    pub(crate) fn add(&mut self, range: Range<u64>, access: Access) -> Result<(), Errno> {
        self.hide(&range);
        let actions = self.areas.insert(range.clone(), access);
        self.apply(actions).inspect_err(|_| {
            self.areas.remove(&range);
        })
    }

    pub(crate) fn protect(&mut self, range: &Range<u64>, access: Access) -> Result<(), Errno> {
        if access.write {
            self.copy_fixed(range)?;
        }
        let actions = self.areas.protect(range, access).ok_or(Errno::NoMemory)?;
        self.apply(actions)
    }

    pub(crate) fn remove(&mut self, range: &Range<u64>) -> Result<(), Errno> {
        self.hide(range);
        let actions = self.areas.remove(range);
        self.apply(actions)
    }

    /// Byte che il programma può leggere.
    pub(crate) fn read(&self, address: u64, length: u64) -> Result<&[u8], Errno> {
        if length == 0 {
            return Ok(&[]);
        }
        self.check(address, length, |access| access.read)?;
        let start = ptr::with_exposed_provenance(address as usize);
        // SAFETY: la memoria esiste, è leggibile e lo resta: toglierla o modificarla da qui richiede un accesso
        // esclusivo a questo valore. Un altro thread del programma che la modifica durante la chiamata
        // sbaglia, e i byte sono suoi: ogni valore va bene, perché chi lo usa lo controlla dopo averlo copiato.
        Ok(unsafe { slice::from_raw_parts(start, length as usize) })
    }

    /// Byte che il programma può modificare.
    pub(crate) fn write(&mut self, address: u64, length: u64) -> Result<&mut [u8], Errno> {
        if length == 0 {
            return Ok(&mut []);
        }
        self.check(address, length, |access| access.write)?;
        let start = ptr::with_exposed_provenance_mut(address as usize);
        // SAFETY: come sopra, ed è scrivibile.
        Ok(unsafe { slice::from_raw_parts_mut(start, length as usize) })
    }

    /// Sostituisce un numero e restituisce quello di prima. Intanto un altro thread può usarlo.
    pub(crate) fn exchange(
        &mut self,
        address: u64,
        change: impl Fn(u32) -> u32,
    ) -> Result<u32, Errno> {
        if !address.is_multiple_of(4) {
            return Err(Errno::Invalid);
        }
        self.check(address, 4, |access| access.read && access.write)?;
        // SAFETY: la memoria esiste, è modificabile e allineata.
        let word =
            unsafe { AtomicU32::from_ptr(ptr::with_exposed_provenance_mut(address as usize)) };
        let mut old = word.load(Ordering::SeqCst);
        while let Err(current) =
            word.compare_exchange_weak(old, change(old), Ordering::SeqCst, Ordering::SeqCst)
        {
            old = current;
        }
        Ok(old)
    }

    /// Un numero su cui un altro thread, anche di un altro processo, può attendere.
    pub(crate) fn word(&self, address: u64) -> Result<&AtomicU32, Errno> {
        if !address.is_multiple_of(4) {
            return Err(Errno::Invalid);
        }
        self.check(address, 4, |access| access.read)?;
        // SAFETY: la memoria esiste ed è allineata. Il riferimento serve solo per il suo indirizzo.
        Ok(unsafe { AtomicU32::from_ptr(ptr::with_exposed_provenance_mut(address as usize)) })
    }

    fn check(
        &self,
        address: u64,
        length: u64,
        accept: impl Fn(Access) -> bool,
    ) -> Result<(), Errno> {
        let end = address.checked_add(length).ok_or(Errno::Fault)?;
        let is_valid = self
            .areas
            .is_covered(&(address..end), |area| accept(area.access));
        is_valid.then_some(()).ok_or(Errno::Fault)
    }

    pub(crate) fn read_path(&self, address: u64) -> Result<Vec<u8>, Errno> {
        self.read_text(address, MAX_PATH)?.ok_or(Errno::NameTooLong)
    }

    /// Testo che termina con uno zero, o `None` se non finisce prima di `limit` byte.
    pub(crate) fn read_text(&self, address: u64, limit: usize) -> Result<Option<Vec<u8>>, Errno> {
        let mut path = Vec::new();
        while path.len() < limit {
            let start = address.checked_add(path.len() as u64).ok_or(Errno::Fault)?;
            // La pagina successiva potrebbe non esistere.
            let part = self.read(start, PAGE - start % PAGE)?;
            if let Some(end) = part.iter().position(|byte| *byte == 0) {
                path.extend_from_slice(&part[..end]);
                break;
            }
            path.extend_from_slice(part);
        }
        Ok((path.len() < limit).then_some(path))
    }

    pub(crate) fn read_words<const N: usize>(&self, address: u64) -> Result<[u64; N], Errno> {
        let data = self.read(address, 8 * N as u64)?;
        let mut words = [0; N];
        for (word, bytes) in words.iter_mut().zip(data.as_chunks().0) {
            *word = u64::from_le_bytes(*bytes);
        }
        Ok(words)
    }

    pub(crate) fn write_words(&mut self, address: u64, words: &[u64]) -> Result<(), Errno> {
        let data = self.write(address, 8 * words.len() as u64)?;
        for (word, bytes) in words.iter().zip(data.as_chunks_mut().0) {
            *bytes = word.to_le_bytes();
        }
        Ok(())
    }

    pub(crate) fn map(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        let [address, length, protection, flags, ..] = arguments;
        let access = Access::from_protection(protection).ok_or(Errno::Invalid)?;
        if access.is_writable_code() {
            return Err(Errno::Access);
        }
        let range = self.choose(address, length, flags)?;
        self.add(range.clone(), access)?;
        Ok(range.start)
    }

    /// Dove mettere una parte nuova, con le regole di `mmap`. Può essercene già un'altra, da sostituire.
    pub(crate) fn choose(
        &self,
        address: u64,
        length: u64,
        flags: u64,
    ) -> Result<Range<u64>, Errno> {
        let is_fixed = flags & (FIXED | FIXED_NO_REPLACE) != 0;
        if length == 0 || flags & SHARING == 0 || is_fixed && !address.is_multiple_of(PAGE) {
            return Err(Errno::Invalid);
        }
        let wanted = pages(address / PAGE * PAGE, length).map_err(|_| Errno::NoMemory)?;
        if is_fixed {
            if !self.areas.contains(&wanted) {
                return Err(Errno::NoMemory);
            }
            if flags & FIXED_NO_REPLACE != 0 && !self.areas.is_free(&wanted) {
                return Err(Errno::Exists);
            }
            Ok(wanted)
        } else if self.areas.is_free(&wanted) {
            Ok(wanted)
        } else {
            self.find(wanted.end - wanted.start)
        }
    }

    pub(crate) fn access_at(&self, address: u64) -> Option<Access> {
        let mut areas = self.areas.all().iter();
        let area = areas.find(|area| area.range.contains(&address))?;
        Some(area.access)
    }

    pub(crate) fn find(&self, length: u64) -> Result<Range<u64>, Errno> {
        let start = self.areas.find_free(length).map_err(|_| Errno::NoMemory)?;
        Ok(start..start + length)
    }

    pub(crate) fn unmap(&mut self, address: u64, length: u64) -> Result<u64, Errno> {
        let range = pages(address, length)?;
        if range.is_empty() || !self.areas.contains(&range) {
            return Err(Errno::Invalid);
        }
        self.remove(&range).map(|()| 0)
    }

    pub(crate) fn change(
        &mut self,
        address: u64,
        length: u64,
        protection: u64,
    ) -> Result<u64, Errno> {
        let access = Access::from_protection(protection).ok_or(Errno::Invalid)?;
        let range = pages(address, length)?;
        if access.is_writable_code() {
            return Err(Errno::Access);
        }
        if !range.is_empty() {
            self.protect(&range, access)?;
        }
        Ok(0)
    }

    /// Toglie tutto ciò che appartiene al programma, prima di eseguirne un altro.
    pub(crate) fn clear(&mut self) -> Result<(), Errno> {
        self.remove(&(PLACED_START..PROGRAM_END))
    }

    /// Restituisce sempre la fine attuale: se non è quella chiesta, l'operazione non è riuscita.
    pub(crate) fn set_heap_end(&mut self, end: u64) -> u64 {
        let old = self.heap.start..self.heap.end;
        let (Some(from), Some(to)) = (round_up(old.end), round_up(end)) else {
            return old.end;
        };
        if end < old.start {
            return old.end;
        }
        let is_done = if to > from {
            self.areas.is_free(&(from..to)) && self.add(from..to, READ_WRITE).is_ok()
        } else {
            to == from || self.remove(&(to..from)).is_ok()
        };
        if is_done {
            self.heap.end = end;
        }
        self.heap.end
    }

    /// Cambia la dimensione di una parte, spostandola se serve e se il programma lo permette.
    pub(crate) fn resize(&mut self, arguments: [u64; 6]) -> Result<u64, Errno> {
        const MAY_MOVE: u64 = 1;
        let [address, old_length, new_length, flags, ..] = arguments;
        let old = pages(address, old_length)?;
        let new = pages(address, new_length)?;
        // Con zero byte Linux duplica la memoria condivisa.
        if flags & !MAY_MOVE != 0 || old.is_empty() || new.is_empty() {
            return Err(Errno::Invalid);
        }
        if let Some(result) = self.resize_view(&old, &new, flags & MAY_MOVE != 0) {
            return result;
        }
        let access = self.access_at(old.start).ok_or(Errno::Fault)?;
        if !self.areas.is_covered(&old, |area| area.access == access) {
            return Err(Errno::Fault);
        }
        if new.end <= old.end {
            if new.end < old.end {
                self.remove(&(new.end..old.end))?;
            }
            return Ok(address);
        }
        let rest = old.end..new.end;
        if self.areas.is_free(&rest) {
            return self.add(rest, access).map(|()| address);
        }
        if flags & MAY_MOVE == 0 {
            return Err(Errno::NoMemory);
        }
        let target = self.find(new.end - new.start)?;
        // La copia richiede di leggere da una parte e scrivere nell'altra.
        self.add(target.clone(), READ_WRITE)?;
        if !access.is_none() {
            if !access.read {
                self.protect(&old, READ_WRITE)?;
            }
            self.check(old.start, old.end - old.start, |access| access.read)?;
            let source = ptr::with_exposed_provenance::<u8>(old.start as usize);
            let destination = ptr::with_exposed_provenance_mut::<u8>(target.start as usize);
            // SAFETY: entrambe le parti esistono, sono distinte e hanno i permessi necessari.
            unsafe {
                ptr::copy_nonoverlapping(source, destination, (old.end - old.start) as usize);
            }
        }
        self.protect(&target, access)?;
        self.remove(&old)?;
        Ok(target.start)
    }

    /// Per ogni pagina, uno se occupa memoria. NOVA OS la occupa subito, tranne per le parti solo riservate.
    pub(crate) fn presence(&self, address: u64, length: u64) -> Result<Vec<u8>, Errno> {
        let range = pages(address, length)?;
        if !self.areas.is_covered(&range, |_| true) {
            return Err(Errno::NoMemory);
        }
        let mut result = vec![0; ((range.end - range.start) / PAGE) as usize];
        for area in self.areas.all().iter().filter(|area| area.is_present) {
            let start = area.range.start.max(range.start);
            let end = area.range.end.min(range.end);
            if start < end {
                let part = [start, end].map(|end| ((end - range.start) / PAGE) as usize);
                result[part[0]..part[1]].fill(1);
            }
        }
        Ok(result)
    }

    /// Le indicazioni sull'uso della memoria si possono ignorare, tranne quella che ne perde il contenuto.
    pub(crate) fn advise(&mut self, address: u64, length: u64, advice: u64) -> Result<u64, Errno> {
        let range = pages(address, length)?;
        if range.is_empty() {
            return Ok(0);
        }
        if !self.areas.is_covered(&range, |_| true) {
            return Err(Errno::NoMemory);
        }
        if advice == DISCARD {
            // Ciò che vedono anche altri resta com'è.
            let mut wanted = vec![range];
            for view in &self.views {
                let parts = wanted.iter();
                wanted = parts.flat_map(|part| outside(part, &view.range)).collect();
            }
            let areas = self.areas.all().iter().filter(|area| area.is_present);
            let parts: Vec<_> = areas
                .flat_map(|area| {
                    let inside = wanted.iter().map(|part| {
                        let start = area.range.start.max(part.start);
                        (start..area.range.end.min(part.end), area.access)
                    });
                    inside.filter(|(part, _)| part.start < part.end)
                })
                .collect();
            for (part, access) in parts {
                self.add(part, access)?;
            }
        }
        Ok(0)
    }
}
