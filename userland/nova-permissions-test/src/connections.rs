//! Rete di un'applicazione, usata soltanto con `std::net`.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs,
    UdpSocket,
};
use std::os::nova::take_service;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::{tls, vpn};

/// Router simulato, che rimanda indietro ciò che riceve alla porta 7. Lo stesso valore è in
/// tools/nova-dev, `network.rs`: vanno cambiati insieme.
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
const ECHO: SocketAddr = SocketAddr::new(IpAddr::V4(ROUTER), 7);
/// Lo stesso router con IPv6. I valori sono in network/nova-net-simulator.
const ROUTER_V6: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, 1);
const ECHO_V6: SocketAddr = SocketAddr::new(IpAddr::V6(ROUTER_V6), 7);
/// Porta del router che si collega a sua volta a chi glielo chiede, o gli invia un messaggio.
const BRIDGE: SocketAddr = SocketAddr::new(IpAddr::V4(ROUTER), 9);
/// Porta del router che scollega il cavo a chi glielo chiede, e indica quanti indirizzi ha assegnato.
const CABLE: SocketAddr = SocketAddr::new(IpAddr::V4(ROUTER), 10);
/// Gli indirizzi con cui il router simula un computer su Internet.
const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1));
const PUBLIC_V6: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 3, 0, 0, 0, 1));
const TIMEOUT: Duration = Duration::from_secs(20);
/// Byte scambiati da due thread: più di quanti ne contengano le file.
const LENGTH: usize = 200_000;

pub(crate) fn check_denied() {
    let error = TcpStream::connect(ECHO).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    let error = UdpSocket::bind("0.0.0.0:0").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    let error = "eco.prova:7".to_socket_addrs().map(drop).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(take_service("rete").is_none(), "canale della rete ricevuto");
}

/// Internet sì, dispositivi della rete locale no.
pub(crate) fn check_internet() {
    let mut data = [0; 20];
    let socket = UdpSocket::bind("[::]:0").unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    for (public, local) in [(PUBLIC, ECHO), (PUBLIC_V6, ECHO_V6)] {
        let echo = SocketAddr::new(public, 7);
        let mut stream = connect_to(echo);
        stream.write_all(b"lontano").unwrap();
        stream.read_exact(&mut data[..7]).unwrap();
        assert_eq!(&data[..7], b"lontano");

        // Solo il secondo messaggio parte.
        socket.send_to(b"vicino", local).unwrap();
        socket.send_to(b"lontano", echo).unwrap();
        assert_eq!(socket.recv_from(&mut data).unwrap(), (7, echo));

        // Il computer stesso non è un dispositivo della rete.
        let own = SocketAddr::new(stream.local_addr().unwrap().ip(), 7);
        let error = TcpStream::connect(own).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused, "{own}: {error}");
    }
    // Anche con un nome, che chiunque può associare a un indirizzo della rete locale.
    for address in [
        "eco.prova:7",
        "10.0.2.2:7",
        "10.0.2.99:80",
        "192.168.1.1:80",
        "169.254.1.1:80",
        "[2001:db8:0:1::1]:7",
        "[2001:db8:0:1::99]:80",
        "[fd00::1]:80",
        "[64:ff9b::10.0.2.2]:7",
    ] {
        let error = TcpStream::connect(address).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{address}");
    }
    own_computer();
    println!("Rete locale esclusa senza il permesso");
}

pub(crate) fn check() {
    let mut stream = connect();
    exchange(&mut stream);
    options(&mut stream);
    two_threads(&stream);
    drop(stream);
    ends();
    quick_turnover();
    refusals();
    ipv6();
    own_computer();
    cable();
    names();
    tls::check();
    vpn::check();
    messages();
    let error = UdpSocket::bind("0.0.0.0:8080").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    let short = Duration::from_millis(50);
    assert!(
        !is_reachable(ROUTER.into(), short),
        "messaggio non richiesto"
    );
    let error = TcpListener::bind("0.0.0.0:0").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    println!("Rete usata da un'applicazione con il permesso");
}

/// Il sistema può essere partito da poco, e non avere ancora un indirizzo.
fn connect() -> TcpStream {
    connect_to(ECHO)
}

