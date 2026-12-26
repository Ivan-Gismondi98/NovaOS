//! Protocollo tra il servizio di rete e i programmi.
//!
//! Le richieste passano dal canale. I dati di una connessione passano invece da una memoria condivisa,
//! vedere [`stream`], con un evento che sveglia il servizio
//! e un canale su cui il servizio invia messaggi vuoti per svegliare il programma. Il canale si chiude
//! quando il servizio lascia la connessione.

#![no_std]
#![forbid(unsafe_code)]

pub mod stream;

use core::net::{Ipv4Addr, SocketAddrV4};

/// Nome del servizio.
pub const SERVICE: &str = "rete";
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4e54_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = Status::LENGTH;

const STATUS: u32 = 1;
const CONNECT: u32 = 2;
const SHARE: u32 = 3;

/// Tipi delle risposte.
pub mod reply {
    /// Dati: [`super::Status`].
    pub const STATUS: u32 = 1;
    /// Handle, nell'ordine: memoria della connessione, evento da segnalare al servizio, canale
    /// da cui si ricevono i suoi segnali. Dati: indirizzo locale, come in [`super::encode_address`].
    pub const OPENED: u32 = 2;
    /// Dati: [`super::Refusal`], su un byte.
    pub const REFUSED: u32 = 3;
    /// Handle: un nuovo canale, con le proprie connessioni. Nessuno se i client sono troppi.
    pub const SHARED: u32 = 4;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Chiede la configurazione della rete.
    Status,
    /// Inizia una connessione TCP, che è pronta solo quando lo dice il suo stato.
    Connect(SocketAddrV4),
    /// Chiede un canale da consegnare a un altro programma, che avrà connessioni e limiti propri.
    Share,
}

impl Request {
    /// Interpreta tipo e dati di un messaggio. `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (STATUS, []) => Some(Self::Status),
            (SHARE, []) => Some(Self::Share),
            (CONNECT, data) => decode_address(data).map(Self::Connect),
            _ => None,
        }
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Status => (STATUS, 0),
            Self::Share => (SHARE, 0),
            Self::Connect(address) => {
                buffer[..ADDRESS_LENGTH].copy_from_slice(&encode_address(*address));
                (CONNECT, ADDRESS_LENGTH)
            }
        }
    }
}

/// Byte di indirizzo e porta.
pub const ADDRESS_LENGTH: usize = 6;

#[must_use]
pub fn encode_address(address: SocketAddrV4) -> [u8; ADDRESS_LENGTH] {
    let [a, b, c, d] = address.ip().octets();
    let [low, high] = address.port().to_le_bytes();
    [a, b, c, d, low, high]
}

/// `None` se la lunghezza è errata.
#[must_use]
pub fn decode_address(data: &[u8]) -> Option<SocketAddrV4> {
    let &[a, b, c, d, low, high] = data else {
        return None;
    };
    let port = u16::from_le_bytes([low, high]);
    Some(SocketAddrV4::new([a, b, c, d].into(), port))
}

/// Motivo per cui il servizio non apre una connessione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Refusal {
    /// Richiesta errata.
    Request = 1,
    /// La rete non ha ancora assegnato un indirizzo.
    NoAddress = 2,
    /// Indirizzo o porta non utilizzabili.
    Address = 3,
    /// Troppe connessioni, del programma o in tutto, oppure memoria esaurita.
    Full = 4,
}

impl Refusal {
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let all = [Self::Request, Self::NoAddress, Self::Address, Self::Full];
        all.into_iter().find(|refusal| data == [*refusal as u8])
    }
}

/// Configurazione della rete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Indirizzo e bit che indicano la rete locale, se assegnati.
    pub address: Option<(Ipv4Addr, u8)>,
    pub router: Option<Ipv4Addr>,
    pub name_servers: [Option<Ipv4Addr>; 3],
}

impl Status {
    pub const LENGTH: usize = 21;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        let [first, second, third] = self.name_servers;
        let addresses = [
            self.address.map(|(address, _)| address),
            self.router,
            first,
            second,
            third,
        ];
        for (target, address) in data.as_chunks_mut::<4>().0.iter_mut().zip(addresses) {
            *target = address.unwrap_or(Ipv4Addr::UNSPECIFIED).octets();
        }
        data[20] = self.address.map_or(0, |(_, prefix)| prefix);
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (addresses, &[prefix]) = data.as_chunks::<4>() else {
            return None;
        };
        let addresses: &[[u8; 4]; 5] = addresses.try_into().ok()?;
        // Zero indica un indirizzo assente.
        let addresses = addresses.map(|octets| {
            let address = Ipv4Addr::from(octets);
            (!address.is_unspecified()).then_some(address)
        });
        let [address, router, first, second, third] = addresses;
        if prefix > 32 || address.is_some() != (prefix > 0) {
            return None;
        }
        Some(Self {
            address: address.map(|address| (address, prefix)),
            router,
            name_servers: [first, second, third],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_round_trip() {
        let address = SocketAddrV4::new(Ipv4Addr::new(10, 0, 2, 100), 0x1234);
        for request in [Request::Status, Request::Share, Request::Connect(address)] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut data);
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
            assert_eq!(Request::decode(kind, &data[..=length]), None);
            assert_eq!(Request::decode(99, &data[..length]), None);
        }
        let full = Status {
            address: Some((Ipv4Addr::new(10, 0, 2, 15), 24)),
            router: Some(Ipv4Addr::new(10, 0, 2, 2)),
            name_servers: [Some(Ipv4Addr::new(10, 0, 2, 3)), None, None],
        };
        for status in [Status::default(), full] {
            assert_eq!(Status::decode(&status.encode()), Some(status));
        }
        for refusal in [Refusal::Request, Refusal::Full] {
            assert_eq!(Refusal::decode(&[refusal as u8]), Some(refusal));
        }
    }

    #[test]
    fn wrong_answers_are_refused() {
        let mut data = [0; Status::LENGTH];
        assert_eq!(Status::decode(&data[1..]), None);
        data[20] = 24;
        assert_eq!(Status::decode(&data), None);
        data[0] = 10;
        data[20] = 33;
        assert_eq!(Status::decode(&data), None);
        for data in [&[][..], &[0], &[5], &[1, 0]] {
            assert_eq!(Refusal::decode(data), None);
        }
    }
}
