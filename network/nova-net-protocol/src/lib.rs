//! Protocollo tra il servizio di rete e i programmi.
//!
//! Le richieste passano dal canale. I dati di una connessione passano invece da una memoria condivisa,
//! vedere [`stream`], con un evento che sveglia il servizio
//! e un canale su cui il servizio invia messaggi vuoti per svegliare il programma. Il canale si chiude
//! quando il servizio lascia la connessione.

#![no_std]
#![forbid(unsafe_code)]

pub mod message;
pub mod names;
pub mod stream;
pub mod tunnel;

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use tunnel::{List, Start};

/// Nome del servizio.
pub const SERVICE: &str = "rete";
/// L'unico servizio che può ricevere il traffico della VPN.
pub const TUNNEL_SERVICE: &str = "vpn";
/// Byte del nome di un'applicazione.
pub const MAX_APPLICATION: usize = 64;
/// Protocollo delle richieste; i 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4e54_0001;
/// Spazio per ogni richiesta e ogni risposta.
pub const MAX_LENGTH: usize = 256;
/// Byte di un nome.
pub const MAX_NAME: usize = 253;

const STATUS: u32 = 1;
const CONNECT: u32 = 2;
const SHARE: u32 = 3;
const SHARE_APPLICATION: u32 = 8;
const RESOLVE: u32 = 4;
const LISTEN: u32 = 5;
const BIND: u32 = 6;
const WATCH: u32 = 7;
const TUNNEL_LIST: u32 = 9;
const TUNNEL_START: u32 = 10;
const TUNNEL_STOP: u32 = 11;
const TUNNEL_STATUS: u32 = 12;
const NAMES: u32 = 13;
const FIND_KEYS: u32 = 14;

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
    /// Handle: canale su cui arriverà un solo messaggio con l'esito, [`ADDRESSES`] o [`REFUSED`].
    pub const RESOLVING: u32 = 5;
    /// Dati: [`super::Addresses`].
    pub const ADDRESSES: u32 = 6;
    /// Dati: porta, su due byte. Handle: canale da cui si ricevono le connessioni in arrivo, ognuna in
    /// un messaggio [`ACCEPTED`]. Chiudendolo si smette di ascoltare.
    pub const LISTENING: u32 = 7;
    /// Handle: come [`OPENED`]. Dati: indirizzo locale e remoto.
    pub const ACCEPTED: u32 = 8;
    /// Dati: porta, su due byte. Handle: come [`OPENED`], per i messaggi di [`super::message`].
    pub const BOUND: u32 = 9;
    /// Handle: canale che riceve un messaggio [`CABLE`] subito, o quando c'è una scheda, e poi a ogni
    /// cambiamento. Ne vale uno per ogni client.
    pub const WATCHING: u32 = 10;
    /// Dati: 1 se il cavo è collegato, altrimenti 0.
    pub const CABLE: u32 = 11;
    /// Fatto.
    pub const DONE: u32 = 12;
    /// Handle: come [`OPENED`], per i pacchetti di [`super::tunnel`].
    pub const TUNNEL: u32 = 13;
    /// Dati: 1 se il traffico è affidato alla VPN, altrimenti 0.
    pub const TUNNEL_STATUS: u32 = 14;
    /// Handle: canale per i messaggi di [`super::names`].
    pub const NAMES: u32 = 15;
    /// Dati: [`super::names::Keys`]. Arriva come [`ADDRESSES`], dopo [`RESOLVING`].
    pub const KEYS: u32 = 16;
}

/// Che cosa può fare un programma oltre a collegarsi a Internet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    /// Farsi raggiungere da altri computer.
    pub can_listen: bool,
    /// Raggiungere i dispositivi della rete locale. Senza, può soltanto rispondere a chi lo ha raggiunto.
    pub has_local: bool,
}

impl Access {
    pub const ALL: Self = Self {
        can_listen: true,
        has_local: true,
    };

    fn bits(self) -> u8 {
        u8::from(self.can_listen) | u8::from(self.has_local) << 1
    }

