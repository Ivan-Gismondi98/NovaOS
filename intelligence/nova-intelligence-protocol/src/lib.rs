//! Messaggi con cui una finestra usa l'intelligenza artificiale locale, e [`engine`], quelli tra il servizio e il
//! programma che esegue il modello.
//!
//! Ogni richiesta ha una risposta immediata: la risposta del modello si forma da sola, e [`Request::State`] dice a che
//! punto è. **Il protocollo è provvisorio.**

#![forbid(unsafe_code)]

pub mod engine;

pub const SERVICE: &str = "intelligenza";
/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4941_0003;
/// Byte di un messaggio.
pub const MAX_LENGTH: usize = 1024;
/// Byte di una domanda.
pub const MAX_QUESTION: usize = 1000;
/// Modelli elencati, al massimo.
pub const MAX_MODELS: usize = 32;
/// Byte di [`Request::Guide`].
pub const MAX_GUIDE: usize = 500;
/// Domande ricordate, al massimo. Le più vecchie lasciano il posto alle nuove.
pub const MAX_MEMORIES: usize = 20;

/// Messaggio con cui il gestore delle applicazioni consegna al servizio il canale di una nuova finestra: un byte dice chi è.
pub const CONNECT: u32 = 100;

/// Chi usa il servizio. Lo stabilisce il gestore delle applicazioni, mai la finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Client {
    /// Le impostazioni: le sole che accendono, scelgono e permettono.
    Settings,
    /// NOVA Assistant: domande, e nient'altro.
    Assistant,
    /// Un'altra applicazione, con il permesso dell'utente: domande senza i suoi dati, e che non si ricordano.
    Application,
}

impl Client {
    const ALL: [Self; 3] = [Self::Settings, Self::Assistant, Self::Application];

    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|client| *client as u8 == byte)
    }

    #[must_use]
    pub fn can_ask(self, request: &Request) -> bool {
        match self {
            Self::Settings => !matches!(request, Request::Guide(_)),
            Self::Assistant => matches!(
                request,
                Request::State
                    | Request::Guide(_)
                    | Request::Ask(_)
                    | Request::Answer(_)
                    | Request::Stop
                    | Request::Read
            ),
            Self::Application => matches!(
                request,
                Request::State | Request::Ask(_) | Request::Answer(_) | Request::Stop
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Risposta: [`Reply::State`].
    State,
    /// Rilegge i modelli installati. Risposta: [`Reply::Count`].
    Models,
    /// Un modello dell'ultima lettura, da zero. Risposta: [`Reply::Model`].
    Model(u8),
    /// Accende o spegne. Spegnere interrompe il modello e ne libera la memoria.
    Enable(bool),
    /// Sceglie il modello da usare.
    Choose(String),
    /// Fa una domanda, che prende il posto della precedente e della sua risposta.
    Ask(String),
    /// La risposta a partire da questo byte. Risposta: [`Reply::Text`], vuota se per ora non c'è altro.
    Answer(u32),
    /// Interrompe la risposta. Ciò che è già arrivato resta.
    Stop,
    /// Che cosa ha permesso l'utente. Risposta: [`Reply::Access`].
    Access(Source),
    /// Permette di leggere, o revoca. Una revoca ferma la risposta che ne usa i dati.
    Allow(Source, Grant),
    /// Che cosa ha letto per l'ultima domanda, una voce per riga. Risposta: [`Reply::Text`].
    Read,
    /// Una domanda ricordata, da zero, dalla più vecchia. Risposta: [`Reply::Memory`].
    Memory(u8),
    /// Cancella una domanda ricordata.
    Forget(u8),
    /// Le cancella tutte.
    ForgetAll,
    /// Dove si trova in NOVA OS ciò di cui parla la prossima domanda. Non contiene dati dell'utente.
    Guide(String),
}

/// Ciò che può accompagnare una domanda, se l'utente lo permette. Le password di RustyVault non ne fanno parte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Source {
    /// Processori, memoria e applicazioni aperte.
    Computer,
    /// Nomi dei documenti, e il testo di quello nominato nella domanda.
    Documents,
    /// Domande e risposte precedenti. Solo con questo permesso si ricordano.
    History,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Computer, Self::Documents, Self::History];

    /// Nome per l'utente.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Computer => "Stato del computer",
            Self::Documents => "Documenti",
            Self::History => "Domande precedenti",
        }
    }

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|source| *source as u8 == byte)
    }
}

