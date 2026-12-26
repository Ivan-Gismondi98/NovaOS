//! Valori nei messaggi, con i byte meno significativi per primi.

use nova_vfs::{Info, Kind, Node, Position};

use crate::{MAX_LENGTH, MAX_PATH, Transfer};

pub(crate) fn kind_to_byte(kind: Kind) -> u8 {
    match kind {
        Kind::File => 0,
        Kind::Directory => 1,
        Kind::Other => 2,
    }
}

pub(crate) fn kind_from_byte(byte: u8) -> Option<Kind> {
    match byte {
        0 => Some(Kind::File),
        1 => Some(Kind::Directory),
        2 => Some(Kind::Other),
        _ => None,
    }
}

/// Parte ancora da leggere.
pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*bytes)
    }

    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.bytes::<1>().map(|[byte]| byte)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }

    pub(crate) fn kind(&mut self) -> Option<Kind> {
        kind_from_byte(self.byte()?)
    }

    pub(crate) fn path(&mut self) -> Option<&'a [u8]> {
        let length = self.bytes().map(u16::from_le_bytes)?.into();
        let (path, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        (length <= MAX_PATH).then_some(path)
    }

    pub(crate) fn transfer(&mut self) -> Option<Transfer> {
        Some(Transfer {
            file: self.u32()?,
            position: self.u64()?,
            offset: self.u32()?,
            length: self.u32()?,
        })
    }

    pub(crate) fn position(&mut self) -> Option<Position> {
        let kind = self.byte()?;
        match (kind, [self.u64()?, self.u64()?]) {
            (0, [0, 0]) => Some(Position::Start),
            (1, values) => Some(Position::At(values)),
            (2, [0, 0]) => Some(Position::End),
            _ => None,
        }
    }

    pub(crate) fn info(&mut self) -> Option<Info> {
        Some(Info {
            node: Node(self.u64()?),
            kind: self.kind()?,
            length: self.u64()?,
            modified: self.u64()?,
        })
    }
}

/// Riempie un messaggio dall'inizio. I tipi che lo usano stanno sempre nello spazio.
pub(crate) struct Writer<'a> {
    buffer: &'a mut [u8; MAX_LENGTH],
    length: usize,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(buffer: &'a mut [u8; MAX_LENGTH]) -> Self {
        Self { buffer, length: 0 }
    }

    pub(crate) fn length(&self) -> usize {
        self.length
    }

    fn bytes(&mut self, bytes: &[u8]) {
        let end = self.length + bytes.len();
        self.buffer[self.length..end].copy_from_slice(bytes);
        self.length = end;
    }

    pub(crate) fn byte(&mut self, value: u8) {
        self.bytes(&[value]);
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    pub(crate) fn kind(&mut self, kind: Kind) {
        self.byte(kind_to_byte(kind));
    }

    pub(crate) fn path(&mut self, path: &[u8]) -> Option<()> {
        if path.len() > MAX_PATH {
            return None;
        }
        self.bytes(&(path.len() as u16).to_le_bytes());
        self.bytes(path);
        Some(())
    }

    pub(crate) fn transfer(&mut self, transfer: &Transfer) {
        self.u32(transfer.file);
        self.u64(transfer.position);
        self.u32(transfer.offset);
        self.u32(transfer.length);
    }

    pub(crate) fn position(&mut self, position: Position) {
        let (kind, values) = match position {
            Position::Start => (0, [0, 0]),
            Position::At(values) => (1, values),
            Position::End => (2, [0, 0]),
        };
        self.byte(kind);
        values.into_iter().for_each(|value| self.u64(value));
    }

    pub(crate) fn info(&mut self, info: &Info) {
        self.u64(info.node.0);
        self.kind(info.kind);
        self.u64(info.length);
        self.u64(info.modified);
    }
}
