use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::mem;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::time::Duration;

use nova_ethernet::Address;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::iface::{PollIngressSingleResult, PollResult};
use smoltcp::socket::tcp::{self, CongestionControl, State};
use smoltcp::socket::{dhcpv4, dns, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    DnsQueryType, EthernetAddress, IpAddress, IpCidr, IpEndpoint, IpListenEndpoint, Ipv4Cidr,
    Ipv6Cidr,
};

use crate::Link;
use crate::link::{Adapter, Buffers, ask_owner};
use crate::pace::{MOST, Pace, START};
use crate::tunnel::{Gate, Tunnel};

/// Byte e messaggi in attesa per direzione, per ogni porta UDP.
const UDP_BUFFER: usize = 16 * 1024;
const UDP_MESSAGES: usize = 16;
/// Tempo dopo il quale una connessione che non riceve risposte si considera persa.
const SILENCE: smoltcp::time::Duration = smoltcp::time::Duration::from_secs(60);
/// Tempo concesso a una connessione restituita per concludersi.
const CLOSING: Duration = Duration::from_secs(60);
/// Pacchetti ricevuti a ogni chiamata: un traffico continuo non deve impedire il resto del lavoro.
const BATCH: usize = 64;
/// Porte locali scelte dal sistema, come consigliato dalla IANA.
const FIRST_LOCAL_PORT: u16 = 49152;
/// Tempo concesso a un computer della rete locale per farsi trovare, prima di scartare i messaggi UDP che gli
/// sono diretti: nel frattempo gli altri messaggi della stessa porta attendono. Le ricerche partono
/// ogni secondo: ce ne stanno due, e alla terza la porta è già libera.
const SEARCH: Duration = Duration::from_millis(1900);
/// Tempo concesso alla rete per confermare gli indirizzi dopo aver ricollegato il cavo.
const CONFIRMATION: Duration = Duration::from_secs(20);
/// Attesa prima di chiedere di nuovo l'indirizzo della scheda del router: raddoppia ogni volta.
const FIRST_QUESTION: Duration = Duration::from_secs(1);
const LAST_QUESTION: Duration = Duration::from_secs(64);
/// Porta usata per ottenere l'indirizzo.
const DHCP_PORT: u16 = 68;
/// Connessioni in attesa di essere accettate, per ogni porta in ascolto.
const BACKLOG: usize = 4;
/// Indirizzo con cui il computer chiama sé stesso. Per IPv6 `smoltcp` lo prevede già.
const OWN: IpCidr = IpCidr::Ipv4(Ipv4Cidr::new(Ipv4Addr::LOCALHOST, 8));
/// Elementi totali, compresi quelli in chiusura.
const MAX_SOCKETS: usize = 128;
/// Nomi in corso di traduzione.
const MAX_QUERIES: usize = 16;
/// Servizi dei nomi, quanti ne prevede `smoltcp` con le funzioni scelte in `Cargo.toml`.
const MAX_NAME_SERVERS: usize = 4;
/// Ogni nome ha indirizzi di due tipi, chiesti insieme. Arrivati i primi, gli altri si attendono solo fino
/// a questo tempo dall'inizio: alcuni traduttori non rispondono mai. È poco meno di un secondo, quando
/// le domande senza risposta si ripetono.
const OTHER_ANSWER: Duration = Duration::from_millis(900);
/// Elementi sempre presenti: DHCP e DNS.
#[cfg(test)]
const FIXED: usize = 2;

/// Indirizzo IPv4 assegnato dalla rete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub address: Ipv4Addr,
    /// Bit dell'indirizzo che indicano la rete locale.
    pub prefix: u8,
    pub router: Option<Ipv4Addr>,
    /// Servizi che traducono i nomi in indirizzi.
    pub name_servers: [Option<Ipv4Addr>; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// La rete non ha ancora assegnato un indirizzo dello stesso tipo, IPv4 o IPv6.
    NoAddress,
    /// Indirizzo o porta non utilizzabili.
    Address,
    /// La porta locale è già in uso.
    InUse,
    /// Troppe connessioni aperte.
    Full,
    /// La connessione è chiusa in quella direzione.
    Closed,
    /// L'altra parte ha concluso l'invio.
    Ended,
    /// Messaggio o nome troppo lungo, oppure nome vuoto o con parti vuote.
    Length,
    /// Il nome non esiste, oppure nessun servizio lo ha tradotto.
    NotFound,
}

/// Connessione TCP. Va restituita con [`Stack::close`] o [`Stack::abort`].
#[derive(Debug)]
pub struct Connection {
    handle: SocketHandle,
    /// In arrivo e in uscita.
    paces: [Cell<Pace>; 2],
}

impl Connection {
    fn new(handle: SocketHandle) -> Self {
        Self {
            handle,
            paces: Default::default(),
        }
    }
}

/// Porta TCP in ascolto. Va restituita con [`Stack::stop`].
#[derive(Debug)]
pub struct Listener {
    local: SocketAddr,
    waiting: Vec<SocketHandle>,
}

/// Porta UDP. Va restituita con [`Stack::unbind`].
#[derive(Debug)]
pub struct Port {
    handle: SocketHandle,
    local: IpAddr,
}

/// Nome in corso di traduzione. Va restituito con [`Stack::answer`] o [`Stack::cancel`].
pub struct Query {
    /// Domande in corso: prima gli indirizzi IPv4, poi quelli IPv6.
    pending: [Option<dns::QueryHandle>; 2],
    found: [Vec<IpAddr>; 2],
    start: Duration,
}

