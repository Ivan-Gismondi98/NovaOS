//! Rete: connessioni, messaggi, nomi e attese su molte prese insieme.

use std::ffi::c_int;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs,
    UdpSocket,
};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{array, env, fs, ptr, thread};

use crate::done;

const SHORT: Option<Duration> = Some(Duration::from_millis(50));
const LONG: Option<Duration> = Some(Duration::from_secs(20));

const INPUT: u32 = 1;
const OUTPUT: u32 = 4;
const ENDED: u32 = 0x2000;
const ONLY_NEWS: u32 = 1 << 31;
const ADD: c_int = 1;
const REMOVE: c_int = 2;

#[derive(Clone, Copy)]
#[cfg_attr(target_arch = "x86_64", repr(C, packed))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
struct Event {
    kinds: u32,
    data: u64,
}

unsafe extern "C" {
    fn epoll_create1(options: c_int) -> c_int;
    fn epoll_ctl(poll: c_int, operation: c_int, file: c_int, event: *mut Event) -> c_int;
    fn epoll_wait(poll: c_int, events: *mut Event, count: c_int, timeout: c_int) -> c_int;
    fn eventfd(value: u32, options: c_int) -> c_int;
    fn select(
        count: c_int,
        reads: *mut [u64; 16],
        writes: *mut [u64; 16],
        special: *mut [u64; 16],
        timeout: *mut [i64; 2],
    ) -> c_int;
}

/// `router` rimanda indietro ciò che riceve alla porta 7, con TCP e UDP. Senza, bastano le prove su questo
/// computer.
pub(crate) fn check(router: Option<&str>) -> io::Result<()> {
    if let Some(router) = router {
        let router = router.parse().map_err(io::Error::other)?;
        use_router(router)?;
        use_messages(router)?;
        println!("Rete esterna provata");
        use_names(router)?;
        println!("Nomi tradotti");
    }
    serve_threads(Ipv4Addr::LOCALHOST.into())?;
    serve_threads(Ipv6Addr::LOCALHOST.into())?;
    use_own_messages()?;
    println!("Connessioni locali provate");
    watch_many()?;
    use_select()?;
    println!("Attese su molti file provate");
    Ok(())
}

/// Senza il permesso la rete non esiste, ma il resto del programma funziona.
pub(crate) fn check_denied() {
    let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 7);
    let error = TcpStream::connect(address).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    println!("Rete negata");
}

fn content(length: usize) -> Vec<u8> {
    (0..length).map(|index| ((index * 31) >> 3) as u8).collect()
}

