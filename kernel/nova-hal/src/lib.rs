//! Accesso all'hardware per il kernel di NOVA OS.
//!
//! Qui sta il codice che dipende dal processore; il kernel usa solo i nomi esportati da questo
//! file, uguali per ogni architettura. Oggi esiste soltanto x86-64.

#![no_std]

use core::fmt;

mod lock;

#[cfg(target_arch = "x86_64")]
mod x86_64;
pub use lock::{Guard, Lock};
#[cfg(target_arch = "x86_64")]
pub use x86_64::{
    AddressSpace, BoardDate, Context, Exception, FAST_CALL, KeyboardController, PciPorts, Position,
    ProcessorTables, Redirection, ReferenceCounter, SerialPort, SleepRegisters, SystemCall,
    VectorState, activate_space, board_date, board_seconds, controller_id, controller_of,
    copy_shared, cpu_info, cycles, device_message, disable_interrupts, enable_defenses,
    enable_interrupts, enable_protections, entry_pages, exit_emulator, flush_all_processors,
    forget_predictions, forget_returns, halt, has_separate_tables, has_wide_vectors, init,
    init_interrupts, init_processor, interrupt_controller, interrupts_enabled, is_online,
    is_virtual_machine, leave_processor, leave_user, measure_timer, online_processors, power_off,
    processor_index, protected_entry, provoke, random_address_bits, reset_processor, restart,
    restore_interrupts, resume_processor, run_user, set_thread_pointer, set_timer,
    set_user_handlers, set_user_stack, sleep, speculation_control, start_processor,
    stop_other_processors, switch_context, topology, wait_for_interrupt, wake_processor,
    write_back, write_startup_page,
};

#[cfg(not(target_arch = "x86_64"))]
compile_error!("nova-hal supporta solo x86-64");

pub const PAGE_SIZE: u64 = 4096;
/// Processori che il kernel può usare.
pub const MAX_PROCESSORS: usize = 64;
/// Interrupt disponibili per i dispositivi.
pub const DEVICE_INTERRUPTS: usize = 32;

/// Permessi di una pagina. La lettura è sempre consentita al kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub write: bool,
    pub execute: bool,
    /// Accessibile anche al codice utente.
    pub user: bool,
    pub cache: Cache,
}

impl Access {
    pub const READ: Self = Self {
        write: false,
        execute: false,
        user: false,
        cache: Cache::Normal,
    };
    pub const READ_WRITE: Self = Self {
        write: true,
        ..Self::READ
    };
    pub const READ_EXECUTE: Self = Self {
        execute: true,
        ..Self::READ
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    Normal,
    /// Raggruppa le scritture: adatta al framebuffer.
    WriteCombining,
    /// Nessuna cache: necessaria per i registri dei dispositivi.
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapError {
    /// Indirizzo o lunghezza non allineati o fuori dai limiti.
    Address,
    /// Memoria insieme scrivibile ed eseguibile.
    Permissions,
    AlreadyMapped,
    NotMapped,
    /// L'indirizzo appartiene a una pagina grande, che non si può dividere.
    LargePage,
    /// Mancano pagine fisiche per le tabelle.
    OutOfMemory,
}

/// Protezioni facoltative del processore che sono state attivate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protections {
    /// Il kernel non può eseguire pagine utente (SMEP).
    pub user_execution: bool,
    /// Il kernel non può leggere o scrivere per errore pagine utente (SMAP).
    pub user_access: bool,
}

/// Difese dagli attacchi basati sull'esecuzione speculativa, scelte per un processore. Le descrive
/// `docs/kernel/esecuzione-speculativa.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defenses {
    /// I programmi usano tabelle di pagina senza il kernel (Meltdown).
    pub separate_tables: bool,
    /// Le previsioni dei salti nei programmi non valgono nel kernel (Spectre, variante 2).
    pub branches: BranchDefense,
    /// Un programma non influenza le previsioni di un altro.
    pub barrier: PredictionBarrier,
    /// Due programmi sullo stesso processore fisico non condividono le previsioni.
    pub separate_siblings: bool,
    /// La cronologia dei salti di un programma non vale nel kernel.
    pub history: HistoryDefense,
    /// Prima di tornare a un programma si cancellano i dati rimasti nei buffer del processore.
    pub clear_buffers: bool,
    /// I registri AVX di un programma non si possono ricavare da un altro (Downfall): solo allora sono
    /// permessi.
    pub wide_vectors: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchDefense {
    /// Il processore non offre alcun comando: serve un aggiornamento del suo microcodice.
    Missing,
    /// Comando da ripetere a ogni ingresso nel kernel.
    EveryEntry,
    /// Comando dato una sola volta.
    Permanent,
    /// Come sopra, senza altri comandi.
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionBarrier {
    /// Come [`BranchDefense::Missing`].
    Missing,
    ProgramChange,
    /// Protegge anche i ritorni dalle funzioni del kernel, ma costa molto.
    EveryEntry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDefense {
    Unneeded,
    Hardware,
    Software,
}

impl fmt::Display for Defenses {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "tabelle separate {}, salti {}, previsioni scartate {}, processori affiancati {}, \
             cronologia {}, buffer {}, registri AVX {}",
            if self.separate_tables {
                "attive"
            } else {
                "non necessarie"
            },
            match self.branches {
                BranchDefense::Missing => "NON PROTETTI",
                BranchDefense::EveryEntry => "protetti a ogni ingresso",
                BranchDefense::Permanent => "protetti",
                BranchDefense::Automatic => "protetti dal processore",
            },
            match self.barrier {
                PredictionBarrier::Missing => "MAI",
                PredictionBarrier::ProgramChange => "al cambio di programma",
                PredictionBarrier::EveryEntry => "a ogni ingresso",
            },
            if self.separate_siblings {
                "separati"
            } else {
                "senza separazione"
            },
            match self.history {
                HistoryDefense::Unneeded => "innocua",
                HistoryDefense::Hardware => "ignorata",
                HistoryDefense::Software => "cancellata",
            },
            if self.clear_buffers {
                "cancellati"
            } else {
                "innocui"
            },
            if self.wide_vectors {
                "sicuri"
            } else {
                "VIETATI"
            }
        )
    }
}

/// Interrupt da gestire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interrupt {
    Timer,
    /// Un altro processore, o questo stesso, ha chiesto di controllare se c'è altro da fare.
    Wake,
    /// Il controller segnala un errore, descritto dal valore del suo registro.
    ControllerError(u32),
    /// Un dispositivo ha inviato il messaggio di [`device_message`] con questo indice.
    Device(usize),
}