pub struct Stack {
    /// Occupa alcuni KiB, che passando da una funzione all'altra peserebbero sullo stack.
    interface: Box<Interface>,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    queries: usize,
    /// Servizi dei nomi in uso, sia IPv4 sia IPv6.
    name_servers: Vec<IpAddress>,
    configuration: Option<Configuration>,
    /// Dopo [`Self::restart`], quando rinunciare alla configurazione precedente se nessuno la conferma.
    unconfirmed: Option<Duration>,
    /// Quando chiedere di nuovo l'indirizzo della scheda del router, e dopo quanto la volta successiva.
    next_question: (Duration, Duration),
    /// Connessioni già restituite, che devono finire di inviare i dati, e quando interromperle.
    closing: Vec<(SocketHandle, Duration)>,
    /// Porte UDP i cui messaggi non partono perché il destinatario non si trova, e da quando.
    stuck: Vec<(SocketHandle, IpAddress, Duration)>,
    /// Ora dell'ultima chiamata a [`Self::poll`].
    now: Duration,
    /// Porte TCP in ascolto.
    listening: Vec<u16>,
    buffers: Box<Buffers>,
    /// Byte che tutte le connessioni insieme possono occupare in più: vedere [`Self::share`].
    shared: usize,
    /// Indirizzo della scheda.
    address: EthernetAddress,
    next_port: u16,
}

fn instant(now: Duration) -> Instant {
    Instant::from_micros(i64::try_from(now.as_micros()).unwrap_or(i64::MAX))
}

