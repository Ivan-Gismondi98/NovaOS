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
pub const MAX_LENGTH: usize = 64;
/// Dispositivi di una scheda, al massimo: è il limite del bus.
pub const MAX_FUNCTIONS: usize = 8;
/// Byte di un'autorizzazione del servizio di identità.
pub const TICKET: usize = 16;

const WATCH: u32 = 1;
const GET_CARD: u32 = 2;
const ALLOW: u32 = 3;
const REFUSE: u32 = 4;

const WATCHING: u32 = 1;
const CARD: u32 = 2;
const DONE: u32 = 3;
const REFUSED: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Chiede di sapere quando l'elenco cambia. Vale solo l'ultima richiesta.
    Watch,
    /// Scheda alla posizione indicata, dalla prima arrivata.
    GetCard(u32),
    /// Attiva la scheda finché viene tolta o il computer si spegne. Il biglietto dimostra che un amministratore è
    /// d'accordo.
    Allow { ticket: [u8; TICKET], card: u32 },
    /// Lascia ferma la scheda. Un amministratore può ancora autorizzarla.
    Refuse(u32),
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
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        match self {
            Self::Watch => 0,
            Self::GetCard(number) | Self::Refuse(number) => write(buffer, &[&number.to_le_bytes()]),
            Self::Allow { ticket, card } => write(buffer, &[&card.to_le_bytes(), ticket]),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (WATCH, []) => Some(Self::Watch),
            (GET_CARD, data) => number(data).map(Self::GetCard),
            (ALLOW, data) => {
                let (card, ticket) = data.split_first_chunk()?;
                Some(Self::Allow {
                    ticket: ticket.try_into().ok()?,
                    card: u32::from_le_bytes(*card),
                })
            }
            (REFUSE, data) => number(data).map(Self::Refuse),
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
}

impl State {
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Waiting,
            Self::Refused,
            Self::Allowed,
            Self::NotIsolated,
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
    /// Almeno uno, senza posti vuoti prima della fine.
    pub functions: [Option<Function>; MAX_FUNCTIONS],
}

impl Card {
    fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        let mut length = write(buffer, &[&self.id.to_le_bytes(), &[self.state as u8]]);
        for function in self.functions.into_iter().flatten() {
            let end = length + Function::LENGTH;
            buffer[length..end].copy_from_slice(&function.encode());
            length = end;
        }
        length
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let (id, rest) = data.split_first_chunk()?;
        let (state, rest) = rest.split_first()?;
        let (list, []) = rest.as_chunks::<{ Function::LENGTH }>() else {
            return None;
        };
        if !(1..=MAX_FUNCTIONS).contains(&list.len()) {
            return None;
        }
        Some(Self {
            id: u32::from_le_bytes(*id),
            state: State::from_byte(*state)?,
            functions: core::array::from_fn(|index| list.get(index).map(Function::decode)),
        })
    }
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
}

impl Failure {
    fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Request,
            Self::NotFound,
            Self::Denied,
            Self::Locked,
            Self::NotIsolated,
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
    Done,
    Refused(Failure),
}

impl Reply {
    /// Scrive la risposta e ne restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Watching => (WATCHING, 0),
            Self::Card(card) => (CARD, card.encode(buffer)),
            Self::Done => (DONE, 0),
            Self::Refused(failure) => (REFUSED, write(buffer, &[&[*failure as u8]])),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (WATCHING, []) => Some(Self::Watching),
            (CARD, data) => Card::decode(data).map(Self::Card),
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
            },
            Request::Refuse(1),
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
                functions: core::array::from_fn(|index| (index < count).then_some(function)),
            })
        };
        for reply in [
            Reply::Watching,
            card(State::Waiting, 1),
            card(State::Refused, 2),
            card(State::Allowed, MAX_FUNCTIONS),
            card(State::NotIsolated, 1),
            Reply::Done,
            Reply::Refused(Failure::NotIsolated),
        ] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut data);
            assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &data[..=length]), None);
        }
        // Senza dispositivi, con uno in più e con uno stato sconosciuto.
        for (length, state) in [(5, 1), (5 + 6 * 9, 1), (11, 0), (11, 5)] {
            let mut data = [0; 64];
            data[4] = state;
            assert_eq!(Reply::decode(CARD, &data[..length]), None);
        }
        assert_eq!(Reply::decode(REFUSED, &[0]), None);
    }
}
