//! Descrizione dei file nei formati di Linux.

use alloc::vec;
use alloc::vec::Vec;

use crate::Machine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Regular,
    Directory,
    /// Come `/dev/null`.
    Characters,
    Pipe,
    Socket,
    Link,
}

impl FileKind {
    /// Tipo nei bit alti dei permessi.
    fn mode(self) -> u32 {
        match self {
            Self::Pipe => 0o010_000,
            Self::Characters => 0o020_000,
            Self::Directory => 0o040_000,
            Self::Regular => 0o100_000,
            Self::Link => 0o120_000,
            Self::Socket => 0o140_000,
        }
    }
}

/// Ciò che `stat` comunica di un file. NOVA OS non ha permessi per file: il programma vede quelli di chi può
/// fare tutto, poi il servizio dei file accetta o rifiuta ogni operazione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRecord {
    pub kind: FileKind,
    /// Numero che distingue i dispositivi, e del file al loro interno.
    pub device: u32,
    pub node: u64,
    pub length: u64,
    /// Secondi dal 1970. Vale anche per le date che NOVA OS non conserva.
    pub modified: u64,
    /// Utente e gruppo.
    pub owner: u32,
    /// Nomi del file. Per una cartella, uno più di quelle che contiene e di quella che la contiene.
    pub links: u32,
}

const BLOCK: u32 = 4096;

impl FileRecord {
    fn mode(&self) -> u32 {
        self.kind.mode()
            | match self.kind {
                // Nessun altro programma entra nelle cartelle concesse: c'è chi lo controlla.
                FileKind::Directory if self.device != 0 => 0o700,
                FileKind::Regular | FileKind::Directory => 0o755,
                FileKind::Characters => 0o666,
                FileKind::Pipe => 0o600,
                FileKind::Socket => 0o777,
                FileKind::Link => 0o777,
            }
    }

    /// Struttura di `stat`, `fstat` e `newfstatat`.
    #[must_use]
    pub fn stat(&self, machine: Machine) -> Vec<u64> {
        let owner = u64::from(self.owner);
        let [mode, links] = [self.mode(), self.links].map(u64::from);
        let mut words;
        match machine {
            Machine::X86_64 => {
                words = vec![0; 18];
                words[2..5].copy_from_slice(&[links, mode | owner << 32, owner]);
            }
            Machine::Arm64 => {
                words = vec![0; 16];
                words[2..4].copy_from_slice(&[mode | links << 32, owner | owner << 32]);
            }
        }
        words[0] = self.device.into();
        words[1] = self.node;
        words[6] = self.length;
        words[7] = BLOCK.into();
        words[8] = self.length.div_ceil(512);
        // Lettura, modifica e cambio delle informazioni.
        for time in [9, 11, 13] {
            words[time] = self.modified;
        }
        words
    }

    /// Struttura di `statx`.
    #[must_use]
    pub fn statx(&self) -> [u64; 32] {
        /// Tutte le informazioni di base, senza la data di creazione.
        const BASIC: u32 = 0x7ff;
        let pair = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
        let mut words = [0; 32];
        words[0] = pair(BASIC, BLOCK);
        words[2] = pair(self.links, self.owner);
        words[3] = pair(self.owner, self.mode());
        words[4] = self.node;
        words[5] = self.length;
        words[6] = self.length.div_ceil(512);
        for time in [8, 12, 14] {
            words[time] = self.modified;
        }
        words[17] = pair(0, self.device);
        words
    }
}

/// Aggiunge un elemento di una cartella nel formato di `getdents64`, se non supera `limit`. `next` è la
/// posizione dell'elemento successivo.
pub fn push_entry(
    target: &mut Vec<u8>,
    limit: usize,
    name: &[u8],
    node: u64,
    kind: FileKind,
    next: u64,
) -> bool {
    const HEADER: usize = 19;
    let length = (HEADER + name.len() + 1).next_multiple_of(8);
    let end = target.len() + length;
    if end > limit {
        return false;
    }
    target.extend(node.to_le_bytes());
    target.extend(next.to_le_bytes());
    // I nomi arrivano al massimo a 255 byte.
    target.extend((length as u16).to_le_bytes());
    // Lo stesso tipo dei permessi, spostato.
    target.push((kind.mode() >> 12) as u8);
    target.extend_from_slice(name);
    target.resize(end, 0);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_have_the_layout_of_linux() {
        let record = FileRecord {
            kind: FileKind::Regular,
            device: 3,
            node: 77,
            length: 1000,
            modified: 1_800_000_000,
            owner: 1000,
            links: 1,
        };
        let bytes: Vec<u8> = record
            .stat(Machine::X86_64)
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let word = |at: usize| u32::from_le_bytes(bytes[at..][..4].try_into().unwrap());
        assert_eq!(bytes.len(), 144);
        assert_eq!((word(0), word(8), word(24)), (3, 77, 0o100_755));
        assert_eq!((word(28), word(32), word(48)), (1000, 1000, 1000));
        assert_eq!((word(56), word(64), word(88)), (4096, 2, 1_800_000_000));

        let bytes: Vec<u8> = record
            .stat(Machine::Arm64)
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let word = |at: usize| u32::from_le_bytes(bytes[at..][..4].try_into().unwrap());
        assert_eq!(bytes.len(), 128);
        assert_eq!((word(0), word(8), word(16)), (3, 77, 0o100_755));
        assert_eq!((word(20), word(24), word(28)), (1, 1000, 1000));
        assert_eq!((word(48), word(56), word(64)), (1000, 4096, 2));
        assert_eq!((word(72), word(88)), (1_800_000_000, 1_800_000_000));

        let bytes: Vec<u8> = record
            .statx()
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let word = |at: usize| u32::from_le_bytes(bytes[at..][..4].try_into().unwrap());
        assert_eq!(bytes.len(), 256);
        assert_eq!(
            (word(16), word(20), word(24), word(28)),
            (1, 1000, 1000, 0o100_755)
        );
        assert_eq!((word(32), word(40), word(48)), (77, 1000, 2));
        assert_eq!((word(112), word(140)), (1_800_000_000, 3));
    }

    #[test]
    fn entries_stop_at_the_limit() {
        let mut target = Vec::new();
        assert!(push_entry(
            &mut target,
            56,
            b"abcd",
            9,
            FileKind::Directory,
            1
        ));
        assert!(push_entry(
            &mut target,
            56,
            b"abcde",
            10,
            FileKind::Regular,
            2
        ));
        assert_eq!(target.len(), 24 + 32);
        assert!(!push_entry(&mut target, 79, b"a", 11, FileKind::Regular, 3));
        assert_eq!(
            (target[0], target[8], target[16], target[18]),
            (9, 1, 24, 4)
        );
        assert_eq!(target[19..24], *b"abcd\0");
        assert_eq!((target[24], target[40], target[42]), (10, 32, 8));
    }
}
