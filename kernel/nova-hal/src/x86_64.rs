//! Implementazione per x86-64.

mod context;
mod defenses;
mod exceptions;
mod interrupts;
mod keyboard;
mod paging;
mod pci;
mod port;
mod processors;
mod registers;
mod segments;
mod serial;
mod startup;
mod suspend;
mod topology;
mod user;
mod vectors;

use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::iter;
use core::sync::atomic::{AtomicBool, Ordering};

pub use context::{Context, switch_context};
pub use defenses::{
    enable_defenses, forget_predictions, forget_returns, has_separate_tables, speculation_control,
    use_entry_space,
};
pub use exceptions::{Exception, provoke};
pub use interrupts::{
    REFERENCE_NAME, ReferenceCounter, board_seconds, connect_device, controller_id,
    disconnect_device, enable_interrupts, init_interrupts, init_messages, interrupt_controller,
    measure_timer, message_memory, set_timer, wait_for_interrupt,
};
pub use keyboard::KeyboardController;
#[cfg(test)]
pub(crate) use paging::Native;
pub use paging::{AddressSpace, activate_space, enable_protections};
pub use pci::PciPorts;
pub use processors::{
    controller_of, flush_all_processors, is_online, online_processors, processor_index,
    stop_other_processors, wake_processor,
};
pub(crate) use processors::{is_controller, serve_requests};
pub use segments::ProcessorTables;
pub use serial::SerialPort;
pub use startup::{
    STARTS_IN_LOW_MEMORY, protected_entry, reset_processor, start_processor, write_startup_page,
};
pub use suspend::{board_date, is_virtual_machine, leave_processor, resume_processor, sleep};
pub use topology::topology;
pub use user::{
    FAST_CALL, Position, Redirection, SystemCall, copy_shared, leave_user, publish_code, run_user,
    set_thread_pointer, set_user_handlers, set_user_stack,
};
pub use vectors::{VectorState, WIDE_VECTORS, has_wide_vectors};

use crate::{Access, CpuInfo, FirmwareCalls, MAX_PROCESSORS, Outcome, PowerRegisters};

/// Parti che mancano prima di poter completare l'avvio: nessuna.
pub const MISSING: Option<&str> = None;

/// Nomi delle protezioni in [`crate::Protections`].
pub const PROTECTION_NAMES: [&str; 2] = ["SMEP", "SMAP"];

/// Dispositivi a un indirizzo fisso da mappare nelle tabelle del kernel. Qui nessuno: si usano con istruzioni dedicate.
pub fn board_pages() -> impl Iterator<Item = (u64, u64)> {
    iter::empty()
}

/// Riguarda solo ARM64: qui il kernel non chiama il firmware.
pub fn set_firmware_calls(_calls: Option<FirmwareCalls>) {}

/// Porta del dispositivo `isa-debug-exit` di QEMU, configurata da tools/nova-dev.
const DEBUG_EXIT: u16 = 0xf4;

/// Bit dei flag: interrupt abilitati.
const INTERRUPT_FLAG: u64 = 1 << 9;

/// Installa segmenti e gestione delle eccezioni del kernel al posto di quelli del loader.
///
/// `on_exception` riceve ogni eccezione. Se ritorna, l'esecuzione riprende dal punto indicato dal
/// processore: ha senso solo dopo un punto di interruzione, altrimenti l'errore si ripete.
///
/// # Panics
///
/// Se viene chiamata più di una volta.
pub fn init(on_exception: fn(&Exception)) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    assert!(
        !STARTED.swap(true, Ordering::Relaxed),
        "HAL già inizializzata"
    );
    // SAFETY: STARTED garantisce una sola chiamata, su un solo processore e con gli interrupt
    // disabilitati dal loader. I segmenti vanno caricati per primi, perché le voci delle
    // eccezioni usano il selettore del codice e gli stack separati.
    unsafe {
        segments::load_first();
        exceptions::load(on_exception);
    }
}

/// Pagine del kernel, con i permessi, che le tabelle separate dei programmi devono contenere oltre al
/// codice nella sezione `.entry`: senza, il processore non potrebbe tornare nel kernel. Vanno
/// elencate dopo aver preparato tutti i processori.
pub fn entry_pages() -> impl Iterator<Item = (u64, Access)> {
    let gates = (exceptions::gates_page(), Access::READ);
    iter::once(gates).chain(segments::entry_pages().map(|page| (page, Access::READ_WRITE)))
}

