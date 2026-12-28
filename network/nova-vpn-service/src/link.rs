//! Collegamento in corso: trasferisce i pacchetti tra il servizio di rete e il server.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use nova_net_client::tunnel::{Lists, Start, TunnelPort};
use nova_net_client::{Error, Network, Port, Refusal};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_vpn_protocol::{Failure, Phase, State};
use nova_wireguard::{Configuration, NoRandomness, Packet, Tick, Tunnel};

/// Ogni quanto controllare chiavi e tentativi.
const TICK: Duration = Duration::from_millis(250);
/// Attesa di una risposta prima di dire che il server non risponde. Una richiesta persa si ripete ogni 5 secondi.
const SILENCE: Duration = Duration::from_secs(10);
/// Attesa prima di cercare di nuovo il servizio di rete, se si è interrotto.
const RETRY: Duration = Duration::from_secs(1);
/// Pacchetti trasferiti in un colpo solo: anche i controlli del gestore devono avere una risposta.
const BATCH: usize = 64;
/// Il pacchetto cifrato più grande che entra in uno della rete, con IPv4 e con IPv6.
const MAX_MTU: u16 = 1440;
const MAX_MTU_V6: u16 = 1420;

pub(crate) struct Link {
    tunnel: Tunnel,
    server: SocketAddr,
    is_exclusive: bool,
    /// Assenti mentre il servizio di rete riparte.
    ports: Option<Ports>,
    to_server: VecDeque<Packet>,
    to_computer: VecDeque<Packet>,
    /// Il server ha risposto almeno una volta.
    is_known: bool,
    waiting_since: Option<Duration>,
    /// Prossimo controllo, o prossimo tentativo di raggiungere il servizio di rete.
    next: Duration,
    has_more: bool,
}

struct Ports {
    encrypted: (Port, Channel),
    plain: (TunnelPort, Channel),
}

impl Link {
    /// Affida il traffico alla VPN e invia la prima richiesta al server, con un'ora che non precede `time`.
    pub(crate) fn start(
        network: &Network,
        configuration: &Configuration,
        server: SocketAddr,
        time: Duration,
    ) -> Result<Self, Failure> {
        let tunnel = Tunnel::new(configuration);
        let mut link = Self {
            tunnel: tunnel.map_err(|NoRandomness| Failure::Unavailable)?,
            server,
            is_exclusive: configuration.carries_everything(),
            ports: None,
            to_server: VecDeque::new(),
            to_computer: VecDeque::new(),
            is_known: false,
            waiting_since: None,
            next: nova_rt::now() + TICK,
            has_more: false,
        };
        link.tunnel.advance_time(time);
        link.ports = Some(link.open(network, configuration)?);
        link.greet();
        Ok(link)
    }

    fn open(&self, network: &Network, configuration: &Configuration) -> Result<Ports, Failure> {
        let local = SocketAddr::new(
            Ipv6Addr::UNSPECIFIED.into(),
            configuration.listen_port.unwrap_or(0),
        );
        let encrypted = network.bind(local).map_err(|error| match error {
            Error::Refused(Refusal::InUse) => Failure::Port,
            _ => Failure::Unavailable,
        })?;
        let single = |address: &IpAddr| (*address, 0);
        let networks = configuration.peer.allowed.as_slice().iter();
        let own = configuration.addresses.iter();
        let own: Vec<_> = own.map(|own| single(&own.address())).collect();
        let networks: Vec<_> = networks
            .map(|network| (network.address(), network.prefix()))
            .collect();
        let name_servers: Vec<_> = configuration.dns.iter().map(single).collect();
        let lists = Lists {
            addresses: &own,
            networks: &networks,
            name_servers: &name_servers,
        };
        let max = if self.server.is_ipv4() {
            MAX_MTU
        } else {
            MAX_MTU_V6
        };
        let start = Start {
            server: self.server,
            port: encrypted.0.number(),
            mtu: self.tunnel.mtu().min(max),
            is_exclusive: self.is_exclusive,
        };
        let plain = network
            .start_tunnel(&lists, start)
            .map_err(|error| match error {
                Error::Refused(Refusal::Address | Refusal::Request) => Failure::Configuration,
                _ => Failure::Unavailable,
            })?;
        Ok(Ports { encrypted, plain })
    }

    /// Inizia lo scambio delle chiavi, da capo.
    pub(crate) fn greet(&mut self) {
        self.to_server.clear();
        self.to_server.extend(self.tunnel.connect());
        self.has_more = true;
    }

    /// L'ora che accompagna la prossima richiesta.
    pub(crate) fn time(&self) -> Duration {
        self.tunnel.time()
    }

    /// Il server ha risposto almeno una volta.
    pub(crate) fn is_known(&self) -> bool {
        self.is_known
    }