impl Stack {
    /// `seed` e `identifier` sono byte casuali, diversi a ogni avvio. Chi conosce il primo può prevedere i
    /// numeri che proteggono connessioni e traduzioni dei nomi. Il secondo è pubblico: diventa parte degli
    /// indirizzi IPv6.
    ///
    /// # Panics
    ///
    /// Se l'indirizzo non è quello di una sola scheda.
    pub fn new(
        address: Address,
        seed: [u8; 32],
        identifier: [u8; 8],
        now: Duration,
        link: &mut impl Link,
    ) -> Self {
        assert!(address.is_unicast(), "indirizzo della scheda non valido");
        let mut config = Config::new(EthernetAddress(address.0).into());
        config.random_seed = seed;
        // Una parte dell'indirizzo IPv6 la sceglie il computer. Se fosse quella della scheda, come in
        // passato, permetterebbe di riconoscerlo su ogni rete.
        config.slaac = true;
        config.slaac_identifier = Some(identifier);
        let mut buffers = Box::new(Buffers::EMPTY);
        let mut adapter = Adapter {
            link,
            buffers: &mut buffers,
            address: EthernetAddress(address.0),
        };
        let mut interface = Box::new(Interface::new(config, &mut adapter, instant(now)));
        // Serve a parlare con i router, e resta per sempre.
        let mut local = [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        local[8..].copy_from_slice(&identifier);
        interface.update_ip_addrs(|addresses| {
            // L'elenco è vuoto.
            let _ = addresses.push(IpCidr::Ipv6(Ipv6Cidr::new(local.into(), 64)));
            let _ = addresses.push(OWN);
        });
        let mut sockets = SocketSet::new(Vec::new());
        let dhcp = sockets.add(dhcpv4::Socket::new());
        let dns = sockets.add(dns::Socket::new(&[], Vec::new()));
        Self {
            interface,
            sockets,
            dhcp,
            dns,
            queries: 0,
            name_servers: Vec::new(),
            configuration: None,
            unconfirmed: None,
            next_question: (Duration::ZERO, FIRST_QUESTION),
            closing: Vec::new(),
            stuck: Vec::new(),
            now,
            listening: Vec::new(),
            buffers,
            shared: 0,
            address: EthernetAddress(address.0),
            next_port: FIRST_LOCAL_PORT
                + u16::from_le_bytes([seed[0], seed[1]]) % (u16::MAX - FIRST_LOCAL_PORT),
        }
    }

    /// Dà `bytes` di memoria alle connessioni che ne hanno bisogno: con un computer lontano 32 KiB per direzione le
    /// rendono lente. Senza, restano tutte così. Mentre una cresce ne serve per un momento un altro MiB.
    pub fn share(&mut self, bytes: usize) {
        self.shared = bytes;
    }

    /// Riceve, elabora e invia ciò che è pronto. `now` non torna mai indietro. Vero se è arrivato qualcosa,
    /// e quindi connessioni e porte possono avere novità.
    pub fn poll(&mut self, now: Duration, link: &mut impl Link) -> bool {
        self.now = now;
        self.end_abandoned();
        self.discard_stuck();
        let now = instant(now);
        let mut adapter = Adapter {
            link,
            buffers: &mut self.buffers,
            address: self.address,
        };
        self.interface.poll_maintenance(now);
        let mut has_received = false;
        for _ in 0..BATCH {
            let result = self
                .interface
                .poll_ingress_single(now, &mut adapter, &mut self.sockets);
            if matches!(result, PollIngressSingleResult::None) {
                break;
            }
            has_received = true;
        }
        for _ in 0..BATCH {
            let result = self
                .interface
                .poll_egress(now, &mut adapter, &mut self.sockets);
            if matches!(result, PollResult::None) {
                break;
            }
        }
        self.find_stuck(link.has_room());
        self.update_configuration();
        self.find_router(link);
        self.update_name_servers();
        let sockets = &mut self.sockets;
        self.closing.retain(|(handle, _)| {
            let open = sockets.get::<tcp::Socket<'_>>(*handle).is_open();
            if !open {
                sockets.remove(*handle);
            }
            open
        });
        has_received
    }

    /// Nessuno legge più dalle connessioni restituite: i dati in arrivo si scartano, così l'altra parte
    /// può concludere. Se non lo fa in tempo si interrompono.
    fn end_abandoned(&mut self) {
        for (handle, end) in &self.closing {
            let socket = self.sockets.get_mut::<tcp::Socket<'_>>(*handle);
            if self.now >= *end {
                socket.abort();
                continue;
            }
            while socket
                .recv(|data| (data.len(), data.len()))
                .is_ok_and(|count| count > 0)
            {}
        }
    }

    /// Se la scheda ha posto, i messaggi rimasti attendono solo di trovare il destinatario.
    fn find_stuck(&mut self, has_room: bool) {
        let old = mem::take(&mut self.stuck);
        if !has_room {
            return;
        }
        for (handle, socket) in self.sockets.iter_mut() {
            let smoltcp::socket::Socket::Udp(socket) = socket else {
                continue;
            };
            if let Some(remote) = socket.next_destination() {
                let mut same = old.iter();
                let same = same.find(|(old, address, _)| (*old, *address) == (handle, remote.addr));
                let since = same.map_or(self.now, |(_, _, since)| *since);
                self.stuck.push((handle, remote.addr, since));
            }
        }
    }

    fn discard_stuck(&mut self) {
        for (handle, address, since) in &self.stuck {
            if self.now.saturating_sub(*since) < SEARCH {
                continue;
            }
            let socket = self.sockets.get_mut::<udp::Socket<'_>>(*handle);
            while socket
                .next_destination()
                .is_some_and(|remote| remote.addr == *address)
            {
                socket.discard_next();
            }
        }
    }

    /// Tempo massimo prima della prossima chiamata a [`Self::poll`], se nel frattempo non succede
    /// altro. Se la scheda non ha posto bisogna solo aspettare che si liberi.
    pub fn next_poll(&mut self, now: Duration, link: &impl Link) -> Option<Duration> {
        if !link.has_room() {
            return None;
        }
        if self.buffers.has_incoming() {
            return Some(Duration::ZERO);
        }
        let delay = self.interface.poll_delay(instant(now), &self.sockets);
        let end = self.closing.iter().map(|(_, end)| end.saturating_sub(now));
        let unconfirmed = self.unconfirmed.map(|end| end.saturating_sub(now));
        let question = self.wanted_router().is_some();
        let question = question.then(|| self.next_question.0.saturating_sub(now));
        end.chain(delay.map(Duration::from))
            .chain(unconfirmed)
            .chain(question)
            .min()
    }

    /// Indirizzi IPv6 con cui raggiungere altre reti. Li compongono i router, che ne indicano una parte, e il
    /// computer.
    pub fn addresses_v6(&self) -> impl Iterator<Item = Ipv6Addr> {
        let addresses = self.interface.ip_addrs().iter();
        addresses.filter_map(|address| match address {
            IpCidr::Ipv6(address) => {
                Some(address.address()).filter(|address| !address.is_unicast_link_local())
            }
            IpCidr::Ipv4(_) => None,
        })
    }

    /// Vero se si può comunicare con indirizzi di quel tipo.
    #[must_use]
    pub fn can_reach(&self, remote: IpAddr) -> bool {
        let gate = self.buffers.gate.as_ref();
        self.is_own(remote)
            || gate
                .and_then(|gate| gate.can_reach(remote))
                .unwrap_or_else(|| self.can_reach_on_link(remote))
    }

    /// Come [`Self::can_reach`], senza passare dalla VPN.
    fn can_reach_on_link(&self, remote: IpAddr) -> bool {
        match remote {
            IpAddr::V4(_) => self.configuration.is_some(),
            IpAddr::V6(_) => self.addresses_v6().next().is_some(),
        }
    }

    /// Tipi di indirizzi con cui si può comunicare: IPv4 e IPv6.
    #[must_use]
    pub fn reach(&self) -> [bool; 2] {
        let has_v6 = self.addresses_v6().next().is_some();
        let link = [self.configuration.is_some(), has_v6];
        let gate = self.buffers.gate.as_ref();
        gate.map_or(link, |gate| gate.reach(link))
    }

    /// Usa una VPN, o smette con `None`. Le connessioni che non possono proseguire sul nuovo percorso si
    /// interrompono. Finché la VPN è in uso ciò che le è destinato non passa mai altrove, anche se nessuno lo
    /// cifra.
    ///
    /// Se la configurazione non è utilizzabile tutto resta com'era.
    pub fn set_tunnel(&mut self, tunnel: Option<&Tunnel>) -> Result<(), Refusal> {
        let gate = tunnel
            .map(|tunnel| Gate::new(tunnel).ok_or(Refusal::Address))
            .transpose()?;
        self.use_gate(gate);
        Ok(())
    }

    /// Ferma tutto il traffico con gli altri computer, come una VPN che nessuno cifra. Termina con
    /// [`Self::set_tunnel`].
    pub fn block(&mut self) {
        self.use_gate(Some(Gate::closed()));
    }

    fn use_gate(&mut self, gate: Option<Gate>) {
        self.interface
            .set_tunnel(gate.as_ref().map(|gate| gate.route().clone()));
        self.buffers.gate = gate;
        self.close_misplaced();
        self.update_name_servers();
    }

    /// Senza la VPN le connessioni che la usavano le interrompe `smoltcp`, perché manca il loro indirizzo.
    fn close_misplaced(&mut self) {
        let Some(gate) = &self.buffers.gate else {
            return;
        };
        let interface = &self.interface;
        let is_here = |address: IpAddr| address.is_loopback() || interface.has_ip_addr(address);
        for (_, socket) in self.sockets.iter_mut() {
            let smoltcp::socket::Socket::Tcp(socket) = socket else {
                continue;
            };
            let local = socket.local_endpoint().map(|local| local.addr.into());
            let remote = socket.remote_endpoint().map(|remote| remote.addr.into());
            if let (Some(local), Some(remote)) = (local, remote)
                && !is_here(remote)
                && !gate.keeps(local, remote)
            {
                socket.abort();
            }
        }
    }

    /// Prossimo pacchetto IP da cifrare e inviare al server della VPN.
    pub fn next_for_tunnel(&mut self) -> Option<Vec<u8>> {
        self.buffers.gate.as_mut()?.next_outgoing()
    }

    /// Vero se [`Self::next_for_tunnel`] ha un pacchetto.
    #[must_use]
    pub fn has_for_tunnel(&self) -> bool {
        self.buffers.gate.as_ref().is_some_and(Gate::has_outgoing)
    }

    /// Accoda un pacchetto IP arrivato dalla VPN, già decifrato. Si perde se non può venire da lì.
    pub fn receive_from_tunnel(&mut self, packet: &[u8]) {
        if let Some(gate) = &mut self.buffers.gate {
            gate.receive(packet, self.address);
        }
    }

    /// Vero se i messaggi per quell'indirizzo passano dalla VPN.
    #[must_use]
    pub fn uses_tunnel(&self, remote: IpAddr) -> bool {
        let gate = self.buffers.gate.as_ref();
        !self.is_own(remote) && gate.is_some_and(|gate| gate.contains(remote))
    }

    /// Vero se l'indirizzo appartiene, o può appartenere, a un dispositivo della rete locale: quella a cui il
    /// computer è collegato e le altre che non fanno parte di Internet. Il computer stesso è escluso.
    #[must_use]
    pub fn is_local(&self, remote: IpAddr) -> bool {
        // Alcune reti raggiungono così gli indirizzi IPv4.
        if let IpAddr::V6(address) = remote
            && let [0x64, 0xff9b, 0, 0, 0, 0, high, low] = address.segments()
        {
            let address = Ipv4Addr::from(u32::from(high) << 16 | u32::from(low));
            return self.is_local(address.into());
        }
        let address = IpAddress::from(remote);
        let mut own = self.interface.ip_addrs().iter();
        !self.is_own(remote) && (is_private(remote) || own.any(|own| own.contains_addr(&address)))
    }

    /// Vero se è un indirizzo di questo computer.
    #[must_use]
    pub fn is_own(&self, address: IpAddr) -> bool {
        address.is_loopback() || self.interface.has_ip_addr(address)
    }

    /// Configurazione IPv4.
    #[must_use]
    pub fn configuration(&self) -> Option<&Configuration> {
        self.configuration.as_ref()
    }

    /// Usa un'altra scheda, che ha questo indirizzo. Connessioni e porte restano aperte; segue [`Self::restart`].
    ///
    /// # Panics
    ///
    /// Se l'indirizzo non è quello di una sola scheda.
    pub fn set_card(&mut self, address: Address) {
        assert!(address.is_unicast(), "indirizzo della scheda non valido");
        self.address = EthernetAddress(address.0);
        self.interface.set_hardware_addr(self.address.into());
        // Quelli in attesa hanno l'indirizzo di prima. Come ogni pacchetto perso, chi deve li ripete.
        self.buffers.forget_own();
    }

    /// Il cavo è stato ricollegato, forse a un'altra rete: chiede di nuovo gli indirizzi. Se restano gli
    /// stessi le connessioni continuano; quelli che nessuno conferma valgono ancora per poco.
    pub fn restart(&mut self, now: Duration) {
        let end = now + CONFIRMATION;
        self.unconfirmed = self.configuration.map(|_| end);
        self.forget_router();
        self.sockets
            .get_mut::<dhcpv4::Socket<'_>>(self.dhcp)
            .reset();
        self.interface.restart_link(instant(end));
    }

    /// Da qui il computer si presenta come un altro: gli indirizzi ricevuti prima non valgono più, perché usandoli
    /// direbbe di essere lo stesso. Le connessioni si chiudono. Poi va chiamato [`Self::restart`].
    pub fn forget_network(&mut self, now: Duration) {
        self.configure(None);
        self.interface.restart_link(instant(now));
    }

    /// Indirizzo della scheda del router IPv4, che permette di riconoscere una rete già vista. `None` finché il
    /// router non risponde.
    #[must_use]
    pub fn router_address(&self) -> Option<Address> {
        self.buffers.router.1.map(|address| Address(address.0))
    }

    /// Router di cui manca l'indirizzo della scheda.
    fn wanted_router(&self) -> Option<Ipv4Addr> {
        self.buffers
            .router
            .0
            .filter(|_| self.buffers.router.1.is_none())
    }

    fn forget_router(&mut self) {
        let router = self.configuration.and_then(|current| current.router);
        self.buffers.router = (router, None);
        self.next_question = (self.now, FIRST_QUESTION);
    }

    /// Chiede l'indirizzo della scheda del router, sempre più di rado se non risponde. `smoltcp` lo farebbe solo
    /// per inviare qualcosa, e non lo comunica.
    fn find_router(&mut self, link: &mut impl Link) {
        let (time, delay) = self.next_question;
        if let (Some(router), Some(own)) = (self.wanted_router(), self.configuration)
            && self.now >= time
            && link.has_room()
        {
            link.send(&ask_owner(router, self.address, own.address));
            self.next_question = (self.now + delay, (delay * 2).min(LAST_QUESTION));
        }
    }

    fn update_configuration(&mut self) {
        let socket = self.sockets.get_mut::<dhcpv4::Socket<'_>>(self.dhcp);
        let is_late = self.unconfirmed.is_some_and(|end| self.now >= end);
        let configuration = match socket.poll() {
            None if is_late => None,
            None => return,
            // L'indirizzo precedente vale finché non ne arriva uno nuovo.
            Some(dhcpv4::Event::Deconfigured) if self.unconfirmed.is_some() && !is_late => return,
            Some(dhcpv4::Event::Deconfigured) => None,
            Some(dhcpv4::Event::Configured(config)) => {
                let servers = config.dns_servers.iter().copied();
                let mut servers = servers.filter(|server| is_other(*server));
                let network = config.address;
                Some(Configuration {
                    address: network.address(),
                    prefix: network.prefix_len(),
                    // `smoltcp` si interrompe se deve inviare a un router impossibile.
                    router: config
                        .router
                        .filter(|router| is_host(*router, network) && *router != network.address()),
                    name_servers: core::array::from_fn(|_| servers.next()),
                })
            }
        };
        // Una risposta può contenere qualsiasi valore.
        self.configure(
            configuration
                .filter(|new| is_host(new.address, Ipv4Cidr::new(new.address, new.prefix))),
        );
    }

    fn configure(&mut self, configuration: Option<Configuration>) {
        self.unconfirmed = None;
        if configuration == self.configuration {
            return;
        }
        self.configuration = configuration;
        self.forget_router();
        self.interface.update_ip_addrs(|addresses| {
            addresses.retain(|address| matches!(address, IpCidr::Ipv6(_)));
            if let Some(new) = configuration {
                let address = Ipv4Cidr::new(new.address, new.prefix);
                // Gli indirizzi IPv6 sono al massimo tre, e in tutto ne servono cinque.
                let _ = addresses.push(IpCidr::Ipv4(address));
            }
            // Per ultimo: verso gli altri computer si usa il primo.
            let _ = addresses.push(OWN);
        });
        let routes = self.interface.routes_mut();
        routes.remove_default_ipv4_route();
        if let Some(router) = configuration.and_then(|new| new.router) {
            // Il posto manca solo se nella rete ci sono otto router IPv6.
            let _ = routes.add_default_ipv4_route(router);
        }
    }

    #[cfg(test)]
    pub(crate) fn name_servers(&self) -> Vec<IpAddr> {
        let servers = self.name_servers.iter();
        servers.map(|server| IpAddr::from(*server)).collect()
    }

    /// Prima i servizi IPv4: quelli IPv6 servono soprattutto alle reti che hanno solo quelli.
    fn update_name_servers(&mut self) {
        let v4 = self.configuration.iter().flat_map(|new| new.name_servers);
        let v4 = v4.flatten().map(IpAddress::Ipv4);
        let gate = self.buffers.gate.as_ref();
        let is_blocked = |server: IpAddress| {
            gate.is_some_and(|gate| gate.can_reach(server.into()) == Some(false))
        };
        let v6 = self.interface.slaac_name_servers(instant(self.now));
        // Un router può indicare il proprio indirizzo sul cavo. Gli altri servono a poco senza un indirizzo
        // con cui raggiungerli, e il computer stesso non traduce nomi.
        let v6 = v6.filter(|server| {
            let own = self.interface.ip_addrs();
            let is_usable = server.is_unicast_link_local() || self.can_reach((*server).into());
            is_usable && own.iter().all(|own| own.address() != (*server).into())
        });
        let all = v4.chain(v6.map(IpAddress::Ipv6));
        let mut servers: Vec<_> = all.filter(|server| !is_blocked(*server)).collect();
        // Chi gestisce la rete non deve sapere quali nomi cerca chi usa una VPN.
        if let Some(gate) = gate
            && !gate.name_servers.is_empty()
        {
            servers.clone_from(&gate.name_servers);
        }
        servers.truncate(MAX_NAME_SERVERS);
        if servers == self.name_servers {
            return;
        }
        // Senza servizi le traduzioni in corso finiscono con un errore.
        self.sockets
            .get_mut::<dns::Socket<'_>>(self.dns)
            .update_servers(&servers);
        self.name_servers = servers;
    }

    #[cfg(test)]
    pub(crate) fn buffers_are_waiting(&self) -> bool {
        self.buffers.has_incoming()
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.sockets.iter().count() - FIXED
    }

    fn check_room(&self, count: usize) -> Result<(), Refusal> {
        if self.sockets.iter().count() + count > MAX_SOCKETS {
            Err(Refusal::Full)
        } else {
            Ok(())
        }
    }

    fn is_tcp_port_used(&self, port: u16) -> bool {
        let is_local = |socket: &tcp::Socket<'_>| {
            let local = socket.local_endpoint();
            local.is_some_and(|local| local.port == port)
        };
        self.listening.contains(&port)
            || self.sockets.iter().any(|(_, socket)| match socket {
                smoltcp::socket::Socket::Tcp(socket) => is_local(socket),
                _ => false,
            })
    }