pub(crate) fn connect_to(remote: SocketAddr) -> TcpStream {
    let start = Instant::now();
    loop {
        match TcpStream::connect(remote) {
            Err(error) if error.kind() == ErrorKind::NetworkUnreachable => {
                assert!(start.elapsed() < TIMEOUT, "indirizzo non assegnato");
                thread::sleep(Duration::from_millis(10));
            }
            stream => {
                let stream = stream.unwrap();
                // Un difetto deve far fallire la prova, non fermarla.
                stream.set_read_timeout(Some(TIMEOUT)).unwrap();
                stream.set_write_timeout(Some(TIMEOUT)).unwrap();
                return stream;
            }
        }
    }
}

fn exchange(stream: &mut TcpStream) {
    assert_eq!(stream.peer_addr().unwrap(), ECHO);
    let local = stream.local_addr().unwrap();
    assert_eq!(local.ip(), Ipv4Addr::new(10, 0, 2, 0x56));
    assert!(local.port() >= 49152, "porta {local}");

    stream.write_all(b"dalla rete").unwrap();
    let mut data = [0; 10];
    assert!(stream.peek(&mut data).unwrap() > 0);
    assert_eq!(data[0], b'd');
    stream.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"dalla rete");
}

fn options(stream: &mut TcpStream) {
    let mut byte = [0];
    stream
        .set_read_timeout(Some(Duration::from_millis(30)))
        .unwrap();
    let start = Instant::now();
    let error = stream.read(&mut byte).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(start.elapsed() >= Duration::from_millis(30));
    assert!(stream.set_read_timeout(Some(Duration::ZERO)).is_err());
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();

    stream.set_nonblocking(true).unwrap();
    let error = stream.read(&mut byte).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    // Prima o poi le file si riempiono, perché nessuno legge.
    let mut sent = 0;
    let error = loop {
        match stream.write(&[7; 4096]) {
            Ok(count) => sent += count,
            Err(error) => break error,
        }
    };
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    stream.set_nonblocking(false).unwrap();
    let mut data = vec![0; sent];
    stream.read_exact(&mut data).unwrap();
    assert!(data.iter().all(|byte| *byte == 7));

    stream.set_nodelay(true).unwrap();
    assert!(stream.nodelay().unwrap());
    stream.write_all(b"subito").unwrap();
    stream.read_exact(&mut data[..6]).unwrap();
    assert_eq!(&data[..6], b"subito");
}

/// Un thread invia mentre l'altro riceve dalla stessa connessione.
fn two_threads(stream: &TcpStream) {
    let content = |index: usize| (index * 31 >> 3) as u8;
    let mut sender = stream.try_clone().unwrap();
    let thread = thread::spawn(move || {
        let data: Vec<u8> = (0..LENGTH).map(content).collect();
        sender.write_all(&data).unwrap();
    });
    let mut data = vec![0; LENGTH];
    (&*stream).read_exact(&mut data).unwrap();
    thread.join().unwrap();
    let is_same = data
        .iter()
        .enumerate()
        .all(|(index, byte)| *byte == content(index));
    assert!(is_same, "eco diversa");
}

fn ends() {
    // L'eco rimanda tutto e poi conclude a sua volta.
    let mut stream = connect();
    stream.write_all(b"ultimi dati").unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    assert_eq!(text, "ultimi dati");
    let error = stream.write(b"altro").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BrokenPipe);

    // Chiudere la lettura sveglia ogni thread che attende.
    let stream = connect();
    let (sender, receiver) = mpsc::channel();
    for _ in 0..3 {
        let mut stream = stream.try_clone().unwrap();
        let sender = sender.clone();
        thread::spawn(move || sender.send(stream.read(&mut [0; 8]).unwrap()));
    }
    thread::sleep(Duration::from_millis(50));
    assert!(receiver.try_recv().is_err(), "lettura senza dati");
    stream.shutdown(Shutdown::Read).unwrap();
    let start = Instant::now();
    for _ in 0..3 {
        assert_eq!(receiver.recv_timeout(TIMEOUT), Ok(0));
    }
    assert!(
        start.elapsed() < TIMEOUT / 4,
        "attesa finita solo per il tempo"
    );
}

