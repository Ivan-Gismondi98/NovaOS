//! Attese su molti file insieme, come `epoll`.
//!
//! Con `EPOLLET` il programma vuole sapere solo le novità. Qui un evento già comunicato torna tale dopo ogni
//! operazione sul file nello stesso verso: può ripetersi una volta di troppo, ma non può andare perso.

use alloc::rc::{Rc, Weak};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use nova_linux_abi::Errno;

use crate::files::{Files, OUTPUT, Open};

/// Opzioni di un'attesa.
const ONCE: u32 = 1 << 30;
const ONLY_NEWS: u32 = 1 << 31;

struct Watch {
    file: u64,
    open: Weak<Open>,
    options: u32,
    /// Valore scelto dal programma, che ritrova negli eventi.
    data: u64,
    /// Operazioni già eseguite sul file quando il programma ha saputo che era pronto, in lettura e in scrittura.
    told: [Option<u64>; 2],
    is_active: bool,
}

#[derive(Default)]
pub(crate) struct Poll(RefCell<Vec<Watch>>);

/// Richieste di `epoll_ctl`.
pub(crate) enum Change {
    Add(u32, u64),
    Replace(u32, u64),
    Remove,
}

impl Watch {
    /// Gli eventi che il programma non conosce ancora, tra quelli indicati.
    fn unknown(&self, open: &Open, events: u16) -> u16 {
        if self.options & ONLY_NEWS == 0 {
            return events;
        }
        let [reads, writes] = &open.operations;
        let is_known = |index: usize, count: &Cell<u64>| self.told[index] == Some(count.get());
        let mut events = events;
        if is_known(0, reads) {
            // Errori e chiusure si comunicano insieme a ciò che si può leggere.
            events &= OUTPUT;
        }
        if is_known(1, writes) {
            events &= !OUTPUT;
        }
        events
    }

    fn wanted(&self) -> u16 {
        self.options as u16
    }
}

impl Poll {
    pub(crate) fn change(&self, file: u64, open: &Rc<Open>, change: &Change) -> Result<(), Errno> {
        let mut watches = self.0.borrow_mut();
        watches.retain(|watch| watch.open.strong_count() > 0);
        let position = watches
            .iter()
            .position(|watch| watch.file == file && watch.open.as_ptr() == Rc::as_ptr(open));
        let new = |options, data| Watch {
            file,
            open: Rc::downgrade(open),
            options,
            data,
            told: [None; 2],
            is_active: true,
        };
        match (change, position) {
            (Change::Add(..), Some(_)) => return Err(Errno::Exists),
            (&Change::Add(options, data), None) => watches.push(new(options, data)),
            (_, None) => return Err(Errno::NotFound),
            (&Change::Replace(options, data), Some(index)) => watches[index] = new(options, data),
            (Change::Remove, Some(index)) => drop(watches.remove(index)),
        }
        Ok(())
    }

    /// Al massimo `limit` eventi, con il valore scelto dal programma. Con `peeks` restano da comunicare.
    pub(crate) fn collect(&self, files: &Files, limit: usize, peeks: bool) -> Vec<(u32, u64)> {
        let mut watches = self.0.borrow_mut();
        let mut ready = Vec::new();
        let mut last = 0;
        for (index, watch) in watches.iter_mut().enumerate() {
            let Some(open) = watch.open.upgrade().filter(|_| watch.is_active) else {
                continue;
            };
            if ready.len() == limit {
                break;
            }
            let events = files.events(&open, watch.wanted());
            if watch.unknown(&open, events) == 0 {
                continue;
            }
            ready.push((events.into(), watch.data));
            last = index + 1;
            if !peeks {
                for (told, (event, count)) in
                    (watch.told.iter_mut()).zip([!OUTPUT, OUTPUT].into_iter().zip(&open.operations))
                {
                    if events & event != 0 {
                        *told = Some(count.get());
                    }
                }
                watch.is_active = watch.options & ONCE == 0;
            }
        }
        if ready.len() == limit && !peeks {
            // La prossima volta tocca prima agli altri.
            watches.rotate_left(last);
        }
        ready
    }

    /// Tutti i suoi file.
    pub(crate) fn watched(&self) -> Vec<*const Open> {
        self.0
            .borrow()
            .iter()
            .map(|watch| watch.open.as_ptr())
            .collect()
    }

    /// I file da attendere, con gli eventi che il programma non conosce ancora.
    pub(crate) fn waited(&self) -> Vec<(Rc<Open>, u16)> {
        let watches = self.0.borrow();
        let active = watches.iter().filter(|watch| watch.is_active);
        active
            .filter_map(|watch| {
                let open = watch.open.upgrade()?;
                let wanted = watch.unknown(&open, watch.wanted());
                (wanted != 0).then_some((open, wanted))
            })
            .collect()
    }
}
