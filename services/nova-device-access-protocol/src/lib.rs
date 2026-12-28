//! Protocollo con cui la sessione mostra le schede in attesa e ne riferisce l'autorizzazione.
//!
//! Una scheda collegata a computer acceso resta senza driver e senza memoria finché un amministratore non la
//! autorizza. Decide il programma iniziale: la sessione può solo chiederlo, con un biglietto del servizio di identità.

#![no_std]
#![forbid(unsafe_code)]

/// Nome del canale tra le risorse di una sessione.
pub const SERVICE: &str = "schede";
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4441_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 72;
/// Canali della stessa sessione, al massimo.
pub const MAX_CLIENTS: usize = 4;
/// Dispositivi di una scheda, al massimo: è il limite del bus.
pub const MAX_FUNCTIONS: usize = 8;
/// Byte di un'autorizzazione del servizio di identità.
pub const TICKET: usize = 16;

const WATCH: u32 = 1;
const GET_CARD: u32 = 2;
const ALLOW: u32 = 3;
const REFUSE: u32 = 4;
const REVOKE: u32 = 5;
const STOP: u32 = 6;
const GET_KNOWN: u32 = 7;
const FORGET: u32 = 8;
const SHARE: u32 = 9;

const WATCHING: u32 = 1;
const CARD: u32 = 2;
const DONE: u32 = 3;
const REFUSED: u32 = 4;
const KNOWN: u32 = 5;
const SHARED: u32 = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Chiede di sapere quando l'elenco cambia. Vale solo l'ultima richiesta.
    Watch,
    /// Scheda alla posizione indicata, dalla prima arrivata.
    GetCard(u32),
    /// Attiva la scheda finché viene tolta o il computer si spegne. Con `is_permanent` si attiva da sola anche le volte
    /// successive. Il biglietto dimostra che un amministratore è d'accordo.
    Allow {
        ticket: [u8; TICKET],
        card: u32,
        is_permanent: bool,
    },
    /// Lascia ferma la scheda. Un amministratore può ancora autorizzarla.
    Refuse(u32),
    /// Toglie l'autorizzazione a una scheda in uso, anche quella permanente. I suoi dischi si chiudono, poi la scheda si
    /// ferma: vedere [`State::Closing`].
    Revoke { ticket: [u8; TICKET], card: u32 },
    /// Ferma subito una scheda in [`State::Stuck`]. Le modifiche non ancora scritte si perdono.
    Stop(u32),
    /// Scheda con un'autorizzazione permanente alla posizione indicata, anche se non è collegata.
    GetKnown(u32),
    /// Toglie l'autorizzazione permanente a una scheda che non è collegata, indicata dal numero di serie.
    Forget { ticket: [u8; TICKET], serial: u64 },
    /// Un altro canale con le stesse possibilità, per un altro componente della sessione.
    Share,
}

