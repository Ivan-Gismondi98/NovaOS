//! Libreria di base dei programmi di NOVA OS.
//!
//! **Interfaccia provvisoria.** Il kernel non esegue ancora programmi installati: oggi la usa solo
//! il programma di prova.

#![no_std]

use core::fmt;
#[cfg(target_os = "none")]
use core::panic::PanicInfo;
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicPtr, Ordering};
use core::time::Duration;

#[cfg_attr(target_arch = "aarch64", path = "aarch64.rs")]
#[cfg_attr(target_arch = "x86_64", path = "x86_64.rs")]
mod arch;
pub mod device;
pub mod heap;
pub mod ipc;
pub mod memory;
pub mod pipe;
pub mod placed;
pub mod process;
pub mod queue;
pub mod thread;

pub use nova_abi::{
    CONTIGUOUS_MEMORY, Call, CallError, MAX_DATA, MAX_HANDLES, MAX_LOG, MAX_PROGRAM,
    MAX_SHARED_MEMORY, MAX_SHARED_PAGES, MAX_WAIT, MEMORY_BLOCK, PLACED_END, PLACED_START,
    PlacedAccess, RESUME, Rights, ScreenMode,
};

/// Codice di uscita dopo un panic, lo stesso dei programmi Rust su altri sistemi.
#[cfg(target_os = "none")]
const PANIC_EXIT_CODE: u32 = 101;

/// Chiama il kernel con valori qualsiasi. Le altre funzioni sono più comode e sicure.
///
/// # Safety
///
/// La chiamata non deve togliere memoria ancora in uso, come può fare [`Call::Unmap`], né scrivere
/// in memoria del programma che altri stanno usando, come può fare [`Call::Receive`].
pub unsafe fn call(number: u64, arguments: [u64; 3]) -> Result<u64, CallError> {
    // SAFETY: garantito da chi chiama.
    let result = unsafe { arch::call(number, arguments) };
    nova_abi::decode(result)
}

pub fn exit(code: u32) -> ! {
    // SAFETY: la chiamata non toglie memoria: il programma finisce qui.
    let _ = unsafe { call(Call::Exit as u64, [code.into(), 0, 0]) };
    // Il kernel non ritorna da questa chiamata.
    loop {
        core::hint::spin_loop();
    }
}

/// Scrive un messaggio nel registro del kernel, al massimo [`MAX_LOG`] byte senza caratteri di
/// controllo.
pub fn log(text: &str) -> Result<(), CallError> {
    let arguments = [text.as_ptr().addr() as u64, text.len() as u64, 0];
    // SAFETY: la chiamata legge soltanto il testo.
    unsafe { call(Call::Log as u64, arguments) }.map(drop)
}

/// Come [`log`], ma compone il testo. Ciò che supera [`MAX_LOG`] byte viene tagliato.
pub fn log_format(arguments: fmt::Arguments<'_>) -> Result<(), CallError> {
    let mut line = Line {
        buffer: [0; MAX_LOG],
        length: 0,
    };
    // L'errore indica solo che il testo è stato tagliato.
    let _ = fmt::write(&mut line, arguments);
    log(core::str::from_utf8(&line.buffer[..line.length]).unwrap_or_default())
}

struct Line {
    buffer: [u8; MAX_LOG],
    length: usize,
}

impl fmt::Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = text.floor_char_boundary(MAX_LOG - self.length);
        self.buffer[self.length..self.length + end].copy_from_slice(&text.as_bytes()[..end]);
        self.length += end;
        if end == text.len() {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}

pub fn yield_now() {
    // SAFETY: la chiamata non usa memoria. Non può fallire.
    let _ = unsafe { call(Call::Yield as u64, [0; 3]) };
}

pub fn sleep(duration: Duration) -> Result<(), CallError> {
    let nanoseconds = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
    // SAFETY: la chiamata non usa memoria.
    unsafe { call(Call::Sleep as u64, [nanoseconds, 0, 0]) }.map(drop)
}

/// Tempo trascorso dall'avvio del sistema.
#[must_use]
pub fn now() -> Duration {
    // SAFETY: la chiamata non usa memoria.
    let result = unsafe { call(Call::Now as u64, [0; 3]) };
    Duration::from_nanos(result.unwrap_or(0))
}

/// Tempo trascorso dal 1970, con la precisione di un secondo. Assente se la macchina non conosce la
/// data.
#[must_use]
pub fn date() -> Option<Duration> {
    // SAFETY: la chiamata non usa memoria.
    let result = unsafe { call(Call::Date as u64, [0; 3]) };
    result.ok().map(Duration::from_nanos)
}

/// Aggiunge questi secondi alla data letta all'avvio, al posto della correzione precedente. Vale per tutti i programmi,
/// e serve l'handle dell'intero computer con il diritto [`Rights::WRITE`].
pub fn correct_date(machine: &ipc::Handle, seconds: i64) -> Result<(), CallError> {
    // SAFETY: la chiamata non usa memoria.
    unsafe {
        call(
            Call::CorrectDate as u64,
            [machine.raw(), seconds.cast_unsigned(), 0],
        )
    }
    .map(drop)
}

