//! Ciò che un programma per Linux si aspetta dal sistema, senza chiamate a NOVA OS: si prova su Linux.
//!
//! Il file e gli argomenti possono essere ostili. Un errore qui danneggia solo il processo che esegue il
//! programma.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod addresses;
mod alsa;
mod areas;
mod calls;
mod clock;
mod dialogs;
mod executable;
mod filter;
mod machine;
mod names;
mod paths;
mod records;
mod sound;
mod stack;
mod system;
mod wake;

pub use addresses::{IPV4, IPV6, MAX_ADDRESS, address_family, read_address, write_address};
pub use alsa::{PARAMETERS_LENGTH, SoundPlan, choose_parameters, refine_parameters};
pub use areas::{Action, Area, Areas, NoSpace};
pub use calls::{Errno, encode, name, number};
pub use clock::{CLOCK_ADDRESSES, SIGNAL_RETURN, clock_library};
pub use dialogs::{DIALOGS_PATH, Dialog, Endings, ending};
pub use executable::{Executable, ProgramError, Segment};
pub use filter::{Filter, FilteredCall, INSTRUCTION, MAX_FILTER, Verdict, judge};
pub use machine::Machine;
pub use names::{Failure, Question};
pub use paths::{MAX_PATH, Paths, Place, absolute};
pub use records::{FileKind, FileRecord, push_entry};
pub use sound::{Frame, Samples, SoundFormat, SoundReader, SoundWriter};
pub use stack::{Auxiliary, Start, TooLong};
pub use system::{ProcessRecord, descriptor, memory_map, own_path, system_file};
pub use wake::WakeRule;

/// Byte di una pagina.
pub const PAGE: u64 = 4096;

/// Nome con cui chi avvia un programma gli consegna una memoria condivisa.
pub const SHARED_SERVICE: &str = "memoria-condivisa";
/// Dispositivo in cui il programma la trova. Si scrive soltanto, con `pwrite`.
pub const SHARED_PATH: &str = "/dev/nova/memoria";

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

    /// Contrario di [`Self::from_protection`].
    #[must_use]
    pub fn protection(self) -> u64 {
        u64::from(self.read) | u64::from(self.write) << 1 | u64::from(self.execute) << 2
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