/// Per quanto vale un permesso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Grant {
    #[default]
    Never,
    Hour,
    Day,
    /// Finché l'utente non lo revoca.
    Always,
}

impl Grant {
    pub const ALL: [Self; 4] = [Self::Never, Self::Hour, Self::Day, Self::Always];

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|grant| *grant as u8 == byte)
    }
}

/// Un permesso in vigore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub grant: Grant,
    /// Minuti che restano, arrotondati per eccesso. Zero se non scade.
    pub minutes: u32,
}

/// Una domanda ricordata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Memory {
    pub question: String,
    pub answer: String,
}

impl Memory {
    pub const MAX_QUESTION: usize = 300;
    pub const MAX_ANSWER: usize = 600;

    /// Conserva solo l'inizio di testi molto lunghi.
    #[must_use]
    pub fn new(question: &str, answer: &str) -> Self {
        let start = |text: &str, limit| text[..text.floor_char_boundary(limit)].to_owned();
        Self {
            question: start(question, Self::MAX_QUESTION),
            answer: start(answer, Self::MAX_ANSWER),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    #[default]
    Idle,
    /// Il modello si sta caricando in memoria.
    Loading,
    Answering,
}

/// Perché una richiesta o una risposta non è riuscita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Richiesta errata.
    Request,
    /// È spenta.
    Disabled,
    /// Nessun modello è scelto, oppure non è più installato.
    Missing,
    /// Sta già rispondendo.
    Busy,
    /// La scelta non si può conservare.
    Storage,
    /// La memoria libera non basta a questo modello.
    Memory,
    /// Il processore non ha le istruzioni necessarie.
    Processor,
    /// Il modello è rovinato, o di una famiglia che questa versione non conosce.
    Model,
    /// Il programma del modello si è interrotto.
    Interrupted,
    /// Questa finestra non lo può chiedere.
    Forbidden,
}

impl Failure {
    const ALL: [Self; 10] = [
        Self::Request,
        Self::Disabled,
        Self::Missing,
        Self::Busy,
        Self::Storage,
        Self::Memory,
        Self::Processor,
        Self::Model,
        Self::Interrupted,
        Self::Forbidden,
    ];

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| *failure as u8 == byte)
    }
}

/// Come è finita l'ultima risposta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Complete,
    /// Era troppo lunga.
    Cut,
    /// L'utente l'ha interrotta.
    Stopped,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub is_enabled: bool,
    /// Numero del modello scelto, per [`Request::Model`].
    pub chosen: Option<u8>,
    pub phase: Phase,
    /// Vero se il modello occupa memoria.
    pub is_loaded: bool,
    /// Byte della risposta arrivati finora.
    pub length: u32,
    /// Assente se non c'è una risposta, o se non è finita.
    pub ending: Option<Ending>,
    /// Quante cose ha letto per l'ultima domanda.
    pub read: u8,
    /// Quante domande ricorda.
    pub memories: u8,
}

/// Modello installato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// Identificativo del pacchetto.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    /// Byte dei pesi sul disco.
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Done,
    State(State),
    Count(u8),
    Model(Model),
    Text(String),
    Failed(Failure),
    Access(Access),
    Memory(Memory),
}

impl Request {
    /// Tipo e dati del messaggio, che non devono superare [`MAX_LENGTH`].
    #[must_use]
    pub fn encode(&self) -> (u32, Vec<u8>) {
        match self {
            Self::State => (1, Vec::new()),
            Self::Models => (2, Vec::new()),
            Self::Model(index) => (3, vec![*index]),
            Self::Enable(is_enabled) => (4, vec![(*is_enabled).into()]),
            Self::Choose(name) => (5, name.as_bytes().to_vec()),
            Self::Ask(text) => (6, text.as_bytes().to_vec()),
            Self::Answer(start) => (7, start.to_le_bytes().to_vec()),
            Self::Stop => (8, Vec::new()),
            Self::Access(source) => (9, vec![*source as u8]),
            Self::Allow(source, grant) => (10, vec![*source as u8, *grant as u8]),
            Self::Read => (11, Vec::new()),
            Self::Memory(index) => (12, vec![*index]),
            Self::Forget(index) => (13, vec![*index]),
            Self::ForgetAll => (14, Vec::new()),
            Self::Guide(text) => (15, text.as_bytes().to_vec()),
        }
    }

