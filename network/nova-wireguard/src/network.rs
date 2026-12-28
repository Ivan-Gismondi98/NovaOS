//! Reti: quali indirizzi passano dalla VPN.

use core::fmt;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Un indirizzo e quanti bit ne identificano la rete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Network {
    address: IpAddr,
    prefix: u8,
}

impl Network {
    /// Non valida se il prefisso supera la lunghezza dell'indirizzo.
    #[must_use]
    pub fn new(address: IpAddr, prefix: u8) -> Option<Self> {
        (prefix <= bits(address)).then_some(Self { address, prefix })
    }

    #[must_use]
    pub const fn address(&self) -> IpAddr {
        self.address
    }

    #[must_use]
    pub const fn prefix(&self) -> u8 {
        self.prefix
    }

    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        let (first, last) = self.range();
        self.address.is_ipv4() == address.is_ipv4() && (first..=last).contains(&number(address))
    }

    /// Senza prefisso è un solo indirizzo.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(decimal(prefix)?)),
            None => (text, None),
        };
        let address = address.parse().ok()?;
        Self::new(address, prefix.unwrap_or(bits(address)))
    }

    /// Primo e ultimo indirizzo.
    fn range(&self) -> (u128, u128) {
        let host = u32::from(bits(self.address) - self.prefix);
        let mask = 1u128.checked_shl(host).map_or(u128::MAX, |size| size - 1);
        let address = number(self.address);
        (address & !mask, address | mask)
    }
}

impl fmt::Display for Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.address, self.prefix)
    }
}

/// Le reti raggiungibili attraverso il server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Networks(pub(crate) Vec<Network>);

impl Networks {
    #[must_use]
    pub fn new(networks: Vec<Network>) -> Self {
        Self(networks)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Network] {
        &self.0
    }

    #[must_use]
    pub fn contain(&self, address: IpAddr) -> bool {
        self.0.iter().any(|network| network.contains(address))
    }

    /// Vero se nella VPN passa tutto il traffico IPv4, anche quando le reti sono divise in parti.
    #[must_use]
    pub fn cover_all_ipv4(&self) -> bool {
        self.cover(IpAddr::V4(Ipv4Addr::BROADCAST))
    }

    /// Come [`Self::cover_all_ipv4`], per IPv6.
    #[must_use]
    pub fn cover_all_ipv6(&self) -> bool {
        self.cover(IpAddr::V6(Ipv6Addr::from(u128::MAX)))
    }

    fn cover(&self, last: IpAddr) -> bool {
        let same_kind = |network: &&Network| network.address.is_ipv4() == last.is_ipv4();
        let mut ranges: Vec<_> = self
            .0
            .iter()
            .filter(same_kind)
            .map(Network::range)
            .collect();
        ranges.sort_unstable();
        // Primo indirizzo non ancora coperto.
        let mut next = 0;
        for (first, end) in ranges {
            if first > next {
                return false;
            }
            if end >= number(last) {
                return true;
            }
            next = next.max(end + 1);
        }
        false
    }
}

/// Solo cifre: `u8::from_str` ammetterebbe anche un segno.
pub(crate) fn decimal<T: core::str::FromStr>(text: &str) -> Option<T> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

const fn bits(address: IpAddr) -> u8 {
    if address.is_ipv4() { 32 } else { 128 }
}

fn number(address: IpAddr) -> u128 {
    match address {
        IpAddr::V4(address) => u32::from(address).into(),
        IpAddr::V6(address) => address.into(),
    }
}