    pub(crate) fn state(&self, now: Duration) -> State {
        let is_late = self
            .waiting_since
            .is_some_and(|since| now >= since + SILENCE);
        let status = self.tunnel.status();
        State {
            phase: match self.is_known {
                false => Phase::Connecting,
                true if is_late || self.ports.is_none() => Phase::Silent,
                true => Phase::Connected,
            },
            active: None,
            failure: None,
            is_exclusive: self.is_exclusive,
            sent: status.sent as u64,
            received: status.received as u64,
            last_handshake: status.last_handshake,
        }
    }

    pub(crate) fn channels(&self) -> impl Iterator<Item = &Handle> {
        let ports = self.ports.iter();
        ports.flat_map(|ports| [&ports.encrypted.1.0, &ports.plain.1.0])
    }

    pub(crate) fn timeout(&self, now: Duration) -> Duration {
        if self.has_more {
            Duration::ZERO
        } else {
            self.next.saturating_sub(now)
        }
    }

    /// Vero se il servizio di rete si è interrotto ed è il momento di cercarlo: segue [`Self::restore`].
    pub(crate) fn needs_network(&self, now: Duration) -> bool {
        self.ports.is_none() && now >= self.next
    }

    /// Riprende il collegamento con un servizio di rete appena ripartito, che intanto tiene fermo il traffico.
    pub(crate) fn restore(&mut self, network: Option<&Network>, configuration: &Configuration) {
        self.next = nova_rt::now() + RETRY;
        self.ports = network.and_then(|network| self.open(network, configuration).ok());
        if self.ports.is_some() {
            self.greet();
        }
    }

    /// Trasferisce ciò che è pronto. Falso se il servizio di rete si è interrotto.
    pub(crate) fn work(&mut self, now: Duration) -> bool {
        if self.ports.is_none() {
            return true;
        }
        if now >= self.next {
            self.next = now + TICK;
            match self.tunnel.tick() {
                Tick::Nothing => {}
                Tick::Send(message) => self.to_server.push_back(message),
                // Chi ha chiesto il collegamento lo vuole ancora: si ricomincia finché non si scollega.
                Tick::Unreachable => self.greet(),
            }
        }
        let result = self.transfer();
        let status = self.tunnel.status();
        if status.waiting {
            self.waiting_since.get_or_insert(now);
        } else {
            self.waiting_since = None;
        }
        self.is_known |= status.last_handshake.is_some();
        if result.is_err() {
            self.ports = None;
            self.has_more = false;
            self.next = now;
        }
        result.is_ok()
    }

    fn transfer(&mut self) -> Result<(), Error> {
        let Some(Ports { encrypted, plain }) = &mut self.ports else {
            return Ok(());
        };
        // Prima di leggere: una novità che arriva dopo sveglierà di nuovo.
        for channel in [&encrypted.1, &plain.1] {
            loop {
                match channel.receive(&mut [], Some(Duration::ZERO)) {
                    Ok(_) => {}
                    Err(CallError::TimedOut) => break,
                    Err(_) => return Err(Error::Unavailable),
                }
            }
        }
        let (encrypted, plain) = (&mut encrypted.0, &mut plain.0);
        let mut buffer = [0; TunnelPort::MAX_PACKET];
        self.has_more = false;
        for _ in 0..BATCH {
            let mut is_idle = true;
            while let Some(message) = self.to_server.front() {
                match encrypted.send(message, self.server) {
                    Ok(None) => break,
                    Err(Error::Unavailable | Error::Closed) => return Err(Error::Unavailable),
                    // Senza rete il messaggio si perde, e la libreria lo ripete quando serve.
                    Ok(Some(())) | Err(_) => drop(self.to_server.pop_front()),
                }
            }
            while let Some(packet) = self.to_computer.front() {
                match plain.deliver(packet) {
                    Ok(false) => break,
                    Err(Error::Unavailable | Error::Closed) => return Err(Error::Unavailable),
                    Ok(true) | Err(_) => drop(self.to_computer.pop_front()),
                }
            }
            if self.to_computer.is_empty()
                && let Some((length, source)) = encrypted.receive(&mut buffer)?
            {
                is_idle = false;
                let message = Packet::copy_from(&buffer[..length]);
                let received = self.tunnel.receive(source, message);
                self.to_server.extend(received.send);
                self.to_computer.extend(received.packet);
            }
            if self.to_server.is_empty()
                && let Some(length) = plain.next(&mut buffer)?
            {
                is_idle = false;
                // Un pacchetto che non può passare si perde, come lungo ogni strada.
                let message = self.tunnel.send(Packet::copy_from(&buffer[..length]));
                self.to_server.extend(message.ok().flatten());
            }
            if is_idle {
                return Ok(());
            }
        }
        self.has_more = true;
        Ok(())
    }
}
