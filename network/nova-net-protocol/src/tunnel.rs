//! Richieste con cui il servizio della VPN affida al servizio di rete il traffico da cifrare.
//!
//! Gli elenchi arrivano prima, a pezzi, con [`List`]; poi [`Start`] li applica tutti insieme. I pacchetti passano
//! dalla memoria condivisa come messaggi di [`crate::message`], il cui indirizzo non conta: verso il servizio di rete
//! quelli arrivati dalla VPN, verso il servizio della VPN quelli da cifrare.

use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::{ADDRESS_LENGTH, decode_address, decode_ip, encode_address, encode_ip};

/// File in cui il servizio di rete ricorda la VPN in uso, nella propria cartella. Vale fino allo spegnimento.
pub const FILE: &str = "vpn";

/// Che cosa contiene un [`List`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Part {
    /// Indirizzi di questo computer nella VPN.
    Address = 1,
    /// Reti raggiunte attraverso la VPN.
    Network = 2,
    /// Servizi dei nomi da usare con la VPN.
    NameServer = 3,
}

/// Indirizzi, ognuno con i bit che identificano la sua rete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    pub part: Part,
    entries: [(IpAddr, u8); Self::MAX],
    count: usize,
}

const ENTRY: usize = 17;

impl List {
    /// Elementi di una richiesta.
    pub const MAX: usize = 14;
    /// Elementi di ogni tipo, in tutte le richieste.
    pub const MAX_TOTAL: usize = 1024;

    /// Conserva i primi [`Self::MAX`] elementi.
    #[must_use]
    pub fn new(part: Part, entries: &[(IpAddr, u8)]) -> Self {
        let mut list = Self {
            part,
            entries: [(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0); Self::MAX],
            count: entries.len().min(Self::MAX),
        };
        list.entries[..list.count].copy_from_slice(&entries[..list.count]);
        list
    }

    #[must_use]
    pub fn entries(&self) -> &[(IpAddr, u8)] {
        &self.entries[..self.count]
    }

    /// Byte occupati da un elenco pieno.
    pub const MAX_LENGTH: usize = 1 + Self::MAX * ENTRY;

    /// Scrive l'elenco e ne restituisce la lunghezza.
    pub fn encode(&self, buffer: &mut [u8; Self::MAX_LENGTH]) -> usize {
        buffer[0] = self.part as u8;
        let slots = buffer[1..].as_chunks_mut::<ENTRY>().0;
        for (slot, (address, prefix)) in slots.iter_mut().zip(self.entries()) {
            slot[..16].copy_from_slice(&encode_ip(*address));
            slot[16] = *prefix;
        }
        1 + self.count * ENTRY
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (&part, data) = data.split_first()?;
        let all = [Part::Address, Part::Network, Part::NameServer];
        let part = all.into_iter().find(|all| *all as u8 == part)?;
        let (slots, []) = data.as_chunks::<ENTRY>() else {
            return None;
        };
        if slots.is_empty() || slots.len() > Self::MAX {
            return None;
        }
        let mut list = Self::new(part, &[]);
        for (entry, slot) in list.entries.iter_mut().zip(slots) {
            let (address, &[prefix]) = slot.split_first_chunk::<16>()? else {
                return None;
            };
            *entry = (decode_ip(*address), prefix);
        }
        list.count = slots.len();
        Some(list)
    }
}

/// Ciò che serve per iniziare, oltre agli elenchi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// Server della VPN.
    pub server: SocketAddr,
    /// Porta UDP, già aperta, con cui gli si scrive.
    pub port: u16,
    /// Byte di un pacchetto nella VPN.
    pub mtu: u16,
    /// Fuori dalla VPN non deve passare altro.
    pub is_exclusive: bool,
}

impl Start {
    pub const LENGTH: usize = ADDRESS_LENGTH + 5;

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let mut data = [0; Self::LENGTH];
        data[..ADDRESS_LENGTH].copy_from_slice(&encode_address(self.server));
        data[ADDRESS_LENGTH..][..2].copy_from_slice(&self.port.to_le_bytes());
        data[ADDRESS_LENGTH + 2..][..2].copy_from_slice(&self.mtu.to_le_bytes());
        data[ADDRESS_LENGTH + 4] = self.is_exclusive.into();
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (server, &[p0, p1, m0, m1, is_exclusive @ (0 | 1)]) =
            data.split_first_chunk::<ADDRESS_LENGTH>()?
        else {
            return None;
        };
        Some(Self {
            server: decode_address(server)?,
            port: u16::from_le_bytes([p0, p1]),
            mtu: u16::from_le_bytes([m0, m1]),
            is_exclusive: is_exclusive == 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use core::net::Ipv6Addr;

    use super::*;

    #[test]
    fn lists_and_starts_survive_the_round_trip() {
        let entries: [(IpAddr, u8); 15] = core::array::from_fn(|index| match index {
            0 => (Ipv4Addr::UNSPECIFIED.into(), 0),
            1 => (Ipv6Addr::UNSPECIFIED.into(), 0),
            _ => (Ipv4Addr::new(10, 0, 0, index as u8).into(), 32),
        });
        for part in [Part::Address, Part::Network, Part::NameServer] {
            for count in [1, 14, 15] {
                let list = List::new(part, &entries[..count]);
                assert_eq!(list.entries(), &entries[..count.min(List::MAX)]);
                let mut data = [0; List::MAX_LENGTH];
                let length = list.encode(&mut data);
                assert_eq!(List::decode(&data[..length]), Some(list));
                assert_eq!(List::decode(&data[..length - 1]), None);
            }
        }
        for data in [&[][..], &[1], &[0; 18], &[4; 18]] {
            assert_eq!(List::decode(data), None);
        }
        for is_exclusive in [false, true] {
            let start = Start {
                server: "192.0.2.1:51820".parse().unwrap(),
                port: 40000,
                mtu: 1420,
                is_exclusive,
            };
            let mut data = start.encode();
            assert_eq!(Start::decode(&data), Some(start));
            assert_eq!(Start::decode(&data[1..]), None);
            data[Start::LENGTH - 1] = 2;
            assert_eq!(Start::decode(&data), None);
        }
    }
}