/// Ciò che si lascia non conta più, nemmeno se si ricomincia subito.
fn quick_turnover() {
    for _ in 0..10 {
        // Quante un programma ne può avere insieme.
        let sockets = [(); 32].map(|()| UdpSocket::bind("0.0.0.0:0").unwrap());
        let error = UdpSocket::bind("0.0.0.0:0").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::QuotaExceeded);
        for socket in &sockets {
            socket.send_to(b"ultimo", ECHO).unwrap();
        }
        drop(sockets);
    }
}

fn refusals() {
    // Chi non risponde, chi rifiuta, e indirizzi che non portano ad altri computer.
    let silent = (Ipv4Addr::new(10, 0, 2, 99), 80).into();
    let error = TcpStream::connect_timeout(&silent, Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    for (address, kind) in [
        ("10.0.2.2:81", ErrorKind::ConnectionRefused),
        ("localhost:7", ErrorKind::ConnectionRefused),
        ("127.0.0.2:7", ErrorKind::AddrNotAvailable),
        ("10.0.2.2:0", ErrorKind::AddrNotAvailable),
        ("[::1]:7", ErrorKind::ConnectionRefused),
        ("[fe80::1]:7", ErrorKind::AddrNotAvailable),
    ] {
        let error = TcpStream::connect(address).unwrap_err();
        assert_eq!(error.kind(), kind, "{address}: {error}");
    }
}

/// I nomi e i loro indirizzi sono in network/nova-net-simulator, `names.rs`.
fn names() {
    let mut stream = TcpStream::connect("alias.prova:7").unwrap();
    assert_eq!(stream.peer_addr().unwrap(), ECHO);
    stream.write_all(b"per nome").unwrap();
    let mut data = [0; 8];
    stream.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"per nome");

    let addresses: Vec<_> = "molti.prova:80".to_socket_addrs().unwrap().collect();
    let v4 = [1, 2, 3].map(|last| (Ipv4Addr::new(192, 0, 2, last), 80).into());
    let v6 = [1, 2].map(|last| (Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, last), 80).into());
    assert_eq!(addresses, [&v4[..], &v6].concat());
    let stream = TcpStream::connect("sei.prova:7").unwrap();
    assert_eq!(stream.peer_addr().unwrap(), ECHO_V6);
    let long = "a".repeat(300);
    for (name, kind) in [
        ("nessuno.prova", ErrorKind::NotFound),
        ("due..punti", ErrorKind::InvalidInput),
        (&long, ErrorKind::InvalidInput),
    ] {
        let error = (name, 80).to_socket_addrs().map(drop).unwrap_err();
        assert_eq!(error.kind(), kind, "{name}: {error}");
    }

    // Più traduzioni insieme. Chi non riceve risposta non ferma le altre.
    let silent = thread::spawn(|| "muto.prova:1".to_socket_addrs().map(drop));
    let others = [0, 1, 2].map(|_| thread::spawn(|| "eco.prova:7".to_socket_addrs()));
    for thread in others {
        let addresses: Vec<_> = thread.join().unwrap().unwrap().collect();
        assert_eq!(addresses, [ECHO, ECHO_V6]);
    }
    assert!(!silent.is_finished(), "risposta inattesa");
}

