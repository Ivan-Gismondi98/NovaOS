//! Protocollo tra il servizio Wi-Fi, il servizio di rete e i programmi.
//!
//! Il servizio di rete riceve una porta come quella di una scheda con il cavo, collegato quando lo è la rete. Una
//! sessione cerca le reti e ne sceglie una. La password va solo verso il servizio, che la conserva tra i segreti
//! dell'utente quando la rete la accetta: nessuna risposta la contiene.

#![no_std]
#![forbid(unsafe_code)]

/// Nome del servizio.
pub const SERVICE: &str = "wifi";
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x5746_0004;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 128;
/// Byte del nome di una rete, che può non essere testo.
pub const MAX_SSID: usize = 32;
/// Byte di una password: da 8 a 63 caratteri, oppure 64 cifre esadecimali.
pub const MAX_PASSPHRASE: usize = 64;

const OPEN_CARD: u32 = 1;
const OPEN_SESSION: u32 = 2;
const SEARCH: u32 = 3;
const GET_NETWORK: u32 = 4;
const CONNECT: u32 = 5;
const DISCONNECT: u32 = 6;
const STATE: u32 = 7;
const SHARE: u32 = 8;
const CONNECT_SAVED: u32 = 9;
const GET_SAVED: u32 = 10;
const FORGET: u32 = 11;
const GET_ADDRESS: u32 = 12;
const CHOOSE_ADDRESS: u32 = 13;

const CARD: u32 = 1;
const SHARED: u32 = 2;
const DONE: u32 = 3;
const REFUSED: u32 = 4;
const NETWORK: u32 = 5;
const CURRENT: u32 = 6;
const SAVED: u32 = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// Solo il servizio di rete: chiede la scheda, con una porta che sostituisce la precedente.
    OpenCard,
    /// Solo il servizio di rete: indirizzo da usare ora, che cambia da una rete all'altra.
    GetAddress,
    /// Solo chi avvia il sistema: apre la sessione dell'utente indicato e ne chiede un canale. Con la richiesta arriva
    /// anche il canale dei segreti dell'utente. Da qui il servizio si collega da solo alle reti conservate.
    OpenSession(&'a str),
    /// Solo chi avvia il sistema: un altro canale per la stessa sessione, se il servizio non è ripartito.
    Share,

    // Canale di una sessione.
    /// Cerca le reti vicine. La fine si vede con [`Self::State`].
    Search,
    /// Rete alla posizione indicata, dopo l'ultima ricerca conclusa.
    GetNetwork(u32),
    /// Sceglie una rete e lascia la precedente. Senza password deve essere aperta. L'esito si legge con
    /// [`Self::State`]. Se la rete accetta la password, il servizio la conserva.
    Connect {
        ssid: &'a [u8],
        passphrase: Option<&'a str>,
        /// La rete non dice il proprio nome e va chiamata: chi ascolta lo scopre.
        is_hidden: bool,
    },
    /// Come [`Self::Connect`], con la password conservata.
    ConnectSaved(&'a [u8]),
    /// Lascia la rete. Il servizio non si collega più da solo, finché non se ne sceglie un'altra o non si accede di
    /// nuovo.
    Disconnect,
    /// Rete conservata alla posizione indicata.
    GetSaved(u32),
    /// Con quale indirizzo il computer si presenta a una rete conservata. Se la rete è in uso, si ricollega.
    ChooseAddress {
        ssid: &'a [u8],
        is_card: bool,
    },
    /// Elimina una password conservata. Se la rete è in uso, la lascia.
    Forget(&'a [u8]),
    State,
}

/// Una password non deve finire nei registri: si vede solo il tipo.
impl core::fmt::Debug for Request<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "Request({})", self.kind())
    }
}

fn write(buffer: &mut [u8; MAX_LENGTH], parts: &[&[u8]]) -> Option<usize> {
    let mut length = 0;
    for part in parts {
        let end = length + part.len();
        buffer.get_mut(length..end)?.copy_from_slice(part);
        length = end;
    }
    Some(length)
}