/// Un biglietto non deve finire nei registri: si vede solo il tipo.
impl core::fmt::Debug for Request {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

impl Request {
    #[must_use]
    pub const fn kind(&self) -> u32 {
        match self {
            Self::Watch => WATCH,
            Self::GetCard(_) => GET_CARD,
            Self::Allow { .. } => ALLOW,
            Self::Refuse(_) => REFUSE,
            Self::Revoke { .. } => REVOKE,
            Self::Stop(_) => STOP,
            Self::GetKnown(_) => GET_KNOWN,
            Self::Forget { .. } => FORGET,
            Self::Share => SHARE,
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        match self {
            Self::Watch | Self::Share => 0,
            Self::GetCard(number)
            | Self::Refuse(number)
            | Self::Stop(number)
            | Self::GetKnown(number) => write(buffer, &[&number.to_le_bytes()]),
            Self::Allow {
                ticket,
                card,
                is_permanent,
            } => write(
                buffer,
                &[ticket, &card.to_le_bytes(), &[(*is_permanent).into()]],
            ),
            Self::Revoke { ticket, card } => write(buffer, &[ticket, &card.to_le_bytes()]),
            Self::Forget { ticket, serial } => write(buffer, &[ticket, &serial.to_le_bytes()]),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (WATCH, []) => Some(Self::Watch),
            (SHARE, []) => Some(Self::Share),
            (GET_CARD, data) => number(data).map(Self::GetCard),
            (REFUSE, data) => number(data).map(Self::Refuse),
            (STOP, data) => number(data).map(Self::Stop),
            (GET_KNOWN, data) => number(data).map(Self::GetKnown),
            (ALLOW | REVOKE | FORGET, data) => {
                let (ticket, data) = data.split_first_chunk()?;
                let ticket = *ticket;
                match (kind, data) {
                    (ALLOW, [card @ .., is_permanent @ (0 | 1)]) => Some(Self::Allow {
                        ticket,
                        card: number(card)?,
                        is_permanent: *is_permanent == 1,
                    }),
                    (REVOKE, card) => Some(Self::Revoke {
                        ticket,
                        card: number(card)?,
                    }),
                    (FORGET, serial) => Some(Self::Forget {
                        ticket,
                        serial: u64::from_le_bytes(serial.try_into().ok()?),
                    }),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Dispositivo di una scheda, come si presenta. Una scheda può mentire: il nome che ne deriva è un aiuto, non una prova.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    pub vendor: u16,
    pub model: u16,
    pub class: u8,
    pub subclass: u8,
}

impl Function {
    const LENGTH: usize = 6;

    fn encode(self) -> [u8; Self::LENGTH] {
        let [a, b] = self.vendor.to_le_bytes();
        let [c, d] = self.model.to_le_bytes();
        [a, b, c, d, self.class, self.subclass]
    }

    fn decode(&[a, b, c, d, class, subclass]: &[u8; Self::LENGTH]) -> Self {
        Self {
            vendor: u16::from_le_bytes([a, b]),
            model: u16::from_le_bytes([c, d]),
            class,
            subclass,
        }
    }
}

/// Che cosa fa un dispositivo, da ciò che dichiara.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Disk,
    Network,
    Graphics,
    Sound,
    Usb,
    Other,
}

impl Kind {
    /// Come lo si chiama parlando con l'utente.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Disk => "disco",
            Self::Network => "scheda di rete",
            Self::Graphics => "scheda grafica",
            Self::Sound => "scheda audio",
            Self::Usb => "porte USB",
            Self::Other => "dispositivo di altro tipo",
        }
    }
}

impl Function {
    #[must_use]
    pub const fn kind(self) -> Kind {
        match (self.class, self.subclass) {
            (0x01, _) => Kind::Disk,
            (0x02, _) => Kind::Network,
            (0x03, _) => Kind::Graphics,
            // Il resto della classe è video.
            (0x04, 0x01 | 0x03) => Kind::Sound,
            (0x0c, 0x03) => Kind::Usb,
            _ => Kind::Other,
        }
    }
}

/// Dispositivi diversi di una scheda, senza ripetizioni e dal più riconoscibile.
pub fn kinds(functions: &[Option<Function>; MAX_FUNCTIONS]) -> impl Iterator<Item = Kind> {
    [
        Kind::Disk,
        Kind::Network,
        Kind::Graphics,
        Kind::Sound,
        Kind::Usb,
        Kind::Other,
    ]
    .into_iter()
    .filter(|kind| {
        let mut functions = functions.iter().flatten();
        functions.any(|function| function.kind() == *kind)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// Nessuno ha ancora deciso: resta ferma.
    Waiting = 1,
    /// Resta ferma per scelta dell'utente.
    Refused = 2,
    Allowed = 3,
    /// Il computer non può limitare la memoria che raggiungerebbe: non si può autorizzare.
    NotIsolated = 4,
    /// L'autorizzazione è stata tolta: si chiudono i suoi dischi, poi diventa [`Self::Refused`].
    Closing = 5,
    /// Come [`Self::Closing`], ma un disco non ha finito in tempo. Continua a provare, oppure si può fermare con
    /// [`Request::Stop`].
    Stuck = 6,
}

impl State {
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Waiting,
            Self::Refused,
            Self::Allowed,
            Self::NotIsolated,
            Self::Closing,
            Self::Stuck,
        ]
        .into_iter()
        .find(|state| *state as u8 == byte)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    /// Diverso per ogni scheda, anche se è la stessa ricollegata.
    pub id: u32,
    pub state: State,
    /// Ha un numero di serie: senza, un'autorizzazione permanente non è possibile.
    pub has_serial: bool,
    /// L'autorizzazione è permanente.
    pub is_known: bool,
    /// Contiene il disco del sistema: non si può fermare.
    pub is_system: bool,
    /// Almeno uno, senza posti vuoti prima della fine.
    pub functions: [Option<Function>; MAX_FUNCTIONS],
}

impl Card {
    fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        let flags = u8::from(self.has_serial)
            | u8::from(self.is_known) << 1
            | u8::from(self.is_system) << 2;
        let length = write(
            buffer,
            &[&self.id.to_le_bytes(), &[self.state as u8, flags]],
        );
        write_functions(buffer, length, &self.functions)
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let (id, rest) = data.split_first_chunk()?;
        let ([state, flags], rest) = rest.split_first_chunk()?;
        if *flags >= 8 {
            return None;
        }
        Some(Self {
            id: u32::from_le_bytes(*id),
            state: State::from_byte(*state)?,
            has_serial: flags & 1 != 0,
            is_known: flags & 2 != 0,
            is_system: flags & 4 != 0,
            functions: read_functions(rest)?,
        })
    }
}

/// Scheda con un'autorizzazione permanente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub serial: u64,
    /// Secondi dal 1970 della conferma, zero se la data non era nota.
    pub added: u64,
    pub functions: [Option<Function>; MAX_FUNCTIONS],
}

impl Known {
    fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        let numbers = [self.serial, self.added].map(u64::to_le_bytes);
        let length = write(buffer, &[&numbers[0], &numbers[1]]);
        write_functions(buffer, length, &self.functions)
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let (serial, rest) = data.split_first_chunk()?;
        let (added, rest) = rest.split_first_chunk()?;
        Some(Self {
            serial: u64::from_le_bytes(*serial),
            added: u64::from_le_bytes(*added),
            functions: read_functions(rest)?,
        })
    }
}

/// Li scrive da `length` in poi, e restituisce la nuova lunghezza.
fn write_functions(
    buffer: &mut [u8; MAX_LENGTH],
    mut length: usize,
    functions: &[Option<Function>; MAX_FUNCTIONS],
) -> usize {
    for function in functions.iter().flatten() {
        let end = length + Function::LENGTH;
        buffer[length..end].copy_from_slice(&function.encode());
        length = end;
    }
    length
}

fn read_functions(data: &[u8]) -> Option<[Option<Function>; MAX_FUNCTIONS]> {
    let (list, []) = data.as_chunks::<{ Function::LENGTH }>() else {
        return None;
    };
    (1..=MAX_FUNCTIONS)
        .contains(&list.len())
        .then(|| core::array::from_fn(|index| list.get(index).map(Function::decode)))
}

/// Perché una richiesta non è stata eseguita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// La richiesta non rispetta il protocollo.
    Request = 1,
    /// La scheda non c'è più.
    NotFound = 2,
    /// Il biglietto non è valido, o non è di un amministratore.
    Denied = 3,
    /// Lo schermo è bloccato: si decide dopo lo sblocco.
    Locked = 4,
    /// Vedere [`State::NotIsolated`].
    NotIsolated = 5,
    /// La scheda non ha un numero di serie: si può autorizzare solo per questa volta.
    NoSerial = 6,
    /// Contiene il disco del sistema.
    System = 7,
    /// L'elenco delle autorizzazioni permanenti non si può scrivere o è pieno. Una scheda da autorizzare resta ferma. Una da
    /// fermare si ferma, ma potrebbe riattivarsi al prossimo avvio.
    NotSaved = 8,
    /// La scheda non è nello stato che la richiesta prevede.
    State = 9,
    /// Ci sono già [`MAX_CLIENTS`] canali.
    Limit = 10,
}

