//! Strutture di AMD-Vi, dalla specifica "AMD I/O Virtualization Technology (IOMMU)", documento 48882.

use crate::{ADDRESS, Domain, Fault};

/// Byte occupati dai registri.
pub const REGISTERS: u64 = 0x4000;
/// Livelli delle tabelle: ogni unità accetta almeno questi.
pub const LEVELS: u32 = 4;
/// Domini utilizzabili, da zero escluso a questo valore escluso.
pub const DOMAINS: u32 = 1 << 16;

/// Registri a 64 bit, come scostamento in byte.
pub mod register {
    pub const DEVICE_TABLE: u64 = 0x00;
    pub const COMMANDS: u64 = 0x08;
    pub const EVENTS: u64 = 0x10;
    pub const CONTROL: u64 = 0x18;
    /// Area di memoria che i dispositivi raggiungono senza controllo.
    pub const EXCLUSION: u64 = 0x20;
    /// Funzioni offerte.
    pub const FEATURES: u64 = 0x30;
    pub const COMMANDS_HEAD: u64 = 0x2000;
    pub const COMMANDS_TAIL: u64 = 0x2008;
    pub const EVENTS_HEAD: u64 = 0x2010;
    pub const EVENTS_TAIL: u64 = 0x2018;
    pub const STATUS: u64 = 0x2020;
}

/// Bit di [`register::CONTROL`].
pub mod control {
    pub const ENABLED: u64 = 1 << 0;
    pub const EVENTS: u64 = 1 << 2;
    /// L'unità legge la tabella dei dispositivi attraverso la cache del processore.
    pub const COHERENT: u64 = 1 << 10;
    pub const COMMANDS: u64 = 1 << 12;
    /// Impostazioni del collegamento con il processore, scelte dal firmware per questo computer.
    pub const FROM_FIRMWARE: u64 = 1 << 1 | 1 << 8 | 1 << 9 | 1 << 11;
}

/// Vero se l'unità accetta [`invalidate::ALL`], necessario per togliere ciò che resta del firmware. Manca solo nelle
/// prime versioni.
#[must_use]
pub fn is_supported(features: u64) -> bool {
    features & 1 << 6 != 0
}

/// Bit di [`register::STATUS`].
pub mod status {
    /// Un evento è andato perso. L'unità non ne registra altri finché l'elenco non riparte.
    pub const OVERFLOW: u64 = 1 << 0;
    pub const EVENTS_RUNNING: u64 = 1 << 3;
    pub const COMMANDS_RUNNING: u64 = 1 << 4;
}

/// Byte della tabella dei dispositivi, che li comprende tutti: uno assente non verrebbe controllato.
pub const DEVICE_TABLE_SIZE: u64 = DEVICE_ENTRY_SIZE << 16;
pub const DEVICE_ENTRY_SIZE: u64 = 32;

/// Valore di [`register::DEVICE_TABLE`].
#[must_use]
pub fn device_table(address: u64) -> u64 {
    address & ADDRESS | (DEVICE_TABLE_SIZE / 4096 - 1)
}

/// Valore di [`register::COMMANDS`] e [`register::EVENTS`], per una pagina di 256 voci.
#[must_use]
pub fn queue(address: u64) -> u64 {
    address & ADDRESS | 8 << 56
}

const VALID: u64 = 1;

/// Prime due parole di un dispositivo che non raggiunge nulla. Una voce vuota consentirebbe tutto.
pub const NO_MEMORY: [u64; 2] = [VALID | TRANSLATED, 0];
/// Terza parola di un dispositivo che non può generare interrupt. La quarta è sempre zero.
pub const NO_INTERRUPTS: u64 = VALID;
const TRANSLATED: u64 = 1 << 1;

/// Prime due parole di un dispositivo collegato a un dominio.
#[must_use]
pub fn memory(domain: &Domain, identifier: u16) -> [u64; 2] {
    const READ_AND_WRITE: u64 = 1 << 61 | 1 << 62;
    let levels = u64::from(domain.levels()) << 9;
    let root = domain.root() & ADDRESS;
    [
        VALID | TRANSLATED | levels | root | READ_AND_WRITE,
        identifier.into(),
    ]
}

/// Interrupt di un dispositivo.
pub const INTERRUPTS: u16 = 256;

/// Terza parola di un dispositivo che genera gli interrupt descritti da una tabella di [`INTERRUPTS`] voci da 4 byte.
#[must_use]
pub fn interrupts(table: u64) -> u64 {
    const REMAPPED: u64 = 0b10 << 60;
    let length = u64::from(INTERRUPTS.ilog2()) << 1;
    VALID | length | table & ADDRESS | REMAPPED
}