/// Cicli contati dal processore. Un altro processore può essere un po' indietro.
#[must_use]
pub fn cycles() -> u64 {
    // SAFETY: legge un contatore presente su ogni processore a 64 bit.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Come [`cycles`], dopo aver finito ciò che precede: l'ordine tra le letture è quello del programma.
#[must_use]
pub fn ordered_cycles() -> u64 {
    // SAFETY: attende soltanto le istruzioni precedenti.
    unsafe { core::arch::x86_64::_mm_lfence() };
    cycles()
}

/// Il processore dichiara che [`cycles`] ha una frequenza fissa e non si ferma mai, nemmeno a riposo.
#[must_use]
pub fn has_steady_cycles() -> bool {
    const LEAF: u32 = 0x8000_0007;
    const STEADY: u32 = 1 << 8;
    __cpuid(0x8000_0000).eax >= LEAF && __cpuid(LEAF).edx & STEADY != 0
}

/// Numero difficile da prevedere, per scegliere gli indirizzi dei programmi.
///
/// Se il processore non ha un generatore proprio il valore dipende solo dall'istante: non è adatto a
/// chiavi o segreti.
#[must_use]
pub fn random_address_bits() -> u64 {
    const GENERATOR: u32 = 1 << 30;
    if __cpuid(1).ecx & GENERATOR != 0 {
        for _ in 0..10 {
            let (value, valid): (u64, u8);
            // SAFETY: il processore supporta l'istruzione, che scrive solo i registri indicati.
            unsafe {
                asm!("rdrand {}", "setc {}", out(reg) value, out(reg_byte) valid, options(nomem, nostack));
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
    const LINE: usize = 64;
    let first = start.addr() & !(LINE - 1);
    for line in (first..start.addr() + length).step_by(LINE) {
        // SAFETY: l'istruzione, presente su ogni processore a 64 bit, non cambia il contenuto della
        // memoria. Un indirizzo non mappato causa un'eccezione, non un accesso indebito.
        unsafe { core::arch::x86_64::_mm_clflush(line as *const u8) };
    }
    // SAFETY: come sopra: ordina soltanto gli accessi.
    unsafe { core::arch::x86_64::_mm_mfence() };
}

/// Prepara un processore avviato con [`start_processor`] e lo dichiara attivo.
///
/// # Safety
///
/// Va chiamata una sola volta dal nuovo processore, dopo [`init_interrupts`] sul primo, con gli
/// interrupt disabilitati. `tables` deve restare valido per sempre ed essere riservato a questo
/// processore, `index` deve essere diverso da quello di ogni altro.
pub unsafe fn init_processor(tables: *mut ProcessorTables, index: usize) {
    assert!(index < MAX_PROCESSORS, "troppi processori");
    // SAFETY: garantito da chi chiama.
    unsafe {
        segments::load(tables, index);
        exceptions::load_table();
    }
    enable_protections();
    // SAFETY: il processore è partito con le tabelle del kernel, già definitive.
    unsafe { enable_defenses() };
    interrupts::init_local_controller();
    processors::set_online();
}

#[must_use]
pub fn interrupts_enabled() -> bool {
    let flags: u64;
    // SAFETY: legge soltanto lo stato del processore.
    unsafe { asm!("pushfq", "pop {}", out(reg) flags, options(preserves_flags)) };
    flags & INTERRUPT_FLAG != 0
}

/// Disabilita gli interrupt e indica se erano abilitati.
#[must_use]
pub fn disable_interrupts() -> bool {
    let flags: u64;
    // SAFETY: rimanda gli interrupt e non modifica dati. Senza `nomem`, il compilatore non sposta
    // gli accessi alla memoria prima di questo punto.
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
    flags & INTERRUPT_FLAG != 0
}

/// Ripristina lo stato restituito da [`disable_interrupts`].
pub fn restore_interrupts(enabled: bool) {
    if enabled {
        // Gli interrupt in attesa arrivano dopo l'istruzione che segue `sti`. Se è un ritorno, QEMU
        // non li controlla: chi li disabilita di nuovo subito dopo potrebbe non riceverli mai.
        // SAFETY: gli interrupt erano già abilitati, quindi la loro gestione è pronta.
        unsafe { asm!("sti", "nop", options(nostack)) };
    }
}

/// Ferma il processore per sempre.
pub fn halt() -> ! {
    loop {
        // SAFETY: disabilitare gli interrupt e fermarsi non tocca la memoria. Il ciclo copre gli
        // interrupt non mascherabili, che possono risvegliare il processore.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Riavvia il computer con la porta e il valore indicati dal firmware, poi con quelli usati da quasi tutti
/// i PC. Se nessuno funziona si ferma.
///
/// # Safety
///
/// `register` deve essere il registro di riavvio descritto dal firmware.
pub unsafe fn restart(register: Option<(u16, u8)>) -> ! {
    const RESET_CONTROL: u16 = 0xcf9;
    const PREPARE: u8 = 0x02;
    const RESET: u8 = 0x06;
    // SAFETY: il primo registro è garantito da chi chiama, il secondo è dei PC x86-64. Il riavvio
    // interrompe anche i dispositivi.
    unsafe {
        if let Some((port, value)) = register {
            port::write(port, value);
            wait_for_firmware();
        }
        port::write(RESET_CONTROL, PREPARE);
        port::write(RESET_CONTROL, RESET);
    }
    halt()
}

/// Ferma gli altri processori e spegne il computer. Ritorna solo se non ci riesce, senza fermare nulla quando mancano i
/// registri.
///
/// # Safety
///
/// Tutto deve provenire dalle tabelle del firmware.
pub unsafe fn power_off(registers: Option<PowerRegisters>) {
    const ENABLED: u16 = 1;
    const KIND: u16 = 7 << 10;
    const START: u16 = 1 << 13;
    let Some(PowerRegisters {
        ports,
        kinds,
        enable,
    }) = registers
    else {
        return;
    };
    stop_other_processors();
    // SAFETY: garantito da chi chiama. Lo spegnimento interrompe anche i dispositivi.
    unsafe {
        if let Some((port, value)) = enable
            && port::read_u16(ports[0]) & ENABLED == 0
        {
            port::write(port, value);
            for _ in 0..100 {
                if port::read_u16(ports[0]) & ENABLED != 0 {
                    break;
                }
                wait_for_firmware();
            }
        }
        for (port, kind) in ports.into_iter().zip(kinds) {
            if port != 0 {
                let others = port::read_u16(port) & !(KIND | START);
                port::write_u16(port, others | u16::from(kind) << 10 | START);
            }
        }
    }
    wait_for_firmware();
}

/// Lascia al riavvio o allo spegnimento il tempo di avvenire.
fn wait_for_firmware() {
    for _ in 0..1_000_000 {
        core::hint::spin_loop();
    }
}

/// Chiude QEMU comunicando l'esito, poi si ferma. Da usare solo nelle prove: su una macchina
/// reale la porta potrebbe appartenere a un altro dispositivo.
pub fn exit_emulator(outcome: Outcome) -> ! {
    // QEMU termina con il codice (valore * 2) + 1, che tools/nova-dev si aspetta.
    let value = match outcome {
        Outcome::Success => 0x10,
        Outcome::Failure => 0x11,
    };
    // SAFETY: chi chiama ha chiesto una prova in QEMU, dove la porta chiude soltanto l'emulatore.
    unsafe { port::write(DEBUG_EXIT, value) };
    halt()
}

#[must_use]
pub fn cpu_info() -> CpuInfo {
    const FIRST_MODEL_LEAF: u32 = 0x8000_0002;
    const LAST_MODEL_LEAF: u32 = 0x8000_0004;

    let mut info = CpuInfo {
        vendor: [0; 12],
        model: [0; 48],
    };
    let vendor = __cpuid(0);
    copy_words(&mut info.vendor, [vendor.ebx, vendor.edx, vendor.ecx]);
    if __cpuid(0x8000_0000).eax >= LAST_MODEL_LEAF {
        for (part, leaf) in info
            .model
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip(FIRST_MODEL_LEAF..=LAST_MODEL_LEAF)
        {
            let text = __cpuid(leaf);
            copy_words(part, [text.eax, text.ebx, text.ecx, text.edx]);
        }
    }
    info
}

fn copy_words<const N: usize>(target: &mut [u8], words: [u32; N]) {
    for (bytes, word) in target.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *bytes = word.to_le_bytes();
    }
}
