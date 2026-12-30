//! Memoria condivisa attraverso un file senza nome, come quella creata da `memfd_create`, anche tra i processi
//! dell'applicazione.
//!
//! Il contenuto sta in pagine che ognuno di loro può mettere tra i propri indirizzi. La prima non si vede mai: contiene la
//! lunghezza, che così è una sola per tutti. Per leggere e scrivere con le chiamate di sistema il traduttore tiene il file
//! anche in una finestra propria, a indirizzi che il programma non può avere.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, UnsafeCell};
use core::ops::Range;
use core::sync::atomic::{AtomicU64, Ordering};
use core::{ptr, slice};

use nova_linux_abi::{Access, Areas, Errno, PAGE, round_up};
use nova_rt::placed::{SharedPages, remove};
use nova_rt::{MAX_SHARED_PAGES, PLACED_END, PlacedAccess};

use crate::memory::{Memory, READ, READ_WRITE, encode, outside, overlap};
use crate::threads::Lock;

/// Fine degli indirizzi per il programma. Da qui in poi ci sono le finestre.
pub(crate) const PROGRAM_END: u64 = PLACED_END - (128 << 30);
/// Lunghezza massima di un file: una pagina è per la lunghezza stessa.
const LONGEST: u64 = (MAX_SHARED_PAGES - 1) * PAGE;
const SMALLEST_WINDOW: u64 = 16 * PAGE;

/// Finestre in uso.
struct Windows {
    lock: Lock,
    areas: UnsafeCell<Areas>,
}

// SAFETY: le usa un thread alla volta, con il blocco.
unsafe impl Sync for Windows {}

static WINDOWS: Windows = Windows {
    lock: Lock::new(),
    areas: UnsafeCell::new(Areas::new(PROGRAM_END..PLACED_END)),
};

impl Windows {
    fn with<T>(&self, operation: impl FnOnce(&mut Areas) -> T) -> T {
        self.lock.lock();
        // SAFETY: il blocco è di questo thread, e nessuna delle operazioni qui sotto lo richiede di nuovo.
        let result = operation(unsafe { &mut *self.areas.get() });
        self.lock.unlock();
        result
    }
}

/// Toglie una finestra, che nessuno usa più.
fn close(window: &Range<u64>) {
    if !window.is_empty() {
        // SAFETY: solo il file la conosceva, e qui vi rinuncia.
        let result = unsafe { remove(window.start as usize, length(window) as usize) };
        assert!(result.is_ok(), "finestra non coerente: {window:x?}");
    }
}

/// Mette in una finestra le prime `size` byte di `pages`.
fn open(pages: &SharedPages, size: u64) -> Result<Range<u64>, Errno> {
    let new = WINDOWS.with(|areas| {
        let start = areas.find_free(size).map_err(|_| Errno::NoMemory)?;
        areas.insert(start..start + size, READ_WRITE);
        Ok(start..start + size)
    })?;
    let access = PlacedAccess {
        read: true,
        write: true,
        execute: false,
    };
    let result = pages.place(0, new.start as usize, size as usize, access);
    if result.is_err() {
        WINDOWS.with(|areas| drop(areas.remove(&new)));
        return Err(Errno::NoMemory);
    }
    Ok(new)
}

/// Toglie una finestra e ne libera gli indirizzi.
fn discard(window: &Range<u64>) {
    if !window.is_empty() {
        close(window);
        WINDOWS.with(|areas| drop(areas.remove(window)));
    }
}

/// Le finestre di questo processo, che avrà anche una sua copia: le toglie [`close_copied`].
pub(crate) fn windows() -> Vec<u64> {
    WINDOWS.with(|areas| {
        let count = areas.all().len() as u64;
        let limits = areas.all().iter();
        let limits = limits.flat_map(|area| [area.range.start, area.range.end]);
        [count].into_iter().chain(limits).collect()
    })
}

/// In una copia toglie le finestre dell'originale. Restituisce ciò che segue i numeri di [`windows`].
pub(crate) fn close_copied(words: &[u64]) -> Option<&[u64]> {
    let (count, rest) = words.split_first()?;
    let count = usize::try_from(*count).ok()?.checked_mul(2)?;
    let (limits, rest) = rest.split_at_checked(count)?;
    for [start, end] in limits.as_chunks().0 {
        close(&(*start..*end));
    }
    Some(rest)
}