/// La rete simulata non perde messaggi.
fn messages() {
    let socket = bind();
    let local = socket.local_addr().unwrap();
    assert_eq!(local.ip(), Ipv4Addr::UNSPECIFIED);
    assert!(local.port() >= 49152, "porta {local}");
    let mut data = [0; 2000];
    let long: Vec<u8> = (0..1472).map(|index| index as u8).collect();
    for message in [&b"messaggio"[..], &[], &long] {
        assert_eq!(socket.send_to(message, ECHO).unwrap(), message.len());
        let expected = (message.len(), ECHO);
        assert_eq!(socket.peek_from(&mut data).unwrap(), expected);
        assert_eq!(socket.recv_from(&mut data).unwrap(), expected);
        assert_eq!(&data[..message.len()], message);
    }
    // Ciò che non entra va perso, e non finisce nel messaggio successivo.
    socket.send_to(b"tagliato", ECHO).unwrap();
    socket.send_to(b"intero", ECHO).unwrap();
    assert_eq!(socket.recv_from(&mut data[..3]).unwrap().0, 3);
    assert_eq!(&data[..3], b"tag");
    assert_eq!(socket.recv_from(&mut data).unwrap().0, 6);

    for (error, kind) in [
        (socket.send_to(&[0; 1473], ECHO), ErrorKind::InvalidInput),
        (
            socket.send_to(&[], "10.0.2.2:0"),
            ErrorKind::AddrNotAvailable,
        ),
        (
            socket.send_to(&[], "127.0.0.2:7"),
            ErrorKind::AddrNotAvailable,
        ),
        (
            socket.send_to(&[], "[fe80::1]:7"),
            ErrorKind::AddrNotAvailable,
        ),
        (
            socket.send_to(&[], "255.255.255.255:7"),
            ErrorKind::PermissionDenied,
        ),
        (socket.send(&[]), ErrorKind::NotConnected),
    ] {
        assert_eq!(error.unwrap_err().kind(), kind);
    }
    socket.set_nonblocking(true).unwrap();
    let error = socket.recv_from(&mut data).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    socket.set_nonblocking(false).unwrap();
    let short = Duration::from_millis(30);
    socket.set_read_timeout(Some(short)).unwrap();
    let start = Instant::now();
    let error = socket.recv_from(&mut data).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(start.elapsed() >= short);
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();

    // Molti più messaggi di quanti ne entrino nelle file, da un altro thread. Il ricevente può restare
    // indietro, e allora qualcuno si perde: ciascuno attende il precedente.
    let other = socket.try_clone().unwrap();
    let thread = thread::spawn(move || {
        let mut data = [0; 1000];
        for index in 0..100_u32 {
            other.send_to(&[index as u8; 1000], ECHO).unwrap();
            assert_eq!(other.recv(&mut data).unwrap(), 1000);
            assert_eq!(data, [index as u8; 1000]);
        }
    });
    thread.join().unwrap();
    for _ in 0..200 {
        // Non può restare in attesa per sempre, anche se nessuno legge le risposte.
        socket.send_to(&[1; 1400], ECHO).unwrap();
    }

    // Con `connect` si scambiano messaggi con un solo indirizzo, qui per nome.
    let socket = bind();
    socket.connect("eco.prova:7").unwrap();
    assert_eq!(socket.peer_addr().unwrap(), ECHO);
    let address = Ipv4Addr::new(10, 0, 2, 0x56);
    assert_eq!(socket.local_addr().unwrap().ip(), address);
    let port = socket.local_addr().unwrap().port().to_le_bytes();
    socket.send_to(&port, BRIDGE).unwrap();
    socket.send(b"solo da qui").unwrap();
    assert_eq!(socket.recv(&mut data).unwrap(), 11);
    assert_eq!(&data[..11], b"solo da qui");
}

fn bind() -> UdpSocket {
    let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket.set_write_timeout(Some(TIMEOUT)).unwrap();
    socket
}

/// Vero se arrivano messaggi da un indirizzo mai contattato. Li chiede al router, all'indirizzo indicato.
fn is_reachable(router: IpAddr, timeout: Duration) -> bool {
    let target = bind();
    let port = target.local_addr().unwrap().port();
    let socket = bind();
    let mut message = port.to_le_bytes().to_vec();
    message.extend_from_slice(b"sorpresa");
    socket.send_to(&message, (router, 9)).unwrap();
    // L'eco parte dopo, quindi al suo arrivo il messaggio è già passato dal router.
    socket.send_to(b"dopo", (router, 7)).unwrap();
    socket.recv(&mut [0; 8]).unwrap();
    target.set_read_timeout(Some(timeout)).unwrap();
    let mut data = [0; 20];
    match target.recv_from(&mut data) {
        Ok(received) => {
            assert_eq!(received, (8, BRIDGE));
            assert_eq!(&data[..8], b"sorpresa");
            // Può rispondere, e qui il router gli rimanda la risposta.
            message.truncate(2);
            message.extend_from_slice(b"grazie");
            target.send_to(&message, BRIDGE).unwrap();
            assert_eq!(target.recv_from(&mut data).unwrap(), (6, BRIDGE));
            assert_eq!(&data[..6], b"grazie");
            true
        }
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::TimedOut);
            false
        }
    }
}