    fn is_udp_port_used(&self, port: u16) -> bool {
        port == DHCP_PORT
            || self.sockets.iter().any(|(_, socket)| match socket {
                smoltcp::socket::Socket::Udp(socket) => socket.endpoint().port == port,
                _ => false,
            })
    }

    /// Sceglie una porta locale libera.
    fn choose_port(&mut self, is_used: fn(&Self, u16) -> bool) -> Result<u16, Refusal> {
        for _ in FIRST_LOCAL_PORT..=u16::MAX {
            let port = self.next_port;
            self.next_port = port.checked_add(1).unwrap_or(FIRST_LOCAL_PORT);
            if !is_used(self, port) {
                return Ok(port);
            }
        }
        Err(Refusal::Full)
    }

    /// Inizia a tradurre un nome in indirizzi. L'esito si chiede con [`Self::answer`].
    pub fn resolve(&mut self, name: &str) -> Result<Query, Refusal> {
        let [has_v4, has_v6] = self.reach();
        if !has_v4 && !has_v6 {
            return Err(Refusal::NoAddress);
        }
        if self.queries >= MAX_QUERIES {
            return Err(Refusal::Full);
        }
        let socket = self.sockets.get_mut::<dns::Socket<'_>>(self.dns);
        let context = self.interface.context();
        // Con uno spazio che cresce quando serve l'unico errore possibile riguarda il nome.
        let mut ask = |kind| {
            let query = socket.start_query(context, name, kind);
            query.map_err(|_| Refusal::Length)
        };
        let first = ask(DnsQueryType::A)?;
        let second = has_v6.then(|| ask(DnsQueryType::Aaaa)).transpose()?;
        self.queries += 1;
        Ok(Query {
            pending: [Some(first), second],
            found: [Vec::new(), Vec::new()],
            start: self.now,
        })
    }