    /// `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match (kind, data) {
            (1, []) => Self::State,
            (2, []) => Self::Models,
            (3, [index]) => Self::Model(*index),
            (4, [value]) => Self::Enable(flag(*value)?),
            (5, name) => Self::Choose(text(name)?),
            (6, question) if question.len() <= MAX_QUESTION => Self::Ask(text(question)?),
            (7, start) => Self::Answer(u32::from_le_bytes(start.try_into().ok()?)),
            (8, []) => Self::Stop,
            (9, [source]) => Self::Access(Source::from_byte(*source)?),
            (10, [source, grant]) => {
                Self::Allow(Source::from_byte(*source)?, Grant::from_byte(*grant)?)
            }
            (11, []) => Self::Read,
            (12, [index]) => Self::Memory(*index),
            (13, [index]) => Self::Forget(*index),
            (14, []) => Self::ForgetAll,
            (15, guide) if guide.len() <= MAX_GUIDE => Self::Guide(text(guide)?),
            _ => return None,
        })
    }
}

impl Reply {
    /// Tipo e dati del messaggio. Un testo più lungo di [`MAX_LENGTH`] perde la fine.
    #[must_use]
    pub fn encode(&self) -> (u32, Vec<u8>) {
        match self {
            Self::Done => (1, Vec::new()),
            Self::State(state) => (2, state.encode()),
            Self::Count(count) => (3, vec![*count]),
            Self::Model(model) => {
                let mut data = model.size.to_le_bytes().to_vec();
                data.push(model.name.len() as u8);
                data.extend(model.name.as_bytes());
                data.extend(model.title.as_bytes());
                (4, data)
            }
            Self::Text(text) => {
                let end = text.floor_char_boundary(MAX_LENGTH);
                (5, text.as_bytes()[..end].to_vec())
            }
            Self::Failed(failure) => (6, vec![*failure as u8]),
            Self::Access(access) => {
                let mut data = vec![access.grant as u8];
                data.extend(access.minutes.to_le_bytes());
                (7, data)
            }
            Self::Memory(memory) => {
                let mut data = (memory.question.len() as u16).to_le_bytes().to_vec();
                data.extend(memory.question.as_bytes());
                data.extend(memory.answer.as_bytes());
                (8, data)
            }
        }
    }

    /// `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        Some(match (kind, data) {
            (1, []) => Self::Done,
            (2, state) => Self::State(State::decode(state.try_into().ok()?)?),
            (3, [count]) => Self::Count(*count),
            (4, data) => {
                let (size, rest) = data.split_first_chunk()?;
                let (length, rest) = rest.split_first()?;
                let (name, title) = rest.split_at_checked((*length).into())?;
                Self::Model(Model {
                    name: text(name)?,
                    title: text(title)?,
                    size: u64::from_le_bytes(*size),
                })
            }
            (5, content) => Self::Text(text(content)?),
            (6, [failure]) => Self::Failed(Failure::from_byte(*failure)?),
            (7, [grant, minutes @ ..]) => Self::Access(Access {
                grant: Grant::from_byte(*grant)?,
                minutes: u32::from_le_bytes(minutes.try_into().ok()?),
            }),
            (8, data) => {
                let (length, rest) = data.split_first_chunk()?;
                let (question, answer) =
                    rest.split_at_checked(u16::from_le_bytes(*length).into())?;
                Self::Memory(Memory {
                    question: text(question)?,
                    answer: text(answer)?,
                })
            }
            _ => return None,
        })
    }
}

/// Nel messaggio, al posto di un modello scelto.
const NONE: u8 = u8::MAX;
/// Nel messaggio, prima del numero di un [`Failure`].
const FAILED: u8 = 4;

impl State {
    fn encode(&self) -> Vec<u8> {
        let (ending, failure) = match self.ending {
            None => (0, 0),
            Some(Ending::Complete) => (1, 0),
            Some(Ending::Cut) => (2, 0),
            Some(Ending::Stopped) => (3, 0),
            Some(Ending::Failed(failure)) => (FAILED, failure as u8),
        };
        let mut data = vec![
            self.is_enabled.into(),
            self.chosen.unwrap_or(NONE),
            self.phase as u8,
            self.is_loaded.into(),
            ending,
            failure,
            self.read,
            self.memories,
        ];
        data.extend(self.length.to_le_bytes());
        data
    }

