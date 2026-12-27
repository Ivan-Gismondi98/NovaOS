use nova_registers::Registers;

use crate::{Error, MAX_TRANSFER, PAGE};

/// Byte di ogni descrizione.
pub const IDENTIFY_BYTES: usize = PAGE;

/// Ciò che serve della descrizione del controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerData {
    /// Byte di una richiesta, al massimo.
    pub largest: u32,
    /// Le scritture concluse possono essere ancora nella memoria del disco.
    pub has_cache: bool,
}

impl ControllerData {
    #[must_use]
    pub fn read(page: &Registers) -> Self {
        // Potenza di due, in pagine; zero significa senza limite.
        let largest = match page.read::<u8>(77) {
            0 => MAX_TRANSFER,
            exponent => (PAGE as u32)
                .checked_shl(exponent.into())
                .filter(|bytes| (PAGE as u32..=MAX_TRANSFER).contains(bytes))
                .unwrap_or(MAX_TRANSFER),
        };
        Self {
            largest,
            has_cache: page.read::<u8>(525) & 1 != 0,
        }
    }
}

/// Numero del primo spazio di dati, dall'elenco di quelli attivi.
pub fn first_namespace(page: &Registers) -> Result<u32, Error> {
    match page.read(0) {
        0 => Err(Error::NoNamespace),
        namespace => Ok(namespace),
    }
}

/// Spazio di dati, che per gli altri programmi è un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Namespace {
    /// Quanti sono i settori, e i byte di ognuno: 512 oppure 4096.
    pub sectors: u64,
    pub sector_bytes: u32,
    pub read_only: bool,
}

impl Namespace {
    /// Rifiuta i formati con settori diversi da 512 e 4096 byte o con informazioni aggiuntive.
    pub fn read(page: &Registers) -> Result<Self, Error> {
        const FORMATS: usize = 128;
        let sectors = page.read_u64(0);
        if sectors == 0 {
            return Err(Error::NoNamespace);
        }
        let format: u8 = page.read(26);
        // I due bit alti del numero sono separati dagli altri.
        let index = usize::from(format & 0xf | format >> 1 & 0x30);
        let layout: u32 = page.read(FORMATS + 4 * index);
        let metadata = layout & 0xffff;
        let is_protected = page.read::<u8>(29) & 7 != 0;
        let exponent = layout >> 16 & 0xff;
        if !matches!(exponent, 9 | 12) || metadata != 0 || is_protected {
            return Err(Error::Format);
        }
        Ok(Self {
            sectors,
            sector_bytes: 1 << exponent,
            read_only: page.read::<u8>(99) & 1 != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::tests::memory;

    #[test]
    fn the_largest_request_is_always_usable() {
        for (exponent, expected) in [
            (0_u8, MAX_TRANSFER),
            (1, 8192),
            (7, 512 * 1024),
            (8, MAX_TRANSFER),
            (9, MAX_TRANSFER),
            // Oltre 32 bit, o oltre ciò che uno spostamento consente.
            (20, MAX_TRANSFER),
            (31, MAX_TRANSFER),
            (255, MAX_TRANSFER),
        ] {
            let page = memory(PAGE);
            page.write(77, exponent);
            assert_eq!(ControllerData::read(&page).largest, expected, "{exponent}");
        }
    }

    #[test]
    fn unsupported_formats_are_refused() {
        // Settori, formato scelto, protezione, descrizione del formato 17.
        let read = |sectors: u64, format: u8, protection: u8, layout: u32| {
            let page = memory(PAGE);
            page.write_u64(0, sectors);
            page.write(26, format);
            page.write(29, protection);
            page.write(128, 9_u32 << 16);
            page.write(128 + 4 * 17, layout);
            Namespace::read(&page)
        };
        let expected = Namespace {
            sectors: 1 << 33,
            sector_bytes: 512,
            read_only: false,
        };
        assert_eq!(read(1 << 33, 0, 0, 0), Ok(expected));
        assert_eq!(read(1 << 33, 0x21, 0, 9 << 16), Ok(expected));
        let large = Namespace {
            sector_bytes: 4096,
            ..expected
        };
        assert_eq!(read(1 << 33, 0x21, 0, 12 << 16), Ok(large));
        assert_eq!(read(0, 0, 0, 0), Err(Error::NoNamespace));
        assert_eq!(read(1, 0, 1, 0), Err(Error::Format));
        for layout in [0, 11 << 16, 13 << 16, 9 << 16 | 8] {
            assert_eq!(read(1, 0x21, 0, layout), Err(Error::Format));
        }
        assert_eq!(first_namespace(&memory(PAGE)), Err(Error::NoNamespace));
    }
}