    /// Esito di una traduzione, che termina la richiesta. Restituisce la richiesta stessa se bisogna
    /// ancora attendere. Gli indirizzi sono almeno uno, prima quelli del tipo più adatto a questa rete.
    pub fn answer(&mut self, mut query: Query) -> Result<Result<Vec<IpAddr>, Refusal>, Query> {
        let socket = self.sockets.get_mut::<dns::Socket<'_>>(self.dns);
        let is_late = self.now.saturating_sub(query.start) >= OTHER_ANSWER;
        for (pending, found) in query.pending.iter_mut().zip(&mut query.found) {
            let Some(handle) = *pending else {
                continue;
            };
            match socket.get_query_result(handle) {
                Err(dns::GetQueryResultError::Pending) => continue,
                Err(dns::GetQueryResultError::Failed) => {}
                // Chi gestisce un nome non deve poter indirizzare i programmi verso questo stesso computer.
                Ok(addresses) => {
                    let addresses = addresses.into_iter().map(IpAddr::from);
                    found.extend(addresses.filter(|address| !address.is_loopback()));
                }
            }
            *pending = None;
        }
        let is_found = query.found.iter().any(|found| !found.is_empty());
        if query.pending.iter().any(Option::is_some) && !(is_found && is_late) {
            return Err(query);
        }
        let [first, second] = mem::take(&mut query.found);
        self.cancel(query);
        if !is_found {
            return Ok(Err(Refusal::NotFound));
        }
        // Con IPv6 non si scoprono ancora i percorsi che accettano solo pacchetti più piccoli: se c'è, è
        // preferibile IPv4.
        let all = if self.reach()[0] {
            [first, second]
        } else {
            [second, first]
        };
        Ok(Ok(all.concat()))
    }