    fn from_bits(bits: u8) -> Option<Self> {
        (bits < 4).then_some(Self {
            can_listen: bits & 1 != 0,
            has_local: bits & 2 != 0,
        })
    }

    /// Ciò che è concesso da entrambi.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            can_listen: self.can_listen && other.can_listen,
            has_local: self.has_local && other.has_local,
        }
    }
}

/// Applicazione a cui è destinato un canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Application<'a> {
    /// Numero del profilo, definito dal servizio dei permessi.
    pub profile: u8,
    pub name: &'a str,
}

#[expect(
    clippy::large_enum_variant,
    reason = "vive solo il tempo di essere scritta o eseguita"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// Chiede la configurazione della rete.
    Status,
    /// Inizia una connessione TCP, che è pronta solo quando lo dice il suo stato.
    Connect(SocketAddr),
    /// Chiede un canale da consegnare a un altro programma, che avrà connessioni e limiti propri.
    /// Non può ricevere più di ciò che ha chi lo chiede.
    Share(Access),
    /// Come [`Self::Share`], per un'applicazione: a lei si applicano anche le regole del firewall che la
    /// riguardano. Se chi lo chiede ha già un nome conta il suo.
    ShareApplication(Access, Application<'a>),
    /// Accetta connessioni TCP a una porta; con zero la sceglie il servizio. L'indirizzo dice soltanto da chi:
    /// `::` da tutti, gli altri da chi usa lo stesso tipo di indirizzi.
    Listen(SocketAddr),
    /// Apre una porta UDP, indicata come per [`Self::Listen`]. Chi non può farsi raggiungere non la sceglie, e
    /// riceve messaggi solo dagli indirizzi a cui ne ha inviati.
    Bind(SocketAddr),
    /// Chiede gli indirizzi di un nome.
    Resolve(&'a str),
    /// Chiede le chiavi con cui un sito fa nascondere il proprio nome. Se i nomi si traducono in chiaro non ce ne sono
    /// mai: chi osserva la rete lo ha già letto.
    FindKeys(&'a str),
    /// Chiede di sapere quando il cavo viene collegato o scollegato.
    Watch,
    /// Aggiunge elementi alla prossima VPN. Come le tre richieste seguenti vale solo per il servizio
    /// [`TUNNEL_SERVICE`].
    TunnelList(List),
    /// Affida il traffico alla VPN, con gli elenchi ricevuti dopo l'ultima richiesta come questa. Da ora ciò che le è
    /// destinato non passa altrove, fino a [`Self::TunnelStop`], anche se chi l'ha chiesto si interrompe.
    TunnelStart(Start),
    /// Il traffico torna a usare la rete.
    TunnelStop,
    /// Chiede se il traffico è affidato alla VPN.
    TunnelStatus,
    /// Chiede il canale da cui arrivano i nomi da tradurre con un server cifrato. Vale solo per il servizio
    /// [`names::TRANSLATOR`]. Un canale nuovo sostituisce quello di prima.
    Names,
}

impl<'a> Request<'a> {
    /// Interpreta tipo e dati di un messaggio. `None` se il formato è errato.
    #[must_use]
    pub fn decode(kind: u32, data: &'a [u8]) -> Option<Self> {
        match (kind, data) {
            (STATUS, []) => Some(Self::Status),
            (WATCH, []) => Some(Self::Watch),
            (TUNNEL_LIST, data) => List::decode(data).map(Self::TunnelList),
            (TUNNEL_START, data) => Start::decode(data).map(Self::TunnelStart),
            (TUNNEL_STOP, []) => Some(Self::TunnelStop),
            (TUNNEL_STATUS, []) => Some(Self::TunnelStatus),
            (NAMES, []) => Some(Self::Names),
            (SHARE, &[bits]) => Access::from_bits(bits).map(Self::Share),
            (SHARE_APPLICATION, &[bits, profile, ref name @ ..])
                if (1..=MAX_APPLICATION).contains(&name.len()) =>
            {
                let name = str::from_utf8(name).ok()?;
                let application = Application { profile, name };
                Some(Self::ShareApplication(
                    Access::from_bits(bits)?,
                    application,
                ))
            }
            (LISTEN, data) => decode_address(data).map(Self::Listen),
            (BIND, data) => decode_address(data).map(Self::Bind),
            (RESOLVE, data) if (1..=MAX_NAME).contains(&data.len()) => {
                str::from_utf8(data).ok().map(Self::Resolve)
            }
            (FIND_KEYS, data) if (1..=MAX_NAME).contains(&data.len()) => {
                str::from_utf8(data).ok().map(Self::FindKeys)
            }
            (CONNECT, data) => decode_address(data).map(Self::Connect),
            _ => None,
        }
    }

    /// Scrive i dati del messaggio. Restituisce tipo e lunghezza. Un nome troppo lungo diventa una
    /// richiesta non valida.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Status => (STATUS, 0),
            Self::Watch => (WATCH, 0),
            Self::TunnelList(list) => {
                let mut data = [0; List::MAX_LENGTH];
                let length = list.encode(&mut data);
                buffer[..length].copy_from_slice(&data[..length]);
                (TUNNEL_LIST, length)
            }
            Self::TunnelStart(start) => {
                buffer[..Start::LENGTH].copy_from_slice(&start.encode());
                (TUNNEL_START, Start::LENGTH)
            }
            Self::TunnelStop => (TUNNEL_STOP, 0),
            Self::TunnelStatus => (TUNNEL_STATUS, 0),
            Self::Names => (NAMES, 0),
            Self::Share(access) => {
                buffer[0] = access.bits();
                (SHARE, 1)
            }
            Self::ShareApplication(access, Application { profile, name }) => {
                buffer[..2].copy_from_slice(&[access.bits(), *profile]);
                let name = name.as_bytes();
                let length = name.len().min(MAX_LENGTH - 2);
                buffer[2..2 + length].copy_from_slice(&name[..length]);
                (SHARE_APPLICATION, 2 + length)
            }
            Self::Resolve(name) | Self::FindKeys(name) => {
                let kind = if matches!(self, Self::Resolve(_)) {
                    RESOLVE
                } else {
                    FIND_KEYS
                };
                let name = name.as_bytes();
                let length = name.len().min(MAX_LENGTH);
                buffer[..length].copy_from_slice(&name[..length]);
                (kind, length)
            }
            Self::Connect(address) => (CONNECT, write_address(*address, buffer)),
            Self::Listen(address) => (LISTEN, write_address(*address, buffer)),
            Self::Bind(address) => (BIND, write_address(*address, buffer)),
        }
    }
}