/// Il nome di una rete, da mostrare: lo sceglie chi la trasmette, e può contenere caratteri invisibili.
#[derive(Clone, Copy)]
pub struct Name<'a>(pub &'a [u8]);

impl core::fmt::Display for Name<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        use core::fmt::Write;
        const UNKNOWN: char = char::REPLACEMENT_CHARACTER;
        for chunk in self.0.utf8_chunks() {
            for character in chunk.valid().chars() {
                let is_hidden = character.is_control()
                    || matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{ad}');
                formatter.write_char(if is_hidden { UNKNOWN } else { character })?;
            }
            if !chunk.invalid().is_empty() {
                formatter.write_char(UNKNOWN)?;
            }
        }
        Ok(())
    }
}

fn is_ssid(bytes: &[u8]) -> bool {
    (1..=MAX_SSID).contains(&bytes.len())
}

impl<'a> Request<'a> {
    #[must_use]
    pub const fn kind(&self) -> u32 {
        match self {
            Self::OpenCard => OPEN_CARD,
            Self::GetAddress => GET_ADDRESS,
            Self::OpenSession(_) => OPEN_SESSION,
            Self::Search => SEARCH,
            Self::GetNetwork(_) => GET_NETWORK,
            Self::Connect { .. } => CONNECT,
            Self::Disconnect => DISCONNECT,
            Self::State => STATE,
            Self::Share => SHARE,
            Self::ConnectSaved(_) => CONNECT_SAVED,
            Self::GetSaved(_) => GET_SAVED,
            Self::ChooseAddress { .. } => CHOOSE_ADDRESS,
            Self::Forget(_) => FORGET,
        }
    }

    /// Scrive la richiesta e ne restituisce la lunghezza, o `None` se un testo è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<usize> {
        match self {
            Self::OpenCard
            | Self::GetAddress
            | Self::Share
            | Self::Search
            | Self::Disconnect
            | Self::State => Some(0),
            Self::OpenSession(user) => write(buffer, &[user.as_bytes()]),
            Self::GetNetwork(index) | Self::GetSaved(index) => {
                write(buffer, &[&index.to_le_bytes()])
            }
            Self::ConnectSaved(ssid) | Self::Forget(ssid) => {
                is_ssid(ssid).then(|| write(buffer, &[ssid]))?
            }
            Self::ChooseAddress { ssid, is_card } => {
                is_ssid(ssid).then(|| write(buffer, &[&[(*is_card).into()], ssid]))?
            }
            Self::Connect {
                ssid,
                passphrase,
                is_hidden,
            } => {
                let passphrase = passphrase.unwrap_or_default().as_bytes();
                if !is_ssid(ssid) || passphrase.len() > MAX_PASSPHRASE {
                    return None;
                }
                let start = [(*is_hidden).into(), ssid.len() as u8];
                write(buffer, &[&start, ssid, passphrase])
            }
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (OPEN_CARD, []) => Some(Self::OpenCard),
            (GET_ADDRESS, []) => Some(Self::GetAddress),
            (OPEN_SESSION, user) => Some(Self::OpenSession(str::from_utf8(user).ok()?)),
            (SEARCH, []) => Some(Self::Search),
            (GET_NETWORK, data) => {
                let index = u32::from_le_bytes(data.try_into().ok()?);
                Some(Self::GetNetwork(index))
            }
            (CONNECT, [is_hidden @ (0 | 1), length, rest @ ..]) => {
                let (ssid, passphrase) = rest.split_at_checked(usize::from(*length))?;
                let passphrase = str::from_utf8(passphrase).ok()?;
                let is_valid = is_ssid(ssid) && passphrase.len() <= MAX_PASSPHRASE;
                is_valid.then_some(Self::Connect {
                    ssid,
                    passphrase: (!passphrase.is_empty()).then_some(passphrase),
                    is_hidden: *is_hidden == 1,
                })
            }
            (CONNECT_SAVED, ssid) if is_ssid(ssid) => Some(Self::ConnectSaved(ssid)),
            (GET_SAVED, data) => {
                let index = u32::from_le_bytes(data.try_into().ok()?);
                Some(Self::GetSaved(index))
            }
            (CHOOSE_ADDRESS, [is_card @ (0 | 1), ssid @ ..]) if is_ssid(ssid) => {
                Some(Self::ChooseAddress {
                    ssid,
                    is_card: *is_card == 1,
                })
            }
            (FORGET, ssid) if is_ssid(ssid) => Some(Self::Forget(ssid)),
            (SHARE, []) => Some(Self::Share),
            (DISCONNECT, []) => Some(Self::Disconnect),
            (STATE, []) => Some(Self::State),
            _ => None,
        }
    }
}