    pub fn cancel(&mut self, query: Query) {
        let socket = self.sockets.get_mut::<dns::Socket<'_>>(self.dns);
        for handle in query.pending.into_iter().flatten() {
            socket.cancel_query(handle);
        }
        self.queries -= 1;
    }

    /// Inizia una connessione. È pronta quando [`Self::state`] vale [`State::Established`].
    pub fn connect(&mut self, remote: SocketAddr) -> Result<Connection, Refusal> {
        if !is_computer(remote.ip()) || remote.port() == 0 {
            return Err(Refusal::Address);
        }
        if !self.can_reach(remote.ip()) {
            return Err(Refusal::NoAddress);
        }
        self.check_room(1)?;
        let port = self.choose_port(Self::is_tcp_port_used)?;
        let mut socket = new_tcp();
        socket
            .connect(self.interface.context(), IpEndpoint::from(remote), port)
            .map_err(|_| Refusal::Address)?;
        Ok(Connection::new(self.sockets.add(socket)))
    }

    /// Accetta connessioni alla porta indicata; con zero la sceglie il sistema. L'indirizzo dice soltanto da
    /// chi: `::` da tutti, gli altri da chi usa lo stesso tipo di indirizzi.
    pub fn listen(&mut self, local: SocketAddr) -> Result<Listener, Refusal> {
        let port = match local.port() {
            0 => self.choose_port(Self::is_tcp_port_used)?,
            port => port,
        };
        // Le connessioni precedenti, che possono restare per un po', non impediscono di ripartire.
        if self.listening.contains(&port) {
            return Err(Refusal::InUse);
        }
        self.check_room(BACKLOG)?;
        self.listening.push(port);
        let local = SocketAddr::new(local.ip(), port);
        let waiting = (0..BACKLOG).map(|_| self.add_listening(local)).collect();
        Ok(Listener { local, waiting })
    }

    fn add_listening(&mut self, local: SocketAddr) -> SocketHandle {
        let mut socket = new_tcp();
        // Riesce sempre: la porta non è zero e la connessione è nuova.
        let _ = socket.listen(endpoint(local));
        self.sockets.add(socket)
    }

    /// Numero di una porta in ascolto.
    #[must_use]
    pub fn listening_number(&self, listener: &Listener) -> u16 {
        listener.local.port()
    }

    /// Restituisce una connessione arrivata alla porta e il suo mittente, se c'è.
    pub fn accept(&mut self, listener: &mut Listener) -> Option<(Connection, SocketAddr)> {
        for index in 0..listener.waiting.len() {
            let handle = listener.waiting[index];
            let socket = self.sockets.get::<tcp::Socket<'_>>(handle);
            // Una connessione abbandonata prima di essere accettata lascia il posto a un'altra.
            if !socket.is_open() {
                self.sockets.remove(handle);
                listener.waiting[index] = self.add_listening(listener.local);
                continue;
            }
            if matches!(socket.state(), State::Listen | State::SynReceived) {
                continue;
            }
            let Some(remote) = socket.remote_endpoint().map(SocketAddr::from) else {
                continue;
            };
            // Senza posto per un'altra attesa la connessione rimane qui.
            self.check_room(1).ok()?;
            listener.waiting[index] = self.add_listening(listener.local);
            if is_accepted(listener.local.ip(), remote.ip()) {
                return Some((Connection::new(handle), remote));
            }
            self.abort(Connection::new(handle));
        }
        None
    }

    /// Smette di ascoltare e interrompe le connessioni non ancora accettate.
    pub fn stop(&mut self, listener: Listener) {
        self.listening.retain(|port| *port != listener.local.port());
        for handle in listener.waiting {
            self.abort(Connection::new(handle));
        }
    }

    #[must_use]
    pub fn state(&self, connection: &Connection) -> State {
        self.sockets
            .get::<tcp::Socket<'_>>(connection.handle)
            .state()
    }

    /// Indirizzo locale e remoto, finché la connessione esiste.
    #[must_use]
    pub fn addresses(&self, connection: &Connection) -> Option<[SocketAddr; 2]> {
        let socket = self.sockets.get::<tcp::Socket<'_>>(connection.handle);
        let local = socket.local_endpoint()?;
        let remote = socket.remote_endpoint()?;
        Some([local.into(), remote.into()])
    }

