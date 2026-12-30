//! Altri thread dello stesso programma.

use core::ptr;
use core::sync::atomic::AtomicU32;
use core::time::Duration;

use nova_abi::{Call, CallError, THREAD_VERSION, ThreadHeader};

use crate::arch::begin;
use crate::call;
use crate::ipc::{Handle, nanoseconds, simple};

/// Thread avviato. Eliminare questo valore non lo ferma. Si può passare a [`crate::ipc::wait`], che ne
/// attende la fine.
#[derive(Debug)]
pub struct Thread(pub Handle);

impl Thread {
    /// Esegue `entry` in un nuovo thread, con uno stack di `stack_pages` pagine; zero indica la
    /// dimensione predefinita. Il kernel protegge lo stack e lo riprende alla fine.
    ///
    /// # Safety
    ///
    /// `entry` deve poter usare `argument` da un altro thread, anche dopo la fine di questo.
    pub unsafe fn start(
        stack_pages: u32,
        entry: extern "C" fn(usize) -> !,
        argument: usize,
    ) -> Result<Self, CallError> {
        let header = ThreadHeader {
            version: THREAD_VERSION,
            stack_pages,
            entry: begin as *const () as u64,
            arguments: [entry as *const () as u64, argument as u64],
        };
        let address = ptr::from_ref(&header).addr() as u64;
        // SAFETY: il kernel legge soltanto la struttura; per il resto garantisce chi chiama.
        let number = unsafe { call(Call::CreateThread as u64, [address, 0, 0]) }?;
        Handle::from_raw(number).map(Self).ok_or(CallError::Handle)
    }
}

/// Termina il thread corrente. L'ultimo chiude il programma, con codice zero.
///
/// # Safety
///
/// Lo stack del thread sparisce: nessun altro deve averne riferimenti.
pub unsafe fn exit() -> ! {
    let _ = simple(Call::ExitThread, 0, 0);
    // Il kernel non ritorna da questa chiamata.
    loop {
        core::hint::spin_loop();
    }
}

/// Attende [`wake`] sullo stesso valore, se questo è ancora `expected`. Può finire anche senza
/// motivo.
pub fn wait(value: &AtomicU32, expected: u32, timeout: Option<Duration>) -> Result<(), CallError> {
    let arguments = [
        value.as_ptr().addr() as u64,
        expected.into(),
        nanoseconds(timeout),
    ];
    // SAFETY: il kernel legge soltanto il valore.
    unsafe { call(Call::WaitAddress as u64, arguments) }.map(drop)
}

/// Come [`wake`], ma risveglia al massimo `limit` thread, diverso da zero, e restituisce quanti ne attendevano.
pub fn wake_up_to(value: &AtomicU32, limit: u64) -> u64 {
    simple(Call::WakeAddress, value.as_ptr().addr() as u64, limit).unwrap_or(0)
}

/// Risveglia i thread in attesa su questo valore. Va chiamata dopo averlo cambiato.
pub fn wake(value: &AtomicU32) {
    let _ = simple(Call::WakeAddress, value.as_ptr().addr() as u64, 0);
}

/// Come [`wake`], ma risveglia un solo thread.
pub fn wake_one(value: &AtomicU32) {
    let _ = simple(Call::WakeAddress, value.as_ptr().addr() as u64, 1);
}

/// Stabilisce il registro dei dati del thread corrente: la base di `fs` su x86-64, `TPIDR_EL0` su ARM64.
///
/// # Safety
///
/// Il codice che usa quel registro deve trovarvi i dati che si aspetta, finché il thread non finisce.
pub unsafe fn set_pointer(address: *mut u8) -> Result<(), CallError> {
    simple(
        Call::SetThreadPointer,
        address.expose_provenance() as u64,
        0,
    )
    .map(drop)
}
