use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;
use core::net::{Ipv4Addr, SocketAddrV4};
use core::time::Duration;

use nova_ethernet::Address;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::iface::{PollIngressSingleResult, PollResult};
use smoltcp::socket::tcp::{self, CongestionControl, State};
use smoltcp::socket::{dhcpv4, dns, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{DnsQueryType, EthernetAddress, IpAddress, IpCidr, IpEndpoint, Ipv4Cidr};

use crate::Link;
use crate::link::{Adapter, Buffers};

/// Byte in attesa per direzione, per ogni connessione TCP.
const TCP_BUFFER: usize = 32 * 1024;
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
/// Porta usata per ottenere l'indirizzo.
const DHCP_PORT: u16 = 68;
/// Connessioni in attesa di essere accettate, per ogni porta in ascolto.
const BACKLOG: usize = 4;
/// Elementi totali, compresi quelli in chiusura.
const MAX_SOCKETS: usize = 128;
/// Nomi in corso di traduzione.
const MAX_QUERIES: usize = 16;
/// Elementi sempre presenti: DHCP e DNS.
#[cfg(test)]
const FIXED: usize = 2;

/// Indirizzo assegnato dalla rete.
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
    /// La rete non ha ancora assegnato un indirizzo.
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
pub struct Connection(SocketHandle);

/// Porta TCP in ascolto. Va restituita con [`Stack::stop`].
#[derive(Debug)]
pub struct Listener {
    port: u16,
    waiting: Vec<SocketHandle>,
}

/// Porta UDP. Va restituita con [`Stack::unbind`].
#[derive(Debug)]
pub struct Port(SocketHandle);

/// Nome in corso di traduzione. Va restituito con [`Stack::answer`] o [`Stack::cancel`].
pub struct Query(dns::QueryHandle);

pub struct Stack {
    interface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    queries: usize,
    configuration: Option<Configuration>,
    /// Connessioni già restituite, che devono finire di inviare i dati, e quando interromperle.
    closing: Vec<(SocketHandle, Duration)>,
    /// Porte UDP i cui messaggi non partono perché il destinatario non si trova, e da quando.
    stuck: Vec<(SocketHandle, IpAddress, Duration)>,
    /// Ora dell'ultima chiamata a [`Self::poll`].
    now: Duration,
    /// Porte TCP in ascolto.
    listening: Vec<u16>,
    buffers: Box<Buffers>,
    next_port: u16,
}

fn instant(now: Duration) -> Instant {
    Instant::from_micros(i64::try_from(now.as_micros()).unwrap_or(i64::MAX))
}

impl Stack {
    /// `seed` sono byte casuali, diversi a ogni avvio. Chi li conosce può prevedere i numeri che
    /// proteggono connessioni e traduzioni dei nomi.
    ///
    /// # Panics
    ///
    /// Se l'indirizzo non è quello di una sola scheda.
    pub fn new(address: Address, seed: [u8; 32], now: Duration, link: &mut impl Link) -> Self {
        assert!(address.is_unicast(), "indirizzo della scheda non valido");
        let mut config = Config::new(EthernetAddress(address.0).into());
        config.random_seed = seed;
        let mut buffers = Box::new(Buffers::EMPTY);
        let mut adapter = Adapter {
            link,
            buffers: &mut buffers,
        };
        let interface = Interface::new(config, &mut adapter, instant(now));
        let mut sockets = SocketSet::new(Vec::new());
        let dhcp = sockets.add(dhcpv4::Socket::new());
        let dns = sockets.add(dns::Socket::new(&[], Vec::new()));
        Self {
            interface,
            sockets,
            dhcp,
            dns,
            queries: 0,
            configuration: None,
            closing: Vec::new(),
            stuck: Vec::new(),
            now,
            listening: Vec::new(),
            buffers,
            next_port: FIRST_LOCAL_PORT
                + u16::from_le_bytes([seed[0], seed[1]]) % (u16::MAX - FIRST_LOCAL_PORT),
        }
    }

    /// Riceve, elabora e invia ciò che è pronto. `now` non torna mai indietro.
    pub fn poll(&mut self, now: Duration, link: &mut impl Link) {
        self.now = now;
        self.end_abandoned();
        self.discard_stuck();
        let now = instant(now);
        let mut adapter = Adapter {
            link,
            buffers: &mut self.buffers,
        };
        self.interface.poll_maintenance(now);
        for _ in 0..BATCH {
            let result = self
                .interface
                .poll_ingress_single(now, &mut adapter, &mut self.sockets);
            if matches!(result, PollIngressSingleResult::None) {
                break;
            }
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
        let sockets = &mut self.sockets;
        self.closing.retain(|(handle, _)| {
            let open = sockets.get::<tcp::Socket<'_>>(*handle).is_open();
            if !open {
                sockets.remove(*handle);
            }
            open
        });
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
        let delay = self.interface.poll_delay(instant(now), &self.sockets);
        let end = self.closing.iter().map(|(_, end)| end.saturating_sub(now));
        end.chain(delay.map(Duration::from)).min()
    }

    #[must_use]
    pub fn configuration(&self) -> Option<&Configuration> {
        self.configuration.as_ref()
    }

    /// Dimentica l'indirizzo e ne chiede un altro, per esempio dopo aver ricollegato il cavo.
    pub fn restart(&mut self) {
        self.sockets
            .get_mut::<dhcpv4::Socket<'_>>(self.dhcp)
            .reset();
    }

    fn update_configuration(&mut self) {
        let socket = self.sockets.get_mut::<dhcpv4::Socket<'_>>(self.dhcp);
        let configuration = match socket.poll() {
            None => return,
            Some(dhcpv4::Event::Deconfigured) => None,
            Some(dhcpv4::Event::Configured(config)) => {
                let servers = config.dns_servers.iter().copied();
                let mut servers = servers.filter(|server| is_computer(*server));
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
        let configuration = configuration
            .filter(|new| is_host(new.address, Ipv4Cidr::new(new.address, new.prefix)));
        if configuration == self.configuration {
            return;
        }
        self.configuration = configuration;
        let servers = configuration.iter().flat_map(|new| new.name_servers);
        let servers: Vec<_> = servers.flatten().map(IpAddress::Ipv4).collect();
        // Senza servizi le traduzioni in corso finiscono con un errore.
        self.sockets
            .get_mut::<dns::Socket<'_>>(self.dns)
            .update_servers(&servers);
        self.interface.update_ip_addrs(|addresses| {
            addresses.clear();
            if let Some(new) = configuration {
                let address = Ipv4Cidr::new(new.address, new.prefix);
                // L'elenco è appena stato svuotato.
                let _ = addresses.push(IpCidr::Ipv4(address));
            }
        });
        let routes = self.interface.routes_mut();
        routes.remove_default_ipv4_route();
        if let Some(router) = configuration.and_then(|new| new.router) {
            // Anche qui c'è posto.
            let _ = routes.add_default_ipv4_route(router);
        }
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
        self.configuration.ok_or(Refusal::NoAddress)?;
        if self.queries >= MAX_QUERIES {
            return Err(Refusal::Full);
        }
        let socket = self.sockets.get_mut::<dns::Socket<'_>>(self.dns);
        // Con uno spazio che cresce quando serve l'unico errore possibile riguarda il nome.
        let query = socket
            .start_query(self.interface.context(), name, DnsQueryType::A)
            .map_err(|_| Refusal::Length)?;
        self.queries += 1;
        Ok(Query(query))
    }

    /// Esito di una traduzione, che termina la richiesta. Restituisce la richiesta stessa se bisogna
    /// ancora attendere. Gli indirizzi sono almeno uno.
    pub fn answer(&mut self, query: Query) -> Result<Result<Vec<Ipv4Addr>, Refusal>, Query> {
        let socket = self.sockets.get_mut::<dns::Socket<'_>>(self.dns);
        let answer = match socket.get_query_result(query.0) {
            Err(dns::GetQueryResultError::Pending) => return Err(query),
            Err(dns::GetQueryResultError::Failed) => Err(Refusal::NotFound),
            Ok(addresses) => {
                let addresses = addresses.into_iter().map(|address| {
                    let IpAddress::Ipv4(address) = address;
                    address
                });
                Ok(addresses.collect())
            }
        };
        self.queries -= 1;
        Ok(answer)
    }

    pub fn cancel(&mut self, query: Query) {
        self.sockets
            .get_mut::<dns::Socket<'_>>(self.dns)
            .cancel_query(query.0);
        self.queries -= 1;
    }

    /// Inizia una connessione. È pronta quando [`Self::state`] vale [`State::Established`].
    pub fn connect(&mut self, remote: SocketAddrV4) -> Result<Connection, Refusal> {
        let source = self.configuration.ok_or(Refusal::NoAddress)?.address;
        if !is_computer(*remote.ip()) || remote.port() == 0 {
            return Err(Refusal::Address);
        }
        self.check_room(1)?;
        let port = self.choose_port(Self::is_tcp_port_used)?;
        let mut socket = new_tcp();
        let local = IpEndpoint::new(IpAddress::Ipv4(source), port);
        socket
            .connect(self.interface.context(), endpoint(remote), local)
            .map_err(|_| Refusal::Address)?;
        Ok(Connection(self.sockets.add(socket)))
    }

    /// Accetta connessioni alla porta indicata; con zero la sceglie il sistema.
    pub fn listen(&mut self, port: u16) -> Result<Listener, Refusal> {
        let port = if port == 0 {
            self.choose_port(Self::is_tcp_port_used)?
        } else {
            port
        };
        // Le connessioni precedenti, che possono restare per un po', non impediscono di ripartire.
        if self.listening.contains(&port) {
            return Err(Refusal::InUse);
        }
        self.check_room(BACKLOG)?;
        self.listening.push(port);
        let waiting = (0..BACKLOG).map(|_| self.add_listening(port)).collect();
        Ok(Listener { port, waiting })
    }

    fn add_listening(&mut self, port: u16) -> SocketHandle {
        let mut socket = new_tcp();
        // Riesce sempre: la porta non è zero e la connessione è nuova.
        let _ = socket.listen(port);
        self.sockets.add(socket)
    }

    /// Numero di una porta in ascolto.
    #[must_use]
    pub fn listening_number(&self, listener: &Listener) -> u16 {
        listener.port
    }

    /// Restituisce una connessione arrivata alla porta e il suo mittente, se c'è.
    pub fn accept(&mut self, listener: &mut Listener) -> Option<(Connection, SocketAddrV4)> {
        for index in 0..listener.waiting.len() {
            let handle = listener.waiting[index];
            let socket = self.sockets.get::<tcp::Socket<'_>>(handle);
            // Una connessione abbandonata prima di essere accettata lascia il posto a un'altra.
            if !socket.is_open() {
                self.sockets.remove(handle);
                listener.waiting[index] = self.add_listening(listener.port);
                continue;
            }
            if matches!(socket.state(), State::Listen | State::SynReceived) {
                continue;
            }
            let Some(remote) = socket.remote_endpoint().and_then(address) else {
                continue;
            };
            // Senza posto per un'altra attesa la connessione rimane qui.
            self.check_room(1).ok()?;
            listener.waiting[index] = self.add_listening(listener.port);
            return Some((Connection(handle), remote));
        }
        None
    }

    /// Smette di ascoltare e interrompe le connessioni non ancora accettate.
    pub fn stop(&mut self, listener: Listener) {
        self.listening.retain(|port| *port != listener.port);
        for handle in listener.waiting {
            self.abort(Connection(handle));
        }
    }

    #[must_use]
    pub fn state(&self, connection: &Connection) -> State {
        self.sockets.get::<tcp::Socket<'_>>(connection.0).state()
    }

    /// Indirizzo locale e remoto, finché la connessione esiste.
    #[must_use]
    pub fn addresses(&self, connection: &Connection) -> Option<[SocketAddrV4; 2]> {
        let socket = self.sockets.get::<tcp::Socket<'_>>(connection.0);
        let local = socket.local_endpoint().and_then(address)?;
        let remote = socket.remote_endpoint().and_then(address)?;
        Some([local, remote])
    }

    /// Accoda dati da inviare e ne restituisce la quantità accettata, zero se non c'è posto.
    pub fn send(&mut self, connection: &Connection, data: &[u8]) -> Result<usize, Refusal> {
        let socket = self.sockets.get_mut::<tcp::Socket<'_>>(connection.0);
        match socket.state() {
            State::SynSent | State::SynReceived => Ok(0),
            _ => socket.send_slice(data).map_err(|_| Refusal::Closed),
        }
    }

    /// Copia i dati ricevuti e ne restituisce la quantità, zero se non ce ne sono ancora.
    /// Quando non ne arriveranno altri restituisce [`Refusal::Ended`] se l'altra parte ha concluso,
    /// [`Refusal::Closed`] se la connessione si è interrotta.
    pub fn receive(
        &mut self,
        connection: &Connection,
        target: &mut [u8],
    ) -> Result<usize, Refusal> {
        let socket = self.sockets.get_mut::<tcp::Socket<'_>>(connection.0);
        match socket.state() {
            State::SynSent | State::SynReceived => Ok(0),
            _ => socket.recv_slice(target).map_err(|error| match error {
                tcp::RecvError::Finished => Refusal::Ended,
                tcp::RecvError::InvalidState => Refusal::Closed,
            }),
        }
    }

    /// Con `true` i dati partono subito, anche se pochi. Altrimenti, finché i precedenti non sono
    /// confermati, si attende di riempire un pacchetto.
    pub fn set_prompt(&mut self, connection: &Connection, is_prompt: bool) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.0)
            .set_nagle_enabled(!is_prompt);
    }

    /// Conclude l'invio: l'altra parte riceve i dati rimasti e poi la fine. Si può ancora ricevere.
    pub fn finish(&mut self, connection: &Connection) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.0)
            .close();
    }

    /// Chiude la connessione dopo aver inviato i dati rimasti.
    pub fn close(&mut self, connection: Connection) {
        self.finish(&connection);
        self.closing.push((connection.0, self.now + CLOSING));
    }

    /// Interrompe la connessione e lo comunica all'altra parte.
    pub fn abort(&mut self, connection: Connection) {
        self.sockets
            .get_mut::<tcp::Socket<'_>>(connection.0)
            .abort();
        // Resta fino alla prossima chiamata a `poll`, che invia l'avviso.
        self.closing.push((connection.0, self.now + CLOSING));
    }

    /// Apre una porta UDP; con zero la sceglie il sistema.
    pub fn bind(&mut self, port: u16) -> Result<Port, Refusal> {
        self.check_room(1)?;
        let port = if port == 0 {
            self.choose_port(Self::is_udp_port_used)?
        } else if self.is_udp_port_used(port) {
            return Err(Refusal::InUse);
        } else {
            port
        };
        let buffer = || {
            let messages = vec![udp::PacketMetadata::EMPTY; UDP_MESSAGES];
            udp::PacketBuffer::new(messages, vec![0; UDP_BUFFER])
        };
        let mut socket = udp::Socket::new(buffer(), buffer());
        socket.bind(port).map_err(|_| Refusal::Address)?;
        Ok(Port(self.sockets.add(socket)))
    }

    /// Numero di una porta UDP.
    #[must_use]
    pub fn number(&self, port: &Port) -> u16 {
        self.sockets.get::<udp::Socket<'_>>(port.0).endpoint().port
    }

    /// Accoda un messaggio. Restituisce `false` se non c'è posto. Si perde se il destinatario, o il router
    /// che porta fino a lui, non si trova.
    pub fn send_to(
        &mut self,
        port: &Port,
        data: &[u8],
        remote: SocketAddrV4,
    ) -> Result<bool, Refusal> {
        self.configuration.ok_or(Refusal::NoAddress)?;
        if !is_destination(*remote.ip()) || remote.port() == 0 {
            return Err(Refusal::Address);
        }
        if data.len() > Self::MAX_MESSAGE {
            return Err(Refusal::Length);
        }
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.0);
        match socket.send_slice(data, endpoint(remote)) {
            Ok(()) => Ok(true),
            Err(udp::SendError::BufferFull) => Ok(false),
            Err(udp::SendError::Unaddressable) => Err(Refusal::Address),
        }
    }

    /// Byte di un messaggio UDP: ciò che entra in un pacchetto senza dividerlo.
    pub const MAX_MESSAGE: usize = nova_ethernet::MAX_PAYLOAD - 20 - 8;

    /// Copia il prossimo messaggio ricevuto. Restituisce lunghezza e mittente. Ciò che non entra in
    /// `target` va perso.
    pub fn receive_from(
        &mut self,
        port: &Port,
        target: &mut [u8],
    ) -> Option<(usize, SocketAddrV4)> {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.0);
        let (data, metadata) = socket.recv().ok()?;
        let length = data.len().min(target.len());
        target[..length].copy_from_slice(&data[..length]);
        Some((length, address(metadata.endpoint)?))
    }

    /// Vero se restano messaggi da inviare.
    #[must_use]
    pub fn has_unsent(&mut self, port: &Port) -> bool {
        let socket = self.sockets.get_mut::<udp::Socket<'_>>(port.0);
        socket.next_destination().is_some()
    }

    /// Chiude una porta UDP. I messaggi non ancora inviati si perdono.
    pub fn unbind(&mut self, port: Port) {
        self.stuck.retain(|(handle, ..)| *handle != port.0);
        self.sockets.remove(port.0);
    }
}

