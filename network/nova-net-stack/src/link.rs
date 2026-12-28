use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use nova_ethernet::MAX_PACKET;
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;
use smoltcp::wire::{
    ArpOperation, ArpPacket, ArpRepr, EthernetAddress, EthernetFrame, EthernetProtocol, Ipv4Packet,
    Ipv6Packet,
};

use crate::tunnel::Gate;

/// Pacchetti diretti a questo stesso computer in attesa di essere elaborati.
const MAX_OWN: usize = 64;

/// Scheda di rete.
pub trait Link {
    /// Vero se si può inviare un pacchetto.
    fn has_room(&self) -> bool;
    /// Invia un pacchetto, dopo che [`Self::has_room`] ha restituito `true`. Può andare perso.
    fn send(&mut self, packet: &[u8]);
    /// Riceve un pacchetto, se c'è, e ne restituisce la lunghezza.
    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize>;
}

/// Spazio per il pacchetto in arrivo e per quello in partenza.
pub(crate) struct Buffers {
    incoming: [u8; MAX_PACKET],
    outgoing: [u8; MAX_PACKET],
    /// Pacchetti diretti a questo stesso computer, che non passano dalla scheda.
    own: VecDeque<Vec<u8>>,
    /// VPN in uso.
    pub(crate) gate: Option<Gate>,
    /// Router IPv4 e indirizzo della sua scheda, appreso dalle sue risposte.
    pub(crate) router: (Option<Ipv4Addr>, Option<EthernetAddress>),
}

impl Buffers {
    pub(crate) const EMPTY: Self = Self {
        incoming: [0; MAX_PACKET],
        outgoing: [0; MAX_PACKET],
        own: VecDeque::new(),
        gate: None,
        router: (None, None),
    };

    /// Vero se ci sono già pacchetti da elaborare.
    pub(crate) fn has_incoming(&self) -> bool {
        !self.own.is_empty() || self.gate.as_ref().is_some_and(Gate::has_incoming)
    }

    pub(crate) fn forget_own(&mut self) {
        self.own.clear();
    }
}

/// Unisce scheda e spazio nel modo previsto da `smoltcp`.
pub(crate) struct Adapter<'a, L> {
    pub(crate) link: &'a mut L,
    pub(crate) buffers: &'a mut Buffers,
    /// Indirizzo della scheda.
    pub(crate) address: EthernetAddress,
}

pub(crate) struct Incoming<'a>(&'a [u8]);

impl RxToken for Incoming<'_> {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, action: F) -> R {
        action(self.0)
    }
}

pub(crate) struct Outgoing<'a, L> {
    link: &'a mut L,
    buffer: &'a mut [u8; MAX_PACKET],
    own: &'a mut VecDeque<Vec<u8>>,
    gate: Option<&'a mut Gate>,
    address: EthernetAddress,
}

impl<L: Link> TxToken for Outgoing<'_, L> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, length: usize, action: F) -> R {
        // `smoltcp` rispetta il limite dichiarato in `capabilities`.
        let packet = &mut self.buffer[..length];
        let result = action(packet);
        if EthernetFrame::new_unchecked(&*packet).dst_addr() == self.address {
            self.own.push_back(packet.to_vec());
        } else if self.gate.is_none_or(|gate| gate.send(packet)) {
            self.link.send(packet);
        }
        result
    }
}

