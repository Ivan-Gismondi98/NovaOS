//! Connessioni TCP e messaggi UDP tramite il servizio di rete, che il programma raggiunge solo se chi lo ha avviato
//! gli ha consegnato il canale.

use nova_net_client::{Addresses, Connection, Error, Listener, Network, Port, Refusal, SERVICE};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};

use super::each_addr;
use crate::ffi::OsStr;
use crate::fmt;
use crate::io::{self, BorrowedCursor, ErrorKind, IoSlice, IoSliceMut};
use crate::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, ToSocketAddrs};
use crate::sync::atomic::{Atomic, AtomicBool, Ordering};
use crate::sync::{Arc, Condvar, Mutex};
use crate::sys::{environment, unsupported};
use crate::time::{Duration, Instant};

/// Il servizio rinuncia dopo 60 secondi senza dire perché. Rinunciando prima si distingue chi non risponde
/// da chi rifiuta.
const CONNECT_LIMIT: Duration = Duration::from_secs(50);

/// Il servizio rinuncia prima, dopo 10 secondi per ognuno dei traduttori, che sono al massimo tre.
const LOOKUP_LIMIT: Duration = Duration::from_secs(40);

/// Canale verso il servizio, preso dall'ambiente la prima volta che serve.
static NETWORK: Mutex<Option<Network>> = Mutex::new(None);

/// Chiede qualcosa al servizio, che risponde subito.
fn ask<T>(request: impl FnOnce(&Network) -> Result<T, Error>) -> io::Result<T> {
    let mut network = NETWORK.lock().unwrap();
    if network.is_none() {
        let handle = environment().services.lock().unwrap().remove(OsStr::new(SERVICE));
        *network = handle.and_then(Handle::from_raw).map(|handle| Network(Channel(handle)));
    }
    let Some(network) = &*network else {
        return Err(io::const_error!(
            ErrorKind::PermissionDenied,
            "this program has no access to the network",
        ));
    };
    request(network).map_err(describe_refusal)
}

fn describe_refusal(error: Error) -> io::Error {
    match error {
        Error::Refused(Refusal::NoAddress) => {
            io::const_error!(ErrorKind::NetworkUnreachable, "the network has not assigned an address")
        }
        Error::Refused(Refusal::Address) => {
            io::const_error!(ErrorKind::AddrNotAvailable, "invalid destination address")
        }
        Error::Refused(Refusal::Full) => {
            io::const_error!(ErrorKind::QuotaExceeded, "too many open connections, ports or lookups")
        }
        Error::Refused(Refusal::Denied) => {
            io::const_error!(
                ErrorKind::PermissionDenied,
                "this program may not be reached from the network",
            )
        }
        Error::Refused(Refusal::InUse) => {
            io::const_error!(ErrorKind::AddrInUse, "the port is already in use")
        }
        Error::Refused(Refusal::Name) => {
            io::const_error!(ErrorKind::InvalidInput, "invalid host name")
        }
        Error::Refused(Refusal::NotFound) => {
            io::const_error!(ErrorKind::NotFound, "the host name was not found")
        }
        Error::Length => {
            io::const_error!(ErrorKind::InvalidInput, "the message does not fit in a packet")
        }
        Error::TimedOut => io::const_error!(ErrorKind::TimedOut, "the operation timed out"),
        _ => io::const_error!(ErrorKind::NetworkDown, "the network service is not running"),
    }
}

/// Errore di una connessione già iniziata. `closed` vale se l'altra parte l'ha chiusa.
fn describe(error: Error, closed: io::Error) -> io::Error {
    match error {
        Error::Closed => closed,
        Error::TimedOut => io::const_error!(ErrorKind::TimedOut, "the operation timed out"),
        _ => io::const_error!(ErrorKind::ConnectionAborted, "the network service has stopped"),
    }
}

/// Turni di chi attende sul canale, che consegna ogni messaggio a un solo thread.
#[derive(Default)]
struct Turns {
    is_taken: bool,
    /// Volte in cui un'attesa sul canale è finita.
    ended: u64,
}

/// Ciò che un programma usa insieme al servizio: una connessione o una porta UDP.
struct Shared<P> {
    part: Mutex<P>,
    channel: Channel,
    turns: Mutex<Turns>,
    turn_ended: Condvar,
    /// Tempo massimo per ricevere e per inviare.
    timeouts: Mutex<[Option<Duration>; 2]>,
    is_nonblocking: Atomic<bool>,
}