fn length(range: &Range<u64>) -> u64 {
    range.end - range.start
}

pub(crate) struct MemoryFile {
    pages: SharedPages,
    /// Parte che il traduttore può raggiungere, dalla prima pagina in poi.
    window: Cell<(u64, u64)>,
}

impl Drop for MemoryFile {
    fn drop(&mut self) {
        let (start, end) = self.window.get();
        discard(&(start..end));
    }
}

impl MemoryFile {
    pub(crate) fn new() -> Result<Rc<Self>, Errno> {
        let pages = SharedPages::new().map_err(|_| Errno::NoMemory)?;
        Ok(Rc::new(Self::from_pages(pages)))
    }

    pub(crate) fn from_pages(pages: SharedPages) -> Self {
        Self {
            pages,
            window: Cell::new((0, 0)),
        }
    }

    pub(crate) fn with_content(content: &[u8]) -> Result<Rc<Self>, Errno> {
        let file = Self::new()?;
        file.write(0, content)?;
        Ok(file)
    }

    pub(crate) fn pages(&self) -> &SharedPages {
        &self.pages
    }

    /// Inizio della finestra, che comprende almeno i primi `end` byte del contenuto.
    fn window(&self, end: u64) -> Result<u64, Errno> {
        let (start, last) = self.window.get();
        let needed = end.checked_add(PAGE).and_then(round_up);
        let needed = needed
            .filter(|needed| *needed <= LONGEST + PAGE)
            .ok_or(Errno::TooLarge)?;
        if needed <= last - start {
            return Ok(start);
        }
        // Crescendo del doppio, un file che si allunga poco alla volta la cambia di rado.
        let size = needed
            .max(SMALLEST_WINDOW)
            .max((2 * (last - start)).min(LONGEST + PAGE));
        let new = open(&self.pages, size)?;
        self.window.set((new.start, new.end));
        discard(&(start..last));
        Ok(new.start)
    }

    /// La lunghezza, in comune con gli altri processi.
    fn shared_length(&self) -> Result<&AtomicU64, Errno> {
        let start = self.window(0)?;
        // SAFETY: la finestra esiste, è allineata e tutti usano questi byte solo come numero atomico. Il riferimento
        // non dura più della funzione che lo usa, che intanto non cambia la finestra.
        Ok(unsafe { AtomicU64::from_ptr(ptr::with_exposed_provenance_mut(start as usize)) })
    }

    /// Byte del contenuto, da copiare o da cambiare subito.
    fn at(&self, range: &Range<u64>) -> Result<*mut u8, Errno> {
        let start = self.window(range.end)? + PAGE + range.start;
        Ok(ptr::with_exposed_provenance_mut(start as usize))
    }

    pub(crate) fn length(&self) -> u64 {
        // Senza una finestra nessuno potrebbe nemmeno leggerlo.
        self.shared_length()
            .map_or(0, |length| length.load(Ordering::Acquire).min(LONGEST))
    }

    /// Ciò che si aggiunge vale zero.
    pub(crate) fn set_length(&self, length: u64) -> Result<(), Errno> {
        if length > i64::MAX as u64 {
            return Err(Errno::Invalid);
        }
        if length > LONGEST {
            return Err(Errno::TooLarge);
        }
        let old = self.length();
        if length < old {
            // Se poi si allunga si devono rivedere zeri.
            let lost = self.at(&(length..old))?;
            // SAFETY: la parte sta nella finestra. Chi la usa intanto da un altro thread o processo può trovare i
            // valori di prima o zero, come su Linux.
            unsafe { ptr::write_bytes(lost, 0, (old - length) as usize) };
        }
        self.shared_length()?.store(length, Ordering::Release);
        Ok(())
    }

    /// Copia i byte da `position` in poi. Tutti devono esistere.
    pub(crate) fn copy_to(&self, position: u64, target: &mut [u8]) -> Result<(), Errno> {
        let end = position.checked_add(target.len() as u64);
        if end.is_none_or(|end| end > self.length()) {
            return Err(Errno::Fault);
        }
        self.read(position, target).map(drop)
    }