impl<L: Link> Device for Adapter<'_, L> {
    type RxToken<'b>
        = Incoming<'b>
    where
        Self: 'b;
    type TxToken<'b>
        = Outgoing<'b, L>
    where
        Self: 'b;

    fn receive(&mut self, _: Instant) -> Option<(Incoming<'_>, Outgoing<'_, L>)> {
        // Un pacchetto ricevuto può richiedere una risposta immediata: senza posto si aspetta.
        if !self.link.has_room() {
            return None;
        }
        let Buffers {
            incoming,
            outgoing,
            own,
            gate,
            router,
        } = self.buffers;
        let length = if let Some(packet) = own.pop_front() {
            incoming[..packet.len()].copy_from_slice(&packet);
            packet.len()
        } else if let Some(packet) = gate.as_mut().and_then(Gate::next_incoming) {
            incoming[..packet.len()].copy_from_slice(&packet);
            packet.len()
        } else {
            loop {
                let length = self.link.receive(incoming)?;
                let packet = &incoming[..length];
                if let (Some(address), known) = router
                    && let Some(owner) = owner(packet, *address)
                {
                    *known = Some(owner);
                }
                let is_accepted = gate.as_ref().is_none_or(|gate| gate.accepts(packet));
                if is_accepted && !claims_to_be_local(packet) {
                    break length;
                }
            }
        };
        let outgoing = Outgoing {
            link: self.link,
            buffer: outgoing,
            own,
            gate: gate.as_mut(),
            address: self.address,
        };
        Some((Incoming(&incoming[..length]), outgoing))
    }

    fn transmit(&mut self, _: Instant) -> Option<Outgoing<'_, L>> {
        let has_room = self.link.has_room() && self.buffers.own.len() < MAX_OWN;
        has_room.then_some(Outgoing {
            link: self.link,
            buffer: &mut self.buffers.outgoing,
            own: &mut self.buffers.own,
            gate: self.buffers.gate.as_mut(),
            address: self.address,
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = MAX_PACKET;
        capabilities
    }
}

/// Domanda, per tutta la rete locale, su chi usa un indirizzo.
pub(crate) fn ask_owner(target: Ipv4Addr, own: EthernetAddress, address: Ipv4Addr) -> Vec<u8> {
    let question = ArpRepr::EthernetIpv4 {
        operation: ArpOperation::Request,
        source_hardware_addr: own,
        source_protocol_addr: address,
        target_hardware_addr: EthernetAddress([0; 6]),
        target_protocol_addr: target,
    };
    let length = EthernetFrame::<&[u8]>::buffer_len(question.buffer_len());
    let mut frame = EthernetFrame::new_unchecked(vec![0; length]);
    frame.set_src_addr(own);
    frame.set_dst_addr(EthernetAddress::BROADCAST);
    frame.set_ethertype(EthernetProtocol::Arp);
    question.emit(&mut ArpPacket::new_unchecked(frame.payload_mut()));
    frame.into_inner()
}

/// Scheda che dichiara di usare un indirizzo, se il pacchetto lo dice.
fn owner(packet: &[u8], address: Ipv4Addr) -> Option<EthernetAddress> {
    let frame = EthernetFrame::new_checked(packet).ok()?;
    if frame.ethertype() != EthernetProtocol::Arp {
        return None;
    }
    let packet = ArpPacket::new_checked(frame.payload()).ok()?;
    let ArpRepr::EthernetIpv4 {
        source_hardware_addr,
        source_protocol_addr,
        ..
    } = ArpRepr::parse(&packet).ok()?
    else {
        return None;
    };
    let is_valid = source_protocol_addr == address && source_hardware_addr.is_unicast();
    is_valid.then_some(source_hardware_addr)
}

/// Vero se un pacchetto arrivato dalla rete usa gli indirizzi riservati a chi è su questo computer.
fn claims_to_be_local(packet: &[u8]) -> bool {
    let Ok(frame) = EthernetFrame::new_checked(packet) else {
        return false;
    };
    match frame.ethertype() {
        EthernetProtocol::Ipv4 => Ipv4Packet::new_checked(frame.payload())
            .is_ok_and(|packet| packet.src_addr().is_loopback() || packet.dst_addr().is_loopback()),
        EthernetProtocol::Ipv6 => Ipv6Packet::new_checked(frame.payload())
            .is_ok_and(|packet| packet.src_addr().is_loopback() || packet.dst_addr().is_loopback()),
        _ => false,
    }
}