/// Scrittura con cui un dispositivo genera un interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptMessage {
    pub address: u64,
    pub value: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterruptError {
    /// Il processore non ha il controller locale o lo usa in una modalità non prevista.
    Unsupported,
    /// Il contatore di riferimento non avanza.
    ReferenceStopped,
    TimerStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupError {
    /// La pagina non è allineata o non sta sotto il primo MiB.
    Page,
    /// Le tabelle di pagina stanno oltre i primi 4 GiB.
    PageTables,
}

/// Esito di una prova, comunicato all'emulatore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

/// Errore del processore da provocare in una prova.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Punto di interruzione: l'unico da cui l'esecuzione può riprendere.
    Breakpoint,
    DivideByZero,
    InvalidInstruction,
    /// Accesso a un indirizzo non rappresentabile.
    InvalidAddress,
    /// Lettura di memoria non mappata.
    UnmappedMemory,
    /// Scrittura nel codice del kernel.
    WriteToCode,
    /// Esecuzione di dati.
    ExecuteData,
    /// Esecuzione a un indirizzo scelto.
    ExecuteAt(u64),
    StackOverflow,
}

/// Posizione di un processore nel computer. I numeri servono solo a confrontare due processori.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topology {
    /// Uguale per i processori dello stesso core, che si dividono la sua velocità.
    pub core: u32,
    /// Uguale per i processori che condividono la cache più grande.
    pub cache: u32,
    /// Core che consuma meno ed è più lento, in un computer che ne ha di tipi diversi.
    pub is_efficient: bool,
}

/// Descrizione del processore, letta dal processore stesso.
#[derive(Clone, Copy)]
pub struct CpuInfo {
    vendor: [u8; 12],
    model: [u8; 48],
}

impl fmt::Display for CpuInfo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_text(formatter, &self.vendor)?;
        formatter.write_str(", ")?;
        write_text(formatter, &self.model)
    }
}

/// Scrive un testo di lunghezza fissa fino al primo zero, senza spazi iniziali e finali. In una
/// macchina virtuale il contenuto è scelto dall'esterno: si mostrano solo caratteri stampabili.
fn write_text(formatter: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let text = bytes[..end].trim_ascii();
    if text.is_empty() {
        return formatter.write_str("sconosciuto");
    }
    for byte in text {
        let shown = if matches!(byte, b' '..=b'~') {
            *byte
        } else {
            b'?'
        };
        fmt::Write::write_char(formatter, char::from(shown))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use super::*;

    #[test]
    fn cpu_text_is_cleaned() {
        let mut info = CpuInfo {
            vendor: *b"Genuine\x1bIntl",
            model: [0; 48],
        };
        assert_eq!(info.to_string(), "Genuine?Intl, sconosciuto");
        info.model[..10].copy_from_slice(b"  CPU 1  \0");
        assert_eq!(info.to_string(), "Genuine?Intl, CPU 1");
    }
}