impl Failure {
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Request,
            Self::NotFound,
            Self::Denied,
            Self::Locked,
            Self::NotIsolated,
            Self::NoSerial,
            Self::System,
            Self::NotSaved,
            Self::State,
            Self::Limit,
        ]
        .into_iter()
        .find(|failure| *failure as u8 == byte)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Con un evento, segnalato a ogni cambiamento dell'elenco.
    Watching,
    Card(Card),
    Known(Known),
    /// Handle: il canale.
    Shared,
    Done,
    Refused(Failure),
}

impl Reply {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Watching => (WATCHING, 0),
            Self::Shared => (SHARED, 0),
            Self::Card(card) => (CARD, card.encode(buffer)),
            Self::Known(known) => (KNOWN, known.encode(buffer)),
            Self::Done => (DONE, 0),
            Self::Refused(failure) => (REFUSED, write(buffer, &[&[*failure as u8]])),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (WATCHING, []) => Some(Self::Watching),
            (SHARED, []) => Some(Self::Shared),
            (CARD, data) => Card::decode(data).map(Self::Card),
            (KNOWN, data) => Known::decode(data).map(Self::Known),
            (DONE, []) => Some(Self::Done),
            (REFUSED, &[failure]) => Failure::from_byte(failure).map(Self::Refused),
            _ => None,
        }
    }
}