    /// Accoda dati da inviare e ne restituisce la quantità accettata, zero se non c'è posto.
    pub fn send(&mut self, connection: &Connection, data: &[u8]) -> Result<usize, Refusal> {
        let socket = self.sockets.get_mut::<tcp::Socket<'_>>(connection.handle);
        if matches!(socket.state(), State::SynSent | State::SynReceived) {
            return Ok(0);
        }
        let count = socket.send_slice(data).map_err(|_| Refusal::Closed)?;
        let trip = socket.round_trip().unwrap_or_default();
        let old = socket.send_capacity();
        let mut pace = connection.paces[1].get();
        let wanted = pace.pass(count, self.now, trip.into(), old);
        connection.paces[1].set(pace);
        if let Some(wanted) = wanted
            && self.can_grow(wanted - old)
        {
            self.sockets
                .get_mut::<tcp::Socket<'_>>(connection.handle)
                .grow_send_buffer(wanted);
        }
        Ok(count)
    }

    /// Vero se resta posto per questi altri byte. Finito il posto le connessioni restano come sono: nessuna si ferma.
    fn can_grow(&self, more: usize) -> bool {
        let sockets = self.sockets.iter();
        let grown = sockets.map(|(_, socket)| match socket {
            smoltcp::socket::Socket::Tcp(socket) => {
                socket.send_capacity() + socket.recv_capacity() - 2 * START
            }
            _ => 0,
        });
        grown.sum::<usize>() + more <= self.shared
    }

    /// Copia i dati ricevuti e ne restituisce la quantità, zero se non ce ne sono ancora.
    /// Quando non ne arriveranno altri restituisce [`Refusal::Ended`] se l'altra parte ha concluso,
    /// [`Refusal::Closed`] se la connessione si è interrotta.
    pub fn receive(
        &mut self,
        connection: &Connection,
        target: &mut [u8],
    ) -> Result<usize, Refusal> {
        let socket = self.sockets.get_mut::<tcp::Socket<'_>>(connection.handle);
        if matches!(socket.state(), State::SynSent | State::SynReceived) {
            return Ok(0);
        }
        let count = socket.recv_slice(target).map_err(|error| match error {
            tcp::RecvError::Finished => Refusal::Ended,
            tcp::RecvError::InvalidState => Refusal::Closed,
        })?;
        let trip = socket.round_trip().unwrap_or_default();
        let old = socket.recv_capacity();
        let mut pace = connection.paces[0].get();
        let wanted = pace.pass(count, self.now, trip.into(), old);
        connection.paces[0].set(pace);
        if let Some(wanted) = wanted
            && self.can_grow(wanted - old)
        {
            self.sockets
                .get_mut::<tcp::Socket<'_>>(connection.handle)
                .grow_recv_buffer(wanted);
        }
        Ok(count)
    }

    /// Con `true` i dati partono subito, anche se pochi. Altrimenti, finché i precedenti non sono
    /// confermati, si attende di riempire un pacchetto.
    pub fn set_prompt(&mut self, connection: &Connection, is_prompt: bool) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.handle)
            .set_nagle_enabled(!is_prompt);
    }

    /// Conclude l'invio: l'altra parte riceve i dati rimasti e poi la fine. Si può ancora ricevere.
    pub fn finish(&mut self, connection: &Connection) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.handle)
            .close();
    }

    /// Chiude la connessione dopo aver inviato i dati rimasti.
    pub fn close(&mut self, connection: Connection) {
        self.finish(&connection);
        self.closing.push((connection.handle, self.now + CLOSING));
    }

    /// Interrompe la connessione e lo comunica all'altra parte.
    pub fn abort(&mut self, connection: Connection) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.handle)
            .abort();
        // Resta fino alla prossima chiamata a `poll`, che invia l'avviso.
        self.closing.push((connection.handle, self.now + CLOSING));
    }

    /// Apre una porta UDP; con zero la sceglie il sistema. L'indirizzo ha lo stesso significato che in
    /// [`Self::listen`].
    pub fn bind(&mut self, local: SocketAddr) -> Result<Port, Refusal> {
        self.check_room(1)?;
        let port = match local.port() {
            0 => self.choose_port(Self::is_udp_port_used)?,
            port if self.is_udp_port_used(port) => return Err(Refusal::InUse),
            port => port,
        };
        let buffer = || {
            let messages = vec![udp::PacketMetadata::EMPTY; UDP_MESSAGES];
            udp::PacketBuffer::new(messages, vec![0; UDP_BUFFER])
        };
        let mut socket = udp::Socket::new(buffer(), buffer());
        let local = SocketAddr::new(local.ip(), port);
        socket.bind(endpoint(local)).map_err(|_| Refusal::Address)?;
        Ok(Port {
            handle: self.sockets.add(socket),
            local: local.ip(),
        })
    }

    /// Numero di una porta UDP.
    #[must_use]
    pub fn number(&self, port: &Port) -> u16 {
        self.sockets
            .get::<udp::Socket<'_>>(port.handle)
            .endpoint()
            .port
    }

    /// Accoda un messaggio. Restituisce `false` se non c'è posto. Si perde se il destinatario, o il router
    /// che porta fino a lui, non si trova.
    pub fn send_to(
        &mut self,
        port: &Port,
        data: &[u8],
        remote: SocketAddr,
    ) -> Result<bool, Refusal> {
        if !is_destination(remote.ip()) || remote.port() == 0 {
            return Err(Refusal::Address);
        }
        let number = self.number(port);
        let gate = self.buffers.gate.as_ref();
        let is_encrypted = gate.is_some_and(|gate| gate.is_encrypted(number, remote));
        // I messaggi cifrati sono gli unici per il server che non passano dalla VPN.
        let local = if is_encrypted {
            let address = match remote.ip() {
                _ if !self.can_reach_on_link(remote.ip()) => None,
                IpAddr::V4(remote) => {
                    let address = self.interface.get_source_address_ipv4(&remote);
                    address.map(IpAddress::Ipv4)
                }
                IpAddr::V6(remote) => Some(self.interface.get_source_address_ipv6(&remote).into()),
            };
            Some(address.ok_or(Refusal::NoAddress)?)
        } else if self.can_reach(remote.ip()) {
            None
        } else {
            return Err(Refusal::NoAddress);
        };
        // Il mittente sarebbe un indirizzo che gli altri computer usano per sé stessi.
        if port.local.is_loopback() && !remote.ip().is_loopback() {
            return Err(Refusal::Address);
        }
        if data.len() > max_message(remote.ip()) {
            return Err(Refusal::Length);
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.handle);
        let mut metadata = udp::UdpMetadata::from(IpEndpoint::from(remote));
        metadata.local_address = local;
        match socket.send_slice(data, metadata) {
            Ok(()) => Ok(true),
            Err(udp::SendError::BufferFull) => Ok(false),
            Err(udp::SendError::Unaddressable) => Err(Refusal::Address),
        }
    }

    /// Copia il prossimo messaggio ricevuto. Restituisce lunghezza e mittente. Ciò che non entra in
    /// `target` va perso.
    pub fn receive_from(&mut self, port: &Port, target: &mut [u8]) -> Option<(usize, SocketAddr)> {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.handle);
        loop {
            let (data, metadata) = socket.recv().ok()?;
            let sender = SocketAddr::from(metadata.endpoint);
            if is_accepted(port.local, sender.ip()) {
                let length = data.len().min(target.len());
                target[..length].copy_from_slice(&data[..length]);
                return Some((length, sender));
            }
        }
    }

    /// Vero se restano messaggi da inviare.
    #[must_use]
    pub fn has_unsent(&mut self, port: &Port) -> bool {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.handle);
        socket.next_destination().is_some()
    }

    /// Chiude una porta UDP. I messaggi non ancora inviati si perdono.
    pub fn unbind(&mut self, port: Port) {
        self.stuck.retain(|(handle, ..)| *handle != port.handle);
        self.sockets.remove(port.handle);
    }
}

