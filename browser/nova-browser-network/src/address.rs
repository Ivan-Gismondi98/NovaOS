//! Indirizzi che una pagina può raggiungere.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Falso per questo computer, la rete di casa e gli indirizzi che non appartengono a Internet.
#[must_use]
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    let is_shared = a == 100 && b & 0xc0 == 64;
    let is_protocol = [a, b, c] == [192, 0, 0];
    let is_measured = a == 198 && b & 0xfe == 18;
    // Da 224 in su: gruppi, indirizzi riservati e tutti.
    !(a == 0
        || a >= 224
        || address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || is_shared
        || is_protocol
        || is_measured)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let parts = address.segments();
    let inner = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match parts {
        // Un indirizzo IPv4 tradotto dal gestore della rete.
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => inner(high, low),
        // Uno trasportato con 6to4.
        [0x2002, high, low, ..] => inner(high, low),
        // Teredo, che nasconde un altro indirizzo.
        [0x2001, 0, ..] => false,
        // Internet usa solo questi: restano fuori quelli locali, i gruppi e gli IPv4 scritti come IPv6.
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_internet_is_reachable() {
        for address in [
            "1.1.1.1",
            "198.51.100.1",
            "172.15.0.1",
            "172.32.0.1",
            "100.63.0.1",
            "100.128.0.1",
            "192.0.2.1",
            "2606:4700::1111",
            "2002:101:101::1",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
        for address in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.2.2",
            "127.0.0.1",
            "127.9.9.9",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "100.64.0.1",
            "192.0.0.1",
            "198.18.0.1",
            "224.0.0.251",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:192.168.1.1",
            "::ffff:1.1.1.1",
            "::7f00:1",
            "fe80::1",
            "fec0::1",
            "fd00::1",
            "ff02::fb",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2002:c0a8:101::1",
            "64:ff9b::c0a8:101",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
    }
}