/// Scrive le parti di seguito. Lo spazio basta sempre: vedere le prove.
fn write(buffer: &mut [u8; MAX_LENGTH], parts: &[&[u8]]) -> usize {
    let mut length = 0;
    for part in parts {
        let end = length + part.len();
        buffer[length..end].copy_from_slice(part);
        length = end;
    }
    length
}

fn number(data: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(data.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;

    use super::*;

    #[test]
    fn requests_survive_the_round_trip() {
        for request in [
            Request::Watch,
            Request::GetCard(3),
            Request::Allow {
                ticket: [7; TICKET],
                card: u32::MAX,
                is_permanent: true,
            },
            Request::Refuse(1),
            Request::Revoke {
                ticket: [7; TICKET],
                card: 2,
            },
            Request::Stop(4),
            Request::Share,
            Request::GetKnown(5),
            Request::Forget {
                ticket: [7; TICKET],
                serial: u64::MAX - 1,
            },
        ] {
            let mut data = [0; MAX_LENGTH];
            let length = request.encode(&mut data);
            assert_eq!(
                Request::decode(request.kind(), &data[..length]),
                Some(request)
            );
            assert_eq!(Request::decode(request.kind(), &data[..=length]), None);
            assert_eq!(
                format!("{request:?}"),
                format!("Request({})", request.kind())
            );
        }
        assert_eq!(Request::decode(ALLOW, &[0; TICKET]), None);
        assert_eq!(Request::decode(ALLOW, &[2; TICKET + 5]), None);
        assert_eq!(Request::decode(99, &[]), None);
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let function = Function {
            vendor: 0x8086,
            model: 0x10d3,
            class: 2,
            subclass: 0,
        };
        let card = |state, count| {
            Reply::Card(Card {
                id: 9,
                state,
                has_serial: count > 1,
                is_known: count > 2,
                is_system: count == 1,
                functions: core::array::from_fn(|index| (index < count).then_some(function)),
            })
        };
        for reply in [
            Reply::Watching,
            Reply::Shared,
            card(State::Waiting, 1),
            card(State::Refused, 2),
            card(State::Allowed, MAX_FUNCTIONS),
            card(State::NotIsolated, 1),
            card(State::Closing, 1),
            card(State::Stuck, 1),
            Reply::Known(Known {
                serial: 1,
                added: 2,
                functions: [Some(function); MAX_FUNCTIONS],
            }),
            Reply::Done,
            Reply::Refused(Failure::NotIsolated),
        ] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut data);
            assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &data[..=length]), None);
        }
        // Senza dispositivi, con uno in più e con uno stato sconosciuto.
        for (length, state) in [(6, 1), (6 + 6 * 9, 1), (12, 0), (12, 7)] {
            let mut data = [0; 64];
            data[4] = state;
            assert_eq!(Reply::decode(CARD, &data[..length]), None);
        }
        assert_eq!(Reply::decode(REFUSED, &[0]), None);
    }

    #[test]
    fn a_card_is_named_after_its_devices() {
        let function = |class, subclass| {
            Some(Function {
                vendor: 0x1af4,
                model: 0x1041,
                class,
                subclass,
            })
        };
        let mut functions = [None; MAX_FUNCTIONS];
        functions[0] = function(0x0c, 0x03);
        functions[1] = function(0x04, 0x03);
        functions[2] = function(0x04, 0x01);
        assert!(kinds(&functions).eq([Kind::Sound, Kind::Usb]));
        functions[0] = function(0x04, 0x00);
        assert!(kinds(&functions).eq([Kind::Sound, Kind::Other]));
    }
}
