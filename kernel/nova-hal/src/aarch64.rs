//! Implementazione per ARM64 (AArch64), provata sulla macchina `virt` di QEMU.
//!
//! Il kernel gira al livello di eccezione 1, oppure al 2 se il loader lo lascia lì: con l'estensione VHE i registri
//! hanno gli stessi nomi e lo stesso significato, tranne quelli del timer. Ha uno stack per ogni thread. Ciò che manca sta in
//! `missing.rs`: usarlo ferma il kernel con un messaggio.

mod context;
mod defenses;
mod exceptions;
mod firmware;
mod interrupts;
mod messages;
mod missing;
mod paging;
mod processors;
mod serial;
mod startup;
mod user;
mod vectors;

use core::arch::asm;
use core::sync::atomic::{AtomicBool, Ordering};

pub use context::{Context, switch_context};
pub use defenses::{
    enable_defenses, entry_pages, forget_predictions, forget_returns, has_separate_tables,
    speculation_control, use_entry_space,
};
pub use exceptions::{Exception, provoke};
pub use firmware::{power_off, restart, set_firmware_calls};
pub use interrupts::{
    REFERENCE_NAME, ReferenceCounter, controller_id, enable_interrupts, init_interrupts,
    interrupt_controller, measure_timer, set_timer, wait_for_interrupt,
};
pub use messages::{connect_device, disconnect_device, init_messages, message_memory};
pub use missing::{
    DevicePorts, KeyboardController, PciPorts, board_date, is_virtual_machine, leave_processor,
    protected_entry, resume_processor, sleep,
};
pub use paging::{AddressSpace, activate_space, enable_protections};
pub use processors::{
    ProcessorTables, controller_of, flush_all_processors, init_processor, is_online,
    online_processors, processor_index, stop_other_processors, topology, wake_processor,
};
pub(crate) use processors::{is_controller, serve_requests};
pub use serial::{SerialPort, board_pages, board_seconds};
pub use startup::{STARTS_IN_LOW_MEMORY, reset_processor, start_processor, write_startup_page};
pub use user::{
    FOREIGN_CALL_BYTES, Position, Redirection, SystemCall, copy_shared, leave_user, publish_code,
    run_user, set_thread_pointer, set_user_handlers, set_user_stack, thread_pointer,
};
pub use vectors::{VectorState, WIDE_VECTORS, has_wide_vectors};

use crate::{CpuInfo, Outcome};

/// Nomi delle protezioni in [`crate::Protections`].
pub const PROTECTION_NAMES: [&str; 2] = ["PXN", "PAN"];

/// Legge un registro di sistema.
macro_rules! read_register {
    ($name:literal) => {{
        let value: u64;
        // SAFETY: legge soltanto un registro, presente su ogni processore a cui il kernel arriva.
        unsafe {
            core::arch::asm!(
                concat!("mrs {}, ", $name),
                out(reg) value,
                options(nomem, nostack, preserves_flags)
            );
        }
        value
    }};
}
use read_register;

/// Installa la gestione delle eccezioni del kernel al posto di quella del loader.
///
/// `on_exception` riceve ogni eccezione. Se ritorna, l'esecuzione riprende dall'istruzione interrotta, o da
/// quella dopo per un punto di interruzione.
///
/// # Panics
///
/// Se viene chiamata più di una volta, o se il loader non ha lasciato il processore in uno dei due stati previsti.
pub fn init(on_exception: fn(&Exception)) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    assert!(
        !STARTED.swap(true, Ordering::Relaxed),
        "HAL già inizializzata"
    );
    // SAFETY: STARTED garantisce una sola chiamata, su un solo processore e con gli interrupt
    // disabilitati dal loader. I dati del processore servono alle eccezioni, quindi vengono prima.
    unsafe {
        processors::load_first();
        exceptions::load(on_exception);
    }
    let level = exception_level();
    let is_valid =
        level == 1 || level == 2 && read_register!("hcr_el2") & firmware::VHE == firmware::VHE;
    assert!(is_valid, "livello di eccezione {level} non previsto");
}

/// Privilegio del codice in esecuzione: 1 per un kernel, 2 per chi può gestire macchine virtuali.
fn exception_level() -> u64 {
    read_register!("CurrentEL") >> 2 & 0b11
}

/// Scatti contati dal processore, a frequenza fissa.
#[must_use]
pub fn cycles() -> u64 {
    // SAFETY: attende le istruzioni precedenti, perché il contatore non venga letto in anticipo.
    unsafe { asm!("isb", options(nostack, preserves_flags)) };
    read_register!("cntvct_el0")
}

/// Come [`cycles`].
#[must_use]
pub fn ordered_cycles() -> u64 {
    cycles()
}

/// Su ARM64 [`ReferenceCounter`] è già il contatore del processore: non ne serve un altro.
#[must_use]
pub fn has_steady_cycles() -> bool {
    false
}