/// L'indirizzo arriva poco dopo l'avvio della rete.
fn connect(address: SocketAddr) -> io::Result<TcpStream> {
    let start = Instant::now();
    loop {
        match TcpStream::connect(address) {
            Err(error)
                if error.kind() == ErrorKind::NetworkUnreachable
                    && start.elapsed() < Duration::from_secs(10) =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

fn use_router(router: IpAddr) -> io::Result<()> {
    let address = SocketAddr::new(router, 7);
    let mut stream = connect(address)?;
    assert_eq!(stream.peer_addr()?, address);
    assert!(!stream.local_addr()?.ip().is_loopback());
    stream.set_nodelay(true)?;
    stream.set_read_timeout(SHORT)?;
    let start = Instant::now();
    let error = stream.read(&mut [0]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    assert!(start.elapsed() >= SHORT.unwrap());

    stream.set_read_timeout(LONG)?;
    let sent = content(100_000);
    let mut writer = stream.try_clone()?;
    let copy = sent.clone();
    let thread = thread::spawn(move || {
        writer.write_all(&copy).unwrap();
        writer.shutdown(Shutdown::Write).unwrap();
    });
    let mut first = [0; 4];
    while stream.peek(&mut first)? < 4 {}
    let mut received = Vec::new();
    stream.read_to_end(&mut received)?;
    thread.join().unwrap();
    assert!(received == sent && first == sent[..4]);

    let closed = SocketAddr::new(router, 81);
    for result in [
        TcpStream::connect(closed),
        TcpStream::connect_timeout(&closed, LONG.unwrap()),
    ] {
        assert_eq!(result.unwrap_err().kind(), ErrorKind::ConnectionRefused);
    }
    TcpStream::connect_timeout(&address, LONG.unwrap()).map(drop)
}

fn use_messages(router: IpAddr) -> io::Result<()> {
    let address = SocketAddr::new(router, 7);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_read_timeout(LONG)?;
    let mut target = [0; 2000];
    for length in [1, 0, 1400] {
        let sent = content(length);
        assert_eq!(socket.send_to(&sent, address)?, length);
        let (count, from) = socket.recv_from(&mut target)?;
        assert_eq!((&target[..count], from), (&sent[..], address));
    }
    socket.connect(address)?;
    assert_eq!(socket.peer_addr()?, address);
    assert!(!socket.local_addr()?.ip().is_unspecified());
    socket.send(b"due parole")?;
    // Ciò che non trova posto va perso.
    assert_eq!(socket.recv(&mut target[..3])?, 3);
    assert_eq!(target[..3], *b"due");
    socket.set_nonblocking(true)?;
    let error = socket.recv(&mut target).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    let error = socket.send(&[0; 10_000]).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(90));
    Ok(())
}

fn use_names(router: IpAddr) -> io::Result<()> {
    let find = |name: &str| -> io::Result<Vec<IpAddr>> {
        Ok((name, 7)
            .to_socket_addrs()?
            .map(|found| found.ip())
            .collect())
    };
    let addresses = find("router.prova")?;
    assert!(addresses.contains(&router), "{addresses:?}");
    assert!(addresses.iter().any(IpAddr::is_ipv6), "{addresses:?}");
    let many = find("molti.prova")?;
    assert_eq!(many.iter().filter(|ip| ip.is_ipv4()).count(), 3);
    assert!(find("nessuno.prova").is_err());
    let own = find("localhost")?;
    assert!(own.iter().all(IpAddr::is_loopback) && !own.is_empty());

    let mut stream = TcpStream::connect(("router.prova", 7))?;
    stream.write_all(b"ciao")?;
    let mut received = [0; 4];
    stream.read_exact(&mut received)?;
    assert_eq!(received, *b"ciao");
    Ok(())
}

/// Un thread per connessione, e un client in un altro processo.
fn serve_threads(ip: IpAddr) -> io::Result<()> {
    const CLIENTS: usize = 3;
    let listener = TcpListener::bind((ip, 0))?;
    let address = listener.local_addr()?;
    assert!(address.ip() == ip && address.port() != 0);
    let server = thread::spawn(move || {
        let threads: [_; CLIENTS] = array::from_fn(|_| {
            let (mut stream, remote) = listener.accept().unwrap();
            assert!(remote.ip().is_loopback());
            thread::spawn(move || {
                let mut data = Vec::new();
                stream.read_to_end(&mut data).unwrap();
                data.reverse();
                stream.write_all(&data).unwrap();
            })
        });
        for thread in threads {
            thread.join().unwrap();
        }
        listener
    });
    let clients: [_; CLIENTS - 1] =
        array::from_fn(|index| thread::spawn(move || ask(address, 1000 * index + 1)));
    let child = Command::new(env::current_exe()?)
        .args(["chiede", &address.to_string()])
        .stdin(Stdio::null())
        .status()?;
    assert!(child.success());
    for client in clients {
        client.join().unwrap()?;
    }
    let listener = server.join().unwrap();
    listener.set_nonblocking(true)?;
    let error = listener.accept().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    Ok(())
}

/// Il servizio restituisce i dati al contrario.
fn ask(address: SocketAddr, length: usize) -> io::Result<()> {
    let mut stream = TcpStream::connect(address)?;
    let mut data = content(length);
    stream.write_all(&data)?;
    stream.shutdown(Shutdown::Write)?;
    let mut received = Vec::new();
    stream.read_to_end(&mut received)?;
    data.reverse();
    assert!(received == data);
    // Chi ha concluso l'invio non può riprendere.
    assert_eq!(
        stream.write(&[0]).unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
    Ok(())
}

/// La parte dell'altro processo.
pub(crate) fn act(address: &str) -> io::Result<ExitCode> {
    ask(address.parse().map_err(io::Error::other)?, 5000)?;
    Ok(ExitCode::SUCCESS)
}

fn use_own_messages() -> io::Result<()> {
    let first = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let second = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    first.connect(second.local_addr()?)?;
    stranger.send_to(b"estraneo", first.local_addr()?)?;
    second.send_to(b"atteso", first.local_addr()?)?;
    first.set_read_timeout(LONG)?;
    let mut target = [0; 100];
    assert_eq!(first.peek(&mut target)?, 6);
    let count = first.recv(&mut target)?;
    assert_eq!(target[..count], *b"atteso");
    Ok(())
}

struct Poll(OwnedFd);

impl Poll {
    fn new() -> io::Result<Self> {
        // SAFETY: nessun effetto sulla memoria.
        let file = unsafe { epoll_create1(0) };
        if file < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: il descrittore è nuovo, e nessun altro lo usa.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(file) }))
    }

    fn change(&self, operation: c_int, file: c_int, kinds: u32) -> io::Result<()> {
        let mut event = Event {
            kinds,
            data: file as u64,
        };
        // SAFETY: l'evento è valido.
        done(unsafe { epoll_ctl(self.0.as_raw_fd(), operation, file, &raw mut event) })
    }

    fn wait(&self, timeout: c_int) -> io::Result<Vec<(u32, c_int)>> {
        let mut events = [Event { kinds: 0, data: 0 }; 8];
        // SAFETY: c'è posto per gli eventi richiesti.
        let count = unsafe { epoll_wait(self.0.as_raw_fd(), events.as_mut_ptr(), 8, timeout) };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        let events = &events[..count as usize];
        Ok(events
            .iter()
            .map(|event| (event.kinds, event.data as c_int))
            .collect())
    }
}

/// Un solo thread per tutte le connessioni, come nei programmi asincroni.
fn watch_many() -> io::Result<()> {
    const CLIENTS: usize = 3;
    let poll = Poll::new()?;
    // SAFETY: nessun effetto sulla memoria.
    let bell = unsafe { eventfd(0, 0o4000) };
    done(if bell < 0 { -1 } else { 0 })?;
    // SAFETY: il descrittore è nuovo, e nessun altro lo usa.
    let bell = Arc::new(fs::File::from(unsafe { OwnedFd::from_raw_fd(bell) }));
    let bell_file = bell.as_raw_fd();
    poll.change(ADD, bell_file, INPUT | ONLY_NEWS)?;
    assert_eq!(
        poll.change(ADD, bell_file, INPUT)
            .unwrap_err()
            .raw_os_error(),
        Some(17)
    );
    assert!(poll.wait(0)?.is_empty() && poll.wait(20)?.is_empty());

    // Ogni avviso è una novità, anche se nessuno ha letto il precedente.
    for _ in 0..2 {
        (&*bell).write_all(&1_u64.to_ne_bytes())?;
        assert_eq!(poll.wait(0)?, [(INPUT, bell_file)]);
        assert!(poll.wait(0)?.is_empty());
    }
    let mut count = [0; 8];
    (&*bell).read_exact(&mut count)?;
    assert_eq!(u64::from_ne_bytes(count), 2);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    poll.change(ADD, listener.as_raw_fd(), INPUT)?;
    let clients: [_; CLIENTS] = array::from_fn(|index| {
        let bell = Arc::clone(&bell);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(10 * index as u64));
            ask(address, 40_000).unwrap();
            (&*bell).write_all(&1_u64.to_ne_bytes()).unwrap();
        })
    });
    let mut streams: Vec<(TcpStream, Vec<u8>, bool)> = Vec::new();
    let mut finished = 0;
    let mut waits = 0;
    while finished < CLIENTS as u64 {
        waits += 1;
        // Con le sole novità un'attesa non deve finire di continuo.
        assert!(waits < 2000, "troppi eventi");
        for (kinds, file) in poll.wait(10_000)? {
            if file == bell_file {
                let mut count = [0; 8];
                (&*bell).read_exact(&mut count)?;
                finished += u64::from_ne_bytes(count);
            } else if file == listener.as_raw_fd() {
                let (stream, _) = listener.accept()?;
                stream.set_nonblocking(true)?;
                let wanted = INPUT | OUTPUT | ENDED | ONLY_NEWS;
                poll.change(ADD, stream.as_raw_fd(), wanted)?;
                streams.push((stream, Vec::new(), false));
            } else {
                assert!(kinds & (INPUT | OUTPUT) != 0);
                advance(&mut streams, file)?;
            }
        }
    }
    for client in clients {
        client.join().unwrap();
    }
    assert!(streams.is_empty());
    poll.change(REMOVE, listener.as_raw_fd(), 0)?;
    assert!(poll.wait(0)?.is_empty());
    Ok(())
}