/// Tabella degli interrupt, se il dispositivo ne ha una.
#[must_use]
pub fn interrupt_table(word: u64) -> Option<u64> {
    (word != NO_INTERRUPTS).then_some(word & ADDRESS)
}

/// Voce della tabella degli interrupt. Quella vuota li rifiuta.
#[must_use]
pub fn interrupt_entry(vector: u8, controller: u8) -> u32 {
    1 | u32::from(controller) << 8 | u32::from(vector) << 16
}

/// Indirizzo a cui il dispositivo scrive per generare un interrupt. Il valore è il numero della voce.
pub const INTERRUPT_ADDRESS: u64 = 0xfee0_0000;

/// Comandi. L'unità conserva copie delle tabelle: dopo ogni modifica vanno scartate.
pub mod invalidate {
    /// Ogni copia, di tutti i dispositivi.
    pub const ALL: [u64; 2] = [0x8 << 60, 0];

    #[must_use]
    pub fn device(source: u16) -> [u64; 2] {
        [0x2 << 60 | source as u64, 0]
    }

    /// Tutte le traduzioni di un dominio, tabelle intermedie comprese.
    #[must_use]
    pub fn translations(identifier: u16) -> [u64; 2] {
        const EVERYTHING: u64 = 0x7fff_ffff_ffff_f000;
        const SEVERAL_PAGES: u64 = 1 << 0;
        const TABLES: u64 = 1 << 1;
        [
            0x3 << 60 | (identifier as u64) << 32,
            EVERYTHING | TABLES | SEVERAL_PAGES,
        ]
    }

    #[must_use]
    pub fn interrupts(source: u16) -> [u64; 2] {
        [0x5 << 60 | source as u64, 0]
    }

    /// Scrive `value` all'indirizzo fisico indicato quando i comandi precedenti sono conclusi.
    #[must_use]
    pub fn then_write(value: u64, address: u64) -> [u64; 2] {
        const WRITE: u64 = 1 << 0;
        [0x1 << 60 | address & 0x000f_ffff_ffff_fff8 | WRITE, value]
    }
}

/// Legge un evento, se riguarda un dispositivo.
#[must_use]
pub fn fault([low, address]: [u64; 2]) -> Option<Fault> {
    let reason = (low >> 60) as u8;
    // Voce del dispositivo errata, accesso rifiutato, errori della memoria, richiesta non valida.
    matches!(reason, 1..=4 | 8).then_some(Fault {
        source: low as u16,
        address,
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

    #[test]
    fn device_entries_follow_the_format() -> Result<(), Full> {
        assert_eq!(device_table(0x20_0000), 0x20_01ff);
        assert_eq!(queue(0x3000), 0x0800_0000_0000_3000);
        assert_eq!(NO_MEMORY, [3, 0]);
        let domain = Domain::new(Format::Amd, LEVELS, true, &mut OnePage)?;
        assert_eq!(memory(&domain, 7), [0x6000_0000_0012_3803, 7]);
        Ok(())
    }

    #[test]
    fn interrupts_belong_to_one_device() {
        let word = interrupts(0x4000);
        assert_eq!(word, 0x2000_0000_0000_4011);
        assert_eq!(interrupt_table(word), Some(0x4000));
        assert_eq!(interrupt_table(NO_INTERRUPTS), None);
        assert_eq!(interrupt_entry(0x51, 3), 0x0051_0301);
    }

    #[test]
    fn commands_and_events_follow_the_format() {
        assert_eq!(invalidate::device(0x0113), [0x2000_0000_0000_0113, 0]);
        assert_eq!(
            invalidate::translations(7),
            [0x3000_0007_0000_0000, 0x7fff_ffff_ffff_f003]
        );
        assert_eq!(invalidate::interrupts(0x0113), [0x5000_0000_0000_0113, 0]);
        assert_eq!(
            invalidate::then_write(9, 0x5008),
            [0x1000_0000_0000_5009, 9]
        );
        let expected = Fault {
            source: 0x0100,
            address: 0x20_0008,
            reason: 2,
        };
        assert_eq!(fault([0x2020_0007_0000_0100, 0x20_0008]), Some(expected));
        // Un comando errato non riguarda un dispositivo.
        assert_eq!(fault([0x5000_0000_0000_0000, 0x5000]), None);
        assert_eq!(fault([0, 0]), None);
    }
}