/// Numero difficile da prevedere, per scegliere gli indirizzi dei programmi.
///
/// Se il processore non ha un generatore proprio il valore dipende solo dall'istante: non è adatto a
/// chiavi o segreti.
#[must_use]
pub fn random_address_bits() -> u64 {
    if read_register!("id_aa64isar0_el1") >> 60 != 0 {
        for _ in 0..10 {
            let (value, valid): (u64, u64);
            // SAFETY: il processore ha il registro RNDR, che cambia soltanto i flag.
            unsafe {
                asm!("mrs {}, s3_3_c2_c4_0", "cset {}, ne", out(reg) value, out(reg) valid, options(nomem, nostack));
            }
            if valid != 0 {
                return value;
            }
        }
    }
    crate::mix(cycles())
}

/// Porta dalla cache alla memoria ciò che contiene l'intervallo, per i dispositivi che leggono solo
/// quella. Al ritorno le scritture precedenti sono concluse.
pub fn write_back(start: *const u8, length: usize) {
    // Il campo contiene il logaritmo del numero di parole da 4 byte.
    let line = 4_usize << (read_register!("ctr_el0") >> 16 & 0xf);
    let first = start.addr() & !(line - 1);
    for address in (first..start.addr() + length).step_by(line) {
        // SAFETY: l'istruzione non cambia il contenuto della memoria. Un indirizzo non mappato causa
        // un'eccezione, non un accesso indebito.
        unsafe { asm!("dc civac, {}", in(reg) address, options(nostack, preserves_flags)) };
    }
    // SAFETY: ordina soltanto gli accessi.
    unsafe { asm!("dsb sy", options(nostack, preserves_flags)) };
}

/// Bit che indica gli interrupt disabilitati.
const INTERRUPTS_MASKED: u64 = 1 << 7;

#[must_use]
pub fn interrupts_enabled() -> bool {
    read_register!("daif") & INTERRUPTS_MASKED == 0
}

/// Disabilita gli interrupt e indica se erano abilitati.
#[must_use]
pub fn disable_interrupts() -> bool {
    let enabled = interrupts_enabled();
    // SAFETY: rimanda gli interrupt e non modifica dati. Senza `nomem`, il compilatore non sposta
    // gli accessi alla memoria prima di questo punto.
    unsafe { asm!("msr daifset, #2", options(nostack, preserves_flags)) };
    enabled
}

/// Ripristina lo stato restituito da [`disable_interrupts`].
pub fn restore_interrupts(enabled: bool) {
    if enabled {
        // SAFETY: gli interrupt erano già abilitati, quindi la loro gestione è pronta.
        unsafe { asm!("msr daifclr, #2", options(nostack, preserves_flags)) };
    }
}

/// Ferma il processore per sempre.
pub fn halt() -> ! {
    loop {
        // SAFETY: disabilitare gli interrupt e fermarsi non tocca la memoria. Il ciclo copre i
        // risvegli senza motivo, che l'architettura permette.
        unsafe { asm!("msr daifset, #0xf", "wfi", options(nomem, nostack)) };
    }
}

/// Chiude QEMU comunicando l'esito, poi si ferma. Da usare solo nelle prove: usa le chiamate all'emulatore, che su un
/// computer reale non esistono e provocano un'eccezione.
pub fn exit_emulator(outcome: Outcome) -> ! {
    const EXIT: u64 = 0x18;
    const APPLICATION_ENDED: u64 = 0x2_0026;
    // Gli stessi codici con cui QEMU termina su x86-64, che tools/nova-dev si aspetta.
    let code = match outcome {
        Outcome::Success => 33,
        Outcome::Failure => 35,
    };
    let block = [APPLICATION_ENDED, code];
    // SAFETY: chi chiama ha chiesto una prova in QEMU, dove l'istruzione chiude soltanto l'emulatore.
    unsafe {
        asm!("hlt #0xf000", inout("x0") EXIT => _, in("x1") &raw const block, options(nostack));
    }
    halt()
}

#[must_use]
pub fn cpu_info() -> CpuInfo {
    let id = read_register!("midr_el1");
    let (maker, part) = (id >> 24 & 0xff, id >> 4 & 0xfff);
    let vendor = match maker {
        0x41 => "ARM",
        0x51 => "Qualcomm",
        0x61 => "Apple",
        0xc0 => "Ampere",
        _ => "",
    };
    let model = match (maker, part) {
        (0x41, 0xd03) => "Cortex-A53",
        (0x41, 0xd05) => "Cortex-A55",
        (0x41, 0xd07) => "Cortex-A57",
        (0x41, 0xd08) => "Cortex-A72",
        (0x41, 0xd0b) => "Cortex-A76",
        (0x41, 0xd0c) => "Neoverse N1",
        (0x41, 0xd40) => "Neoverse V1",
        (0x41, 0xd47) => "Cortex-A710",
        _ => "",
    };
    let mut info = CpuInfo {
        vendor: [0; 12],
        model: [0; 48],
    };
    info.vendor[..vendor.len()].copy_from_slice(vendor.as_bytes());
    info.model[..model.len()].copy_from_slice(model.as_bytes());
    info
}
