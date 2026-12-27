use crate::{ENTRIES, PAGE};

/// Byte di una richiesta di lettura o scrittura, al massimo. Anche se non iniziano con una pagina, l'elenco delle
/// pagine successive sta in una sola.
pub const MAX_TRANSFER: u32 = 1024 * 1024;

/// Richiesta, senza il numero che la distingue dalle altre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Command {
    pub(crate) operation: u8,
    pub(crate) namespace: u32,
    /// Indirizzi dei dati (`PRP1` e `PRP2`).
    pub(crate) data: [u64; 2],
    /// Argomenti, da `CDW10` a `CDW12`.
    pub(crate) arguments: [u32; 3],
}

impl Command {
    /// Descrizione del controller, in una pagina.
    #[must_use]
    pub fn identify_controller(page: u64) -> Self {
        Self::identify(0, 1, page)
    }

    /// Elenco degli spazi di dati attivi, in una pagina.
    #[must_use]
    pub fn list_namespaces(page: u64) -> Self {
        Self::identify(0, 2, page)
    }

    #[must_use]
    pub fn identify_namespace(namespace: u32, page: u64) -> Self {
        Self::identify(namespace, 0, page)
    }

    fn identify(namespace: u32, kind: u32, page: u64) -> Self {
        Self {
            operation: 0x06,
            namespace,
            data: [page, 0],
            arguments: [kind, 0, 0],
        }
    }

    /// Chiede una coda per le richieste e una per le risposte, oltre a quelle di amministrazione.
    #[must_use]
    pub fn request_queues() -> Self {
        const NUMBER_OF_QUEUES: u32 = 7;
        Self {
            operation: 0x09,
            arguments: [NUMBER_OF_QUEUES, 0, 0],
            ..Self::default()
        }
    }

    /// Crea la coda delle risposte, che le annuncia con il primo interrupt.
    #[must_use]
    pub fn create_completions(queue: u16, address: u64) -> Self {
        const CONTIGUOUS: u32 = 1;
        const INTERRUPT: u32 = 1 << 1;
        Self {
            operation: 0x05,
            data: [address, 0],
            arguments: [queue_size(queue), INTERRUPT | CONTIGUOUS, 0],
            ..Self::default()
        }
    }

    /// Crea la coda delle richieste. Le risposte arrivano in quella con lo stesso numero.
    #[must_use]
    pub fn create_submissions(queue: u16, address: u64) -> Self {
        const CONTIGUOUS: u32 = 1;
        Self {
            operation: 0x01,
            data: [address, 0],
            arguments: [queue_size(queue), u32::from(queue) << 16 | CONTIGUOUS, 0],
            ..Self::default()
        }
    }

    /// Rende permanenti le scritture concluse.
    #[must_use]
    pub fn flush(namespace: u32) -> Self {
        Self {
            namespace,
            ..Self::default()
        }
    }

    /// Legge `count` settori, o li scrive. `length` sono i byte in tutto, `address` indica memoria contigua e `list` una pagina con il contenuto
    /// di [`list_entries`].
    ///
    /// # Panics
    ///
    /// Se `count` non è compreso tra 1 e 65536.
    #[must_use]
    pub fn transfer(
        namespace: u32,
        is_write: bool,
        sector: u64,
        count: u32,
        (address, length): (u64, u32),
        list: u64,
    ) -> Self {
        assert!((1..=1 << 16).contains(&count), "numero di settori");
        let mut entries = list_entries(address, length);
        let second = match (entries.next(), entries.next()) {
            (None, _) => 0,
            // Una sola altra pagina si indica direttamente.
            (Some(page), None) => page,
            _ => list,
        };
        Self {
            operation: if is_write { 0x01 } else { 0x02 },
            namespace,
            data: [address, second],
            arguments: [sector as u32, (sector >> 32) as u32, count - 1],
        }
    }

    pub(crate) fn encode(&self, number: u16) -> [u32; 16] {
        let mut words = [0; 16];
        words[0] = u32::from(number) << 16 | u32::from(self.operation);
        words[1] = self.namespace;
        for (index, address) in self.data.iter().enumerate() {
            words[6 + 2 * index] = *address as u32;
            words[7 + 2 * index] = (address >> 32) as u32;
        }
        words[10..13].copy_from_slice(&self.arguments);
        words
    }
}

fn queue_size(queue: u16) -> u32 {
    u32::from(ENTRIES - 1) << 16 | u32::from(queue)
}

/// Indirizzi delle pagine dopo la prima, per dati contigui.
pub fn list_entries(address: u64, length: u32) -> impl Iterator<Item = u64> {
    let first = address - address % PAGE as u64;
    let end = address + u64::from(length);
    (first..end).step_by(PAGE).skip(1)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    const LIST: u64 = 0x9000;

    fn addresses(address: u64, count: u32) -> [u64; 2] {
        Command::transfer(1, false, 0, count, (address, count * 512), LIST).data
    }

    #[test]
    fn pages_cover_exactly_the_data() {
        // Una pagina intera, due mezze, e una lettura che finisce al confine.
        assert_eq!(addresses(0x1_0000, 8), [0x1_0000, 0]);
        assert_eq!(addresses(0x1_0800, 8), [0x1_0800, 0x1_1000]);
        assert_eq!(addresses(0x1_0e00, 1), [0x1_0e00, 0]);
        assert_eq!(addresses(0x1_0e00, 2), [0x1_0e00, 0x1_1000]);
        assert_eq!(addresses(0x1_0000, 16), [0x1_0000, 0x1_1000]);
        assert_eq!(addresses(0x1_0000, 17), [0x1_0000, LIST]);

        let entries: Vec<_> = list_entries(0x1_0000, 17 * 512).collect();
        assert_eq!(entries, [0x1_1000, 0x1_2000]);
        // La richiesta più grande, nella posizione peggiore, sta nell'elenco.
        let entries: Vec<_> = list_entries(0x1_0e00, MAX_TRANSFER).collect();
        assert_eq!(entries.len(), 256);
        assert_eq!(entries[255], 0x11_0000);
        assert!(entries.len() * 8 <= PAGE);
    }

    #[test]
    fn commands_have_the_expected_format() {
        let sector = 0x1_2345_6789;
        let data = (0xa_0000_0000, 65536 * 512);
        let words = Command::transfer(3, true, sector, 65536, data, LIST).encode(0x1234);
        assert_eq!(words[..2], [0x1234_0001, 3]);
        assert_eq!(words[2..6], [0; 4]);
        assert_eq!(words[6..10], [0, 0xa, 0x9000, 0]);
        assert_eq!(words[10..], [0x2345_6789, 1, 0xffff, 0, 0, 0]);

        let words = Command::create_completions(1, 0x4000).encode(0);
        assert_eq!((words[0], words[10], words[11]), (5, 0x3f_0001, 3));
        let words = Command::create_submissions(1, 0x3000).encode(0);
        assert_eq!((words[0], words[10], words[11]), (1, 0x3f_0001, 0x1_0001));
        assert_eq!(Command::flush(7).encode(2)[..2], [0x2_0000, 7]);
    }
}
