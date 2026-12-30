//! Voci delle tabelle di pagina di ARM64, con pagine da 4 KiB e indirizzi fisici fino a 48 bit.
//!
//! Il file contiene solo calcoli, così si prova anche su Linux.

use crate::{Access, Cache};

pub(crate) const PRESENT: u64 = 1 << 0;
/// Tabella successiva, oppure pagina da 4 KiB all'ultimo livello. Spento indica una pagina grande.
const NOT_LARGE: u64 = 1 << 1;
/// Riga di [`MEMORY_KINDS`].
const KIND: u32 = 2;
const USER: u64 = 1 << 6;
const READ_ONLY: u64 = 1 << 7;
/// Cache coerente tra i processori.
const INNER_SHAREABLE: u64 = 0b11 << 8;
/// Senza questo bit il primo accesso causerebbe un errore.
const ACCESSED: u64 = 1 << 10;
/// Vale solo per lo spazio attivo, non per tutti.
const NOT_GLOBAL: u64 = 1 << 11;
const KERNEL_NO_EXECUTE: u64 = 1 << 53;
const USER_NO_EXECUTE: u64 = 1 << 54;
/// Bit che il processore ignora. Il primo, con [`PRESENT`] spento, indica una pagina prenotata; gli altri due una pagina
/// in comune, e se il processo può modificarla dopo averne avuta una copia.
const RESERVED: u64 = 1 << 55;
const SHARED: u64 = 1 << 56;
const WRITABLE_COPY: u64 = 1 << 57;
const ADDRESS: u64 = 0x0000_ffff_ffff_f000;

/// Registro `MAIR_EL1`: memoria normale, memoria senza cache che raggruppa le scritture, registri dei dispositivi. Le
/// prime due righe sono quelle del protocollo Limine.
pub(crate) const MEMORY_KINDS: u64 = 0x04_44_ff;
const NORMAL: u64 = 0;
const WRITE_COMBINING: u64 = 1;
const DEVICE: u64 = 2;

pub(crate) const UPPER_START: u64 = 0xffff_0000_0000_0000;
pub(crate) const HAS_TWO_ROOTS: bool = true;
pub(crate) const ADDRESS_BITS: u64 = ADDRESS;

pub(crate) fn is_present(entry: u64) -> bool {
    entry & PRESENT != 0
}

pub(crate) fn is_large(entry: u64) -> bool {
    entry & NOT_LARGE == 0
}

/// Le tabelle non limitano i permessi: decide l'ultima voce.
pub(crate) fn table(physical: u64) -> u64 {
    physical | PRESENT | NOT_LARGE
}

pub(crate) fn page(physical: u64, access: Access, large: bool) -> u64 {
    let kind = match access.cache {
        Cache::Normal => NORMAL,
        Cache::WriteCombining => WRITE_COMBINING,
        Cache::Device => DEVICE,
    };
    let size = if large { 0 } else { NOT_LARGE };
    physical | PRESENT | size | kind << KIND | INNER_SHAREABLE | ACCESSED | permissions(access)
}

fn permissions(access: Access) -> u64 {
    // Nemmeno le pagine del kernel: con le tabelle separate una loro traduzione non deve valere durante un programma.
    let mut bits = NOT_GLOBAL;
    if !access.write {
        bits |= READ_ONLY;
    }
    if access.user {
        bits |= USER;
    }
    // Il kernel non esegue mai le pagine dei programmi, né i programmi le sue.
    if !access.execute || access.user {
        bits |= KERNEL_NO_EXECUTE;
    }
    if !access.execute || !access.user {
        bits |= USER_NO_EXECUTE;
    }
    bits
}

pub(crate) fn access(entry: u64) -> Access {
    let user = entry & USER != 0;
    let no_execute = if user {
        USER_NO_EXECUTE
    } else {
        KERNEL_NO_EXECUTE
    };
    Access {
        write: entry & READ_ONLY == 0 || entry & WRITABLE_COPY != 0,
        execute: entry & no_execute == 0,
        user,
        cache: match entry >> KIND & 0b111 {
            WRITE_COMBINING => Cache::WriteCombining,
            DEVICE => Cache::Device,
            _ => Cache::Normal,
        },
    }
}

pub(crate) fn reservation(access: Access) -> u64 {
    permissions(access) | RESERVED
}

pub(crate) fn reserved(entry: u64) -> Option<Access> {
    (entry & (PRESENT | RESERVED) == RESERVED).then(|| Access {
        cache: Cache::Normal,
        ..access(entry)
    })
}

pub(crate) fn shared(entry: u64) -> u64 {
    let copy = if entry & READ_ONLY == 0 {
        WRITABLE_COPY
    } else {
        0
    };
    entry | READ_ONLY | copy | SHARED
}

pub(crate) fn is_shared(entry: u64) -> bool {
    entry & SHARED != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_match_the_architecture() {
        // Valori ricavati dal manuale: AttrIndx, AP, SH, AF, nG, PXN e UXN.
        assert_eq!(
            page(0x5000, Access::READ_EXECUTE, false),
            0x0040_0000_0000_5f83
        );
        assert_eq!(
            page(0x5000, Access::READ_WRITE, false),
            0x0060_0000_0000_5f03
        );
        let code = Access {
            user: true,
            ..Access::READ_EXECUTE
        };
        assert_eq!(page(0x20_0000, code, true), 0x0020_0000_0020_0fc1);
        let device = Access {
            cache: Cache::Device,
            ..Access::READ_WRITE
        };
        assert_eq!(page(0, device, false), 0x0060_0000_0000_0f0b);
        assert_eq!(MEMORY_KINDS >> (8 * DEVICE), 0x04);
    }
}