    fn decode(data: &[u8; 12]) -> Option<Self> {
        let [
            is_enabled,
            chosen,
            phase,
            is_loaded,
            ending,
            failure,
            read,
            memories,
            length @ ..,
        ] = *data;
        Some(Self {
            is_enabled: flag(is_enabled)?,
            chosen: (chosen != NONE).then_some(chosen),
            phase: match phase {
                0 => Phase::Idle,
                1 => Phase::Loading,
                2 => Phase::Answering,
                _ => return None,
            },
            is_loaded: flag(is_loaded)?,
            length: u32::from_le_bytes(length),
            ending: match (ending, failure) {
                (0, 0) => None,
                (1, 0) => Some(Ending::Complete),
                (2, 0) => Some(Ending::Cut),
                (3, 0) => Some(Ending::Stopped),
                (FAILED, failure) => Some(Ending::Failed(Failure::from_byte(failure)?)),
                _ => return None,
            },
            read,
            memories,
        })
    }
}

fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn text(data: &[u8]) -> Option<String> {
    String::from_utf8(data.to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_conversion() {
        for request in [
            Request::State,
            Request::Models,
            Request::Model(3),
            Request::Enable(true),
            Request::Choose("modello".into()),
            Request::Ask("Perché?".into()),
            Request::Answer(70_000),
            Request::Stop,
            Request::Access(Source::Documents),
            Request::Allow(Source::History, Grant::Day),
            Request::Read,
            Request::Memory(3),
            Request::Forget(0),
            Request::ForgetAll,
            Request::Guide("Impostazioni, Suoni".into()),
        ] {
            let (kind, data) = request.encode();
            assert_eq!(Request::decode(kind, &data), Some(request));
        }
        for (kind, data) in [
            (0, &[][..]),
            (1, &[0]),
            (3, &[]),
            (4, &[2]),
            (5, &[0xff]),
            (6, &[b'a'; MAX_QUESTION + 1]),
            (15, &[b'a'; MAX_GUIDE + 1]),
            (7, &[0; 3]),
            (9, &[3]),
            (10, &[0, 4]),
            (10, &[0]),
        ] {
            assert_eq!(Request::decode(kind, data), None, "{kind}");
        }
    }

    #[test]
    fn only_the_settings_decide() {
        for request in [
            Request::Enable(true),
            Request::Choose("modello".into()),
            Request::Allow(Source::Documents, Grant::Always),
            Request::Memory(0),
            Request::ForgetAll,
        ] {
            assert!(Client::Settings.can_ask(&request));
            assert!(!Client::Assistant.can_ask(&request), "{request:?}");
        }
        assert_eq!(Client::from_byte(1), Some(Client::Assistant));
        assert_eq!(Client::from_byte(3), None);
    }

    #[test]
    fn replies_survive_the_conversion() {
        let mut replies = vec![
            Reply::Done,
            Reply::Count(2),
            Reply::Model(Model {
                name: "modello".into(),
                title: "Il più piccolo".into(),
                size: 5 << 30,
            }),
            Reply::Text("Così.".into()),
            Reply::Access(Access {
                grant: Grant::Hour,
                minutes: 60,
            }),
            Reply::Memory(Memory::new(&"è".repeat(900), &"ù".repeat(900))),
        ];
        replies.extend(Failure::ALL.map(Reply::Failed));
        let mut endings = vec![
            None,
            Some(Ending::Complete),
            Some(Ending::Cut),
            Some(Ending::Stopped),
        ];
        endings.extend(Failure::ALL.map(|failure| Some(Ending::Failed(failure))));
        replies.extend(endings.into_iter().map(|ending| {
            Reply::State(State {
                is_enabled: true,
                chosen: Some(1),
                phase: Phase::Answering,
                is_loaded: true,
                length: 70_000,
                ending,
                read: 2,
                memories: 20,
            })
        }));
        replies.push(Reply::State(State::default()));
        for reply in replies {
            let (kind, data) = reply.encode();
            assert!(data.len() <= MAX_LENGTH);
            assert_eq!(Reply::decode(kind, &data), Some(reply));
        }
        assert_eq!(Reply::decode(2, &[0; 11]), None);
        assert_eq!(Reply::decode(4, &[0, 0, 0, 0, 0, 0, 0, 0, 9, b'a']), None);
        assert_eq!(Reply::decode(6, &[99]), None);
        assert_eq!(Reply::decode(7, &[9, 0, 0, 0, 0]), None);
        assert_eq!(Reply::decode(8, &[9, 0, b'a']), None);
    }

    #[test]
    fn a_long_text_is_cut_between_two_letters() {
        let (kind, data) = Reply::Text("è".repeat(MAX_LENGTH)).encode();
        assert_eq!(
            Reply::decode(kind, &data),
            Some(Reply::Text("è".repeat(MAX_LENGTH / 2)))
        );
    }
}
