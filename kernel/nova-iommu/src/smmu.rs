//! Strutture di SMMUv3, dalla specifica "Arm System Memory Management Unit Architecture Specification, version 3",
//! documento IHI 0070.
//!
//! L'unità riconosce ogni dispositivo da un numero, che qui è sempre `device` e può essere diverso da quello sul bus. Gli
//! interrupt sono scritture in memoria come le altre: per consentirli basta che il dominio comprenda la pagina del
//! controller, che poi accetta solo quelli assegnati al dispositivo.

use crate::{Domain, Fault};

/// Byte occupati dai registri, in due parti da 64 KiB.
pub const REGISTERS: u64 = 0x2_0000;
/// Livelli delle tabelle, per indirizzi da 48 bit.
pub const LEVELS: u32 = 4;

/// Registri, come scostamento in byte. Da 32 bit, tranne dove indicato.
pub mod register {
    pub const FEATURES: u64 = 0x00;
    pub const SIZES: u64 = 0x04;
    pub const ADDRESSES: u64 = 0x14;
    pub const CONTROL: u64 = 0x20;
    /// Ripete [`CONTROL`] quando l'unità lo ha applicato.
    pub const CONTROL_DONE: u64 = 0x24;
    pub const CACHE: u64 = 0x28;
    pub const OPTIONS: u64 = 0x2c;
    /// Trattamento degli accessi quando l'unità è spenta.
    pub const WHEN_OFF: u64 = 0x44;
    pub const INTERRUPTS: u64 = 0x50;
    /// Da 64 bit.
    pub const DEVICE_TABLE: u64 = 0x80;
    pub const DEVICE_TABLE_FORMAT: u64 = 0x88;
    /// Da 64 bit.
    pub const COMMANDS: u64 = 0x90;
    pub const COMMANDS_WRITTEN: u64 = 0x98;
    pub const COMMANDS_READ: u64 = 0x9c;
    /// Da 64 bit.
    pub const EVENTS: u64 = 0xa0;
    pub const EVENTS_WRITTEN: u64 = 0x1_00a8;
    pub const EVENTS_READ: u64 = 0x1_00ac;
}

/// Bit di [`register::CONTROL`].
pub mod control {
    pub const ENABLED: u32 = 1 << 0;
    pub const EVENTS: u32 = 1 << 2;
    pub const COMMANDS: u32 = 1 << 3;
    /// Rifiuta gli indirizzi che un dispositivo dichiara di aver già tradotto da sé.
    pub const CHECK_TRANSLATED: u32 = 1 << 4;
}

/// Valore di [`register::CACHE`]: tabelle e code si leggono attraverso la cache dei processori.
pub const CACHE: u32 = 0b11_01_01 << 6 | 0b11_01_01;
/// Valore di [`register::OPTIONS`]: segnala i numeri fuori dalla tabella e ignora gli annullamenti dei processori, che
/// riguardano le loro tabelle.
pub const OPTIONS: u32 = 1 << 1 | 1 << 2;

/// Bit di [`register::WHEN_OFF`].
pub mod when_off {
    pub const REFUSE: u32 = 1 << 20;
    /// Applica il valore. Torna a zero quando è fatto.
    pub const UPDATE: u32 = 1 << 31;
}

/// Ciò che serve sapere di un'unità.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// Domini utilizzabili, da zero escluso a questo valore escluso.
    pub domains: u32,
    /// Bit del numero di un dispositivo.
    pub device_bits: u32,
    /// Logaritmo dei posti nelle code, al massimo una pagina ciascuna.
    pub command_bits: u32,
    pub event_bits: u32,
    /// Bit degli indirizzi fisici, come codice da scrivere nei domini.
    address_size: u64,
}

/// Interpreta i registri [`register::FEATURES`], [`register::SIZES`] e [`register::ADDRESSES`]. `None` se manca una
/// funzione necessaria.
#[must_use]
pub fn features(features: u32, sizes: u32, addresses: u32) -> Option<Features> {
    let field = |value: u32, start: u32, bits: u32| value >> start & ((1 << bits) - 1);
    let has_first_stage = field(features, 1, 1) != 0;
    let has_long_tables = field(features, 3, 1) != 0;
    // Legge le tabelle attraverso la cache. Senza, il kernel leggerebbe eventi vecchi.
    let is_coherent = field(features, 4, 1) != 0;
    // Un accesso errato si può concludere subito, invece di restare sospeso.
    let can_terminate = field(features, 24, 2) != 0b10;
    let is_little_endian = field(features, 21, 2) != 0b11;
    let has_two_levels = field(features, 27, 2) == 1;
    let has_small_pages = field(addresses, 4, 1) != 0;
    // Code e tabelle già scelte dal produttore, in memoria propria.
    let is_fixed = field(sizes, 29, 2) != 0;
    let command_bits = field(sizes, 21, 5).min(8);
    let is_supported = has_first_stage
        && has_long_tables
        && is_coherent
        && can_terminate
        && is_little_endian
        && has_two_levels
        && has_small_pages
        && !is_fixed
        && command_bits >= 3;
    is_supported.then_some(Features {
        domains: 1 << if field(features, 12, 1) != 0 { 16 } else { 8 },
        device_bits: field(sizes, 0, 6).min(32),
        command_bits,
        event_bits: field(sizes, 16, 5).min(7),
        // Le tabelle con pagine da 4 KiB non vanno oltre 48 bit.
        address_size: field(addresses, 0, 3).min(5).into(),
    })
}

