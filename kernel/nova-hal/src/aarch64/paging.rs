//! Tabelle di pagina attive e protezioni della memoria.

use core::arch::asm;

use super::{read_register, serial};
use crate::paging::Format;
use crate::{Access, Protections, entries};

pub struct Native;

/// Spazio di indirizzamento virtuale.
pub type AddressSpace = crate::paging::Space<Native>;

impl Format for Native {
    const UPPER_START: u64 = entries::UPPER_START;
    const HAS_TWO_ROOTS: bool = entries::HAS_TWO_ROOTS;
    const ADDRESS: u64 = entries::ADDRESS_BITS;

    fn is_present(entry: u64) -> bool {
        entries::is_present(entry)
    }

    fn is_large(entry: u64) -> bool {
        entries::is_large(entry)
    }

    fn table(physical: u64, _user: bool) -> u64 {
        entries::table(physical)
    }

    fn page(physical: u64, access: Access, large: bool) -> u64 {
        entries::page(physical, access, large)
    }

    fn access(entry: u64, _large: bool) -> Access {
        entries::access(entry)
    }

    fn reservation(access: Access) -> u64 {
        entries::reservation(access)
    }

    fn reserved(entry: u64) -> Option<Access> {
        entries::reserved(entry)
    }

    fn shared(entry: u64) -> u64 {
        entries::shared(entry)
    }

    fn is_shared(entry: u64) -> bool {
        entries::is_shared(entry)
    }

    fn publish() {
        // SAFETY: attende che la voce scritta sia visibile a tutti i processori.
        unsafe { asm!("dsb ishst", "isb", options(nostack, preserves_flags)) };
    }

    /// Raggiunge anche gli altri processori.
    fn flush(address: u64) {
        /// L'istruzione accetta solo il numero di pagina.
        const PAGE: u64 = (1 << 44) - 1;
        // SAFETY: scarta soltanto traduzioni memorizzate, dopo che la modifica è visibile a tutti.
        unsafe {
            asm!(
                "dsb ishst",
                "tlbi vaae1is, {}",
                "dsb ish",
                "isb",
                in(reg) address >> 12 & PAGE,
                options(nostack, preserves_flags)
            );
        }
    }

    unsafe fn activate(lower: u64, upper: u64) {
        // SAFETY: garantito da chi chiama. Tra le due scritture e la cancellazione il processore può usare sia le
        // tabelle nuove sia quelle precedenti, che contengono le stesse pagine.
        unsafe {
            asm!(
                "dsb ishst",
                "msr ttbr1_el1, {upper}",
                "msr ttbr0_el1, {lower}",
                "isb",
                "tlbi vmalle1",
                "dsb nsh",
                "ic iallu",
                "dsb nsh",
                "isb",
                upper = in(reg) upper,
                lower = in(reg) lower,
                options(nostack, preserves_flags)
            );
        }
        serial::use_kernel_pages();
    }
}

/// Sceglie lo spazio del programma da riprendere, attivo da subito. Quello del kernel ha la metà inferiore vuota.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Lo spazio deve essere quello del kernel o venire da
/// [`crate::paging::Space::for_process`], ed esistere finché non se ne sceglie un altro.
pub unsafe fn activate_space(root: u64) {
    // SAFETY: garantito da chi chiama. La metà superiore non cambia.
    unsafe {
        asm!(
            "msr ttbr0_el1, {}",
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            in(reg) root,
            options(nostack, preserves_flags)
        );
    }
}

/// Attiva le protezioni della memoria offerte dal processore. Che i dati non si eseguano e che il kernel non esegua le
/// pagine dei programmi dipende solo dalle tabelle, su ogni processore.
pub fn enable_protections() -> Protections {
    /// Una pagina scrivibile non è mai eseguibile, qualunque cosa dica la tabella.
    const WRITE_NO_EXECUTE: u64 = 1 << 19;
    /// Con zero, ogni ingresso nel kernel vieta l'accesso alle pagine dei programmi.
    const KEEP_USER_ACCESS: u64 = 1 << 23;

    let user_access = read_register!("id_aa64mmfr1_el1") >> 20 & 0xf != 0;
    let mut control = read_register!("sctlr_el1") | WRITE_NO_EXECUTE;
    if user_access {
        control &= !KEEP_USER_ACCESS;
    }
    // SAFETY: il kernel non esegue pagine scrivibili e non ha pagine dei programmi in uso. Le righe di `MAIR_EL1`
    // usate dal loader per la memoria normale non cambiano; quella dello schermo vale solo per la mappa del
    // loader, che il kernel sta per abbandonare.
    unsafe {
        asm!(
            "msr mair_el1, {kinds}",
            "msr sctlr_el1, {control}",
            "isb",
            kinds = in(reg) entries::MEMORY_KINDS,
            control = in(reg) control,
            options(nostack, preserves_flags)
        );
        if user_access {
            // `msr pan, #1`, che il compilatore accetta solo per processori recenti.
            asm!(".inst 0xd500419f", options(nostack, preserves_flags));
        }
    }
    Protections {
        user_execution: true,
        user_access,
    }
}
