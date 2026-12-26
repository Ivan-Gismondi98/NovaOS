//! Indirizzi di rete nel formato delle prese di Linux.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Famiglie di indirizzi.
pub const IPV4: u16 = 2;
pub const IPV6: u16 = 10;
/// Byte della struttura più lunga.
pub const MAX_ADDRESS: usize = 28;

/// Scrive un indirizzo per una presa del tipo indicato e ne restituisce la lunghezza. Una presa IPv6 vede gli
/// indirizzi IPv4 nella forma `::ffff:a.b.c.d`.
pub fn write_address(address: SocketAddr, is_ipv6: bool, target: &mut [u8; MAX_ADDRESS]) -> usize {
    target.fill(0);
    target[2..4].copy_from_slice(&address.port().to_be_bytes());
    let (family, length) = match address.ip() {
        IpAddr::V4(ip) if !is_ipv6 => {
            target[4..8].copy_from_slice(&ip.octets());
            (IPV4, 16)
        }
        ip => {
            let octets = match ip {
                IpAddr::V4(ip) if ip.is_unspecified() => Ipv6Addr::UNSPECIFIED,
                IpAddr::V4(ip) => ip.to_ipv6_mapped(),
                IpAddr::V6(ip) => ip,
            };
            target[8..24].copy_from_slice(&octets.octets());
            (IPV6, MAX_ADDRESS)
        }
    };
    target[..2].copy_from_slice(&family.to_le_bytes());
    length
}

/// Famiglia di un indirizzo, se è completo quanto basta per leggerla.
#[must_use]
pub fn address_family(source: &[u8]) -> Option<u16> {
    source
        .first_chunk()
        .map(|family| u16::from_le_bytes(*family))
}

/// `None` se la famiglia è diversa o mancano dei byte.
#[must_use]
pub fn read_address(source: &[u8]) -> Option<SocketAddr> {
    let port = u16::from_be_bytes(*source.get(2..)?.first_chunk()?);
    let ip = match address_family(source)? {
        IPV4 if source.len() >= 16 => Ipv4Addr::from(*source[4..].first_chunk::<4>()?).into(),
        IPV6 if source.len() >= 24 => {
            IpAddr::from(*source[8..].first_chunk::<16>()?).to_canonical()
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_survive_the_round_trip() {
        let mut data = [0xff; MAX_ADDRESS];
        let v4: SocketAddr = "10.0.2.3:53".parse().unwrap();
        assert_eq!(write_address(v4, false, &mut data), 16);
        assert_eq!(data[..8], [2, 0, 0, 53, 10, 0, 2, 3]);
        assert_eq!(read_address(&data[..16]), Some(v4));
        assert_eq!(read_address(&data[..15]), None);

        assert_eq!(write_address(v4, true, &mut data), 28);
        assert_eq!(data[18..24], [0xff, 0xff, 10, 0, 2, 3]);
        assert_eq!(read_address(&data), Some(v4));

        let v6: SocketAddr = "[2001:db8::1]:8080".parse().unwrap();
        write_address(v6, true, &mut data);
        assert_eq!(read_address(&data), Some(v6));
        assert_eq!(read_address(&data[..23]), None);

        let any: SocketAddr = "0.0.0.0:0".parse().unwrap();
        write_address(any, true, &mut data);
        assert_eq!(read_address(&data), Some("[::]:0".parse().unwrap()));
        data[0] = 1;
        assert_eq!(read_address(&data), None);
        assert_eq!((read_address(&[]), address_family(&[1])), (None, None));
    }
}
