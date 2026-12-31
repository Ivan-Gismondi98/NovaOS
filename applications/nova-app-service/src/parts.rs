//! Divisione in messaggi di una domanda o di una risposta.

use alloc::vec::Vec;

use crate::MAX_LENGTH;

/// Byte di un messaggio, il massimo per il kernel.
pub(crate) const PART: usize = 1024;
/// Il primo contiene il numero della domanda, la lunghezza di tutto e l'inizio.
const FIRST: u32 = 2;
/// Il seguito.
const MORE: u32 = 3;
/// Byte prima dell'inizio.
const HEAD: usize = 8;

/// Il messaggio non segue il protocollo: chi lo ha mandato va scollegato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// Messaggi da inviare, con il loro tipo. `data` rispetta [`MAX_LENGTH`].
pub(crate) fn split(number: u32, data: &[u8]) -> impl Iterator<Item = (u32, Vec<u8>)> {
    let (start, rest) = data.split_at(data.len().min(PART - HEAD));
    let length = data.len() as u32;
    let first = [&number.to_le_bytes()[..], &length.to_le_bytes(), start].concat();
    let rest = rest.chunks(PART).map(|part| (MORE, part.to_vec()));
    core::iter::once((FIRST, first)).chain(rest)
}

/// Ciò che è arrivato finora. Occupa la memoria dei byte arrivati, non di quelli annunciati.
#[derive(Debug, Default)]
pub(crate) struct Assembly(Option<Partial>);

#[derive(Debug)]
struct Partial {
    number: u32,
    length: usize,
    data: Vec<u8>,
}

impl Assembly {
    /// Aggiunge un messaggio. Restituisce numero e contenuto quando è l'ultimo.
    pub(crate) fn add(
        &mut self,
        kind: u32,
        part: &[u8],
    ) -> Result<Option<(u32, Vec<u8>)>, Malformed> {
        let partial = match (kind, self.0.take()) {
            (FIRST, None) => {
                let (number, rest) = part.split_first_chunk().ok_or(Malformed)?;
                let (length, start) = rest.split_first_chunk().ok_or(Malformed)?;
                Partial {
                    number: u32::from_le_bytes(*number),
                    length: u32::from_le_bytes(*length) as usize,
                    data: start.into(),
                }
            }
            // Un messaggio vuoto non finirebbe mai.
            (MORE, Some(mut partial)) if !part.is_empty() => {
                partial.data.extend(part);
                partial
            }
            _ => return Err(Malformed),
        };
        if partial.length > MAX_LENGTH || partial.data.len() > partial.length {
            return Err(Malformed);
        }
        if partial.data.len() == partial.length {
            return Ok(Some((partial.number, partial.data)));
        }
        self.0 = Some(partial);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn everything_arrives_as_it_left() {
        let mut assembly = Assembly::default();
        let first = PART - HEAD;
        for length in [0, 1, first, first + 1, first + PART, MAX_LENGTH] {
            let data: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
            let mut parts = split(7, &data).peekable();
            while let Some((kind, part)) = parts.next() {
                assert!(part.len() <= PART);
                let expected = parts.peek().is_none().then(|| (7, data.clone()));
                assert_eq!(assembly.add(kind, &part), Ok(expected), "{length}");
            }
        }
    }

    #[test]
    fn wrong_messages_are_refused() {
        let first = |length: u32, data: &[u8]| {
            [&1_u32.to_le_bytes()[..], &length.to_le_bytes(), data].concat()
        };
        let add = |messages: &[(u32, Vec<u8>)]| {
            let mut assembly = Assembly::default();
            let results = messages
                .iter()
                .map(|(kind, part)| assembly.add(*kind, part));
            results.last().unwrap()
        };
        let long = MAX_LENGTH as u32;
        for messages in [
            vec![(FIRST, vec![0; HEAD - 1])],
            vec![(FIRST, first(long + 1, b""))],
            vec![(FIRST, first(u32::MAX, b""))],
            vec![(FIRST, first(1, b"ab"))],
            vec![(MORE, b"a".to_vec())],
            vec![(9, first(1, b"a"))],
            vec![(FIRST, first(2, b"a")), (FIRST, first(1, b"a"))],
            vec![(FIRST, first(2, b"a")), (MORE, vec![])],
            vec![(FIRST, first(2, b"a")), (MORE, b"bc".to_vec())],
        ] {
            assert_eq!(add(&messages), Err(Malformed), "{messages:?}");
        }
        // Annunciarne tanti non basta a occuparli.
        let mut assembly = Assembly::default();
        assert_eq!(assembly.add(FIRST, &first(long, b"a")), Ok(None));
        assert!(assembly.0.unwrap().data.capacity() < PART);
    }
}
