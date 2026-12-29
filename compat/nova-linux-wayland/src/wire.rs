//! Formato dei messaggi: oggetto, codice, lunghezza e argomenti, in parole di quattro byte.

use alloc::vec::Vec;

/// Byte di un messaggio, al massimo: lo stesso limite delle librerie più diffuse.
pub(crate) const MAX_LENGTH: usize = 4096;
const HEAD: usize = 8;

/// Una richiesta del programma.
pub(crate) struct Message {
    pub(crate) object: u32,
    pub(crate) code: u16,
    pub(crate) arguments: Vec<u8>,
}

/// La richiesta non segue il formato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// Toglie da `data` la prima richiesta, se è arrivata tutta.
pub(crate) fn next(data: &mut Vec<u8>) -> Result<Option<Message>, Malformed> {
    let Some((object, rest)) = data.split_first_chunk() else {
        return Ok(None);
    };
    let Some(second) = rest.first_chunk() else {
        return Ok(None);
    };
    let second = u32::from_le_bytes(*second);
    let length = (second >> 16) as usize;
    if !(HEAD..=MAX_LENGTH).contains(&length) || !length.is_multiple_of(4) {
        return Err(Malformed);
    }
    let Some(arguments) = data.get(HEAD..length) else {
        return Ok(None);
    };
    let message = Message {
        object: u32::from_le_bytes(*object),
        code: second as u16,
        arguments: arguments.to_vec(),
    };
    data.drain(..length);
    Ok(Some(message))
}

/// Argomenti di una richiesta, uno dopo l'altro.
pub(crate) struct Arguments<'a>(pub(crate) &'a [u8]);

impl<'a> Arguments<'a> {
    pub(crate) fn number(&mut self) -> Result<u32, Malformed> {
        let (word, rest) = self.0.split_first_chunk().ok_or(Malformed)?;
        self.0 = rest;
        Ok(u32::from_le_bytes(*word))
    }

    pub(crate) fn signed(&mut self) -> Result<i32, Malformed> {
        self.number().map(u32::cast_signed)
    }

    /// Un testo, senza lo zero finale.
    pub(crate) fn text(&mut self) -> Result<&'a [u8], Malformed> {
        let length = self.number()? as usize;
        let filled = length.checked_next_multiple_of(4).ok_or(Malformed)?;
        let (text, rest) = self.0.split_at_checked(filled).ok_or(Malformed)?;
        self.0 = rest;
        text[..length].strip_suffix(b"\0").ok_or(Malformed)
    }

    /// Un testo che può mancare.
    pub(crate) fn optional_text(&mut self) -> Result<Option<&'a [u8]>, Malformed> {
        if self.0.first_chunk() == Some(&[0; 4]) {
            self.number()?;
            return Ok(None);
        }
        self.text().map(Some)
    }

    pub(crate) fn numbers<const N: usize>(&mut self) -> Result<[u32; N], Malformed> {
        let mut numbers = [0; N];
        for number in &mut numbers {
            *number = self.number()?;
        }
        Ok(numbers)
    }
}

/// Un evento da inviare al programma.
pub(crate) struct Event {
    data: Vec<u8>,
}

impl Event {
    pub(crate) fn new(object: u32, code: u16) -> Self {
        let mut data = Vec::with_capacity(32);
        data.extend(object.to_le_bytes());
        data.extend(u32::from(code).to_le_bytes());
        Self { data }
    }

    #[must_use]
    pub(crate) fn number(mut self, number: u32) -> Self {
        self.data.extend(number.to_le_bytes());
        self
    }

    #[must_use]
    pub(crate) fn signed(self, number: i32) -> Self {
        self.number(number.cast_unsigned())
    }

    #[must_use]
    pub(crate) fn text(self, text: &str) -> Self {
        self.bytes(text.as_bytes())
    }

    /// Un testo del programma, che può non essere UTF-8.
    #[must_use]
    pub(crate) fn bytes(self, text: &[u8]) -> Self {
        let mut event = self.number(text.len() as u32 + 1);
        event.data.extend(text);
        event.data.push(0);
        event.fill()
    }

    #[must_use]
    pub(crate) fn array(self, numbers: &[u32]) -> Self {
        let event = self.number(4 * numbers.len() as u32);
        numbers
            .iter()
            .fold(event, |event, number| event.number(*number))
    }

    fn fill(mut self) -> Self {
        let length = self.data.len().next_multiple_of(4);
        self.data.resize(length, 0);
        self
    }

    /// Aggiunge l'evento a ciò che va inviato.
    pub(crate) fn push_to(mut self, target: &mut Vec<u8>) {
        let length = (self.data.len() as u32) << 16;
        if let Some(head) = self.data.get_mut(6..HEAD) {
            head.copy_from_slice(&length.to_le_bytes()[2..]);
        }
        target.extend(self.data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_one_at_a_time() {
        let mut data = Vec::new();
        Event::new(7, 3).number(9).text("ciao").push_to(&mut data);
        Event::new(8, 1).array(&[1, 2]).push_to(&mut data);
        let whole = data.clone();
        for length in 0..24 {
            let mut part = whole[..length].to_vec();
            assert!(next(&mut part).unwrap().is_none(), "{length}");
        }
        let first = next(&mut data).unwrap().unwrap();
        assert_eq!((first.object, first.code), (7, 3));
        let mut arguments = Arguments(&first.arguments);
        assert_eq!(arguments.number(), Ok(9));
        assert_eq!(arguments.text(), Ok(&b"ciao"[..]));
        assert_eq!(arguments.number(), Err(Malformed));
        let second = next(&mut data).unwrap().unwrap();
        assert_eq!(second.arguments.len(), 12);
        assert!(data.is_empty());
    }

    #[test]
    fn wrong_lengths_are_refused() {
        for length in [0, 4, 7, 10, 4100_u32] {
            let mut data = [1, length << 16].map(u32::to_le_bytes).concat();
            data.resize(8000, 0);
            assert_eq!(next(&mut data).err(), Some(Malformed), "{length}");
        }
        // Un testo più lungo del messaggio, o senza la fine.
        for words in [[u32::MAX, 0], [8, 0], [4, u32::MAX], [0, 0]] {
            let data = words.map(u32::to_le_bytes).concat();
            assert_eq!(Arguments(&data).text(), Err(Malformed));
        }
    }
}