impl<P> Shared<P> {
    fn new(part: P, channel: Channel) -> Self {
        Self {
            part: Mutex::new(part),
            channel,
            turns: Mutex::default(),
            turn_ended: Condvar::new(),
            timeouts: Mutex::new([None; 2]),
            is_nonblocking: AtomicBool::new(false),
        }
    }

    /// Ripete `action` a ogni novità finché non restituisce un valore. Più thread possono attendere
    /// insieme: uno solo riceve dal canale e poi avvisa gli altri, che riprovano.
    fn wait<T>(
        &self,
        timeout: Option<Duration>,
        mut action: impl FnMut(&mut P) -> Result<Option<T>, Error>,
    ) -> Result<T, Error> {
        let end = timeout.and_then(|timeout| Instant::now().checked_add(timeout));
        loop {
            // Va letto prima di provare: le novità successive faranno riprovare.
            let seen = self.turns.lock().unwrap().ended;
            if let Some(value) = action(&mut self.part.lock().unwrap())? {
                return Ok(value);
            }
            let left = end.map(|end| end.saturating_duration_since(Instant::now()));
            let mut turns = self.turns.lock().unwrap();
            if turns.ended != seen {
                continue;
            }
            if turns.is_taken {
                match left {
                    None => drop(self.turn_ended.wait(turns).unwrap()),
                    Some(Duration::ZERO) => return Err(Error::TimedOut),
                    Some(left) => drop(self.turn_ended.wait_timeout(turns, left).unwrap()),
                }
                continue;
            }
            turns.is_taken = true;
            drop(turns);
            let received = self.channel.receive(&mut [], left);
            let mut turns = self.turns.lock().unwrap();
            turns.is_taken = false;
            turns.ended += 1;
            drop(turns);
            self.turn_ended.notify_all();
            match received {
                Ok(_) => {}
                Err(CallError::TimedOut) => return Err(Error::TimedOut),
                // Il servizio può averne scritto il motivo prima di fermarsi.
                Err(_) => {
                    let last = action(&mut self.part.lock().unwrap())?;
                    return last.ok_or(Error::Unavailable);
                }
            }
        }
    }

    /// Come [`Self::wait`], secondo le opzioni scelte dal programma. `direction` è l'indice in
    /// `timeouts`.
    fn perform<T>(
        &self,
        direction: usize,
        describe: impl FnOnce(Error) -> io::Error,
        action: impl FnMut(&mut P) -> Result<Option<T>, Error>,
    ) -> io::Result<T> {
        let is_nonblocking = self.is_nonblocking.load(Ordering::Relaxed);
        let timeout =
            if is_nonblocking { Some(Duration::ZERO) } else { self.timeout(direction) };
        self.wait(timeout, action).map_err(|error| match error {
            Error::TimedOut if is_nonblocking => would_block(),
            error => describe(error),
        })
    }

    fn timeout(&self, direction: usize) -> Option<Duration> {
        self.timeouts.lock().unwrap()[direction]
    }

    fn set_timeout(&self, direction: usize, timeout: Option<Duration>) -> io::Result<()> {
        if timeout == Some(Duration::ZERO) {
            return Err(io::Error::ZERO_TIMEOUT);
        }
        self.timeouts.lock().unwrap()[direction] = timeout;
        Ok(())
    }
}

const READ: usize = 0;
const WRITE: usize = 1;

fn would_block() -> io::Error {
    io::const_error!(ErrorKind::WouldBlock, "the operation would block")
}

fn reset() -> io::Error {
    io::const_error!(ErrorKind::ConnectionReset, "the connection was closed by the other end")
}

struct Stream {
    shared: Shared<Connection>,
    local: SocketAddr,
    remote: SocketAddr,
    is_prompt: Atomic<bool>,
    /// Direzioni chiuse da questo programma.
    is_read_closed: Atomic<bool>,
    is_write_closed: Atomic<bool>,
}

#[derive(Clone)]
pub struct TcpStream(Arc<Stream>);

impl TcpStream {
    fn new(connection: Connection, channel: Channel, remote: SocketAddr) -> Self {
        Self(Arc::new(Stream {
            local: connection.local(),
            shared: Shared::new(connection, channel),
            remote,
            is_prompt: AtomicBool::new(false),
            is_read_closed: AtomicBool::new(false),
            is_write_closed: AtomicBool::new(false),
        }))
    }

    fn receive(
        &self,
        mut action: impl FnMut(&mut Connection) -> Result<Option<usize>, Error>,
    ) -> io::Result<usize> {
        let describe = |error| describe(error, reset());
        self.0.shared.perform(READ, describe, |connection| {
            let received = action(connection)?;
            let is_closed = self.0.is_read_closed.load(Ordering::Relaxed);
            Ok(received.or(is_closed.then_some(0)))
        })
    }

