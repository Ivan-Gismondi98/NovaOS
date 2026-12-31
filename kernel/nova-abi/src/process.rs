/// Versione di [`StartHeader`].
pub const START_VERSION: u32 = 2;
/// Pagine di stack di un processo, se chi lo avvia non ne chiede altre.
pub const DEFAULT_STACK_PAGES: u32 = 16;
/// Numero massimo di pagine di stack.
pub const MAX_STACK_PAGES: u32 = 2048;

/// Thread di un solo processo, al massimo.
pub const PROCESS_THREADS: u32 = 32;
/// Come sopra, per un processo avviato con [`StartHeader::MANY_THREADS`].
pub const MANY_THREADS: u32 = 128;
/// Secondo argomento di [`crate::Call::Stop`]: ferma anche i processi avviati da quello, e da questi a loro volta. Vale anche se
/// lui è già finito. Chi annida più di 32 processi ne sottrae alcuni ai più vicini, mai a quelli più lontani.
pub const WITH_DESCENDANTS: u64 = 1;

/// Urgenza dei thread di un processo. Non può superare quella di chi lo avvia, se non con il permesso
/// dato da [`Self::Supervisor`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Priority {
    /// La stessa di chi lo avvia.
    #[default]
    Inherited,
    /// Riceve un ottavo del tempo di un programma ordinario, se il processore è conteso.
    Background,
    /// Lavora quasi solo quando nessun altro ne ha bisogno.
    Idle,
    /// Passa davanti ai programmi ordinari, ma se altri attendono usa solo una parte del processore. È
    /// per chi ha una scadenza, come il suono. Serve il permesso.
    Realtime,
    /// La stessa di chi lo avvia, con il permesso di assegnare [`Self::Realtime`] e di concedere questo
    /// permesso, che non si eredita. Può darlo solo chi lo ha.
    Supervisor,
}

impl Priority {
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        [
            Self::Inherited,
            Self::Background,
            Self::Idle,
            Self::Realtime,
            Self::Supervisor,
        ]
        .into_iter()
        .find(|priority| *priority as u32 == number)
    }
}

/// Profilo di sistema: quanto spazio ha il lavoro in secondo piano, cioè quello avviato con [`Priority::Background`] o
/// [`Priority::Idle`], oppure come le applicazioni si dividono il tempo conteso. Nessun programma resta fermo, e quelli
/// con una scadenza non cambiano mai. Un'applicazione è un processo con dei [`Limits`], insieme ai suoi discendenti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u64)]
pub enum Profile {
    #[default]
    Balanced = 0,
    /// Il secondo piano cede quasi tutto il tempo conteso.
    Performance = 1,
    /// Il secondo piano usa al massimo un quarto dei processori, anche se sono liberi.
    Efficiency = 2,
    /// L'applicazione in uso, indicata con [`crate::Call::SetFocus`], riceve quattro volte il tempo di un'altra.
    Gaming = 3,
    /// Un'applicazione riceve tempo per ogni thread che lavora, fino a quattro volte quello di una che ne usa uno.
    Creative = 4,
    /// Un thread dell'applicazione riceve otto volte il tempo di uno dei programmi che ha avviato.
    Development = 5,
}

impl Profile {
    pub const ALL: [Self; 6] = [
        Self::Balanced,
        Self::Performance,
        Self::Efficiency,
        Self::Gaming,
        Self::Creative,
        Self::Development,
    ];

    #[must_use]
    pub fn from_number(number: u64) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|profile| *profile as u64 == number)
    }
}

/// Limiti di un processo e di tutti quelli che avvierà, considerati insieme. Quelli di chi lo avvia
/// valgono comunque. Con almeno un limite il processo e i suoi discendenti ricevono, tutti insieme, il
/// tempo di un solo thread di chi lo ha avviato.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Thread esistenti nello stesso momento, o zero.
    pub threads: u32,
    /// Tempo di processore, in millesimi di un processore, o zero.
    pub processor: u32,
    pub priority: Priority,
}

impl Limits {
    /// Nessun limite proprio.
    pub const NONE: Self = Self {
        threads: 0,
        processor: 0,
        priority: Priority::Inherited,
    };
}

/// Descrive un processo da avviare nella chiamata `Start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct StartHeader {
    pub version: u32,
    /// Pagine di stack. Zero indica [`DEFAULT_STACK_PAGES`]; il massimo è [`MAX_STACK_PAGES`], e
    /// devono essere meno di [`Self::pages`]. Quelle oltre [`DEFAULT_STACK_PAGES`] si occupano al primo uso,
    /// che termina il processo se le sue pagine sono finite.
    pub stack_pages: u32,
    /// Pagine a disposizione del processo e di quelli che avvierà, sottratte a chi lo avvia finché
    /// non terminano tutti, salvo [`Self::SHARE_PAGES`].
    pub pages: u64,
    /// Primi due argomenti del processo.
    pub arguments: [u64; 2],
    /// Handle da consegnare come terzo argomento, o zero.
    pub handle: u64,
    /// Campi di [`Limits`].
    pub threads: u32,
    pub processor: u32,
    pub priority: u32,
    /// Unione di [`Self::CAN_PLACE`], [`Self::COPY_PLACED`], [`Self::SHARE_PAGES`] e [`Self::MANY_THREADS`].
    pub flags: u32,
}