fn write_address(address: SocketAddr, buffer: &mut [u8; MAX_LENGTH]) -> usize {
    buffer[..ADDRESS_LENGTH].copy_from_slice(&encode_address(address));
    ADDRESS_LENGTH
}

/// Byte di indirizzo e porta.
pub const ADDRESS_LENGTH: usize = 18;

/// Gli indirizzi IPv4 si scrivono come IPv6, nella forma `::ffff:a.b.c.d`.
#[must_use]
pub fn encode_address(address: SocketAddr) -> [u8; ADDRESS_LENGTH] {
    let mut data = [0; ADDRESS_LENGTH];
    data[..16].copy_from_slice(&encode_ip(address.ip()));
    data[16..].copy_from_slice(&address.port().to_le_bytes());
    data
}

/// `None` se la lunghezza è errata.
#[must_use]
pub fn decode_address(data: &[u8]) -> Option<SocketAddr> {
    let (ip, &[low, high]) = data.split_first_chunk::<16>()? else {
        return None;
    };
    let port = u16::from_le_bytes([low, high]);
    Some(SocketAddr::new(decode_ip(*ip), port))
}

fn encode_ip(address: IpAddr) -> [u8; 16] {
    match address {
        IpAddr::V4(address) => address.to_ipv6_mapped().octets(),
        IpAddr::V6(address) => address.octets(),
    }
}

fn decode_ip(octets: [u8; 16]) -> IpAddr {
    IpAddr::from(octets).to_canonical()
}