    /// Come `read` di un file: meno byte di quelli chiesti solo alla fine.
    pub(crate) fn read(&self, position: u64, target: &mut [u8]) -> Result<usize, Errno> {
        let rest = self.length().saturating_sub(position);
        let count = rest.min(target.len() as u64);
        if count > 0 {
            let source = self.at(&(position..position + count))?;
            // SAFETY: la parte sta nella finestra, che non è memoria del programma né del traduttore. Se qualcuno la
            // cambia intanto, ogni valore va bene: sono byte suoi.
            unsafe { ptr::copy(source, target.as_mut_ptr(), count as usize) };
        }
        Ok(count as usize)
    }

    /// Scrive `source` e allunga il file se serve.
    pub(crate) fn write(&self, position: u64, source: &[u8]) -> Result<usize, Errno> {
        let end = position.checked_add(source.len() as u64);
        let end = end.filter(|end| *end <= LONGEST).ok_or(Errno::TooLarge)?;
        if !source.is_empty() {
            let target = self.at(&(position..end))?;
            // SAFETY: come sopra.
            unsafe { ptr::copy(source.as_ptr(), target, source.len()) };
            self.shared_length()?.fetch_max(end, Ordering::AcqRel);
        }
        Ok(source.len())
    }
}

/// Contenuto di un file che non cambia, in memoria una volta sola per tutti i processi dell'applicazione. Il kernel non
/// permette più a nessuno di modificarlo, quindi può contenere codice.
pub(crate) struct Fixed(pub(crate) SharedPages);

impl Fixed {
    /// `read` riempie tutto il contenuto.
    pub(crate) fn new(
        length: u64,
        read: impl FnOnce(&mut [u8]) -> Result<(), Errno>,
    ) -> Result<Self, Errno> {
        let size = round_up(length).filter(|size| (1..=LONGEST).contains(size));
        let size = size.ok_or(Errno::TooLarge)?;
        let pages = SharedPages::new().map_err(|_| Errno::NoMemory)?;
        let window = open(&pages, size)?;
        let start = ptr::with_exposed_provenance_mut(window.start as usize);
        // SAFETY: la finestra è appena nata, tutta scrivibile, e la conosce solo questa funzione.
        let result = read(unsafe { slice::from_raw_parts_mut(start, length as usize) });
        discard(&window);
        result?;
        pages.seal().map_err(|_| Errno::NoMemory)?;
        Ok(Self(pages))
    }
}

/// Indirizzi in cui il programma vede un file.
pub(crate) struct View {
    pub(crate) range: Range<u64>,
    /// `None` in una copia del processo: la vede ancora, ma non la può più ingrandire.
    file: Option<Rc<MemoryFile>>,
    /// Posizione nel file.
    position: u64,
    /// Mostra [`Fixed`]: per scriverci serve una copia.
    pub(crate) is_fixed: bool,
}

impl View {
    pub(crate) fn copied(range: Range<u64>, is_fixed: bool) -> Self {
        Self {
            range,
            file: None,
            position: 0,
            is_fixed,
        }
    }
}

impl Memory {
    /// Mostra una parte del file. `arguments` sono quelli di `mmap`, senza gli ultimi due.
    pub(crate) fn show(
        &mut self,
        file: &Rc<MemoryFile>,
        position: u64,
        [address, length, protection, flags]: [u64; 4],
    ) -> Result<u64, Errno> {
        let access = Access::from_protection(protection).ok_or(Errno::Invalid)?;
        if access.execute {
            return Err(Errno::Access);
        }
        if !position.is_multiple_of(PAGE) {
            return Err(Errno::Invalid);
        }
        let range = self.choose(address, length, flags)?;
        self.show_at(file, position, range.clone(), access)?;
        Ok(range.start)
    }

