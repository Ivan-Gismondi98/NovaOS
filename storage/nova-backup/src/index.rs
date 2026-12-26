//! Elenco dei file di una copia.

use crate::crypto::BlockId;

const FOLDER: u8 = 0;
const FILE: u8 = 1;

/// File o cartella di una copia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Percorso con `/`, che inizia con il nome della cartella copiata.
    pub path: String,
    pub kind: Kind,
    pub(crate) blocks: Vec<BlockId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File { length: u64 },
}

impl Entry {
    pub(crate) fn encode(&self, data: &mut Vec<u8>) {
        let (kind, length) = match self.kind {
            Kind::Folder => (FOLDER, 0),
            Kind::File { length } => (FILE, length),
        };
        data.push(kind);
        data.extend((self.path.len() as u32).to_le_bytes());
        data.extend(self.path.as_bytes());
        if kind == FILE {
            data.extend(length.to_le_bytes());
            data.extend((self.blocks.len() as u32).to_le_bytes());
            for block in &self.blocks {
                data.extend(block.0);
            }
        }
    }

    fn decode(reader: &mut Reader<'_>) -> Option<Self> {
        let kind = reader.take::<1>()?[0];
        let length = reader.count()?;
        let path = str::from_utf8(reader.bytes(length)?).ok()?;
        if !is_valid_path(path) {
            return None;
        }
        let path = path.into();
        if kind == FOLDER {
            return Some(Self {
                path,
                kind: Kind::Folder,
                blocks: Vec::new(),
            });
        }
        if kind != FILE {
            return None;
        }
        let length = u64::from_le_bytes(reader.take()?);
        Some(Self {
            path,
            kind: Kind::File { length },
            blocks: reader.blocks()?,
        })
    }
}

/// Una sola lettura errata rende inutilizzabile l'elenco.
pub(crate) fn decode(data: &[u8]) -> Option<Vec<Entry>> {
    let mut reader = Reader(data);
    let mut entries = Vec::new();
    while !reader.0.is_empty() {
        entries.push(Entry::decode(&mut reader)?);
    }
    Some(entries)
}

/// Un nome che non esce dalla propria cartella.
pub(crate) fn is_valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn is_valid_path(path: &str) -> bool {
    path.split('/').all(is_valid_name)
}

pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }

    fn count(&mut self) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.take()?)).ok()
    }

    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (first, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(first)
    }

    pub(crate) fn blocks(&mut self) -> Option<Vec<BlockId>> {
        let count = self.count()?;
        let data = self.bytes(count.checked_mul(32)?)?;
        let (blocks, _) = data.as_chunks::<32>();
        Some(blocks.iter().copied().map(BlockId).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_survive_and_errors_do_not() {
        let entries = [
            Entry {
                path: "documenti".into(),
                kind: Kind::Folder,
                blocks: Vec::new(),
            },
            Entry {
                path: "documenti/perché.txt".into(),
                kind: Kind::File { length: 1 << 40 },
                blocks: vec![BlockId([7; 32]), BlockId([9; 32])],
            },
        ];
        let mut data = Vec::new();
        for entry in &entries {
            entry.encode(&mut data);
        }
        assert_eq!(decode(&data).unwrap(), entries);
        let folder = 1 + 4 + "documenti".len();
        for length in 1..data.len() {
            assert_eq!(decode(&data[..length]).is_some(), length == folder);
        }
    }

    #[test]
    fn paths_stay_inside() {
        for path in ["", "/a", "a/", "a//b", "..", "a/../b", "./a", "a\\b", "a\0"] {
            let entry = Entry {
                path: path.into(),
                kind: Kind::Folder,
                blocks: Vec::new(),
            };
            let mut data = Vec::new();
            entry.encode(&mut data);
            assert_eq!(decode(&data), None, "{path:?}");
        }
    }
}