/// Valori che viaggiano in un byte.
macro_rules! byte_enum {
    ($(#[$note:meta])* $name:ident { $($(#[$inner:meta])* $value:ident = $number:literal,)* }) => {
        $(#[$note])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum $name {
            $($(#[$inner])* $value = $number,)*
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$value),*];

            fn from_byte(byte: u8) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| *value as u8 == byte)
            }
        }
    };
}

byte_enum! {
    /// Che cosa sta facendo la scheda.
    Phase {
        /// Nessuna rete scelta.
        Idle = 0,
        /// Cerca la rete scelta.
        Searching = 1,
        /// Chiede di entrare e concorda le chiavi.
        Joining = 2,
        Connected = 3,
        /// La rete non si sente più o ha chiuso: si riprova tra poco.
        Waiting = 4,
    }
}

byte_enum! {
    /// Perché l'ultimo collegamento non è riuscito, o una richiesta non è stata eseguita.
    Failure {
        /// Richiesta errata.
        Request = 1,
        /// Il canale non dà questo diritto.
        Denied = 2,
        /// La scheda manca o si è fermata.
        NoRadio = 3,
        /// Nessuna rete vicina ha quel nome, o quella posizione.
        NotFound = 4,
        /// La rete ha un'altra protezione rispetto a quella attesa, o una non ammessa.
        Security = 5,
        /// La password non può essere valida: per esempio è troppo corta.
        Passphrase = 6,
        /// Quasi certamente la password è sbagliata.
        WrongPassphrase = 7,
        /// La rete non risponde.
        Silence = 8,
        /// La rete ha rifiutato questo computer.
        Rejected = 9,
        /// La rete ha chiuso il collegamento.
        Closed = 10,
        /// La sicurezza annunciata non è quella confermata con le chiavi: possibile attacco.
        Tampered = 11,
        /// La password non è tra quelle conservate, o non si può leggere.
        NotSaved = 12,
    }
}

byte_enum! {
    /// Protezione di una rete.
    Security {
        /// Nessuna: chi è vicino può leggere ciò che non è cifrato in altro modo.
        Open = 0,
        Wpa2 = 1,
        /// Cifratura superata: non ammessa.
        Obsolete = 2,
        /// Chiede un nome utente, come nelle aziende: non ancora ammessa.
        Enterprise = 3,
        /// Più robusta di WPA2: la password non si può indovinare a tentativi da ciò che passa in aria.
        Wpa3 = 4,
        Unknown = 5,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State<'a> {
    pub phase: Phase,
    /// Perché l'ultimo collegamento non è riuscito.
    pub failure: Option<Failure>,
    /// Forza del segnale della rete in uso, in dBm.
    pub signal: Option<i8>,
    /// Cambia alla fine di ogni ricerca.
    pub searches: u32,
    pub is_searching: bool,
    /// Rete scelta; vuoto se non c'è.
    pub ssid: &'a [u8],
}

/// Una rete vicina. Se ha più punti di accesso, compare una volta sola con il segnale più forte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Network<'a> {
    /// Vuoto se la rete è nascosta.
    pub ssid: &'a [u8],
    pub signal: i8,
    pub security: Security,
}