/// Indirizzi di un nome, almeno uno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Addresses {
    list: [IpAddr; Self::MAX],
    count: usize,
}

impl Addresses {
    /// Otto per tipo.
    pub const MAX: usize = 16;

    /// Conserva i primi [`Self::MAX`] indirizzi. `None` se non ce ne sono.
    pub fn new(addresses: impl IntoIterator<Item = IpAddr>) -> Option<Self> {
        let mut result = Self {
            list: [IpAddr::V4(Ipv4Addr::UNSPECIFIED); Self::MAX],
            count: 0,
        };
        for (slot, address) in result.list.iter_mut().zip(addresses) {
            *slot = address;
            result.count += 1;
        }
        (result.count > 0).then_some(result)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[IpAddr] {
        &self.list[..self.count]
    }

    /// Scrive i dati del messaggio e ne restituisce la lunghezza.
    pub fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        let slots = buffer.as_chunks_mut::<16>().0;
        for (slot, address) in slots.iter_mut().zip(self.as_slice()) {
            *slot = encode_ip(*address);
        }
        self.count * 16
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (addresses, []) = data.as_chunks::<16>() else {
            return None;
        };
        if addresses.len() > Self::MAX {
            return None;
        }
        Self::new(addresses.iter().map(|octets| decode_ip(*octets)))
    }
}

/// Motivo per cui il servizio non esegue una richiesta.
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
    /// Il nome non è valido.
    Name = 5,
    /// Il nome non esiste, oppure nessun servizio lo ha tradotto.
    NotFound = 6,
    /// Il programma non può farsi raggiungere da altri computer.
    Denied = 7,
    /// La porta è già in uso.
    InUse = 8,
}

impl Refusal {
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let all = [
            Self::Request,
            Self::NoAddress,
            Self::Address,
            Self::Full,
            Self::Name,
            Self::NotFound,
            Self::Denied,
            Self::InUse,
        ];
        all.into_iter().find(|refusal| data == [*refusal as u8])
    }
}

/// Configurazione della rete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Il cavo è collegato. Dopo averlo scollegato gli indirizzi restano validi per un po'.
    pub is_connected: bool,
    /// Indirizzo IPv4 e bit che indicano la rete locale, se assegnati.
    pub address: Option<(Ipv4Addr, u8)>,
    pub router: Option<Ipv4Addr>,
    pub name_servers: [Option<Ipv4Addr>; 3],
    /// Indirizzi IPv6 con cui raggiungere altre reti.
    pub addresses_v6: [Option<Ipv6Addr>; 2],
    /// Indirizzo della scheda del router IPv4, da cui si riconosce la rete.
    pub router_card: Option<[u8; 6]>,
    /// Come si traducono i nomi.
    pub names: names::State,
}

