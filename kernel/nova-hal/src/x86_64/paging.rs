//! Voci delle tabelle di pagina, e protezioni della memoria.

use core::arch::asm;

use super::{registers, segments};
use crate::paging::Format;
use crate::{Access, Cache, Protections};

const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const WRITE_THROUGH: u64 = 1 << 3;
const CACHE_DISABLE: u64 = 1 << 4;
/// Pagina grande, nelle tabelle del secondo livello.
const LARGE: u64 = 1 << 7;
/// Bit che, con i due precedenti, sceglie la riga della tabella PAT.
const PAT_SMALL: u64 = 1 << 7;
const PAT_LARGE: u64 = 1 << 12;
/// Con [`PRESENT`] spento: pagina prenotata, vedere [`crate::paging::Space::reserve`]. Il processore ignora questo bit,
/// e gli altri dicono solo i permessi: nessun indirizzo, che potrebbe usare in anticipo.
const RESERVED: u64 = 1 << 9;
/// Pagina usata anche da altri processi, vedere [`crate::paging::Space::share`]. [`WRITABLE`] è spento; il bit che segue
/// indica se il processo può modificarla, dopo averne avuta una copia. Il processore li ignora entrambi.
const SHARED: u64 = 1 << 10;
const WRITABLE_COPY: u64 = 1 << 11;
const NO_EXECUTE: u64 = 1 << 63;

/// Tipi di cache: le prime quattro righe sono quelle iniziali del processore, la quinta è a
/// scrittura protetta e la sesta combina le scritture, per il framebuffer. È la stessa tabella del
/// protocollo Limine.
const PAT: u64 = 0x0007_0105_0007_0406;
const PAT_REGISTER: u32 = 0x277;

pub struct Native;

/// Spazio di indirizzamento virtuale.
pub type AddressSpace = crate::paging::Space<Native>;

impl Format for Native {
    const UPPER_START: u64 = 0xffff_8000_0000_0000;
    const HAS_TWO_ROOTS: bool = false;
    const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

    fn is_present(entry: u64) -> bool {
        entry & PRESENT != 0
    }

    fn is_large(entry: u64) -> bool {
        entry & LARGE != 0
    }

    fn table(physical: u64, user: bool) -> u64 {
        physical | PRESENT | WRITABLE | if user { USER } else { 0 }
    }

    fn page(physical: u64, access: Access, large: bool) -> u64 {
        physical | flags(access, large)
    }

    fn access(entry: u64, large: bool) -> Access {
        let pat = if large { PAT_LARGE } else { PAT_SMALL };
        Access {
            write: entry & (WRITABLE | WRITABLE_COPY) != 0,
            execute: entry & NO_EXECUTE == 0,
            user: entry & USER != 0,
            cache: if entry & CACHE_DISABLE != 0 {
                Cache::Device
            } else if entry & pat != 0 {
                Cache::WriteCombining
            } else {
                Cache::Normal
            },
        }
    }

    fn reservation(access: Access) -> u64 {
        flags(access, false) & (WRITABLE | USER | NO_EXECUTE) | RESERVED
    }

    fn reserved(entry: u64) -> Option<Access> {
        (entry & (PRESENT | RESERVED) == RESERVED).then_some(Access {
            write: entry & WRITABLE != 0,
            execute: entry & NO_EXECUTE == 0,
            user: entry & USER != 0,
            cache: Cache::Normal,
        })
    }

    fn shared(entry: u64) -> u64 {
        let copy = if entry & WRITABLE != 0 {
            WRITABLE_COPY
        } else {
            0
        };
        entry & !WRITABLE | copy | SHARED
    }

    fn is_shared(entry: u64) -> bool {
        entry & SHARED != 0
    }

    fn publish() {
        // Una voce assente non è mai nella cache degli indirizzi.
    }

    fn flush(address: u64) {
        // SAFETY: scarta soltanto una traduzione memorizzata dal processore.
        unsafe { asm!("invlpg [{}]", in(reg) address, options(nostack, preserves_flags)) };
    }

    /// # Panics
    ///
    /// Se il loader ha attivato le tabelle a cinque livelli, che questo codice non prevede.
    unsafe fn activate(lower: u64, _upper: u64) {
        const FIVE_LEVELS: u64 = 1 << 12;
        let control: u64;
        // SAFETY: legge soltanto un registro di controllo.
        unsafe { asm!("mov {}, cr4", out(reg) control, options(nomem, nostack, preserves_flags)) };
        assert!(
            control & FIVE_LEVELS == 0,
            "tabelle di pagina a cinque livelli non previste"
        );
        // SAFETY: garantito da chi chiama.
        unsafe { asm!("mov cr3, {}", in(reg) lower, options(nostack, preserves_flags)) };
    }
}

/// Sceglie lo spazio del programma da riprendere. Se le tabelle sono separate diventa attivo solo al
/// ritorno al programma, altrimenti subito.
///
/// # Safety
///
/// Gli interrupt devono essere disabilitati. Lo spazio deve essere quello del kernel o venire da
/// [`AddressSpace::for_process`], ed esistere finché non se ne sceglie un altro.
pub unsafe fn activate_space(root: u64) {
    if super::has_separate_tables() {
        // SAFETY: garantito da chi chiama.
        unsafe { segments::set_user_root(root) };
        return;
    }
    // SAFETY: garantito da chi chiama: senza tabelle separate lo spazio contiene tutto il kernel.
    unsafe { asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags)) };
}