/// Byte di un messaggio UDP: ciò che entra in un pacchetto senza dividerlo.
#[must_use]
pub fn max_message(remote: IpAddr) -> usize {
    let header = if remote.is_ipv4() { 20 } else { 40 };
    nova_ethernet::MAX_PAYLOAD - header - 8
}

/// Dove attendere. Chi indica l'indirizzo con cui il computer chiama sé stesso è raggiungibile solo da lì; gli
/// altri indirizzi li controlla [`is_accepted`].
fn endpoint(local: SocketAddr) -> IpListenEndpoint {
    IpListenEndpoint {
        addr: local.ip().is_loopback().then(|| local.ip().into()),
        port: local.port(),
    }
}

/// Vero se chi ha indicato l'indirizzo locale `local` vuole comunicare anche con `remote`.
fn is_accepted(local: IpAddr, remote: IpAddr) -> bool {
    local == Ipv6Addr::UNSPECIFIED || local.is_ipv4() == remote.is_ipv4()
}

/// Vero se l'indirizzo non appartiene a Internet, e quindi indica qualcosa di più vicino.
fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            // La rete tra il router di casa e quello del fornitore, RFC 6598.
            let is_shared = address.octets()[0] == 100 && address.octets()[1] & 0xc0 == 64;
            is_shared
                || address.is_private()
                || address.is_link_local()
                || address.is_broadcast()
                || address.is_multicast()
        }
        IpAddr::V6(address) => {
            // Traduzione verso IPv4 decisa dalla rete locale, RFC 8215.
            let is_translated = address.segments()[..3] == [0x64, 0xff9b, 1];
            is_translated
                || address.is_unique_local()
                || address.is_unicast_link_local()
                || address.is_multicast()
                || address
                    .to_ipv4_mapped()
                    .is_some_and(|address| is_private(address.into()))
        }
    }
}

/// Vero se l'indirizzo può appartenere a un solo computer.
fn is_computer(address: IpAddr) -> bool {
    is_destination(address) && address != Ipv4Addr::BROADCAST
}

/// Vero se l'indirizzo può appartenere a un altro computer.
fn is_other(address: Ipv4Addr) -> bool {
    is_computer(address.into()) && !address.is_loopback()
}

/// Vero se l'indirizzo può appartenere a un computer di quella rete.
fn is_host(address: Ipv4Addr, network: Ipv4Cidr) -> bool {
    // Il primo e l'ultimo indirizzo indicano la rete e tutti i suoi computer.
    let is_reserved = network.prefix_len() < 31
        && (Some(address) == network.broadcast() || address == network.network().address());
    network.prefix_len() > 0 && network.contains_addr(&address) && is_other(address) && !is_reserved
}

/// Vero se l'indirizzo può indicare un computer o, per UDP con IPv4, tutti quelli della rete locale.
fn is_destination(address: IpAddr) -> bool {
    if address.is_unspecified() || address.is_multicast() {
        return false;
    }
    match address {
        // Gli altri indirizzi di questo tipo non portano da nessuna parte.
        IpAddr::V4(address) if address.is_loopback() => address == Ipv4Addr::LOCALHOST,
        IpAddr::V4(_) => true,
        // Gli indirizzi che valgono solo sul cavo richiedono di indicare la scheda. Un indirizzo IPv4 scritto
        // come IPv6 non deve uscire sulla rete.
        IpAddr::V6(address) => {
            !address.is_unicast_link_local() && address.to_ipv4_mapped().is_none()
        }
    }
}

fn new_tcp() -> tcp::Socket<'static> {
    let buffer = || tcp::SocketBuffer::new(vec![0; START]);
    let mut socket = tcp::Socket::new(buffer(), buffer());
    socket.set_recv_limit(MOST);
    socket.set_congestion_control(CongestionControl::Reno);
    socket.set_timeout(Some(SILENCE));
    socket
}
