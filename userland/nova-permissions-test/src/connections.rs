//! Rete di un'applicazione, usata soltanto con `std::net`.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream};
use std::os::nova::take_service;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Eco realizzata da QEMU. Lo stesso valore è in tools/nova-dev, `vm.rs`: vanno cambiati insieme.
const ECHO: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(10, 0, 2, 100), 7);
const TIMEOUT: Duration = Duration::from_secs(20);
/// Byte scambiati da due thread: più di quanti ne contengano le file.
const LENGTH: usize = 200_000;

pub(crate) fn check_denied() {
    let error = TcpStream::connect(ECHO).unwrap_err();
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
    println!("Rete usata da un'applicazione con il permesso");
}

/// Il sistema può essere partito da poco, e non avere ancora un indirizzo.
fn connect() -> TcpStream {
    let start = Instant::now();
    loop {
        match TcpStream::connect(ECHO) {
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
    assert_eq!(local.ip(), Ipv4Addr::new(10, 0, 2, 15));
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
    // Chi non risponde, un indirizzo di questo computer, IPv6 e un nome.
    let silent = (Ipv4Addr::new(10, 0, 2, 99), 80).into();
    let error = TcpStream::connect_timeout(&silent, Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    for (address, kind) in [
        ("127.0.0.1:7", ErrorKind::AddrNotAvailable),
        ("10.0.2.100:0", ErrorKind::AddrNotAvailable),
        ("[::1]:7", ErrorKind::NetworkUnreachable),
        ("esempio.it:80", ErrorKind::Unsupported),
    ] {
        let error = TcpStream::connect(address).unwrap_err();
        assert_eq!(error.kind(), kind, "{address}: {error}");
    }
}