/// Una rete conservata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved<'a> {
    pub ssid: &'a [u8],
    /// Indirizzo con cui il computer si presenta. Manca se non è ancora stato scelto, o senza la scheda.
    pub address: Option<[u8; 6]>,
    /// È quello dato dal costruttore alla scheda, uguale in tutte le reti che lo usano.
    pub is_card: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    /// Indirizzo della scheda, con gli handle di `nova_ethernet_port::Port::create`.
    Card([u8; 6]),
    /// Con un canale nuovo. Senza, i client sono troppi.
    Shared,
    Done,
    Refused(Failure),
    Network(Network<'a>),
    State(State<'a>),
    Saved(Saved<'a>),
}

impl<'a> Reply<'a> {
    /// Scrive la risposta e ne restituisce tipo e lunghezza, o `None` se un nome è troppo lungo.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> Option<(u32, usize)> {
        let (kind, length) = match self {
            Self::Card(address) => (CARD, write(buffer, &[address])),
            Self::Shared => (SHARED, Some(0)),
            Self::Done => (DONE, Some(0)),
            Self::Refused(failure) => (REFUSED, write(buffer, &[&[*failure as u8]])),
            Self::Network(network) => {
                let start = [network.signal.cast_unsigned(), network.security as u8];
                (NETWORK, write(buffer, &[&start, network.ssid]))
            }
            Self::Saved(saved) => {
                // Una scheda con un indirizzo di soli zeri non esiste.
                let address = saved.address.unwrap_or_default();
                let parts: [&[u8]; 3] = [&[saved.is_card.into()], &address, saved.ssid];
                (SAVED, is_ssid(saved.ssid).then(|| write(buffer, &parts))?)
            }
            Self::State(state) => {
                let start = [
                    state.phase as u8,
                    state.failure.map_or(0, |failure| failure as u8),
                    state.is_searching.into(),
                    // Zero indica che manca: un segnale così forte non esiste.
                    state.signal.unwrap_or(0).cast_unsigned(),
                ];
                let searches = state.searches.to_le_bytes();
                (CURRENT, write(buffer, &[&start, &searches, state.ssid]))
            }
        };
        Some((kind, length?))
    }

    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (CARD, data) => Some(Self::Card(data.try_into().ok()?)),
            (SHARED, []) => Some(Self::Shared),
            (SAVED, [is_card @ (0 | 1), rest @ ..]) => {
                let (address, ssid) = rest.split_first_chunk()?;
                is_ssid(ssid).then_some(Self::Saved(Saved {
                    ssid,
                    address: (*address != [0; 6]).then_some(*address),
                    is_card: *is_card == 1,
                }))
            }
            (DONE, []) => Some(Self::Done),
            (REFUSED, &[failure]) => Failure::from_byte(failure).map(Self::Refused),
            (NETWORK, &[signal, security, ref ssid @ ..]) => {
                (ssid.len() <= MAX_SSID).then_some(Self::Network(Network {
                    ssid,
                    signal: signal.cast_signed(),
                    security: Security::from_byte(security)?,
                }))
            }
            (
                CURRENT,
                &[
                    phase,
                    failure,
                    is_searching @ (0 | 1),
                    signal,
                    ref rest @ ..,
                ],
            ) => {
                let (searches, ssid) = rest.split_first_chunk()?;
                (ssid.len() <= MAX_SSID).then_some(Self::State(State {
                    phase: Phase::from_byte(phase)?,
                    failure: match failure {
                        0 => None,
                        failure => Some(Failure::from_byte(failure)?),
                    },
                    signal: (signal != 0).then_some(signal.cast_signed()),
                    searches: u32::from_le_bytes(*searches),
                    is_searching: is_searching == 1,
                    ssid,
                }))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;

    use super::*;

    #[test]
    fn requests_survive_the_round_trip() {
        let longest = "x".repeat(MAX_PASSPHRASE);
        for request in [
            Request::OpenCard,
            Request::GetAddress,
            Request::OpenSession("ada"),
            Request::Search,
            Request::GetNetwork(7),
            Request::Connect {
                ssid: b"Bar",
                passphrase: None,
                is_hidden: false,
            },
            Request::Connect {
                ssid: &[0xff; MAX_SSID],
                passphrase: Some(&longest),
                is_hidden: true,
            },
            Request::ConnectSaved(b"Casa"),
            Request::Disconnect,
            Request::GetSaved(3),
            Request::ChooseAddress {
                ssid: &[0xff; MAX_SSID],
                is_card: true,
            },
            Request::ChooseAddress {
                ssid: b"Casa",
                is_card: false,
            },
            Request::Forget(&[0; MAX_SSID]),
            Request::Share,
            Request::State,
        ] {
            let mut data = [0; MAX_LENGTH];
            let length = request.encode(&mut data).unwrap();
            assert!(Request::decode(request.kind(), &data[..length]) == Some(request));
            let expected = format!("Request({})", request.kind());
            assert_eq!(format!("{request:?}"), expected);
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        let too_long = "x".repeat(MAX_PASSPHRASE + 1);
        for (ssid, passphrase) in [
            (&b""[..], None),
            (&[1; MAX_SSID + 1], None),
            (b"Bar", Some(&*too_long)),
        ] {
            let request = Request::Connect {
                ssid,
                passphrase,
                is_hidden: false,
            };
            assert_eq!(request.encode(&mut [0; MAX_LENGTH]), None);
        }
        for data in [
            &[][..],
            &[0],
            &[0, 0],
            &[2, 1, b'a'],
            &[0, 4, 1, 2, 3],
            &[0, 1, b'a', 0xff],
            &[33; 40],
        ] {
            assert!(Request::decode(CONNECT, data).is_none());
        }
        for (kind, data) in [
            (SEARCH, &[1][..]),
            (GET_NETWORK, &[1]),
            (CONNECT_SAVED, &[]),
            (FORGET, &[1; MAX_SSID + 1]),
            (CHOOSE_ADDRESS, &[]),
            (CHOOSE_ADDRESS, &[1]),
            (CHOOSE_ADDRESS, &[2, b'a']),
            (99, &[]),
        ] {
            assert!(Request::decode(kind, data).is_none());
        }
    }

    #[test]
    fn replies_survive_the_round_trip() {
        let check = |reply: Reply<'_>| {
            let mut data = [0xff; MAX_LENGTH];
            let (kind, length) = reply.encode(&mut data).unwrap();
            assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
        };
        check(Reply::Card([2, 0, 0, 0, 0, 1]));
        check(Reply::Shared);
        check(Reply::Done);
        for (address, is_card) in [(None, true), (Some([2, 0, 0, 0, 0, 1]), false)] {
            check(Reply::Saved(Saved {
                ssid: b"Casa",
                address,
                is_card,
            }));
        }
        for failure in Failure::ALL {
            check(Reply::Refused(*failure));
        }
        for security in Security::ALL {
            check(Reply::Network(Network {
                ssid: &[7; MAX_SSID],
                signal: -90,
                security: *security,
            }));
        }
        for phase in Phase::ALL {
            for failure in [None, Some(Failure::Silence)] {
                check(Reply::State(State {
                    phase: *phase,
                    failure,
                    signal: failure.map(|_| -30),
                    searches: u32::MAX,
                    is_searching: failure.is_some(),
                    ssid: b"Casa",
                }));
            }
        }
    }

    #[test]
    fn names_show_no_hidden_characters() {
        let name = Name("Casa\u{202e}\n".as_bytes());
        assert_eq!(format!("{name}"), "Casa\u{fffd}\u{fffd}");
        assert_eq!(format!("{}", Name(b"Caff\xe8")), "Caff\u{fffd}");
    }

    #[test]
    fn wrong_replies_are_refused() {
        for (kind, data) in [
            (CARD, &[1, 2, 3][..]),
            (REFUSED, &[0]),
            (REFUSED, &[13]),
            (NETWORK, &[1]),
            (SAVED, &[]),
            (NETWORK, &[1, 6]),
            (NETWORK, &[1; 40]),
            (CURRENT, &[5, 0, 0, 0, 0, 0, 0, 0]),
            (CURRENT, &[0, 13, 0, 0, 0, 0, 0, 0]),
            (CURRENT, &[0, 0, 2, 0, 0, 0, 0, 0]),
            (CURRENT, &[0, 0, 0, 0, 0]),
            (99, &[]),
        ] {
            assert_eq!(Reply::decode(kind, data), None, "{kind} {data:?}");
        }
    }
}