/// Cambia il profilo di sistema, per tutti i programmi. Serve l'handle dell'intero computer con il diritto
/// [`Rights::WRITE`].
pub fn set_profile(machine: &ipc::Handle, profile: process::Profile) -> Result<(), CallError> {
    let arguments = [machine.raw(), profile as u64, 0];
    // SAFETY: la chiamata non usa memoria.
    unsafe { call(Call::SetProfile as u64, arguments) }.map(drop)
}

/// Indica l'applicazione che l'utente sta usando, o nessuna: conta con il profilo [`process::Profile::Gaming`]. Falso se il
/// processo è finito, o se fa parte di un'altra applicazione perché non ha limiti propri. Serve l'handle dell'intero computer con il diritto [`Rights::FOCUS`]; quello dell'applicazione può non averne.
pub fn set_focus(
    machine: &ipc::Handle,
    application: Option<&ipc::Handle>,
) -> Result<bool, CallError> {
    let application = application.map_or(0, ipc::Handle::raw);
    // SAFETY: la chiamata non usa memoria.
    unsafe { call(Call::SetFocus as u64, [machine.raw(), application, 0]) }
        .map(|is_set| is_set != 0)
}

/// Vero se il computer prevede la sospensione. Serve l'handle dell'intero computer con il diritto [`Rights::WRITE`].
pub fn can_suspend(machine: &ipc::Handle) -> Result<bool, CallError> {
    // SAFETY: la chiamata non usa memoria.
    match unsafe { call(Call::Suspend as u64, [machine.raw(), 0, 0]) } {
        Ok(_) => Ok(true),
        Err(CallError::Unavailable) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Sospende il computer e ritorna dopo il risveglio. L'errore è [`CallError::Busy`] se un programma usa un dispositivo.
/// Serve lo stesso handle di [`can_suspend`].
pub fn suspend(machine: &ipc::Handle) -> Result<(), CallError> {
    // SAFETY: la chiamata non usa memoria.
    unsafe { call(Call::Suspend as u64, [machine.raw(), 1, 0]) }.map(drop)
}

/// Riempie `target` con numeri casuali, adatti anche alla sicurezza: quelli del processore o, se non ne offre, quelli
/// raccolti dal kernel. L'errore è [`CallError::Unavailable`] se nessuno dei due ne ha.
pub fn random(target: &mut [u8]) -> Result<(), CallError> {
    if !arch::has_random() {
        return kernel_random(target);
    }
    for part in target.chunks_mut(8) {
        // Il generatore può non averne di pronti, ma solo per pochi tentativi.
        let value = (0..32).find_map(|_| arch::random());
        let value = value.ok_or(CallError::Unavailable)?;
        part.copy_from_slice(&value.to_ne_bytes()[..part.len()]);
    }
    Ok(())
}

fn kernel_random(target: &mut [u8]) -> Result<(), CallError> {
    for part in target.chunks_mut(nova_abi::MAX_RANDOM) {
        let arguments = [
            part.as_mut_ptr().expose_provenance() as u64,
            part.len() as u64,
            0,
        ];
        // SAFETY: il kernel scrive solo nei byte indicati, prestati in modo esclusivo.
        unsafe { call(Call::Random as u64, arguments) }?;
    }
    Ok(())
}

/// Chiede memoria azzerata. `length` è in byte, multiplo di 4096.
pub fn map(length: usize) -> Result<NonNull<u8>, CallError> {
    // SAFETY: la chiamata aggiunge soltanto memoria.
    let address = unsafe { call(Call::Map as u64, [length as u64, 0, 0]) }?;
    NonNull::new(ptr::with_exposed_provenance_mut(address as usize)).ok_or(CallError::Memory)
}

/// Restituisce memoria ottenuta con [`map`].
///
/// # Safety
///
/// Nessuno deve più usarla.
pub unsafe fn unmap(start: NonNull<u8>, length: usize) -> Result<(), CallError> {
    let arguments = [start.addr().get() as u64, length as u64, 0];
    // SAFETY: garantito da chi chiama.
    unsafe { call(Call::Unmap as u64, arguments) }.map(drop)
}

// La libreria standard ha il proprio.
// I programmi con la libreria standard hanno già il suo.
#[cfg(target_os = "none")]
#[panic_handler]
fn on_panic(info: &PanicInfo<'_>) -> ! {
    if let Some(location) = info.location() {
        let _ = log_format(format_args!("[PANIC] {location}: {}", info.message()));
    }
    let action = LAST_ACTION.swap(ptr::null_mut(), Ordering::AcqRel);
    if !action.is_null() {
        // SAFETY: l'indirizzo viene da `before_panic_exit`, che accetta solo funzioni di questo tipo.
        let action = unsafe { core::mem::transmute::<*mut (), fn()>(action) };
        action();
    }
    exit(PANIC_EXIT_CODE)
}

static LAST_ACTION: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Dopo un panic esegue `action` prima di terminare il programma. Non deve usare lo heap né attendere altri thread: non si
/// sa in che punto fosse il programma. Un secondo panic non la esegue di nuovo.
pub fn before_panic_exit(action: fn()) {
    LAST_ACTION.store(action as *mut (), Ordering::Release);
}
