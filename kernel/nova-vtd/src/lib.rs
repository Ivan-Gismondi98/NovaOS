//! Strutture di Intel VT-d, l'unità che limita la memoria raggiungibile dai dispositivi (IOMMU).
//!
//! Qui stanno formati e tabelle, senza accesso all'hardware: registri e memoria sono del kernel. Ogni
//! dispositivo ha un dominio, cioè tabelle proprie. Ciò che non vi compare è vietato.

#![no_std]
#![forbid(unsafe_code)]

mod domain;

pub use domain::{Domain, Full, Tables};

const PRESENT: u64 = 1;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

/// Registri, come scostamento in byte. Dove non indicato sono a 32 bit.
pub mod register {
    /// 64 bit.
    pub const CAPABILITY: u64 = 0x08;
    /// 64 bit.
    pub const EXTENDED_CAPABILITY: u64 = 0x10;
    pub const COMMAND: u64 = 0x18;
    pub const STATUS: u64 = 0x1c;
    /// 64 bit.
    pub const ROOT_TABLE: u64 = 0x20;
    pub const FAULT_STATUS: u64 = 0x34;
    /// 64 bit.
    pub const QUEUE_TAIL: u64 = 0x88;
    /// 64 bit.
    pub const QUEUE_ADDRESS: u64 = 0x90;
    /// 64 bit.
    pub const INTERRUPT_TABLE: u64 = 0xb8;
}

/// Bit di [`register::COMMAND`], ripetuti in [`register::STATUS`] quando hanno effetto.
pub mod command {
    pub const TRANSLATION: u32 = 1 << 31;
    pub const SET_ROOT_TABLE: u32 = 1 << 30;
    pub const QUEUE: u32 = 1 << 26;
    pub const INTERRUPTS: u32 = 1 << 25;
    pub const SET_INTERRUPT_TABLE: u32 = 1 << 24;
    /// Comandi che descrivono uno stato; gli altri valgono una volta sola.
    pub const PERSISTENT: u32 = TRANSLATION | QUEUE | INTERRUPTS;
}

/// Caratteristiche dell'unità che servono al kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// Livelli delle tabelle: 3 o 4.
    pub levels: u32,
    /// Domini utilizzabili, da zero escluso a questo valore escluso.
    pub domains: u32,
    /// L'unità non legge la cache del processore: le tabelle vanno scritte fino in memoria.
    pub needs_flush: bool,
    /// L'unità accetta pagine da 2 MiB.
    pub has_large_pages: bool,
    /// Posizione e numero dei registri che descrivono gli accessi rifiutati.
    pub faults: u64,
    pub fault_count: u64,
}

impl Features {
    /// Interpreta i due registri. `None` se manca una funzione necessaria: tabelle da 3 o 4 livelli,
    /// coda dei comandi, controllo degli interrupt.
    #[must_use]
    pub fn new(capability: u64, extended: u64) -> Option<Self> {
        const THREE_LEVELS: u64 = 1 << 9;
        const FOUR_LEVELS: u64 = 1 << 10;
        const LARGE_PAGES: u64 = 1 << 34;
        const COHERENT: u64 = 1 << 0;
        const QUEUE: u64 = 1 << 1;
        const INTERRUPTS: u64 = 1 << 3;
        let levels = if capability & FOUR_LEVELS != 0 {
            4
        } else if capability & THREE_LEVELS != 0 {
            3
        } else {
            return None;
        };
        if extended & (QUEUE | INTERRUPTS) != QUEUE | INTERRUPTS {
            return None;
        }
        Some(Self {
            levels,
            domains: 1 << (4 + 2 * (capability & 7).min(6)),
            has_large_pages: capability & LARGE_PAGES != 0,
            needs_flush: extended & COHERENT == 0,
            faults: (capability >> 24 & 0x3ff) * 16,
            fault_count: (capability >> 40 & 0xff) + 1,
        })
    }
}

/// Identifica un dispositivo nei messaggi sul bus: bus, dispositivo e funzione.
#[must_use]
pub fn source(bus: u8, device: u8, function: u8) -> u16 {
    u16::from(bus) << 8 | u16::from(device & 31) << 3 | u16::from(function & 7)
}

/// Voce della tabella principale, una per bus.
#[must_use]
pub fn root_entry(context_table: u64) -> [u64; 2] {
    [context_table & ADDRESS | PRESENT, 0]
}

