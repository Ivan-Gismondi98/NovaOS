use alloc::vec::Vec;

use super::packet::{IpPayload, Packet};
use crate::wire::{EthernetAddress, Icmpv6Repr, IpAddress, IpCidr, IpEndpoint};

/// Networks reached through a tunnel, instead of the Ethernet link.
///
/// The interface does not encapsulate packets: frames for these networks have
/// [`TUNNEL_HARDWARE_ADDRESS`] as destination, and the device must handle them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    /// Networks reached through the tunnel.
    pub networks: Vec<IpCidr>,
    /// Addresses of this host inside the tunnel.
    pub addresses: Vec<IpAddress>,
    /// Maximum size of the IP packets inside the tunnel.
    pub mtu: usize,
    /// Local UDP port of the encapsulated traffic, which uses the Ethernet link.
    pub port: u16,
    /// Destination of the encapsulated traffic.
    pub server: IpEndpoint,
}

/// Destination address of the frames for a [`Tunnel`], never assigned to a card.
pub const TUNNEL_HARDWARE_ADDRESS: EthernetAddress = EthernetAddress([0x02, 0, 0, 0, 0, 0]);

impl Tunnel {
    /// Whether an address is reached through the tunnel.
    pub fn contains(&self, addr: &IpAddress) -> bool {
        let is_nearby = match addr {
            IpAddress::Ipv4(addr) => addr.is_loopback() || addr.is_multicast(),
            IpAddress::Ipv6(addr) => {
                addr.is_loopback() || addr.is_multicast() || addr.is_unicast_link_local()
            }
        };
        !is_nearby && self.networks.iter().any(|cidr| cidr.contains_addr(addr))
    }

    /// Address of this host for the packets to `addr`, if any has the same version.
    pub fn source_address(&self, addr: &IpAddress) -> Option<IpAddress> {
        let mut addresses = self.addresses.iter().copied();
        addresses.find(|own| own.version() == addr.version())
    }

    /// Whether a packet needs the Ethernet link even if its destination is in the tunnel.
    pub(crate) fn needs_link(&self, packet: &Packet) -> bool {
        match packet.payload() {
            #[cfg(feature = "socket-dhcpv4")]
            IpPayload::Dhcpv4(..) => true,
            IpPayload::Icmpv6(Icmpv6Repr::Ndisc(_)) => true,
            IpPayload::Udp(repr, _) => {
                let addr = packet.ip_repr().dst_addr();
                repr.src_port == self.port && IpEndpoint::new(addr, repr.dst_port) == self.server
            }
            _ => false,
        }
    }
}
