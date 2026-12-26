//! Ciò che un programma Linux x86-64 si aspetta dal sistema, senza chiamate a NOVA OS: si prova su Linux.
//!
//! Il file e gli argomenti possono essere ostili. Un errore qui danneggia solo il processo che esegue il
//! programma.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod areas;
mod calls;
mod executable;
mod paths;
mod records;
mod stack;

pub use areas::{Action, Area, Areas, NoSpace};
pub use calls::{Errno, encode, name, number};
pub use executable::{Executable, ProgramError, Segment};
pub use paths::{MAX_PATH, Paths, Place, absolute};
pub use records::{FileKind, FileRecord, push_entry};
pub use stack::{Auxiliary, Start, TooLong};

/// Byte di una pagina.
pub const PAGE: u64 = 4096;

/// Permessi di una parte della memoria.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl Access {
    /// Dai bit di `mmap` e `mprotect`. `None` se ce ne sono altri.
    #[must_use]
    pub fn from_protection(bits: u64) -> Option<Self> {
        (bits < 8).then_some(Self {
            read: bits & 1 != 0,
            write: bits & 2 != 0,
            execute: bits & 4 != 0,
        })
    }

    #[must_use]
    pub fn is_none(self) -> bool {
        self == Self::default()
    }

    /// NOVA OS non lo permette.
    #[must_use]
    pub fn is_writable_code(self) -> bool {
        self.write && self.execute
    }
}

/// Il primo multiplo di una pagina da `value` in poi.
#[must_use]
pub fn round_up(value: u64) -> Option<u64> {
    value.checked_next_multiple_of(PAGE)
}