impl StartHeader {
    pub const SIZE: usize = 56;
    /// Il processo può scegliere dove mettere la propria memoria e renderla eseguibile. Serve a chi esegue
    /// programmi di altri sistemi.
    pub const CAN_PLACE: u32 = 1;
    /// Con [`Self::CAN_PLACE`]: il processo parte con una copia della memoria a indirizzi scelti di chi lo avvia,
    /// che deve averla avuta permessa. Il programma avviato è comunque quello indicato.
    pub const COPY_PLACED: u32 = 2;
    /// Le pagine non si sottraggono in anticipo: quelle che il processo usa contano anche per chi lo avvia, che
    /// può quindi restarne senza. Sono processi dello stesso programma: ognuno può avere anche gli stessi thread.
    pub const SHARE_PAGES: u32 = 4;
    /// Il processo può avere da solo tutti i thread indicati da [`Self::threads`], fino a [`MANY_THREADS`] invece che a
    /// [`PROCESS_THREADS`]. Vale anche per quelli che avvierà con [`Self::SHARE_PAGES`].
    pub const MANY_THREADS: u32 = 8;

    /// Contenuto della struttura in memoria.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let words = [
            u64::from(self.version) | u64::from(self.stack_pages) << 32,
            self.pages,
            self.arguments[0],
            self.arguments[1],
            self.handle,
            u64::from(self.threads) | u64::from(self.processor) << 32,
            u64::from(self.priority) | u64::from(self.flags) << 32,
        ];
        let mut bytes = [0; Self::SIZE];
        for (target, word) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(words) {
            *target = word.to_le_bytes();
        }
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        let mut words = [0; Self::SIZE / 8];
        for (word, source) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*source);
        }
        Self {
            version: words[0] as u32,
            stack_pages: (words[0] >> 32) as u32,
            pages: words[1],
            arguments: [words[2], words[3]],
            handle: words[4],
            threads: words[5] as u32,
            processor: (words[5] >> 32) as u32,
            priority: words[6] as u32,
            flags: (words[6] >> 32) as u32,
        }
    }
}

/// Come è finito un processo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Uscita volontaria, con un codice.
    Exited(u32),
    /// Errore del processore, con il suo numero.
    Failed(u8),
    /// Fermato da chi ne aveva il diritto.
    Stopped,
}

impl Outcome {
    /// Valore restituito dalla chiamata `GetOutcome`.
    #[must_use]
    pub fn encode(self) -> u64 {
        match self {
            Self::Exited(code) => 1 << 32 | u64::from(code),
            Self::Failed(vector) => 2 << 32 | u64::from(vector),
            Self::Stopped => 3 << 32,
        }
    }

    #[must_use]
    pub fn decode(value: u64) -> Option<Self> {
        match value >> 32 {
            1 => Some(Self::Exited(value as u32)),
            2 => Some(Self::Failed(value as u8)),
            3 => Some(Self::Stopped),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;

    #[test]
    fn bytes_match_the_structure() {
        let header = StartHeader {
            version: 1,
            stack_pages: 2,
            pages: 3,
            arguments: [4, 5],
            handle: 6,
            threads: 7,
            processor: 8,
            priority: 9,
            flags: 10,
        };
        let bytes = header.to_bytes();
        assert_eq!(StartHeader::from_bytes(&bytes), header);
        assert_eq!(size_of::<StartHeader>(), StartHeader::SIZE);
        assert_eq!(bytes[offset_of!(StartHeader, stack_pages)], 2);
        assert_eq!(bytes[offset_of!(StartHeader, pages)], 3);
        assert_eq!(bytes[offset_of!(StartHeader, arguments)], 4);
        assert_eq!(bytes[offset_of!(StartHeader, handle)], 6);
        assert_eq!(bytes[offset_of!(StartHeader, threads)], 7);
        assert_eq!(bytes[offset_of!(StartHeader, processor)], 8);
        assert_eq!(bytes[offset_of!(StartHeader, priority)], 9);
        assert_eq!(bytes[offset_of!(StartHeader, flags)], 10);
    }

    #[test]
    fn unknown_priorities_are_refused() {
        for priority in [
            Priority::Inherited,
            Priority::Background,
            Priority::Idle,
            Priority::Realtime,
            Priority::Supervisor,
        ] {
            assert_eq!(Priority::from_number(priority as u32), Some(priority));
        }
        assert_eq!(Priority::from_number(5), None);
    }

    #[test]
    fn unknown_profiles_are_refused() {
        for profile in Profile::ALL {
            assert_eq!(Profile::from_number(profile as u64), Some(profile));
        }
        assert_eq!(Profile::from_number(6), None);
        assert_eq!(Profile::from_number(u64::MAX), None);
    }

    #[test]
    fn outcomes_survive_the_round_trip() {
        for outcome in [
            Outcome::Exited(0),
            Outcome::Exited(u32::MAX),
            Outcome::Failed(14),
            Outcome::Stopped,
        ] {
            assert_eq!(Outcome::decode(outcome.encode()), Some(outcome));
        }
        assert_eq!(Outcome::decode(0), None);
    }
}
