//! Supporto di NOVA OS.
//!
//! Non contiene chiamate al kernel: usa i crate `nova-rt` e `nova-program` del progetto.

use crate::io;

mod environment;

pub(crate) use environment::{Folder, environment, open_folder};

use nova_program::files;
use nova_rt::CallError;

/// Il kernel allinea lo stack a 16 byte, ma una funzione se lo aspetta dopo una `call`.
#[cfg(not(test))]
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    crate::arch::naked_asm!("call {start}", "ud2", start = sym start)
}

/// Il primo argomento distingue i servizi, il secondo è libero; il terzo è il canale con i dati di avvio oppure, per un
/// servizio, quello del suo gestore.
#[cfg(not(test))]
extern "C" fn start(kind: u64, _: u64, channel: u64) -> ! {
    unsafe extern "C" {
        fn main(argc: isize, argv: *const *const u8) -> i32;
    }

    // SAFETY: il thread non ha ancora usato dati propri.
    unsafe { crate::sys::thread_local::key::init_thread() };
    environment::init(kind, channel);
    // SAFETY: `main` è generata dal compilatore, e non legge gli argomenti su questo sistema.
    let code = unsafe { main(0, crate::ptr::null()) };
    crate::sys::exit::exit(code)
}

// SAFETY: must be called only once during runtime initialization.
// NOTE: `start` ha già preparato tutto.
pub unsafe fn init(_argc: isize, _argv: *const *const u8, _sigpipe: u8) {}

// SAFETY: must be called only once during runtime cleanup.
// NOTE: this is not guaranteed to run, for example when the program aborts.
pub unsafe fn cleanup() {}

pub fn unsupported<T>() -> io::Result<T> {
    Err(unsupported_err())
}

pub fn unsupported_err() -> io::Error {
    io::Error::UNSUPPORTED_PLATFORM
}

pub fn abort_internal() -> ! {
    core::intrinsics::abort()
}

/// Gli errori del kernel conservano il proprio numero, quelli dei file partono da qui.
pub(crate) const FIRST_FILE_ERROR: i32 = 256;

pub(crate) fn call_error(error: CallError) -> io::Error {
    io::Error::from_raw_os_error(error as i32)
}

pub(crate) fn file_error(error: files::Error) -> io::Error {
    match error {
        files::Error::Refused(error) => {
            io::Error::from_raw_os_error(FIRST_FILE_ERROR + i32::from(error.to_byte()))
        }
        files::Error::Call(CallError::Closed) => {
            io::const_error!(io::ErrorKind::NotConnected, "the file service is not running")
        }
        files::Error::Call(error) => call_error(error),
        files::Error::Reply => {
            io::const_error!(io::ErrorKind::InvalidData, "invalid reply from the file service")
        }
    }
}