    fn show_at(
        &mut self,
        file: &Rc<MemoryFile>,
        position: u64,
        range: Range<u64>,
        access: Access,
    ) -> Result<(), Errno> {
        self.remove(&range)?;
        let first = position / PAGE + 1;
        let size = length(&range) as usize;
        let result = file
            .pages
            .place(first, range.start as usize, size, encode(access));
        result.map_err(|_| Errno::NoMemory)?;
        self.areas.insert_present(range.clone(), access);
        self.views.push(View {
            range,
            file: Some(Rc::clone(file)),
            position,
            is_fixed: false,
        });
        Ok(())
    }

    /// Mostra una parte di un file che non cambia, senza scrittura. Dopo la fine del file ci sono zeri.
    pub(crate) fn show_fixed(
        &mut self,
        fixed: &Fixed,
        position: u64,
        range: Range<u64>,
        access: Access,
    ) -> Result<(), Errno> {
        self.remove(&range)?;
        let size = length(&range) as usize;
        let result = fixed
            .0
            .place(position / PAGE, range.start as usize, size, encode(access));
        result.map_err(|_| Errno::NoMemory)?;
        self.areas.insert_present(range.clone(), access);
        self.views.push(View::copied(range, true));
        Ok(())
    }

    /// Dà al programma una copia propria di ciò che in `range` mostra un file che non cambia. È leggibile e scrivibile.
    pub(crate) fn copy_fixed(&mut self, range: &Range<u64>) -> Result<(), Errno> {
        let views = self.views.iter().filter(|view| view.is_fixed);
        let parts: Vec<_> = views
            .map(|view| view.range.start.max(range.start)..view.range.end.min(range.end))
            .filter(|part| !part.is_empty())
            .collect();
        for part in parts {
            self.protect(&part, READ)?;
            let content = self.read(part.start, length(&part))?.to_vec();
            self.add(part.clone(), READ_WRITE)?;
            self.write(part.start, length(&part))?
                .copy_from_slice(&content);
        }
        Ok(())
    }

    /// Il programma non vede più nessun file a questi indirizzi.
    pub(crate) fn hide(&mut self, range: &Range<u64>) {
        if !self.views.iter().any(|view| overlap(&view.range, range)) {
            return;
        }
        let split = |view: &View| {
            let start = view.range.start;
            let (file, position, is_fixed) = (view.file.clone(), view.position, view.is_fixed);
            outside(&view.range, range).map(move |part| View {
                position: position + (part.start - start),
                file: file.clone(),
                range: part,
                is_fixed,
            })
        };
        self.views = self.views.iter().flat_map(split).collect();
    }

    pub(crate) fn is_shared(&self, address: u64) -> bool {
        self.views.iter().any(|view| view.range.contains(&address))
    }

    /// Cambia la dimensione di una parte che mostra un file, vedere [`Self::resize`]. `None` se non ne mostra.
    pub(crate) fn resize_view(
        &mut self,
        old: &Range<u64>,
        new: &Range<u64>,
        may_move: bool,
    ) -> Option<Result<u64, Errno>> {
        let mut views = self.views.iter();
        let view = views.find(|view| view.range.contains(&old.start))?;
        if view.range.end < old.end {
            return Some(Err(Errno::Fault));
        }
        let position = view.position + (old.start - view.range.start);
        let file = view.file.clone();
        Some(self.resize_file(file, position, old, new, may_move))
    }

    fn resize_file(
        &mut self,
        file: Option<Rc<MemoryFile>>,
        position: u64,
        old: &Range<u64>,
        new: &Range<u64>,
        may_move: bool,
    ) -> Result<u64, Errno> {
        if new.end <= old.end {
            if new.end < old.end {
                self.remove(&(new.end..old.end))?;
            }
            return Ok(new.start);
        }
        let access = self.access_at(old.start).ok_or(Errno::Fault)?;
        let file = file.ok_or(Errno::NoMemory)?;
        let rest = old.end..new.end;
        if self.areas.is_free(&rest) {
            let position = position + length(old);
            return (self.show_at(&file, position, rest, access)).map(|()| new.start);
        }
        if !may_move {
            return Err(Errno::NoMemory);
        }
        let target = self.find(length(new))?;
        self.show_at(&file, position, target.clone(), access)?;
        self.remove(old)?;
        Ok(target.start)
    }
}
