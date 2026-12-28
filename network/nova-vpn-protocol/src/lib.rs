//! Protocollo tra il servizio della VPN e i programmi.
//!
//! La configurazione passa da una memoria condivisa, che chi la invia azzera subito dopo la risposta: contiene la chiave
//! segreta. Il servizio non la restituisce mai, nemmeno negli errori.

#![no_std]
#![forbid(unsafe_code)]

use core::time::Duration;

/// Nome del servizio.
pub const SERVICE: &str = "vpn";
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5650_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 64;
/// Byte di una configurazione, che è anche la dimensione della memoria condivisa.
pub const MAX_CONFIGURATION: usize = 64 * 1024;

const SHARE: u32 = 1;
const PREPARE: u32 = 2;
const CONNECT: u32 = 3;
const DISCONNECT: u32 = 4;
const STATE: u32 = 5;

const SHARED: u32 = 1;
const DONE: u32 = 2;
const REFUSED: u32 = 3;
const INVALID: u32 = 4;
const CURRENT: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Chiede un canale da consegnare a un altro programma.
    Share,
    /// Sostituisce la configurazione. È lunga quanto indicato, e si trova nella memoria consegnata con la
    /// richiesta. Non inizia nessun collegamento.
    Prepare(u32),
    /// Inizia il collegamento. L'esito si legge con [`Self::State`].
    Connect,
    /// Conclude il collegamento, dimentica configurazione e chiavi e riapre la rete.
    Disconnect,
    State,
}

impl Request {
    #[must_use]
    pub fn encode(self) -> (u32, [u8; 4], usize) {
        match self {
            Self::Share => (SHARE, [0; 4], 0),
            Self::Prepare(length) => (PREPARE, length.to_le_bytes(), 4),
            Self::Connect => (CONNECT, [0; 4], 0),
            Self::Disconnect => (DISCONNECT, [0; 4], 0),
            Self::State => (STATE, [0; 4], 0),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (SHARE, []) => Some(Self::Share),
            (PREPARE, data) => {
                let length = u32::from_le_bytes(data.try_into().ok()?);
                (length as usize <= MAX_CONFIGURATION).then_some(Self::Prepare(length))
            }
            (CONNECT, []) => Some(Self::Connect),
            (DISCONNECT, []) => Some(Self::Disconnect),
            (STATE, []) => Some(Self::State),
            _ => None,
        }
    }
}

/// Che cosa sta facendo il servizio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// Non c'è una configurazione.
    #[default]
    Empty = 0,
    /// La configurazione è pronta, ma nessuno ha chiesto di collegarsi.
    Ready = 1,
    /// Cerca l'indirizzo del server. La rete funziona ancora come prima.
    Searching = 2,
    /// Attende la prima risposta del server. Da qui in poi il traffico della VPN non passa altrove.
    Connecting = 3,
    Connected = 4,
    /// Il server non risponde più. Il servizio continua a provare.
    Silent = 5,
    /// Il servizio si è interrotto e ha perso la configurazione, ma il traffico è ancora fermo. Riparte con
    /// [`Request::Disconnect`], o con una nuova configurazione.
    Blocked = 6,
}

impl Phase {
    const ALL: [Self; 7] = [
        Self::Empty,
        Self::Ready,
        Self::Searching,
        Self::Connecting,
        Self::Connected,
        Self::Silent,
        Self::Blocked,
    ];

    /// Vero se il traffico destinato alla VPN è fermo, perché nessuno lo può trasportare.
    #[must_use]
    pub fn is_stopped(self) -> bool {
        matches!(self, Self::Connecting | Self::Silent | Self::Blocked)
    }
}

/// Perché l'ultimo collegamento non è iniziato, o una richiesta non è stata eseguita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Failure {
    /// Richiesta errata, o non adatta al momento.
    Request = 1,
    /// Il nome del server non si traduce in un indirizzo.
    ServerName = 2,
    /// La rete non permette di raggiungere il server.
    NoNetwork = 3,
    /// La porta indicata dalla configurazione è già in uso.
    Port = 4,
    /// Il servizio di rete non accetta la configurazione.
    Configuration = 5,
    /// Mancano memoria, numeri casuali o un altro servizio.
    Unavailable = 6,
}

impl Failure {
    const ALL: [Self; 6] = [
        Self::Request,
        Self::ServerName,
        Self::NoNetwork,
        Self::Port,
        Self::Configuration,
        Self::Unavailable,
    ];

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| *failure as u8 == byte)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub phase: Phase,
    /// Perché l'ultimo collegamento non è iniziato.
    pub failure: Option<Failure>,
    /// Tutto il traffico passa dalla VPN.
    pub is_exclusive: bool,
    /// Byte passati dalla VPN.
    pub sent: u64,
    pub received: u64,
    /// Da quanto sono in uso le chiavi attuali.
    pub last_handshake: Option<Duration>,
}

