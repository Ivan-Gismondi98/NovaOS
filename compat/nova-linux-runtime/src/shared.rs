//! Memoria condivisa attraverso un file senza nome, come quella creata da `memfd_create`.
//!
//! Il contenuto si trova in un solo posto alla volta: qui, oppure tra gli indirizzi del programma finché lui lo vede. Chi
//! lo vede più volte riceve sempre gli stessi indirizzi.

use alloc::rc::{Rc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::ops::Range;

use nova_linux_abi::{Access, Errno, PAGE, round_up};

use crate::memory::{DISCARD, Memory, READ_WRITE};

/// Indirizzi tenuti liberi dopo un file che si è già allungato, perché possa farlo ancora senza spostarsi: ogni volta si
/// copierebbe per intero. Non occupano memoria.
const SPARE: u64 = 1 << 30;

#[derive(Default)]
pub(crate) struct MemoryFile {
    length: Cell<u64>,
    /// Oltre la sua fine ci sono zeri. Non è aggiornato mentre il programma vede il file.
    content: RefCell<Vec<u8>>,
    /// Dove il programma vede il file, dall'inizio.
    place: Cell<Option<(u64, u64)>>,
}

/// Indirizzi del programma in cui si vede un file.
pub(crate) struct View {
    file: Weak<MemoryFile>,
    whole: Range<u64>,
    /// Fine degli indirizzi tenuti liberi dopo [`Self::whole`].
    spare: u64,
    /// Parti che il programma ha chiesto e non ha ancora tolto. Senza, il contenuto resta qui finché il file è aperto:
    /// spostarlo occuperebbe anche le pagine mai usate, e certi programmi riservano molto più di ciò che usano.
    used: Vec<Range<u64>>,
}

/// Le parti di `range` fuori da `other`.
fn outside(range: &Range<u64>, other: &Range<u64>) -> impl Iterator<Item = Range<u64>> + use<> {
    let before = range.start..range.end.min(other.start);
    let after = range.start.max(other.end)..range.end;
    [before, after].into_iter().filter(|part| !part.is_empty())
}

fn overlap(first: &Range<u64>, second: &Range<u64>) -> bool {
    first.start < second.end && second.start < first.end
}

impl MemoryFile {
    pub(crate) fn new(content: Vec<u8>) -> Self {
        Self {
            length: Cell::new(content.len() as u64),
            content: RefCell::new(content),
            place: Cell::new(None),
        }
    }

    pub(crate) fn length(&self) -> u64 {
        self.length.get()
    }

    /// Ciò che si aggiunge vale zero.
    pub(crate) fn set_length(&self, memory: &mut Memory, length: u64) -> Result<(), Errno> {
        if length > i64::MAX as u64 {
            return Err(Errno::Invalid);
        }
        let old = self.length.get();
        if let Some((start, end)) = self.place.get() {
            // Se poi si allunga, il programma deve rivedere zeri. Le pagine intere si restituiscono al sistema.
            let old = old.min(end - start);
            let edge = round_up(length).map_or(old, |edge| edge.min(old));
            if length < edge {
                memory.write(start + length, edge - length)?.fill(0);
            }
            if edge < old {
                memory.advise(start + edge, old - edge, DISCARD)?;
            }
        } else if length < old {
            let mut content = self.content.borrow_mut();
            content.truncate(usize::try_from(length).unwrap_or(usize::MAX));
        }
        self.length.set(length);
        Ok(())
    }

    /// Riprende ciò che il programma ha scritto nella propria memoria.
    pub(crate) fn refresh(&self, memory: &Memory) -> Result<(), Errno> {
        if let Some((start, end)) = self.place.get() {
            let length = self.length.get().min(end - start);
            let new = memory.read(start, length)?;
            let mut content = self.content.borrow_mut();
            content.clear();
            content
                .try_reserve_exact(new.len())
                .map_err(|_| Errno::NoMemory)?;
            content.extend_from_slice(new);
        }
        Ok(())
    }

    /// Copia i byte da `position` in poi, che il programma li veda o no. Tutti devono esistere.
    pub(crate) fn copy_to(
        &self,
        memory: &Memory,
        position: u64,
        target: &mut [u8],
    ) -> Result<(), Errno> {
        let end = position.checked_add(target.len() as u64);
        if end.is_none_or(|end| end > self.length.get()) {
            return Err(Errno::Fault);
        }
        if let Some((start, end)) = self.place.get() {
            let seen = (end - start).saturating_sub(position);
            let (seen, rest) = target.split_at_mut(target.len().min(seen as usize));
            seen.copy_from_slice(memory.read(start + position, seen.len() as u64)?);
            rest.fill(0);
            return Ok(());
        }
        let content = self.content.borrow();
        let position = usize::try_from(position).unwrap_or(usize::MAX);
        let source = content.get(position..).unwrap_or_default();
        let count = target.len().min(source.len());
        target[..count].copy_from_slice(&source[..count]);
        target[count..].fill(0);
        Ok(())
    }

    /// Come `read` di un file: meno byte di quelli chiesti solo alla fine. Prima serve [`Self::refresh`].
    pub(crate) fn read(&self, position: u64, target: &mut [u8]) -> usize {
        let rest = self.length.get().saturating_sub(position);
        let count = target
            .len()
            .min(usize::try_from(rest).unwrap_or(usize::MAX));
        let content = self.content.borrow();
        let source = usize::try_from(position).unwrap_or(usize::MAX);
        let source = content.get(source..).unwrap_or_default();
        let copied = count.min(source.len());
        target[..copied].copy_from_slice(&source[..copied]);
        target[copied..count].fill(0);
        count
    }

    /// Scrive `source`, che appartiene alla memoria del programma o no, e allunga il file se serve.
    pub(crate) fn write(
        &self,
        memory: &mut Memory,
        position: u64,
        source: &[u8],
    ) -> Result<usize, Errno> {
        let start = usize::try_from(position).map_err(|_| Errno::TooLarge)?;
        let end = start.checked_add(source.len()).ok_or(Errno::TooLarge)?;
        self.refresh(memory)?;
        let mut content = self.content.borrow_mut();
        if end > content.len() {
            let missing = end - content.len();
            content.try_reserve(missing).map_err(|_| Errno::NoMemory)?;
            content.resize(end, 0);
        }
        content[start..end].copy_from_slice(source);
        self.length.set(self.length.get().max(end as u64));
        if let Some((first, last)) = self.place.get() {
            let seen = (last - first).min(end as u64);
            if position < seen {
                memory
                    .write(first + position, seen - position)?
                    .copy_from_slice(&content[start..seen as usize]);
            }
        }
        Ok(source.len())
    }
}

impl Memory {
    /// Mostra al programma una parte del file e ne restituisce l'indirizzo. Si può sempre modificare: un'altra
    /// parte del programma può vedere gli stessi indirizzi e averne bisogno.
    pub(crate) fn show(
        &mut self,
        file: &Rc<MemoryFile>,
        position: u64,
        length: u64,
    ) -> Result<u64, Errno> {
        if length == 0 || !position.is_multiple_of(PAGE) {
            return Err(Errno::Invalid);
        }
        let end = position.checked_add(length).and_then(round_up);
        let end = end.ok_or(Errno::NoMemory)?;
        let index = file.place.get().and_then(|(start, last)| {
            let mut views = self.views.iter();
            views.position(|view| view.whole == (start..last))
        });
        let index = match index {
            Some(index) if self.extend(index, file, end)? => index,
            _ => self.place(file, end)?,
        };
        let view = &mut self.views[index];
        let start = view.whole.start + position;
        view.used.push(start..view.whole.start + end);
        Ok(start)
    }

    /// Fa vedere un file per almeno `length` byte allo stesso posto. Falso se non c'è spazio.
    fn extend(&mut self, index: usize, file: &Rc<MemoryFile>, length: u64) -> Result<bool, Errno> {
        let View { whole, spare, .. } = &self.views[index];
        let (whole, spare) = (whole.clone(), *spare);
        if whole.end - whole.start >= length {
            return Ok(true);
        }
        let length = round_up(file.length.get())
            .ok_or(Errno::NoMemory)?
            .max(length);
        let end = whole.start.checked_add(length).ok_or(Errno::NoMemory)?;
        if end > spare {
            return Ok(false);
        }
        self.protect(&(whole.end..end), READ_WRITE)?;
        self.views[index].whole.end = end;
        file.place.set(Some((whole.start, end)));
        Ok(true)
    }

    /// Porta il file tra gli indirizzi del programma, con spazio per almeno `length` byte. Se era altrove, gli
    /// indirizzi di prima restano ma non lo rappresentano più: il programma sta per toglierli.
    fn place(&mut self, file: &Rc<MemoryFile>, length: u64) -> Result<usize, Errno> {
        let has_grown = file.place.get().is_some();
        file.refresh(self)?;
        let length = round_up(file.length.get())
            .ok_or(Errno::NoMemory)?
            .max(length);
        let spacious =
            has_grown.then(|| self.find(length.checked_add(SPARE).ok_or(Errno::NoMemory)?));
        let (start, spare) = match spacious {
            Some(Ok(all)) => {
                self.add(all.clone(), Access::default())?;
                let start = all.start..all.start + length;
                self.protect(&start, READ_WRITE)?;
                (start, all.end)
            }
            _ => {
                let start = self.find(length)?;
                self.add(start.clone(), READ_WRITE)?;
                (start.clone(), start.end)
            }
        };
        let content = file.content.take();
        self.write(start.start, content.len() as u64)?
            .copy_from_slice(&content);
        file.place.set(Some((start.start, start.end)));
        self.views.push(View {
            file: Rc::downgrade(file),
            whole: start,
            spare,
            used: Vec::new(),
        });
        Ok(self.views.len() - 1)
    }

    /// Il programma non vuole più vedere questi indirizzi. Restituisce quelli che non riguardano alcun file.
    pub(crate) fn hide(&mut self, range: &Range<u64>) -> Result<Vec<Range<u64>>, Errno> {
        self.give_back(range)?;
        let mut rest = vec![range.clone()];
        let mut hidden = Vec::new();
        for view in &mut self.views {
            if !overlap(&view.whole, range) {
                continue;
            }
            rest = (rest.iter())
                .flat_map(|part| outside(part, &view.whole))
                .collect();
            view.used = (view.used.iter())
                .flat_map(|part| outside(part, range))
                .collect();
            if view.used.is_empty() {
                hidden.push(view.whole.clone());
            }
        }
        for whole in hidden {
            // Il programma può aver tolto i permessi, che servono a chi leggerà il file.
            self.protect(&whole, READ_WRITE)?;
        }
        self.forget_closed()?;
        Ok(rest)
    }

    /// Libera gli indirizzi dei file che nessuno vede né tiene più aperti.
    pub(crate) fn forget_closed(&mut self) -> Result<(), Errno> {
        self.forget(|view| {
            let place = view.file.upgrade().and_then(|file| file.place.get());
            place != Some((view.whole.start, view.whole.end))
        })
    }

    /// Libera anche quelli dei file aperti che il programma non vede, se vuole usare proprio `range`.
    pub(crate) fn vacate(&mut self, range: &Range<u64>) -> Result<(), Errno> {
        self.give_back(range)?;
        self.forget(|view| overlap(&view.whole, range))
    }

    /// Il programma ha scelto indirizzi tra quelli tenuti liberi: tornano a sua disposizione.
    fn give_back(&mut self, range: &Range<u64>) -> Result<(), Errno> {
        for index in 0..self.views.len() {
            let View { whole, spare, .. } = &mut self.views[index];
            let free = whole.end..*spare;
            if overlap(&free, range) {
                *spare = whole.end;
                self.remove(&free)?;
            }
        }
        Ok(())
    }

    /// Toglie le parti scelte da `is_chosen`, tra quelle che il programma non vede.
    fn forget(&mut self, is_chosen: impl Fn(&View) -> bool) -> Result<(), Errno> {
        while let Some(index) =
            (self.views.iter()).position(|view| view.used.is_empty() && is_chosen(view))
        {
            let whole = self.views[index].whole.clone();
            let all = whole.start..self.views[index].spare;
            if let Some(file) = self.views[index].file.upgrade()
                && file.place.get() == Some((whole.start, whole.end))
            {
                file.refresh(self)?;
                file.place.set(None);
            }
            self.views.swap_remove(index);
            self.remove(&all)?;
        }
        Ok(())
    }

    /// Il file che si vede a un indirizzo, e la posizione al suo interno.
    pub(crate) fn seen_at(&self, address: u64) -> Option<(Rc<MemoryFile>, u64)> {
        let mut views = self.views.iter();
        let view = views.find(|view| view.whole.contains(&address))?;
        Some((view.file.upgrade()?, address - view.whole.start))
    }
}