    pub fn connect<A: ToSocketAddrs>(addr: A) -> io::Result<TcpStream> {
        each_addr(addr, |addr| Self::connect_timeout(addr, CONNECT_LIMIT))
    }

    pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<TcpStream> {
        if timeout.is_zero() {
            return Err(io::Error::ZERO_TIMEOUT);
        }
        let remote = canonical(addr);
        let (connection, channel) = ask(|network| network.begin(remote))?;
        let stream = Self::new(connection, channel, remote);
        let timeout = Some(timeout.min(CONNECT_LIMIT));
        stream.0.shared.wait(timeout, |connection| Ok(connection.is_ready()?.then_some(()))).map_err(
            |error| {
                let refused = io::const_error!(
                    ErrorKind::ConnectionRefused,
                    "the other end refused the connection",
                );
                describe(error, refused)
            },
        )?;
        Ok(stream)
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.shared.set_timeout(READ, timeout)
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.shared.set_timeout(WRITE, timeout)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        Ok(self.0.shared.timeout(READ))
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        Ok(self.0.shared.timeout(WRITE))
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.receive(|connection| connection.peek(buf))
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.receive(|connection| connection.receive(buf))
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|buf| self.read(buf), cursor)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let closed = || {
            if self.0.is_write_closed.load(Ordering::Relaxed) {
                io::const_error!(ErrorKind::BrokenPipe, "the connection is closed for writing")
            } else {
                reset()
            }
        };
        let describe = |error| describe(error, closed());
        self.0.shared.perform(WRITE, describe, |connection| connection.send(buf))
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|buf| self.write(buf), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.0.remote)
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.0.local)
    }

    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        let mut connection = self.0.shared.part.lock().unwrap();
        if matches!(how, Shutdown::Read | Shutdown::Both) {
            self.0.is_read_closed.store(true, Ordering::Relaxed);
        }
        let mut result = Ok(());
        if matches!(how, Shutdown::Write | Shutdown::Both) {
            self.0.is_write_closed.store(true, Ordering::Relaxed);
            result = connection.finish();
        }
        // Chi sta attendendo in un altro thread deve accorgersene.
        result.and_then(|()| connection.call()).map_err(|error| describe(error, reset()))
    }

    pub fn duplicate(&self) -> io::Result<TcpStream> {
        Ok(self.clone())
    }

    pub fn set_linger(&self, linger: Option<Duration>) -> io::Result<()> {
        if linger.is_some() { unsupported() } else { Ok(()) }
    }

    pub fn linger(&self) -> io::Result<Option<Duration>> {
        Ok(None)
    }

    pub fn set_keepalive(&self, keepalive: bool) -> io::Result<()> {
        if keepalive { unsupported() } else { Ok(()) }
    }

    pub fn keepalive(&self) -> io::Result<bool> {
        Ok(false)
    }

    pub fn set_nodelay(&self, nodelay: bool) -> io::Result<()> {
        let mut connection = self.0.shared.part.lock().unwrap();
        connection.set_prompt(nodelay).map_err(|error| describe(error, reset()))?;
        self.0.is_prompt.store(nodelay, Ordering::Relaxed);
        Ok(())
    }

    pub fn nodelay(&self) -> io::Result<bool> {
        Ok(self.0.is_prompt.load(Ordering::Relaxed))
    }

    pub fn set_ttl(&self, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn ttl(&self) -> io::Result<u32> {
        unsupported()
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        Ok(None)
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.shared.is_nonblocking.store(nonblocking, Ordering::Relaxed);
        Ok(())
    }
}

impl fmt::Debug for TcpStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TcpStream").field("addr", &self.0.local).field("peer", &self.0.remote).finish()
    }
}

#[derive(Clone)]
pub struct TcpListener(Arc<Listening>);

struct Listening {
    listener: Listener,
    local: SocketAddr,
    is_nonblocking: Atomic<bool>,
}