impl State {
    const LENGTH: usize = 27;

    fn encode(self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[0] = self.phase as u8;
        data[1] = self.failure.map_or(0, |failure| failure as u8);
        data[2] = self.is_exclusive.into();
        // Zero indica che manca.
        let age = self.last_handshake.map_or(0, |age| age.as_secs() + 1);
        for (target, value) in
            data[3..]
                .as_chunks_mut::<8>()
                .0
                .iter_mut()
                .zip([self.sent, self.received, age])
        {
            *target = value.to_le_bytes();
        }
        data
    }

    fn decode(data: &[u8]) -> Option<Self> {
        let (&[phase, failure, is_exclusive @ (0 | 1)], numbers) = data.split_first_chunk()? else {
            return None;
        };
        let ([sent, received, age], []) = numbers.as_chunks::<8>() else {
            return None;
        };
        let age = u64::from_le_bytes(*age);
        let failure = (failure != 0).then(|| Failure::from_byte(failure));
        Some(Self {
            phase: Phase::ALL.into_iter().find(|all| *all as u8 == phase)?,
            failure: match failure {
                Some(failure) => Some(failure?),
                None => None,
            },
            is_exclusive: is_exclusive == 1,
            sent: u64::from_le_bytes(*sent),
            received: u64::from_le_bytes(*received),
            last_handshake: age.checked_sub(1).map(Duration::from_secs),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Con un canale nuovo. Senza, i client sono troppi.
    Shared,
    Done,
    Refused(Failure),
    /// La configurazione è errata, alla riga indicata. Zero se l'errore riguarda tutto il file.
    Invalid(u32),
    State(State),
}

impl Reply {
    /// Scrive i dati e restituisce tipo e lunghezza.
    pub fn encode(self, buffer: &mut [u8]) -> (u32, usize) {
        let mut write = |data: &[u8]| {
            buffer[..data.len()].copy_from_slice(data);
            data.len()
        };
        match self {
            Self::Shared => (SHARED, 0),
            Self::Done => (DONE, 0),
            Self::Refused(failure) => (REFUSED, write(&[failure as u8])),
            Self::Invalid(line) => (INVALID, write(&line.to_le_bytes())),
            Self::State(state) => (CURRENT, write(&state.encode())),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (SHARED, []) => Some(Self::Shared),
            (DONE, []) => Some(Self::Done),
            (REFUSED, &[failure]) => Failure::from_byte(failure).map(Self::Refused),
            (INVALID, data) => Some(Self::Invalid(u32::from_le_bytes(data.try_into().ok()?))),
            (CURRENT, data) => State::decode(data).map(Self::State),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_survive_the_round_trip() {
        for request in [
            Request::Share,
            Request::Prepare(0),
            Request::Prepare(MAX_CONFIGURATION as u32),
            Request::Connect,
            Request::Disconnect,
            Request::State,
        ] {
            let (kind, data, length) = request.encode();
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
            assert_eq!(Request::decode(kind, &[0; 5]), None);
        }
        let (kind, data, _) = Request::Prepare(MAX_CONFIGURATION as u32 + 1).encode();
        assert_eq!(Request::decode(kind, &data), None);

        let check = |reply: Reply| {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut data);
            assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
            assert_eq!(Reply::decode(kind, &data[..=length]), None);
        };
        check(Reply::Shared);
        check(Reply::Done);
        check(Reply::Invalid(7));
        for failure in Failure::ALL {
            check(Reply::Refused(failure));
        }
        for phase in Phase::ALL {
            for failure in [None, Some(Failure::Port)] {
                for age in [None, Some(0), Some(100)] {
                    check(Reply::State(State {
                        phase,
                        failure,
                        is_exclusive: age.is_some(),
                        sent: 1,
                        received: u64::MAX,
                        last_handshake: age.map(Duration::from_secs),
                    }));
                }
            }
        }
    }

    #[test]
    fn wrong_values_are_refused() {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = Reply::State(State::default()).encode(&mut data);
        for (index, value) in [(0, 7), (1, 7), (2, 2)] {
            let mut wrong = data;
            wrong[index] = value;
            assert_eq!(Reply::decode(kind, &wrong[..length]), None);
        }
        assert_eq!(Reply::decode(REFUSED, &[0]), None);
        assert_eq!(Reply::decode(99, &[]), None);
        assert_eq!(Request::decode(99, &[]), None);
    }
}
