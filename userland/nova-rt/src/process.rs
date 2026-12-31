//! Avvio e controllo di altri programmi.

use core::ops::RangeInclusive;

use nova_abi::{Call, CallError, START_VERSION, StartHeader, WITH_DESCENDANTS};

pub use nova_abi::{Limits, MANY_THREADS, Outcome, Priority, Profile, Usage};

use crate::call;
use crate::ipc::{Event, Handle, simple};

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
        let launch = Launch {
            pages,
            arguments,
            ..Launch::ORDINARY
        };
        self.start_with(&launch, handle)
    }

    /// Come [`Self::start`], con altre scelte.
    pub fn start_with(
        &self,
        launch: &Launch,
        handle: Option<Handle>,
    ) -> Result<Process, CallError> {
        let header = StartHeader {
            version: START_VERSION,
            stack_pages: launch.stack_pages,
            pages: launch.pages,
            arguments: launch.arguments,
            handle: handle.as_ref().map_or(0, Handle::raw),
            threads: launch.limits.threads,
            processor: launch.limits.processor,
            priority: launch.limits.priority as u32,
            flags: [
                (launch.can_place, StartHeader::CAN_PLACE),
                (
                    launch.copy_placed,
                    StartHeader::CAN_PLACE | StartHeader::COPY_PLACED,
                ),
                (launch.share_pages, StartHeader::SHARE_PAGES),
                (launch.many_threads, StartHeader::MANY_THREADS),
            ]
            .iter()
            .filter(|(is_set, _)| *is_set)
            .fold(0, |flags, (_, flag)| flags | flag),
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

/// Risorse e argomenti di un nuovo processo.
#[derive(Clone, Copy, Debug)]
pub struct Launch {
    /// Sottratte a chi lo avvia, vedere [`Program::start`], salvo `share_pages`.
    pub pages: u64,
    /// `pages` è solo un limite: quelle usate contano anche per chi lo avvia, che può restarne senza.
    pub share_pages: bool,
    /// Il processo può avere da solo tutti i thread di `limits`, vedere [`StartHeader::MANY_THREADS`].
    pub many_threads: bool,
    /// Pagine dello stack, comprese in `pages`. Zero indica la dimensione predefinita.
    pub stack_pages: u32,
    pub arguments: [u64; 2],
    pub limits: Limits,
    /// Può scegliere dove mettere la propria memoria, vedere [`crate::placed`].
    pub can_place: bool,
    /// Come sopra, e parte con una copia di quella di chi lo avvia.
    pub copy_placed: bool,
}

impl Launch {
    /// Senza limiti propri, con lo stack predefinito. Mancano le pagine, da indicare sempre.
    pub const ORDINARY: Self = Self {
        pages: 0,
        share_pages: false,
        many_threads: false,
        stack_pages: 0,
        arguments: [0; 2],
        limits: Limits::NONE,
        can_place: false,
        copy_placed: false,
    };
}

/// Risorse usate da un processo o dal computer, secondo l'handle, che deve avere il diritto [`Rights::READ`]. Di un
/// processo finito non si sa più nulla: l'errore è [`CallError::Closed`].
pub fn usage(handle: &Handle) -> Result<Usage, CallError> {
    read_usage(handle.raw())
}

/// Risorse usate da questo processo.
pub fn own_usage() -> Result<Usage, CallError> {
    read_usage(0)
}

/// Segnala `event`, una volta sola, appena la memoria di questo processo e di quelli che ha avviato esce da `pages`, nel
/// conto di [`Usage::pages`]: anche subito, se ne è già fuori. Prende il posto della richiesta precedente.
pub fn watch_memory(event: &Event, pages: RangeInclusive<u64>) -> Result<(), CallError> {
    let arguments = [event.0.raw(), *pages.start(), *pages.end()];
    // SAFETY: la chiamata non legge né scrive la memoria del programma.
    unsafe { call(Call::WatchMemory as u64, arguments) }.map(drop)
}

/// Chiude questo processo in un recinto, senza ritorno: vedere [`Call::Confine`]. Gli [`Handle`] persi restano numeri senza
/// valore, e chiuderli non ha effetto.
pub fn confine() -> Result<(), CallError> {
    // SAFETY: la chiamata non legge né scrive la memoria del programma.
    unsafe { call(Call::Confine as u64, [0; 3]) }.map(drop)
}

fn read_usage(handle: u64) -> Result<Usage, CallError> {
    let mut data = [0; Usage::LENGTH];
    let arguments = [handle, data.as_mut_ptr().addr() as u64, 0];
    // SAFETY: il kernel scrive soltanto in `data`, che è lungo quanto serve.
    unsafe { call(Call::GetUsage as u64, arguments) }?;
    Ok(Usage::decode(&data))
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

    /// Come [`Self::stop`], anche per i programmi avviati da lui, e da quelli a loro volta. Vale anche se lui è già finito.
    pub fn stop_all(&self) -> Result<(), CallError> {
        simple(Call::Stop, self.0.raw(), WITH_DESCENDANTS).map(drop)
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