fn ipv6() {
    let mut stream = connect_to(ECHO_V6);
    let local = stream.local_addr().unwrap().ip();
    let IpAddr::V6(address) = local else {
        panic!("indirizzo {local}");
    };
    // La rete è quella del router; il resto non deve ricordare l'indirizzo della scheda.
    assert_eq!(address.segments()[..4], ROUTER_V6.segments()[..4]);
    assert_ne!(address.octets()[11..13], [0xff, 0xfe]);
    stream.write_all(b"con IPv6").unwrap();
    let mut data = [0; 2000];
    stream.read_exact(&mut data[..8]).unwrap();
    assert_eq!(&data[..8], b"con IPv6");

    // La stessa porta UDP comunica con entrambi i tipi di indirizzi, se nessuno dei due è escluso.
    let socket = UdpSocket::bind("[::]:0").unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    for (remote, length) in [(ECHO, 1472), (ECHO_V6, 1452)] {
        let message = vec![length as u8; length];
        socket.send_to(&message, remote).unwrap();
        assert_eq!(socket.recv_from(&mut data).unwrap(), (length, remote));
        assert_eq!(&data[..length], message);
        let error = socket.send_to(&vec![0; length + 1], remote).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }
    // Un indirizzo IPv4 si può scrivere anche così.
    let mapped = SocketAddr::new(ROUTER.to_ipv6_mapped().into(), 7);
    socket.send_to(b"misto", mapped).unwrap();
    assert_eq!(socket.recv_from(&mut data).unwrap(), (5, ECHO));
    socket.connect(ECHO_V6).unwrap();
    assert_eq!(socket.local_addr().unwrap().ip(), local);
}

/// I programmi dello stesso computer comunicano senza il permesso di farsi raggiungere dagli altri.
fn own_computer() {
    for address in ["localhost:0", "[::1]:0"] {
        let listener = TcpListener::bind(address).unwrap();
        let local = listener.local_addr().unwrap();
        assert!(local.ip().is_loopback(), "{local}");
        let mut client = connect_to(local);
        let (server, remote) = listener.accept().unwrap();
        assert_eq!(server.local_addr().unwrap(), local);
        assert_eq!(client.local_addr().unwrap(), remote);
        // Il doppio dei dati di una fila, in entrambe le direzioni.
        let echo = thread::spawn(move || io::copy(&mut &server, &mut &server).unwrap());
        two_threads(&client);
        client.shutdown(Shutdown::Write).unwrap();
        assert_eq!(client.read(&mut [0; 8]).unwrap(), 0);
        assert_eq!(echo.join().unwrap(), LENGTH as u64);

        // Un messaggio non richiesto arriva, perché viene da questo computer.
        let target = UdpSocket::bind(SocketAddr::new(local.ip(), 8080)).unwrap();
        target.set_read_timeout(Some(TIMEOUT)).unwrap();
        let sender = UdpSocket::bind("[::]:0").unwrap();
        sender.connect(target.local_addr().unwrap()).unwrap();
        sender.send(b"vicino").unwrap();
        let mut data = [0; 8];
        let received = target.recv_from(&mut data).unwrap();
        assert_eq!(received, (6, sender.local_addr().unwrap()));
        assert_eq!(&data[..6], b"vicino");
        let error = target.send_to(b"lontano", ECHO).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrNotAvailable);
    }
}

/// Una connessione sopravvive al cavo scollegato per poco, e il computer chiede di nuovo l'indirizzo.
fn cable() {
    let mut stream = connect();
    let mut stream_v6 = connect_to(ECHO_V6);
    let socket = bind();
    socket.connect(CABLE).unwrap();
    let mut before = [0];
    socket.send(b"scollega").unwrap();
    socket.recv(&mut before).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let start = Instant::now();
    let mut count = before;
    while count == before {
        assert!(start.elapsed() < TIMEOUT, "indirizzo mai richiesto");
        thread::sleep(Duration::from_millis(20));
        // Con il cavo scollegato i messaggi si perdono.
        socket.send(&[]).unwrap();
        let _ = socket.recv(&mut count);
    }
    for stream in [&mut stream, &mut stream_v6] {
        stream.write_all(b"ancora qui").unwrap();
        let mut data = [0; 10];
        stream.read_exact(&mut data).unwrap();
        assert_eq!(&data, b"ancora qui");
    }
}