/// Dispositivi di una parte della tabella. La tabella principale indica le parti; una assente rifiuta ogni accesso.
pub const PART: u32 = 1 << PART_BITS;
const PART_BITS: u32 = 8;
pub const DEVICE_ENTRY_SIZE: u64 = 64;
pub const DOMAIN_ENTRY_SIZE: u64 = 64;

/// Byte della tabella principale, per numeri di `bits` bit.
#[must_use]
pub fn device_table_size(bits: u32) -> u64 {
    8 << bits.saturating_sub(PART_BITS)
}

/// Valore di [`register::DEVICE_TABLE`].
#[must_use]
pub fn device_table(address: u64) -> u64 {
    READ_HINT | address & TABLE_ADDRESS
}

/// Valore di [`register::DEVICE_TABLE_FORMAT`], per numeri di `bits` bit.
#[must_use]
pub fn device_table_format(bits: u32) -> u32 {
    const TWO_LEVELS: u32 = 1 << 16;
    TWO_LEVELS | PART_BITS << 6 | bits
}

/// Voce della tabella principale: una parte di [`PART`] voci, allineata alla propria lunghezza.
#[must_use]
pub fn part(address: u64) -> u64 {
    address & TABLE_ADDRESS | u64::from(PART_BITS + 1)
}

/// Parte indicata da una voce, se c'è.
#[must_use]
pub fn part_address(entry: u64) -> Option<u64> {
    (entry & 0x1f != 0).then_some(entry & TABLE_ADDRESS)
}

/// Valore di [`register::COMMANDS`] e [`register::EVENTS`], per una coda di `1 << bits` posti.
#[must_use]
pub fn queue(address: u64, bits: u32) -> u64 {
    READ_HINT | address & 0x000f_ffff_ffff_ffe0 | u64::from(bits)
}

const READ_HINT: u64 = 1 << 62;
const TABLE_ADDRESS: u64 = 0x000f_ffff_ffff_ffc0;
const VALID: u64 = 1;

/// Prima parola di un dispositivo, che lo collega al dominio descritto a `domain`. È l'unica che cambia mentre l'unità è
/// in funzione: le altre sono [`DEVICE_OPTIONS`] e zeri.
#[must_use]
pub fn device(domain: u64) -> u64 {
    const FIRST_STAGE: u64 = 0b101 << 1;
    VALID | FIRST_STAGE | domain & TABLE_ADDRESS
}

/// Seconda parola: descrizione del dominio letta attraverso la cache. Il dispositivo non può chiedere traduzioni da
/// conservare: sfuggirebbero agli annullamenti.
pub const DEVICE_OPTIONS: u64 = 0b11_01_01 << 2;

/// Tipi di memoria a cui si riferiscono le tabelle: normale, e registri di dispositivi.
pub const ATTRIBUTES: u64 = 0x04_ff;

impl Features {
    /// Descrizione di un dominio, in [`DOMAIN_ENTRY_SIZE`] byte: le parole mancanti sono zero. La prima si scrive per
    /// ultima.
    #[must_use]
    pub fn domain(&self, domain: &Domain, identifier: u16) -> [u64; 4] {
        const ADDRESS_BITS: u64 = 48;
        /// Tabelle lette attraverso la cache.
        const CACHED: u64 = 0b11_01_01 << 8;
        /// Gli indirizzi alti, che avrebbero tabelle proprie, sono rifiutati.
        const NO_HIGH_ADDRESSES: u64 = 1 << 30;
        const VALID: u64 = 1 << 31;
        const LONG_TABLES: u64 = 1 << 41;
        /// Un accesso rifiutato si registra e il dispositivo riceve un errore.
        const REPORTED: u64 = 1 << 45;
        const REFUSED: u64 = 1 << 46;
        /// Il dominio non è uno di quelli dei processori.
        const PRIVATE: u64 = 1 << 47;
        let size = (64 - ADDRESS_BITS) | self.address_size << 32;
        let options = LONG_TABLES | REPORTED | REFUSED | PRIVATE;
        [
            size | CACHED | NO_HIGH_ADDRESSES | VALID | options | u64::from(identifier) << 48,
            domain.root(),
            0,
            ATTRIBUTES,
        ]
    }
}

/// Posizione in una coda, con un bit in più che cambia a ogni giro: distingue una coda piena da una vuota.
#[must_use]
pub fn advance(position: u32, bits: u32) -> u32 {
    (position + 1) & ((2 << bits) - 1)
}

/// Ultimo bit delle posizioni degli eventi: cambia quando uno è andato perso.
pub const OVERFLOW: u32 = 1 << 31;

pub const COMMAND_SIZE: u64 = 16;
pub const EVENT_SIZE: u64 = 32;

