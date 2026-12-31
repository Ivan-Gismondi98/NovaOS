//! Accesso all'hardware per il kernel di NOVA OS.
//!
//! Qui sta il codice che dipende dal processore; il kernel usa solo i nomi esportati da questo
//! file, uguali per ogni architettura. x86-64 è completa; ad ARM64 mancano le parti elencate in
//! `aarch64/missing.rs`.

#![no_std]

use core::fmt;

#[cfg(target_arch = "aarch64")]
mod aarch64;
#[cfg(any(target_arch = "aarch64", test))]
#[path = "aarch64/entries.rs"]
mod entries;
mod lock;
mod paging;
#[cfg(any(target_arch = "aarch64", test))]
#[path = "aarch64/speculation.rs"]
mod speculation;
#[cfg(target_arch = "x86_64")]
mod x86_64;

#[cfg(target_arch = "aarch64")]
use aarch64 as arch;
#[cfg(target_arch = "x86_64")]
use x86_64 as arch;

// Un solo elenco: ogni architettura deve offrire tutto, oppure non compila.
pub use arch::{
    AddressSpace, Context, DevicePorts, Exception, FOREIGN_CALL_BYTES, KeyboardController,
    PROTECTION_NAMES, PciPorts, Position, ProcessorTables, REFERENCE_NAME, Redirection,
    ReferenceCounter, STARTS_IN_LOW_MEMORY, SerialPort, SystemCall, VectorState, WIDE_VECTORS,
    activate_space, board_date, board_pages, board_seconds, connect_device, controller_id,
    controller_of, copy_shared, cpu_info, cycles, disable_interrupts, disconnect_device,
    enable_defenses, enable_interrupts, enable_protections, entry_pages, exit_emulator,
    flush_all_processors, forget_predictions, forget_returns, halt, has_separate_tables,
    has_steady_cycles, has_wide_vectors, init, init_interrupts, init_messages, init_processor,
    interrupt_controller, interrupts_enabled, is_online, is_virtual_machine, leave_processor,
    leave_user, measure_timer, message_memory, online_processors, ordered_cycles, power_off,
    processor_index, protected_entry, provoke, publish_code, random_address_bits, reset_processor,
    restart, restore_interrupts, resume_processor, run_user, set_firmware_calls,
    set_thread_pointer, set_timer, set_user_handlers, set_user_stack, sleep, speculation_control,
    start_processor, stop_other_processors, switch_context, thread_pointer, topology,
    use_entry_space, wait_for_interrupt, wake_processor, write_back, write_startup_page,
};
pub use lock::{Guard, Lock};

/// Nome dell'architettura, da mostrare.
pub const ARCHITECTURE: &str = if cfg!(target_arch = "aarch64") {
    "ARM64"
} else {
    "x86-64"
};

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("nova-hal supporta solo x86-64 e ARM64");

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
    /// Il kernel non può eseguire pagine utente. I nomi usati dai processori sono in [`PROTECTION_NAMES`].
    pub user_execution: bool,
    /// Il kernel non può leggere o scrivere per errore pagine utente.
    pub user_access: bool,
}

/// Registri con cui sospendere il computer, dalle tabelle del firmware: come in [`power_off`].
#[derive(Clone, Copy, Debug)]
pub struct SleepRegisters {
    pub ports: [u16; 2],
    pub kinds: [u8; 2],
    pub enable: Option<(u16, u8)>,
    /// Porte degli avvisi, che contengono anche la causa del risveglio. Zero se mancano.
    pub events: [u16; 2],
}

/// Registri con cui spegnere il computer su x86-64, dalle tabelle del firmware.
#[derive(Clone, Copy, Debug)]
pub struct PowerRegisters {
    /// Registri di controllo dell'alimentazione. Il secondo vale zero se manca.
    pub ports: [u16; 2],
    /// Valori che indicano lo spegnimento.
    pub kinds: [u8; 2],
    /// Porta, con il valore da scrivervi, che affida quei registri al sistema operativo, se il firmware non l'ha già
    /// fatto.
    pub enable: Option<(u16, u8)>,
}

/// Contatore a frequenza nota descritto dal firmware, su una porta di I/O.
#[derive(Clone, Copy, Debug)]
pub struct FirmwareClock {
    pub port: u16,
    /// Bit significativi.
    pub bits: u32,
    /// In hertz.
    pub frequency: u64,
}

/// Istruzione con cui chiamare il firmware di un computer ARM64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareCalls {
    Hypervisor,
    SecureMonitor,
}

/// Registri di un controller degli interrupt: indirizzo fisico e lunghezza, che vale zero se la parte manca.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControllerArea {
    pub start: u64,
    pub length: u64,
}

/// Memoria affidata per sempre al controller che riceve i messaggi dei dispositivi.
#[derive(Clone, Copy, Debug)]
pub struct MessageMemory {
    /// Indirizzo virtuale.
    pub start: u64,
    pub physical: u64,
    pub length: u64,
}

/// Identificativo con cui gli altri processori ne raggiungono uno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerId(u32);

impl ControllerId {
    /// `None` se questa architettura non può usare l'identificativo indicato dal firmware.
    #[must_use]
    pub fn new(id: u32) -> Option<Self> {
        arch::is_controller(id).then_some(Self(id))
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Data e ora secondo l'orologio della scheda madre, vedere [`board_date`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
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
    /// Un dispositivo ha inviato il messaggio di [`connect_device`] con questo indice.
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
    /// La pagina non è allineata o, su x86-64, non sta sotto il primo MiB.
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

/// Distribuisce i bit bassi, i più variabili, su tutto il valore.
fn mix(value: u64) -> u64 {
    let value = (value ^ value >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ value >> 31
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
