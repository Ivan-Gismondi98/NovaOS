//! Implementazione per x86-64.

mod exceptions;
mod interrupts;
mod paging;
mod port;
mod registers;
mod segments;
mod serial;

use core::arch::asm;
use core::arch::x86_64::__cpuid;
use core::sync::atomic::{AtomicBool, Ordering};

pub use exceptions::{Exception, provoke};
pub use interrupts::{
    ReferenceCounter, board_seconds, enable_interrupts, init_interrupts, interrupt_controller,
    measure_timer, set_timer, wait_for_interrupt,
};
pub use paging::{AddressSpace, enable_protections};
pub use serial::SerialPort;

use crate::{CpuInfo, Outcome};

/// Porta del dispositivo `isa-debug-exit` di QEMU, configurata da tools/nova-dev.
const DEBUG_EXIT: u16 = 0xf4;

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
        segments::load();
        exceptions::load(on_exception);
    }
}

/// Disabilita gli interrupt e indica se erano abilitati.
#[must_use]
pub fn disable_interrupts() -> bool {
    const INTERRUPT_FLAG: u64 = 1 << 9;
    let flags: u64;
    // SAFETY: rimanda gli interrupt e non modifica dati. Senza `nomem`, il compilatore non sposta
    // gli accessi alla memoria prima di questo punto.
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
    flags & INTERRUPT_FLAG != 0
}

/// Ripristina lo stato restituito da [`disable_interrupts`].
pub fn restore_interrupts(enabled: bool) {
    if enabled {
        // SAFETY: gli interrupt erano già abilitati, quindi la loro gestione è pronta.
        unsafe { asm!("sti", options(nostack)) };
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
