//! Ciò che la HAL offre su x86-64 e non ancora su ARM64.
//!
//! I nomi esistono perché il kernel è uno solo. Dove l'interfaccia prevede l'assenza, la risposta è «assente»;
//! altrimenti usarli ferma il kernel con un messaggio. Nessuna funzione finge di riuscire.

use core::fmt;

use crate::{Access, BoardDate, Context, InterruptMessage, SleepRegisters};

/// Parti che mancano per completare l'avvio, da mostrare quando il kernel si ferma.
pub const MISSING: Option<&str> = Some("programmi e driver");

pub(super) fn stop(what: &str) -> ! {
    panic!("non ancora disponibile su ARM64: {what}")
}

const PROGRAMS: &str = "programmi";
const SUSPENSION: &str = "sospensione";

// Programmi.

/// Istruzione `svc #0`, con cui un programma chiama il kernel.
pub const FAST_CALL: [u8; 4] = [0x01, 0x00, 0x00, 0xd4];

#[derive(Clone, Copy, Debug)]
pub struct SystemCall {
    pub number: u64,
    pub arguments: [u64; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Redirection {
    pub entry: u64,
    pub stack: u64,
}

impl Redirection {
    /// Nessun programma può chiederla.
    #[must_use]
    pub fn new(_entry: u64, _stack: u64) -> Option<Self> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub instruction: u64,
    pub stack: u64,
    pub flags: u64,
}

impl Position {
    pub const START: Self = Self {
        instruction: 0,
        stack: 0,
        flags: 0,
    };
}

/// Registri vettoriali di un programma: il kernel li tiene spenti, quindi non c'è nulla da conservare.
#[derive(Clone, Copy)]
pub struct VectorState(());

impl VectorState {
    pub const INITIAL: Self = Self(());

    pub fn save(&mut self) {
        stop(PROGRAMS)
    }

    pub fn restore(&self) {
        stop(PROGRAMS)
    }
}

/// Le funzioni non verranno mai chiamate: [`run_user`] ferma il kernel prima.
pub fn set_user_handlers(
    _on_call: fn(SystemCall) -> u64,
    _on_return: fn(Option<Position>) -> Option<Redirection>,
    _on_invalid: fn(u64) -> Option<Redirection>,
) {
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn run_user(_saved: *mut Context, _entry: u64, _stack: u64, _arguments: [u64; 3]) {
    stop(PROGRAMS)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn leave_user(_saved: *const Context) -> ! {
    stop(PROGRAMS)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn set_user_stack(_saved: &Context, _thread_pointer: u64) {
    stop(PROGRAMS)
}

pub fn set_thread_pointer(_address: u64) {
    stop(PROGRAMS)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn copy_shared(_source: *const u8, _target: *mut u8, _length: usize) {
    stop(PROGRAMS)
}

/// Le istruzioni SVE sono vietate.
#[must_use]
pub fn has_wide_vectors() -> bool {
    false
}

/// Nome delle istruzioni di [`has_wide_vectors`], da mostrare all'avvio.
pub const WIDE_VECTORS: Option<&str> = None;

// Esecuzione speculativa: le difese servono solo quando ci sono programmi da cui difendersi.

/// Descrizione delle difese attive.
#[derive(Clone, Copy, Debug)]
pub struct NoDefenses;

impl fmt::Display for NoDefenses {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NESSUNA DIFESA, i programmi non sono ancora disponibili su ARM64")
    }
}

/// # Safety
///
/// Nessuna condizione: non attiva nulla, e lo dice.
pub unsafe fn enable_defenses() -> NoDefenses {
    NoDefenses
}

#[must_use]
pub fn has_separate_tables() -> bool {
    false
}

pub fn entry_pages() -> impl Iterator<Item = (u64, Access)> {
    core::iter::empty()
}

#[must_use]
pub fn speculation_control() -> Option<(u64, u64)> {
    None
}

pub fn forget_predictions() {
    stop(PROGRAMS)
}

/// Riguarda solo i programmi: tra thread del kernel non c'è nulla da dimenticare.
pub fn forget_returns() {}

// Dispositivi dei PC, che un computer ARM64 non ha: questi valori non possono esistere.

#[derive(Clone, Copy, Debug)]
pub enum KeyboardController {}

impl KeyboardController {
    #[must_use]
    pub fn detect() -> Option<Self> {
        None
    }

    #[must_use]
    pub fn status(self) -> u8 {
        match self {}
    }

    #[must_use]
    pub fn read(self) -> u8 {
        match self {}
    }

    pub fn write(self, _value: u8) {
        match self {}
    }

    #[must_use]
    pub fn command(self, _value: u8) -> bool {
        match self {}
    }
}

#[derive(Debug)]
pub enum PciPorts {}

impl PciPorts {
    /// # Safety
    ///
    /// Nessuna condizione.
    #[must_use]
    pub unsafe fn detect() -> Option<Self> {
        None
    }

    #[must_use]
    pub fn read(&mut self, _bus: u8, _device: u8, _function: u8, _offset: u16) -> u32 {
        match *self {}
    }

    /// # Safety
    ///
    /// Nessuna condizione.
    pub unsafe fn write(
        &mut self,
        _bus: u8,
        _device: u8,
        _function: u8,
        _offset: u16,
        _value: u32,
    ) {
        match *self {}
    }
}

#[must_use]
pub fn device_message(_index: usize) -> InterruptMessage {
    stop("interrupt dei dispositivi")
}

// Orologio della scheda madre.

/// Serve solo dopo la sospensione: la data all'avvio arriva dal loader.
#[must_use]
pub fn board_date() -> Option<BoardDate> {
    None
}

// Sospensione.

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn sleep(_registers: SleepRegisters) {
    stop(SUSPENSION)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn leave_processor() -> ! {
    stop(SUSPENSION)
}

/// # Safety
///
/// Nessuna condizione: ferma il kernel.
pub unsafe fn resume_processor(_index: usize) {
    stop(SUSPENSION)
}

#[must_use]
pub fn is_virtual_machine() -> bool {
    stop(SUSPENSION)
}

#[must_use]
pub fn protected_entry(_page: u64) -> u64 {
    stop(SUSPENSION)
}