/// Voce di un dispositivo: collega il dispositivo a un dominio.
#[must_use]
pub fn context_entry(domain: &Domain, identifier: u16) -> [u64; 2] {
    let width = u64::from(domain.levels() - 2);
    [
        domain.root() & ADDRESS | PRESENT,
        u64::from(identifier) << 8 | width,
    ]
}

/// Voce della tabella degli interrupt: l'unità consegna l'interrupt solo se arriva da `source`.
#[must_use]
pub fn interrupt_entry(vector: u8, controller: u8, source: u16) -> [u64; 2] {
    const VERIFY_SOURCE: u64 = 1 << 18;
    [
        PRESENT | u64::from(vector) << 16 | u64::from(controller) << 40,
        VERIFY_SOURCE | u64::from(source),
    ]
}

/// Indirizzo a cui il dispositivo scrive per generare l'interrupt descritto da una voce. Il valore da
/// scrivere è zero.
#[must_use]
pub fn interrupt_address(entry: u16) -> u64 {
    const REMAPPED: u64 = 1 << 4;
    let entry = u64::from(entry);
    0xfee0_0000 | REMAPPED | (entry & 0x7fff) << 5 | (entry >> 15) << 2
}

/// Comandi per la coda. L'unità conserva copie delle tabelle: dopo ogni modifica vanno scartate.
pub mod invalidate {
    /// Tutte le voci dei dispositivi.
    pub const CONTEXTS: [u64; 2] = [0x1 | 1 << 4, 0];
    /// Tutte le traduzioni, dopo la fine degli accessi in corso.
    pub const TRANSLATIONS: [u64; 2] = [0x2 | 1 << 4 | 1 << 6 | 1 << 7, 0];
    /// Tutti gli interrupt.
    pub const INTERRUPTS: [u64; 2] = [0x4, 0];

    /// Scrive `value` all'indirizzo fisico indicato quando i comandi precedenti sono conclusi.
    #[must_use]
    pub fn then_write(value: u32, address: u64) -> [u64; 2] {
        const WRITE: u64 = 1 << 5;
        [0x5 | WRITE | (value as u64) << 32, address & !3]
    }
}

/// Accesso rifiutato dall'unità.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub source: u16,
    pub address: u64,
    /// Codice del motivo, definito da VT-d.
    pub reason: u8,
}

impl Fault {
    /// Bit che indica una descrizione presente, nella parte alta. Scriverlo la cancella.
    pub const RECORDED: u64 = 1 << 63;

    #[must_use]
    pub fn decode([low, high]: [u64; 2]) -> Option<Self> {
        (high & Self::RECORDED != 0).then_some(Self {
            source: high as u16,
            address: low & !0xfff,
            reason: (high >> 32) as u8,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_are_read() {
        // Tre livelli, 65536 domini, un solo registro degli errori a 0x220.
        let capability = 0x22 << 24 | 1 << 9 | 6;
        let features = Features::new(capability, 0xf0f4a).unwrap();
        assert_eq!((features.levels, features.domains), (3, 1 << 16));
        assert!(features.needs_flush);
        assert_eq!((features.faults, features.fault_count), (0x220, 1));
        let four = Features::new(capability | 1 << 10, 0xf0f4b).unwrap();
        assert_eq!((four.levels, four.needs_flush), (4, false));
        for (capability, extended) in [(0, 0xf0f4a), (capability, 0x2), (capability, 0x8)] {
            assert_eq!(Features::new(capability, extended), None);
        }
    }

    #[test]
    fn entries_follow_the_format() {
        assert_eq!(source(1, 2, 3), 0x0113);
        assert_eq!(root_entry(0x1234_5000), [0x1234_5001, 0]);
        assert_eq!(
            interrupt_entry(0x51, 3, 0x0100),
            [0x0000_0300_0051_0001, 0x0004_0100]
        );
        assert_eq!(interrupt_address(5), 0xfee0_00b0);
        assert_eq!(interrupt_address(0x8001), 0xfee0_0034);
        assert_eq!(
            invalidate::then_write(7, 0x3000),
            [0x0000_0007_0000_0025, 0x3000]
        );
    }

    #[test]
    fn faults_are_decoded() {
        assert_eq!(Fault::decode([0x5000, 5]), None);
        let high = Fault::RECORDED | 0x05 << 32 | 0x0100;
        let expected = Fault {
            source: 0x0100,
            address: 0x20_0000,
            reason: 5,
        };
        assert_eq!(Fault::decode([0x20_0000, high]), Some(expected));
    }
}