fn flags(access: Access, large: bool) -> u64 {
    let mut flags = PRESENT;
    if access.write {
        flags |= WRITABLE;
    }
    if access.user {
        flags |= USER;
    }
    if !access.execute {
        flags |= NO_EXECUTE;
    }
    if large {
        flags |= LARGE;
    }
    flags
        | match access.cache {
            Cache::Normal => 0,
            // Sesta riga della tabella PAT.
            Cache::WriteCombining => WRITE_THROUGH | if large { PAT_LARGE } else { PAT_SMALL },
            // Quarta riga: nessuna cache.
            Cache::Device => WRITE_THROUGH | CACHE_DISABLE,
        }
}

/// Attiva le protezioni della memoria offerte dal processore.
///
/// # Panics
///
/// Se il processore non può impedire l'esecuzione dei dati.
pub fn enable_protections() -> Protections {
    use core::arch::x86_64::{__cpuid, __cpuid_count};

    const EXTENDED_FEATURES: u32 = 0x8000_0001;
    const FEATURE_REGISTER: u32 = 0xc000_0080;
    const NO_EXECUTE_ENABLE: u64 = 1 << 11;
    const WRITE_PROTECT: u64 = 1 << 16;
    /// Segnala gli errori di calcolo con le eccezioni #MF e #XM.
    const FLOATING_POINT_ERRORS: u64 = 1 << 1 | 1 << 5;
    /// Unità in virgola mobile assente, o da rendere disponibile al primo uso. Il kernel ne salva subito
    /// i registri: rimandarlo ha permesso, su alcuni processori, di leggere quelli di altri.
    const FLOATING_POINT_DISABLED: u64 = 1 << 2 | 1 << 3;
    /// Istruzioni SSE.
    const VECTOR_FEATURES: u64 = 1 << 9 | 1 << 10;
    /// Registri AVX, che [`super::enable_defenses`] permette quando è sicuro.
    const EXTENDED_STATE: u64 = 1 << 18;
    /// Lettura dei contatori di prestazioni e scrittura delle basi dei segmenti da parte dei
    /// programmi.
    const USER_FEATURES: u64 = 1 << 8 | 1 << 16;
    /// Istruzione alternativa per le chiamate, che il kernel non gestisce.
    const FAST_SYSTEM_CALL: u64 = 1 << 0;
    const USER_INSTRUCTION_PREVENTION: u64 = 1 << 11;
    const SUPERVISOR_EXECUTION_PREVENTION: u64 = 1 << 20;
    const SUPERVISOR_ACCESS_PREVENTION: u64 = 1 << 21;
    /// Conserva alcune traduzioni quando cambia lo spazio: va spento, o quelle del loader
    /// sopravvivrebbero alle sue tabelle.
    const GLOBAL_PAGES: u64 = 1 << 7;

    assert!(
        __cpuid(EXTENDED_FEATURES).edx & (1 << 20) != 0,
        "il processore non può impedire l'esecuzione dei dati"
    );
    let features = if __cpuid(0).eax >= 7 {
        let leaf = __cpuid_count(7, 0);
        (leaf.ebx, leaf.ecx)
    } else {
        (0, 0)
    };
    let protections = Protections {
        user_execution: features.0 & (1 << 7) != 0,
        user_access: features.0 & (1 << 20) != 0,
    };

    let mut control = 0;
    if features.1 & (1 << 2) != 0 {
        control |= USER_INSTRUCTION_PREVENTION;
    }
    if protections.user_execution {
        control |= SUPERVISOR_EXECUTION_PREVENTION;
    }
    if protections.user_access {
        control |= SUPERVISOR_ACCESS_PREVENTION;
    }

    // SAFETY: i bit attivati sono supportati, SSE da ogni processore a 64 bit, e quelli spenti
    // riguardano funzioni non usate. Il kernel non usa i registri vettoriali, non esegue dati, non scrive in pagine di sola lettura e non ha pagine utente in uso. La tabella
    // PAT coincide con quella impostata dal loader, quindi le mappe attuali non cambiano tipo.
    unsafe {
        registers::write(
            FEATURE_REGISTER,
            registers::read(FEATURE_REGISTER) & !FAST_SYSTEM_CALL | NO_EXECUTE_ENABLE,
        );
        registers::write(PAT_REGISTER, PAT);
        asm!(
            "mov {value}, cr0",
            "or {value}, {bits}",
            "and {value}, {cleared}",
            "mov cr0, {value}",
            "mov {value}, cr4",
            "or {value}, {control}",
            "and {value}, {kept}",
            "mov cr4, {value}",
            value = out(reg) _,
            bits = in(reg) WRITE_PROTECT | FLOATING_POINT_ERRORS,
            cleared = in(reg) !FLOATING_POINT_DISABLED,
            control = in(reg) control | VECTOR_FEATURES,
            kept = in(reg) !(GLOBAL_PAGES | EXTENDED_STATE | USER_FEATURES),
            options(nostack)
        );
    }
    protections
}
