/// Risorse usate, restituite da [`crate::Call::GetUsage`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Nanosecondi di processore usati finora, sommando tutti i processori. Per un processo avviato con dei limiti
    /// comprende i suoi discendenti e i thread già finiti; altrimenti soltanto i propri thread ancora attivi.
    pub processor: u64,
    /// Pagine in uso. Per un processo comprende tutte quelle cedute a chi ha avviato, anche se non le usa.
    pub pages: u64,
    /// Pagine che può usare, o quelle del computer.
    pub limit: u64,
    /// Processori del computer.
    pub processors: u64,
}

impl Usage {
    pub const LENGTH: usize = 32;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        let numbers = [self.processor, self.pages, self.limit, self.processors];
        data.copy_from_slice(numbers.map(u64::to_le_bytes).as_flattened());
        data
    }

    #[must_use]
    pub fn decode(data: &[u8; Self::LENGTH]) -> Self {
        let mut numbers = [0; 4];
        for (number, source) in numbers.iter_mut().zip(data.as_chunks::<8>().0) {
            *number = u64::from_le_bytes(*source);
        }
        let [processor, pages, limit, processors] = numbers;
        Self {
            processor,
            pages,
            limit,
            processors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_survives_the_round_trip() {
        let usage = Usage {
            processor: u64::MAX,
            pages: 2,
            limit: 3,
            processors: 4,
        };
        assert_eq!(Usage::decode(&usage.encode()), usage);
    }
}