/// Chiede al router di collegarsi alla porta indicata. Ciò che si scrive arriva da lì, e viceversa.
fn call_back(port: u16) -> TcpStream {
    call_back_from(PUBLIC, port)
}

fn call_back_from(router: IpAddr, port: u16) -> TcpStream {
    let mut stream = connect_to(SocketAddr::new(router, 9));
    stream.write_all(&port.to_le_bytes()).unwrap();
    stream
}

/// Senza il permesso per la rete locale: chi arriva da lì viene comunque accolto.
pub(crate) fn check_listening() {
    // Attende anche l'indirizzo, se serve.
    drop(connect_to(SocketAddr::new(PUBLIC, 7)));
    let error = TcpStream::connect(ECHO).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 8080)).unwrap();
    assert_eq!(listener.local_addr().unwrap().port(), 8080);
    let error = TcpListener::bind((Ipv4Addr::new(10, 0, 2, 0x56), 8080)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    for address in ["127.0.0.2:0", "10.0.2.2:0", "[fe80::1]:0"] {
        let error = TcpListener::bind(address).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrNotAvailable, "{address}");
    }
    listener.set_nonblocking(true).unwrap();
    let error = listener.accept().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    listener.set_nonblocking(false).unwrap();

    // Un piccolo server: un thread per ogni connessione, che risponde in maiuscolo.
    const VISITS: usize = 3;
    let server = thread::spawn(move || {
        for _ in 0..VISITS {
            let (mut stream, remote) = listener.accept().unwrap();
            assert_eq!(remote.ip(), ROUTER);
            assert_eq!(stream.local_addr().unwrap().port(), 8080);
            assert_eq!(stream.peer_addr().unwrap(), remote);
            stream.set_read_timeout(Some(TIMEOUT)).unwrap();
            thread::spawn(move || {
                let mut text = String::new();
                stream.read_to_string(&mut text).unwrap();
                stream.write_all(text.to_uppercase().as_bytes()).unwrap();
            });
        }
        listener
    });
    let mut visitors = [0, 1, 2].map(|_| call_back(8080));
    for (index, visitor) in visitors.iter_mut().enumerate() {
        write!(visitor, "visita {index}").unwrap();
        visitor.shutdown(Shutdown::Write).unwrap();
    }
    for (index, visitor) in visitors.iter_mut().enumerate() {
        let mut text = String::new();
        visitor.read_to_string(&mut text).unwrap();
        assert_eq!(text, format!("VISITA {index}"));
    }

    // Una porta chiusa rifiuta, e si può riaprire subito.
    drop(server.join().unwrap());
    let refused = call_back(8080).read(&mut [0; 8]).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::ConnectionReset);
    let listener = TcpListener::bind("0.0.0.0:8080").unwrap();
    let mut visitor = call_back(8080);
    let (mut stream, _) = listener.accept().unwrap();
    stream.write_all(b"di nuovo").unwrap();
    let mut data = [0; 8];
    visitor.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"di nuovo");

    // Con `::` si accettano entrambi i tipi di indirizzi, con `0.0.0.0` solo IPv4.
    let both = TcpListener::bind("[::]:8081").unwrap();
    for (router, local) in [
        (PUBLIC, IpAddr::V4(ROUTER)),
        (PUBLIC_V6, IpAddr::V6(ROUTER_V6)),
    ] {
        let mut visitor = call_back_from(router, 8081);
        let (mut stream, remote) = both.accept().unwrap();
        assert_eq!(remote.ip(), local);
        stream.write_all(b"a tutti").unwrap();
        visitor.read_exact(&mut data[..7]).unwrap();
        assert_eq!(&data[..7], b"a tutti");
    }
    let mut refused = call_back_from(PUBLIC_V6, 8080);
    let error = refused.read(&mut data).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ConnectionReset);

    assert!(is_reachable(PUBLIC, TIMEOUT), "messaggio mai arrivato");
    let socket = UdpSocket::bind("0.0.0.0:8080").unwrap();
    assert_eq!(socket.local_addr().unwrap().port(), 8080);
    let error = UdpSocket::bind("0.0.0.0:8080").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    println!("Connessioni in ingresso accettate con il permesso");
}