impl TcpListener {
    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<TcpListener> {
        each_addr(addr, |addr| {
            let local = check_local(addr)?;
            let listener = ask(|network| network.listen(local))?;
            Ok(Self(Arc::new(Listening {
                local: SocketAddr::new(local.ip(), listener.port()),
                listener,
                is_nonblocking: AtomicBool::new(false),
            })))
        })
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.0.local)
    }

    pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let is_nonblocking = self.0.is_nonblocking.load(Ordering::Relaxed);
        let timeout = is_nonblocking.then_some(Duration::ZERO);
        let accepted = self.0.listener.accept(timeout).map_err(|error| match error {
            Error::TimedOut => would_block(),
            _ => describe(error, reset()),
        })?;
        let stream = TcpStream::new(accepted.connection, accepted.channel, accepted.remote);
        Ok((stream, accepted.remote))
    }

    pub fn duplicate(&self) -> io::Result<TcpListener> {
        Ok(self.clone())
    }

    pub fn set_ttl(&self, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn ttl(&self) -> io::Result<u32> {
        unsupported()
    }

    pub fn set_only_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }

    pub fn only_v6(&self) -> io::Result<bool> {
        unsupported()
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        Ok(None)
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.is_nonblocking.store(nonblocking, Ordering::Relaxed);
        Ok(())
    }
}

impl fmt::Debug for TcpListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TcpListener").field("addr", &self.0.local).finish()
    }
}

struct Socket {
    shared: Shared<Port>,
    port: u16,
    /// Indirizzo locale, che può essere `0.0.0.0` o `::`.
    local: Mutex<IpAddr>,
    /// Unico indirizzo con cui scambiare messaggi, scelto con `connect`.
    remote: Mutex<Option<SocketAddr>>,
    can_broadcast: Atomic<bool>,
}

/// I messaggi possono perdersi, e nessuno lo segnala: nemmeno il computer che non li accetta.
#[derive(Clone)]
pub struct UdpSocket(Arc<Socket>);

impl UdpSocket {
    pub fn bind<A: ToSocketAddrs>(addr: A) -> io::Result<UdpSocket> {
        each_addr(addr, |addr| {
            let local = check_local(addr)?;
            let (port, channel) = ask(|network| network.bind(local))?;
            Ok(Self(Arc::new(Socket {
                port: port.number(),
                shared: Shared::new(port, channel),
                local: Mutex::new(local.ip()),
                remote: Mutex::new(None),
                can_broadcast: AtomicBool::new(false),
            })))
        })
    }

    fn remote(&self) -> io::Result<SocketAddr> {
        self.0.remote.lock().unwrap().ok_or(io::const_error!(
            ErrorKind::NotConnected,
            "the socket is not connected to an address",
        ))
    }

    fn receive(
        &self,
        buf: &mut [u8],
        action: fn(&mut Port, &mut [u8]) -> Result<Option<(usize, SocketAddr)>, Error>,
    ) -> io::Result<(usize, SocketAddr)> {
        let (length, sender) = self.0.shared.perform(READ, describe_refusal, |port| {
            // Dopo `connect` i messaggi degli altri si scartano.
            if let Some(remote) = *self.0.remote.lock().unwrap() {
                while port.peek(&mut [])?.is_some_and(|(_, sender)| sender != remote) {
                    port.receive(&mut [])?;
                }
            }
            action(port, buf)
        })?;
        Ok((length, sender))
    }

    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.remote()
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        let local = *self.0.local.lock().unwrap();
        Ok(SocketAddr::new(local, self.0.port))
    }

    pub fn recv_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.receive(buf, |port, buf| port.receive(buf))
    }

    pub fn peek_from(&self, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.receive(buf, |port, buf| port.peek(buf))
    }

    pub fn send_to(&self, buf: &[u8], addr: &SocketAddr) -> io::Result<usize> {
        let remote = canonical(addr);
        if remote.ip() == Ipv4Addr::BROADCAST && !self.0.can_broadcast.load(Ordering::Relaxed) {
            return Err(io::const_error!(
                ErrorKind::PermissionDenied,
                "broadcast is not enabled on this socket",
            ));
        }
        // Chi parla solo con questo computer non ha un indirizzo che gli altri possano usare.
        if self.0.local.lock().unwrap().is_loopback() && !remote.ip().is_loopback() {
            return Err(describe_refusal(Error::Refused(Refusal::Address)));
        }
        self.0.shared.perform(WRITE, describe_refusal, |port| port.send(buf, remote))?;
        Ok(buf.len())
    }

    pub fn duplicate(&self) -> io::Result<UdpSocket> {
        Ok(self.clone())
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.shared.set_timeout(READ, timeout)
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.shared.set_timeout(WRITE, timeout)
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
        Ok(self.0.shared.timeout(READ))
    }

    pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
        Ok(self.0.shared.timeout(WRITE))
    }

    pub fn set_broadcast(&self, broadcast: bool) -> io::Result<()> {
        self.0.can_broadcast.store(broadcast, Ordering::Relaxed);
        Ok(())
    }

    pub fn broadcast(&self) -> io::Result<bool> {
        Ok(self.0.can_broadcast.load(Ordering::Relaxed))
    }

    pub fn set_multicast_loop_v4(&self, _: bool) -> io::Result<()> {
        unsupported()
    }

    pub fn multicast_loop_v4(&self) -> io::Result<bool> {
        unsupported()
    }

    pub fn set_multicast_ttl_v4(&self, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn multicast_ttl_v4(&self) -> io::Result<u32> {
        unsupported()
    }

    pub fn set_multicast_loop_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }

    pub fn multicast_loop_v6(&self) -> io::Result<bool> {
        unsupported()
    }

    pub fn join_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }

    pub fn join_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn leave_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }

    pub fn leave_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn set_ttl(&self, _: u32) -> io::Result<()> {
        unsupported()
    }

    pub fn ttl(&self) -> io::Result<u32> {
        unsupported()
    }

    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        Ok(None)
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.shared.is_nonblocking.store(nonblocking, Ordering::Relaxed);
        Ok(())
    }

    pub fn recv(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.recv_from(buf).map(|(length, _)| length)
    }

    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.peek_from(buf).map(|(length, _)| length)
    }

    pub fn send(&self, buf: &[u8]) -> io::Result<usize> {
        self.send_to(buf, &self.remote()?)
    }

    pub fn connect<A: ToSocketAddrs>(&self, addr: A) -> io::Result<()> {
        each_addr(addr, |addr| {
            let remote = canonical(addr);
            // Da qui in poi l'indirizzo locale è quello vero: alcuni programmi lo chiedono così.
            let status = ask(|network| network.status())?;
            let address = match remote.ip() {
                ip if ip.is_loopback() => Some(ip),
                IpAddr::V4(_) => status.address.map(|(address, _)| IpAddr::V4(address)),
                IpAddr::V6(_) => status.addresses_v6[0].map(IpAddr::V6),
            };
            let Some(address) = address else {
                return Err(describe_refusal(Error::Refused(Refusal::NoAddress)));
            };
            *self.0.local.lock().unwrap() = address;
            *self.0.remote.lock().unwrap() = Some(remote);
            Ok(())
        })
    }
}