impl Status {
    pub const LENGTH: usize = 61;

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
        for (target, address) in data[21..]
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip(self.addresses_v6)
        {
            *target = address.unwrap_or(Ipv6Addr::UNSPECIFIED).octets();
        }
        data[53..59].copy_from_slice(&self.router_card.unwrap_or_default());
        data[59] = self.names as u8;
        data[60] = self.is_connected.into();
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (&connected, data) = data.split_last()?;
        if connected > 1 {
            return None;
        }
        let (&names, data) = data.split_last()?;
        let names = names::State::decode(names)?;
        let (data, card) = data.split_last_chunk::<6>()?;
        let (data, others) = data.split_first_chunk::<21>()?;
        let (addresses, &[prefix]) = data.as_chunks::<4>() else {
            return None;
        };
        let (others, []) = others.as_chunks::<16>() else {
            return None;
        };
        let others: &[[u8; 16]; 2] = others.try_into().ok()?;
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
            is_connected: connected == 1,
            addresses_v6: others.map(|octets| {
                let address = Ipv6Addr::from(octets);
                (!address.is_unspecified()).then_some(address)
            }),
            router_card: (*card != [0; 6]).then_some(*card),
            names,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_round_trip() {
        let address = SocketAddr::new(Ipv4Addr::new(10, 0, 2, 100).into(), 0x1234);
        let address_v6 = SocketAddr::new(Ipv6Addr::LOCALHOST.into(), 0x1234);
        for request in [
            Request::Status,
            Request::Watch,
            Request::Share(Access::default()),
            Request::Share(Access::ALL),
            Request::Share(Access {
                can_listen: true,
                has_local: false,
            }),
            Request::Share(Access {
                can_listen: false,
                has_local: true,
            }),
            Request::Connect(address),
            Request::Connect(address_v6),
            Request::Listen(address),
            Request::Bind(address_v6),
            Request::TunnelStop,
            Request::TunnelStatus,
            Request::Names,
        ] {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = request.encode(&mut data);
            assert_eq!(Request::decode(kind, &data[..length]), Some(request));
            assert_eq!(Request::decode(kind, &data[..=length]), None);
            assert_eq!(Request::decode(99, &data[..length]), None);
        }
        let full = Status {
            is_connected: true,
            address: Some((Ipv4Addr::new(10, 0, 2, 15), 24)),
            router: Some(Ipv4Addr::new(10, 0, 2, 2)),
            name_servers: [Some(Ipv4Addr::new(10, 0, 2, 3)), None, None],
            addresses_v6: [Some(Ipv6Addr::LOCALHOST), None],
            router_card: Some([2, 0, 0, 0, 0, 1]),
            names: names::State::Certificate,
        };
        for status in [Status::default(), full] {
            assert_eq!(Status::decode(&status.encode()), Some(status));
        }
        for refusal in [Refusal::Request, Refusal::InUse] {
            assert_eq!(Refusal::decode(&[refusal as u8]), Some(refusal));
        }
    }

    #[test]
    fn names_and_addresses_survive_the_round_trip() {
        let encode = |name| {
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = Request::Resolve(name).encode(&mut data);
            (kind, data, length)
        };
        let longest = str::from_utf8(&[b'a'; MAX_NAME]).unwrap();
        for name in ["esempio.it", longest] {
            let (kind, data, length) = encode(name);
            let request = Request::decode(kind, &data[..length]);
            assert_eq!(request, Some(Request::Resolve(name)));
            let mut data = [0; MAX_LENGTH];
            let (kind, length) = Request::FindKeys(name).encode(&mut data);
            let request = Request::decode(kind, &data[..length]);
            assert_eq!(request, Some(Request::FindKeys(name)));
        }
        for name in ["", str::from_utf8(&[b'a'; 1000]).unwrap()] {
            let (kind, data, length) = encode(name);
            assert_eq!(Request::decode(kind, &data[..length]), None);
        }
        assert_eq!(Request::decode(RESOLVE, &[0xff]), None);
        assert_eq!(Request::decode(SHARE, &[4]), None);

        let application = |name| {
            let application = Application { profile: 1, name };
            let mut data = [0; MAX_LENGTH];
            let request = Request::ShareApplication(Access::ALL, application);
            let (kind, length) = request.encode(&mut data);
            Request::decode(kind, &data[..length]) == Some(request)
        };
        assert!(application("editor") && application(&longest[..MAX_APPLICATION]));
        assert!(!application("") && !application(longest));

        let all: [IpAddr; 17] = core::array::from_fn(|index| match index {
            0..8 => Ipv4Addr::new(10, 0, 0, index as u8).into(),
            _ => Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, index as u16).into(),
        });
        for count in [1, 16, 17] {
            let addresses = Addresses::new(all[..count].iter().copied()).unwrap();
            let kept = count.min(Addresses::MAX);
            assert_eq!(addresses.as_slice(), &all[..kept]);
            let mut data = [0; MAX_LENGTH];
            let length = addresses.encode(&mut data);
            assert_eq!(Addresses::decode(&data[..length]), Some(addresses));
        }
        assert_eq!(Addresses::new([]), None);
        for length in [0, 4, 17, 272] {
            assert_eq!(Addresses::decode(&[1; 272][..length]), None);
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
        for data in [&[][..], &[0], &[9], &[1, 0]] {
            assert_eq!(Refusal::decode(data), None);
        }
    }
}
