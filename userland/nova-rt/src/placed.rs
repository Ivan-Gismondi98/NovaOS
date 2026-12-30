//! Memoria a indirizzi scelti dal programma e istruzioni `syscall`: servono a chi esegue programmi di altri
//! sistemi, in un processo avviato con [`crate::process::Launch::can_place`].

use core::ptr;
use core::time::Duration;

use nova_abi::{Call, INTERRUPTION, PagesHeader, PlacedAccess, Rights};

use crate::ipc::{Event, Handle, simple};
use crate::{CallError, call};

/// Aggiunge memoria azzerata dove non ce n'è ancora. Ogni pagina si occupa al primo uso, che termina il
/// programma se ha finito le proprie.
pub fn place(address: usize, length: usize, access: PlacedAccess) -> Result<(), CallError> {
    let arguments = [address as u64, length as u64, access.encode()];
    // SAFETY: la chiamata aggiunge soltanto memoria, in un'area che il resto del programma non usa.
    unsafe { call(Call::PlaceMemory as u64, arguments) }.map(drop)
}

/// Memoria che più processi possono usare insieme, a indirizzi scelti da loro. Ogni pagina si occupa al primo uso.
#[derive(Debug)]
pub struct SharedPages(pub Handle);

impl SharedPages {
    pub fn new() -> Result<Self, CallError> {
        let number = simple(Call::CreatePages, 0, 0)?;
        Handle::from_raw(number).map(Self).ok_or(CallError::Handle)
    }

    /// Altro handle per la stessa memoria.
    pub fn try_clone(&self) -> Result<Self, CallError> {
        let rights = Rights::READ | Rights::WRITE | Rights::TRANSFER | Rights::DUPLICATE;
        self.0.duplicate(rights).map(Self)
    }

    /// Rende definitivo il contenuto, che da allora si può anche eseguire, vedere [`Call::SealPages`].
    pub fn seal(&self) -> Result<(), CallError> {
        simple(Call::SealPages, self.0.raw(), 0).map(drop)
    }

    /// Come [`place`], per la parte che inizia dalla pagina `first`. La si cambia e si toglie allo stesso modo, e resta
    /// anche dopo la fine di questo valore.
    pub fn place(
        &self,
        first: u64,
        address: usize,
        length: usize,
        access: PlacedAccess,
    ) -> Result<(), CallError> {
        let header = PagesHeader {
            handle: self.0.raw(),
            address: address as u64,
            length: length as u64,
            first,
            access: access.encode(),
        }
        .to_bytes();
        let arguments = [header.as_ptr().addr() as u64, 0, 0];
        // SAFETY: la chiamata aggiunge soltanto memoria, in un'area che il resto del programma non usa.
        unsafe { call(Call::PlacePages as u64, arguments) }.map(drop)
    }
}

/// Cambia i permessi di memoria ottenuta con [`place`].
///
/// # Safety
///
/// Nessun riferimento deve contare sui permessi precedenti.
pub unsafe fn protect(
    address: usize,
    length: usize,
    access: PlacedAccess,
) -> Result<(), CallError> {
    let arguments = [address as u64, length as u64, access.encode()];
    // SAFETY: garantito da chi chiama.
    unsafe { call(Call::ProtectMemory as u64, arguments) }.map(drop)
}

/// Toglie memoria ottenuta con [`place`], anche solo in parte.
///
/// # Safety
///
/// Nessuno deve più usarla.
pub unsafe fn remove(address: usize, length: usize) -> Result<(), CallError> {
    // SAFETY: garantito da chi chiama.
    unsafe { call(Call::Unmap as u64, [address as u64, length as u64, 0]) }.map(drop)
}

/// Porta a `entry` le istruzioni `syscall` di questo thread, vedere [`Call::RedirectCalls`]. Con zero
/// tornano a essere un errore.
///
/// # Safety
///
/// `entry` deve rispettare le regole della chiamata. `stack` deve essere la fine di uno stack riservato a
/// `entry` e allineato come questa richiede.
pub unsafe fn redirect_calls(entry: usize, stack: usize) -> Result<(), CallError> {
    let arguments = [entry as u64, stack as u64, 0];
    // SAFETY: garantito da chi chiama.
    unsafe { call(Call::RedirectCalls as u64, arguments) }.map(drop)
}

/// Dove si trovava un programma quando è stato interrotto.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub instruction: u64,
    pub stack: u64,
    pub flags: u64,
}

/// Porta questo thread a `entry` quando è segnalato uno degli eventi o arriva `deadline`, solo mentre esegue la
/// memoria di [`place`], vedere [`Call::InterruptProgram`]. Gli eventi restano in uso anche se gli handle si
/// chiudono.
///
/// # Safety
///
/// `entry` deve conservare tutti i registri, e riprendere da ciò che indica [`interrupted`]. Il suo stack è quello di
/// [`redirect_calls`], che va chiamata prima.
pub unsafe fn interrupt_on(
    entry: usize,
    events: [Option<&Event>; 2],
    deadline: Option<Duration>,
) -> Result<(), CallError> {
    let [first, second] = events.map(|event| event.map_or(0, |event| event.0.raw()));
    let deadline = deadline.map_or(u64::MAX, |time| {
        time.as_nanos().try_into().unwrap_or(u64::MAX)
    });
    let numbers: [u64; INTERRUPTION] = [first, second, deadline];
    let arguments = [entry as u64, ptr::from_ref(&numbers).addr() as u64, 0];
    // SAFETY: garantito da chi chiama; il kernel legge soltanto i numeri.
    unsafe { call(Call::InterruptProgram as u64, arguments) }.map(drop)
}

/// L'ultima interruzione di questo thread.
#[must_use]
pub fn interrupted() -> Position {
    let mut numbers = [0_u64; 3];
    let address = ptr::from_mut(&mut numbers).addr() as u64;
    // SAFETY: il kernel scrive soltanto i numeri. L'indirizzo è valido, quindi non ci sono errori.
    let _ = unsafe { call(Call::GetInterrupted as u64, [address, 0, 0]) };
    let [instruction, stack, flags] = numbers;
    Position {
        instruction,
        stack,
        flags,
    }
}