impl fmt::Debug for UdpSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let local = SocketAddr::new(*self.0.local.lock().unwrap(), self.0.port);
        f.debug_struct("UdpSocket").field("addr", &local).finish()
    }
}

/// Un indirizzo IPv4 scritto come IPv6 indica lo stesso computer.
fn canonical(addr: &SocketAddr) -> SocketAddr {
    SocketAddr::new(addr.ip().to_canonical(), addr.port())
}

/// L'indirizzo può essere `0.0.0.0`, `::` o quello del computer, e il servizio ascolta tutta la rete. Con
/// `127.0.0.1` e `::1` ascolta solo i programmi di questo computer.
fn check_local(addr: &SocketAddr) -> io::Result<SocketAddr> {
    let local = canonical(addr);
    let ip = local.ip();
    let is_local = ip == Ipv4Addr::LOCALHOST || ip == Ipv6Addr::LOCALHOST;
    let is_own = ip.is_unspecified() || is_local || {
        let status = ask(|network| network.status())?;
        match local.ip() {
            IpAddr::V4(local) => status.address.is_some_and(|(address, _)| address == local),
            IpAddr::V6(local) => status.addresses_v6.contains(&Some(local)),
        }
    };
    if is_own {
        Ok(local)
    } else {
        Err(io::const_error!(ErrorKind::AddrNotAvailable, "not an address of this computer"))
    }
}

pub struct LookupHost {
    addresses: Addresses,
    next: usize,
    port: u16,
}

impl Iterator for LookupHost {
    type Item = SocketAddr;

    fn next(&mut self) -> Option<SocketAddr> {
        let address = *self.addresses.as_slice().get(self.next)?;
        self.next += 1;
        Some(SocketAddr::new(address, self.port))
    }
}

pub fn lookup_host(host: &str, port: u16) -> io::Result<LookupHost> {
    let addresses = if is_localhost(host) {
        Addresses::new([IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap()
    } else {
        let lookup = ask(|network| network.resolve(host))?;
        lookup.wait(Some(LOOKUP_LIMIT)).map_err(describe_refusal)?
    };
    Ok(LookupHost { addresses, next: 0, port })
}

/// Questo nome indica sempre il computer stesso, e non va chiesto alla rete (RFC 6761).
fn is_localhost(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let last = host.rsplit('.').next().unwrap_or(host);
    last.eq_ignore_ascii_case("localhost")
}
