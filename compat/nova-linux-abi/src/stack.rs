//! Stack iniziale: argomenti, variabili e dati per la libreria C.

use alloc::vec::Vec;

/// Voci informative che il kernel di Linux fornisce a ogni programma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Auxiliary {
    /// Indirizzo, dimensione e numero delle voci dell'eseguibile.
    Entries = 3,
    EntrySize = 4,
    EntryCount = 5,
    PageSize = 6,
    /// Indirizzo del programma che carica le librerie.
    Interpreter = 7,
    /// Punto di ingresso dell'eseguibile.
    Entry = 9,
    User = 11,
    EffectiveUser = 12,
    Group = 13,
    EffectiveGroup = 14,
    /// Funzioni del processore, dalla sua prima pagina di informazioni.
    Capabilities = 16,
    ClockTicks = 17,
    IsSecure = 23,
    /// Indirizzo di 16 byte casuali.
    Random = 25,
    /// Indirizzo del nome del file eseguito.
    FileName = 31,
    /// Indirizzo di [`crate::clock_library`].
    ClockLibrary = 33,
}

/// Gli argomenti non entrano nello stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong;

/// Contenuto dello stack all'inizio del programma.
#[derive(Clone, Copy, Debug)]
pub struct Start<'a> {
    pub arguments: &'a [Vec<u8>],
    /// Nella forma `nome=valore`.
    pub variables: &'a [Vec<u8>],
    pub file_name: &'a [u8],
    pub random: [u8; 16],
    /// Voci oltre a [`Auxiliary::Random`] e [`Auxiliary::FileName`].
    pub auxiliary: &'a [(Auxiliary, u64)],
}

impl Start<'_> {
    /// Compone la fine di uno stack che termina a `end`. Il primo byte del risultato va all'indirizzo
    /// restituito, che è lo stack iniziale. Ciò che contiene un byte nullo finisce lì, come su Linux.
    pub fn build(&self, end: u64, capacity: usize) -> Result<(u64, Vec<u8>), TooLong> {
        let mut texts = Vec::new();
        let mut add = |text: &[u8]| {
            let position = texts.len() as u64;
            texts.extend_from_slice(text);
            texts.push(0);
            position
        };
        let name = add(self.file_name);
        let arguments: Vec<u64> = self.arguments.iter().map(|text| add(text)).collect();
        let variables: Vec<u64> = self.variables.iter().map(|text| add(text)).collect();
        let random = add(&self.random);

        // Numero di argomenti, due elenchi con la fine, le voci con le due di sopra e la fine.
        let words =
            1 + (arguments.len() + 1) + (variables.len() + 1) + 2 * (self.auxiliary.len() + 3);
        let length = words * 8 + texts.len();
        if length + 32 > capacity {
            return Err(TooLong);
        }
        let texts_start = end.checked_sub(texts.len() as u64).ok_or(TooLong)?;
        let start = texts_start.checked_sub(words as u64 * 8).ok_or(TooLong)? & !15;
        let texts_start = start + words as u64 * 8;

        let mut content = Vec::with_capacity(length);
        let mut push = |word: u64| content.extend(word.to_le_bytes());
        push(arguments.len() as u64);
        for list in [arguments, variables] {
            list.iter().for_each(|text| push(texts_start + text));
            push(0);
        }
        let own = [
            (Auxiliary::Random, texts_start + random),
            (Auxiliary::FileName, texts_start + name),
        ];
        for (kind, value) in self.auxiliary.iter().copied().chain(own) {
            push(kind as u64);
            push(value);
        }
        push(0);
        push(0);
        content.extend(texts);
        Ok((start, content))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn a_program_finds_everything() {
        const END: u64 = 0x7000_0000;
        let arguments = [b"prova".to_vec(), b"".to_vec(), b"due parole".to_vec()];
        let variables = [b"LINGUA=it".to_vec()];
        let start = Start {
            arguments: &arguments,
            variables: &variables,
            file_name: b"/bin/prova",
            random: [7; 16],
            auxiliary: &[(Auxiliary::PageSize, 4096)],
        };
        for extra in 0..16 {
            let mut arguments = arguments.to_vec();
            arguments.push(vec![b'x'; extra]);
            let start = Start {
                arguments: &arguments,
                ..start
            };
            let (address, content) = start.build(END, 4096).unwrap();
            assert!(address.is_multiple_of(16) && address + content.len() as u64 <= END);
            let word =
                |index: usize| u64::from_le_bytes(content[index * 8..][..8].try_into().unwrap());
            let text = |pointer: u64| {
                let rest = &content[(pointer - address) as usize..];
                rest.split(|byte| *byte == 0).next().unwrap()
            };
            assert_eq!(word(0), 4);
            let found: Vec<_> = (1..5).map(|index| text(word(index)).to_vec()).collect();
            assert_eq!(found, arguments);
            assert_eq!((word(5), text(word(6)), word(7)), (0, &b"LINGUA=it"[..], 0));
            assert_eq!((word(8), word(9), word(10), word(12)), (6, 4096, 25, 31));
            let random = (word(11) - address) as usize;
            assert_eq!(content[random..][..16], [7; 16]);
            assert_eq!(text(word(13)), b"/bin/prova");
            assert_eq!((word(14), word(15)), (0, 0));
        }
        assert_eq!(start.build(END, 200), Err(TooLong));
        assert_eq!(start.build(100, 4096), Err(TooLong));
    }
}
