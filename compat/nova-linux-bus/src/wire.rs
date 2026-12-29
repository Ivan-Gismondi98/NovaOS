//! Valori nel formato di D-Bus, con i byte meno significativi per primi. Ogni valore è allineato rispetto all'inizio.

use alloc::vec::Vec;

/// Tipi uno dentro l'altro, come nella specifica.
const MAX_DEPTH: usize = 64;

fn alignment(kind: u8) -> usize {
    match kind {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// Divide il primo tipo completo dal resto. `None` se la firma è errata.
fn split(signature: &[u8], depth: usize) -> Option<(&[u8], &[u8])> {
    if depth == MAX_DEPTH {
        return None;
    }
    let length = match signature.first()? {
        b'a' => 1 + split(&signature[1..], depth + 1)?.0.len(),
        open @ (b'(' | b'{') => {
            let close = if *open == b'(' { b')' } else { b'}' };
            let mut length = 1;
            while *signature.get(length)? != close {
                length += split(&signature[length..], depth + 1)?.0.len();
            }
            length + 1
        }
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g'
        | b'v' | b'h' => 1,
        _ => return None,
    };
    Some(signature.split_at(length))
}

/// Legge valori ostili: `None` se non sono come dovrebbero.
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, offset: 0 }
    }

    pub(crate) fn offset(&self) -> usize {
        self.offset
    }

    pub(crate) fn align(&mut self, alignment: usize) -> Option<()> {
        let offset = self.offset.next_multiple_of(alignment);
        self.take(offset - self.offset).map(drop)
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(length)?;
        let data = self.data.get(self.offset..end)?;
        self.offset = end;
        Some(data)
    }

    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|data| data[0])
    }

    pub(crate) fn number(&mut self) -> Option<u32> {
        self.align(4)?;
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn ended(&mut self, length: usize) -> Option<&'a str> {
        let text = self.take(length)?;
        (self.byte()? == 0).then_some(())?;
        str::from_utf8(text).ok()
    }

    /// Un testo o un percorso.
    pub(crate) fn text(&mut self) -> Option<&'a str> {
        let length = self.number()?;
        self.ended(length as usize)
    }

    pub(crate) fn signature(&mut self) -> Option<&'a str> {
        let length = self.byte()?;
        self.ended(length.into())
    }

    /// Esegue `read` per ogni elemento di un elenco.
    pub(crate) fn list(
        &mut self,
        kind: u8,
        mut read: impl FnMut(&mut Self) -> Option<()>,
    ) -> Option<()> {
        let length = self.number()? as usize;
        self.align(alignment(kind))?;
        let end = self.offset.checked_add(length)?;
        let mut elements = Self {
            data: self.data.get(..end)?,
            offset: self.offset,
        };
        while elements.offset < end {
            let start = elements.offset;
            elements.align(alignment(kind))?;
            read(&mut elements)?;
            // Un elemento non può essere vuoto.
            (elements.offset > start).then_some(())?;
        }
        self.offset = end;
        Some(())
    }

    /// Salta un valore del tipo indicato.
    pub(crate) fn skip(&mut self, kind: &[u8]) -> Option<()> {
        self.skip_nested(kind, 0)
    }

    fn skip_nested(&mut self, kind: &[u8], depth: usize) -> Option<()> {
        if depth == MAX_DEPTH {
            return None;
        }
        self.align(alignment(*kind.first()?))?;
        match kind[0] {
            b'y' => self.take(1).map(drop),
            b'n' | b'q' => self.take(2).map(drop),
            b'b' | b'i' | b'u' | b'h' => self.take(4).map(drop),
            b'x' | b't' | b'd' => self.take(8).map(drop),
            b's' | b'o' => self.text().map(drop),
            b'g' => self.signature().map(drop),
            b'v' => {
                let kind = self.variant()?;
                self.skip_nested(kind.as_bytes(), depth + 1)
            }
            b'a' => {
                let length = self.number()? as usize;
                self.align(alignment(*kind.get(1)?))?;
                self.take(length).map(drop)
            }
            b'(' => {
                let mut kinds = &kind[1..];
                while *kinds.first()? != b')' {
                    let (first, rest) = split(kinds, 0)?;
                    self.skip_nested(first, depth + 1)?;
                    kinds = rest;
                }
                Some(())
            }
            _ => None,
        }
    }

    /// Il tipo, completo e unico, del valore che segue.
    pub(crate) fn variant(&mut self) -> Option<&'a str> {
        let signature = self.signature()?;
        let (_, rest) = split(signature.as_bytes(), 0)?;
        rest.is_empty().then_some(signature)
    }
}

#[derive(Default)]
pub(crate) struct Writer(pub(crate) Vec<u8>);

impl Writer {
    pub(crate) fn align(&mut self, alignment: usize) {
        self.0.resize(self.0.len().next_multiple_of(alignment), 0);
    }

    pub(crate) fn number(&mut self, value: u32) {
        self.align(4);
        self.0.extend(value.to_le_bytes());
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.number(text.len() as u32);
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    pub(crate) fn signature(&mut self, signature: &str) {
        self.0.push(signature.len() as u8);
        self.0.extend(signature.as_bytes());
        self.0.push(0);
    }

    /// Un elenco, i cui elementi li scrive `write`.
    pub(crate) fn list(&mut self, kind: u8, write: impl FnOnce(&mut Self)) {
        self.number(0);
        let start = self.0.len();
        self.align(alignment(kind));
        let elements = self.0.len();
        write(self);
        let length = (self.0.len() - elements) as u32;
        self.0[start - 4..start].copy_from_slice(&length.to_le_bytes());
    }
}