/// Vero se l'indirizzo può appartenere a un solo computer.
fn is_computer(address: Ipv4Addr) -> bool {
    is_destination(address) && !address.is_broadcast()
}

/// Vero se l'indirizzo può appartenere a un computer di quella rete.
fn is_host(address: Ipv4Addr, network: Ipv4Cidr) -> bool {
    // Il primo e l'ultimo indirizzo indicano la rete e tutti i suoi computer.
    let is_reserved = network.prefix_len() < 31
        && (Some(address) == network.broadcast() || address == network.network().address());
    network.prefix_len() > 0
        && network.contains_addr(&address)
        && is_computer(address)
        && !is_reserved
}

/// Vero se l'indirizzo può indicare un computer o, per UDP, tutti quelli della rete locale.
fn is_destination(address: Ipv4Addr) -> bool {
    // Un pacchetto diretto a questo computer non deve uscire sulla rete.
    !address.is_unspecified() && !address.is_multicast() && !address.is_loopback()
}

fn new_tcp() -> tcp::Socket<'static> {
    let buffer = || tcp::SocketBuffer::new(vec![0; TCP_BUFFER]);
    let mut socket = tcp::Socket::new(buffer(), buffer());
    socket.set_congestion_control(CongestionControl::Reno);
    socket.set_timeout(Some(SILENCE));
    socket
}

fn endpoint(address: SocketAddrV4) -> IpEndpoint {
    IpEndpoint::new(IpAddress::Ipv4(*address.ip()), address.port())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "con IPv6 non tutti gli indirizzi saranno validi"
)]
fn address(endpoint: IpEndpoint) -> Option<SocketAddrV4> {
    let IpAddress::Ipv4(address) = endpoint.addr;
    Some(SocketAddrV4::new(address, endpoint.port))
}
