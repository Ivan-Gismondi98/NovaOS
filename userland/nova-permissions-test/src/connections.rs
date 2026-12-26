//! Rete di un'applicazione, usata soltanto con `std::net`.

use std::io::{ErrorKind, Read, Write};
use std::net::{
    Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs, UdpSocket,
};
use std::os::nova::take_service;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Router simulato, che rimanda indietro ciò che riceve alla porta 7. Lo stesso valore è in
/// tools/nova-dev, `network.rs`: vanno cambiati insieme.
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
const ECHO: SocketAddrV4 = SocketAddrV4::new(ROUTER, 7);
/// Porta del router che si collega a sua volta a chi glielo chiede, o gli invia un messaggio.
const BRIDGE: SocketAddrV4 = SocketAddrV4::new(ROUTER, 9);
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

pub(crate) fn check() {
    let mut stream = connect();
    exchange(&mut stream);
    options(&mut stream);
    two_threads(&stream);
    drop(stream);
    ends();
    refusals();
    names();
    messages();
    let error = UdpSocket::bind("0.0.0.0:8080").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(!is_reachable(), "messaggio non richiesto");
    let error = TcpListener::bind("0.0.0.0:0").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    println!("Rete usata da un'applicazione con il permesso");
}

/// Il sistema può essere partito da poco, e non avere ancora un indirizzo.
fn connect() -> TcpStream {
    connect_to(ECHO)
}

fn connect_to(remote: SocketAddrV4) -> TcpStream {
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
    assert_eq!(stream.peer_addr().unwrap(), ECHO.into());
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

fn refusals() {
    // Chi non risponde, chi rifiuta, un indirizzo di questo computer e IPv6.
    let silent = (Ipv4Addr::new(10, 0, 2, 99), 80).into();
    let error = TcpStream::connect_timeout(&silent, Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    for (address, kind) in [
        ("10.0.2.2:80", ErrorKind::ConnectionRefused),
        ("127.0.0.1:7", ErrorKind::AddrNotAvailable),
        ("localhost:7", ErrorKind::AddrNotAvailable),
        ("10.0.2.2:0", ErrorKind::AddrNotAvailable),
        ("[::1]:7", ErrorKind::NetworkUnreachable),
    ] {
        let error = TcpStream::connect(address).unwrap_err();
        assert_eq!(error.kind(), kind, "{address}: {error}");
    }
}

/// I nomi e i loro indirizzi sono in network/nova-net-simulator, `names.rs`.
fn names() {
    let mut stream = TcpStream::connect("alias.prova:7").unwrap();
    assert_eq!(stream.peer_addr().unwrap(), ECHO.into());
    stream.write_all(b"per nome").unwrap();
    let mut data = [0; 8];
    stream.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"per nome");

    let addresses: Vec<_> = "molti.prova:80".to_socket_addrs().unwrap().collect();
    let expected = [1, 2, 3].map(|last| (Ipv4Addr::new(192, 0, 2, last), 80).into());
    assert_eq!(addresses, expected);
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
        assert_eq!(addresses, [ECHO.into()]);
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
        let expected = (message.len(), ECHO.into());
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
            socket.send_to(&[], "127.0.0.1:7"),
            ErrorKind::AddrNotAvailable,
        ),
        (
            socket.send_to(&[], "[::1]:7"),
            ErrorKind::NetworkUnreachable,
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
    assert_eq!(socket.peer_addr().unwrap(), ECHO.into());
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

/// Vero se arrivano messaggi da un indirizzo mai contattato.
fn is_reachable() -> bool {
    let target = bind();
    let port = target.local_addr().unwrap().port();
    let socket = bind();
    let mut message = port.to_le_bytes().to_vec();
    message.extend_from_slice(b"sorpresa");
    socket.send_to(&message, BRIDGE).unwrap();
    // L'eco parte dopo, quindi al suo arrivo il messaggio è già passato.
    socket.send_to(b"dopo", ECHO).unwrap();
    socket.recv(&mut [0; 8]).unwrap();
    target
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut data = [0; 20];
    match target.recv_from(&mut data) {
        Ok(received) => {
            assert_eq!(received, (8, BRIDGE.into()));
            assert_eq!(&data[..8], b"sorpresa");
            true
        }
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::TimedOut);
            false
        }
    }
}

/// Chiede al router di collegarsi alla porta indicata. Ciò che si scrive arriva da lì, e viceversa.
fn call_back(port: u16) -> TcpStream {
    let mut stream = connect_to(BRIDGE);
    stream.write_all(&port.to_le_bytes()).unwrap();
    stream
}

pub(crate) fn check_listening() {
    // Attende anche l'indirizzo, se serve.
    drop(connect());
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 8080)).unwrap();
    assert_eq!(listener.local_addr().unwrap().port(), 8080);
    let error = TcpListener::bind((Ipv4Addr::new(10, 0, 2, 0x56), 8080)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    for address in ["127.0.0.1:0", "10.0.2.2:0", "[::]:0"] {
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

    assert!(is_reachable(), "messaggio mai arrivato");
    let socket = UdpSocket::bind("0.0.0.0:8080").unwrap();
    assert_eq!(socket.local_addr().unwrap().port(), 8080);
    let error = UdpSocket::bind("0.0.0.0:8080").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    println!("Connessioni in ingresso accettate con il permesso");
}