/// Legge e scrive finché non dovrebbe attendere.
fn advance(streams: &mut Vec<(TcpStream, Vec<u8>, bool)>, file: c_int) -> io::Result<()> {
    let position = streams
        .iter()
        .position(|(stream, ..)| stream.as_raw_fd() == file);
    // Un evento può riguardare una connessione appena conclusa.
    let Some(position) = position else {
        return Ok(());
    };
    let (stream, data, is_complete) = &mut streams[position];
    let mut buffer = [0; 3000];
    while !*is_complete {
        match stream.read(&mut buffer) {
            Ok(0) => {
                *is_complete = true;
                data.reverse();
            }
            Ok(count) => data.extend_from_slice(&buffer[..count]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }
    }
    while !data.is_empty() {
        match stream.write(data) {
            Ok(count) => drop(data.drain(..count)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }
    }
    drop(streams.remove(position));
    Ok(())
}

fn use_select() -> io::Result<()> {
    let (mut reader, mut writer) = io::pipe()?;
    let files = [reader.as_raw_fd(), writer.as_raw_fd()];
    let bit = |file: c_int| 1_u64 << file;
    let wait = || {
        let mut reads = [0; 16];
        let mut writes = [0; 16];
        reads[0] = bit(files[0]);
        let mut timeout = [0, 20_000];
        // SAFETY: gli insiemi hanno la dimensione che la libreria C si aspetta.
        let count = unsafe {
            select(
                files[0].max(files[1]) + 1,
                &raw mut reads,
                &raw mut writes,
                ptr::null_mut(),
                &raw mut timeout,
            )
        };
        (count, reads[0])
    };
    assert_eq!(wait(), (0, 0));
    writer.write_all(b"x")?;
    assert_eq!(wait(), (1, bit(files[0])));
    reader.read_exact(&mut [0])?;
    Ok(())
}