/// Comandi. L'unità conserva copie delle tabelle: dopo ogni modifica vanno scartate.
pub mod command {
    /// Ogni voce dei dispositivi e ogni descrizione dei domini.
    pub const FORGET_DEVICES: [u64; 2] = [0x04, 31];
    /// Ogni traduzione, tranne quelle di un hypervisor, che il kernel non usa.
    pub const FORGET_TRANSLATIONS: [u64; 2] = [0x30, 0];
    /// Conclude i comandi precedenti e gli accessi che usavano le copie scartate.
    pub const WAIT: [u64; 2] = [0x46, 0];

    /// La voce di un dispositivo, la parte che la contiene e la descrizione del suo dominio.
    #[must_use]
    pub fn forget_device(device: u32) -> [u64; 2] {
        [0x03 | (device as u64) << 32, 0]
    }

    /// Tutte le traduzioni di un dominio.
    #[must_use]
    pub fn forget_domain(identifier: u16) -> [u64; 2] {
        [0x11 | (identifier as u64) << 48, 0]
    }
}

/// Legge un evento, se riguarda un dispositivo. `source` indica il suo numero sul bus.
#[must_use]
pub fn fault(event: [u64; 3], source: impl Fn(u32) -> Option<u16>) -> Option<Fault> {
    let reason = event[0] as u8;
    // Traduzione vietata, tabelle illeggibili, accesso rifiutato.
    let has_address = matches!(reason, 0x07 | 0x0b | 0x10..=0x13);
    // Voci errate, richiesta non valida.
    let is_known = has_address || matches!(reason, 0x02..=0x06 | 0x08..=0x0a);
    is_known.then_some(Fault {
        source: source((event[0] >> 32) as u32)?,
        address: if has_address { event[2] } else { 0 },
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, Full, Tables};

    struct OnePage;

    impl Tables for OnePage {
        fn allocate(&mut self) -> Option<u64> {
            Some(0x12_3000)
        }
        fn release(&mut self, _: u64) {}
        fn read(&self, _: u64) -> u64 {
            0
        }
        fn write(&mut self, _: u64, _: u64) {}
    }

    /// Registri dell'unità di QEMU 8.2.
    const FEATURES: [u32; 3] = [0x0d10_101a, 0x0273_0010, 0x0000_0074];

    #[test]
    fn missing_features_are_noticed() {
        let [first, sizes, addresses] = FEATURES;
        let found = features(first, sizes, addresses).unwrap();
        assert_eq!((found.domains, found.device_bits), (1 << 16, 16));
        assert_eq!((found.command_bits, found.event_bits), (8, 7));
        // Primo stadio, tabelle lunghe, cache, due livelli.
        for bit in [1, 3, 4, 27] {
            assert_eq!(features(first & !(1 << bit), sizes, addresses), None);
        }
        assert_eq!(features(first, sizes, addresses & !(1 << 4)), None);
        assert_eq!(features(first, sizes | 1 << 29, addresses), None);
        assert_eq!(features(first, sizes & !(0x1f << 21), addresses), None);
        let small = features(first & !(1 << 12), sizes, addresses).unwrap();
        assert_eq!(small.domains, 256);
    }

    #[test]
    fn device_entries_follow_the_format() -> Result<(), Full> {
        assert_eq!(device_table_size(16), 2048);
        assert_eq!(device_table_size(4), 8);
        assert_eq!(device_table_format(16), 0x1_0210);
        assert_eq!(part(0x8000), 0x8009);
        assert_eq!(part_address(0x8009), Some(0x8000));
        assert_eq!(part_address(0), None);
        assert_eq!(queue(0x3000, 8), 0x4000_0000_0000_3008);
        assert_eq!(device(0x4040), 0x404b);

        let [first, sizes, addresses] = FEATURES;
        let found = features(first, sizes, addresses).unwrap();
        let domain = Domain::new(Format::Arm, LEVELS, true, &mut OnePage)?;
        assert_eq!(
            found.domain(&domain, 7),
            [0x0007_e204_c000_3510, 0x12_3000, 0, 0x04ff]
        );
        Ok(())
    }

    #[test]
    fn queues_distinguish_full_and_empty() {
        assert_eq!(advance(0, 3), 1);
        assert_eq!(advance(7, 3), 8);
        assert_eq!(advance(15, 3), 0);
    }

    #[test]
    fn commands_and_events_follow_the_format() {
        assert_eq!(command::forget_device(0x0113), [0x0000_0113_0000_0003, 0]);
        assert_eq!(command::forget_domain(7), [0x0007_0000_0000_0011, 0]);
        let known = |device| (device == 0x1_0100).then_some(0x0100);
        let expected = Fault {
            source: 0x0100,
            address: 0x20_0008,
            reason: 0x10,
        };
        let event = [0x0001_0100_0000_0010, 0, 0x20_0008];
        assert_eq!(fault(event, known), Some(expected));
        // Dispositivo che il kernel non conosce, posto vuoto.
        assert_eq!(fault([0x10, 0, 0], known), None);
        assert_eq!(fault([0x0001_0100_0000_0000, 0, 0], known), None);
    }
}
