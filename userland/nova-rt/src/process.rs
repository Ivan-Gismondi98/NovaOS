//! Avvio e controllo di altri programmi.

use nova_abi::{Call, CallError, START_VERSION, StartHeader};

pub use nova_abi::Outcome;

use crate::call;
use crate::ipc::{Handle, simple};

/// Programma che si può avviare.
#[derive(Debug)]
pub struct Program(pub Handle);

impl Program {
    /// Crea un programma da una copia del suo file, che conta tra le pagine di questo processo.
    pub fn from_file(content: &[u8]) -> Result<Self, CallError> {
        let arguments = [content.as_ptr().addr() as u64, content.len() as u64, 0];
        // SAFETY: il kernel legge soltanto il contenuto.
        let number = unsafe { call(Call::CreateProgram as u64, arguments) }?;
        Handle::from_raw(number).map(Self).ok_or(CallError::Handle)
    }

    /// Avvia il programma. `pages` si sottraggono a questo processo finché l'altro non termina;
    /// quelle ancora usate dai suoi discendenti tornano dopo. `handle` passa al nuovo processo.
    pub fn start(
        &self,
        pages: u64,
        arguments: [u64; 2],
        handle: Option<Handle>,
    ) -> Result<Process, CallError> {
        self.start_with_stack(pages, 0, arguments, handle)
    }

    /// Come [`Self::start`], con uno stack di `stack_pages` pagine, comprese in `pages`. Zero indica
    /// la dimensione predefinita.
    pub fn start_with_stack(
        &self,
        pages: u64,
        stack_pages: u32,
        arguments: [u64; 2],
        handle: Option<Handle>,
    ) -> Result<Process, CallError> {
        let header = StartHeader {
            version: START_VERSION,
            stack_pages,
            pages,
            arguments,
            handle: handle.as_ref().map_or(0, Handle::raw),
        };
        let address = core::ptr::from_ref(&header).addr() as u64;
        // SAFETY: il kernel legge soltanto la struttura.
        let result = unsafe { call(Call::Start as u64, [self.0.raw(), address, 0]) };
        let number = result?;
        // Consegnato: non va chiuso qui.
        core::mem::forget(handle);
        Handle::from_raw(number)
            .map(Process)
            .ok_or(CallError::Handle)
    }
}

/// Processo avviato. Eliminare questo valore non lo ferma. Si può passare a [`crate::ipc::wait`],
/// che ne attende la fine.
#[derive(Debug)]
pub struct Process(pub Handle);

impl Process {
    /// Chiede di fermarlo, senza attendere.
    pub fn stop(&self) -> Result<(), CallError> {
        simple(Call::Stop, self.0.raw(), 0).map(drop)
    }

    /// Esito, o `None` se è ancora attivo.
    pub fn outcome(&self) -> Result<Option<Outcome>, CallError> {
        match simple(Call::GetOutcome, self.0.raw(), 0) {
            Ok(value) => Ok(Outcome::decode(value)),
            Err(CallError::Busy) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
