//! Le funzioni con cui il programma legge l'ora senza chiamare il sistema, vedere [`nova_linux_abi::clock_library`].
//!
//! Le esegue un thread del programma, sul proprio stack e senza il blocco: non usano lo stato del processo.

use nova_linux_abi::{CLOCK_FUNCTIONS, Errno};

use crate::calls::{clock, seconds_and_nanoseconds};

/// Nell'ordine di [`CLOCK_FUNCTIONS`].
pub(crate) fn addresses() -> [u64; CLOCK_FUNCTIONS.len()] {
    [
        clock_gettime as *const () as u64,
        gettimeofday as *const () as u64,
        time as *const () as u64,
    ]
}

/// Con questa risposta la libreria C prova con la chiamata ordinaria.
const UNKNOWN: i64 = -(Errno::NoCall as i64);

/// # Safety
///
/// Gli indirizzi, qui e sotto, sono quelli scelti dal programma: se sono sbagliati termina, come su Linux.
unsafe extern "C" fn clock_gettime(id: u32, target: *mut [u64; 2]) -> i64 {
    let Ok(time) = clock(id.into()) else {
        return UNKNOWN;
    };
    // SAFETY: garantito da chi chiama.
    unsafe { target.write_unaligned(seconds_and_nanoseconds(time)) };
    0
}

unsafe extern "C" fn gettimeofday(target: *mut [u64; 2], _zone: u64) -> i64 {
    let Ok(now) = clock(0) else {
        return UNKNOWN;
    };
    if !target.is_null() {
        // SAFETY: garantito da chi chiama.
        unsafe { target.write_unaligned([now.as_secs(), now.subsec_micros().into()]) };
    }
    0
}

unsafe extern "C" fn time(target: *mut u64) -> i64 {
    let Ok(now) = clock(0) else {
        return UNKNOWN;
    };
    if !target.is_null() {
        // SAFETY: garantito da chi chiama.
        unsafe { target.write_unaligned(now.as_secs()) };
    }
    now.as_secs() as i64
}
