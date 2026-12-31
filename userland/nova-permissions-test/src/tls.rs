//! Connessioni cifrate di un'applicazione. Il server è network/nova-net-simulator, `tls.rs`, e il nome decide quale
//! errore commette: i valori vanno cambiati insieme.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};

use nova_repository_client::{Address, Error};
use nova_tls::{Client, Stream};

use crate::connections::connect_to;

const AUTHORITY: &[u8] =
    include_bytes!("../../../network/nova-net-simulator/certificates/radice.der");
const PORT: u16 = 443;
const TIMEOUT: Duration = Duration::from_secs(20);
const REFUSED: [&str; 7] = [
    "scaduto.prova",
    "ignoto.prova",
    "altro.prova",
    "debole.prova",
    "abusivo.prova",
    "manomesso.prova",
    "falso.prova",
];

fn connect(client: &Client, name: &str) -> std::io::Result<Stream<TcpStream>> {
    let address = (name, PORT).to_socket_addrs().unwrap().next().unwrap();
    client.connect(name, connect_to(address))
}

pub(crate) fn check() {
    let client = Client::trusting(&[AUTHORITY]).unwrap();
    let start = Instant::now();
    let mut stream = connect(&client, "tls.prova").unwrap();
    println!("TLS: accordo in {} ms", start.elapsed().as_millis());
    let data: Vec<u8> = (0..60_000_u32).map(|index| index as u8).collect();
    let mut answer = vec![0; data.len()];
    // Meno di quanto entra nelle file lungo il percorso, che altrimenti si riempirebbero in entrambe le direzioni.
    for (data, answer) in data.chunks(4000).zip(answer.chunks_mut(4000)) {
        stream.write_all(data).unwrap();
        stream.read_exact(answer).unwrap();
    }
    assert!(answer == data, "dati errati");
    stream.finish().unwrap();
    assert_eq!(stream.read(&mut answer).unwrap(), 0);

    for name in REFUSED {
        let Err(error) = connect(&client, name) else {
            panic!("{name} accettato");
        };
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{name}: {error}");
    }
    // Chi si fida solo delle autorità pubbliche non accetta quella di prova.
    let public = Client::public().unwrap();
    let error = connect(&public, "tls.prova").err().unwrap();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let router = SocketAddr::from((Ipv4Addr::new(10, 0, 2, 2), PORT));
    client.connect("10.0.2.2", connect_to(router)).unwrap();

    let mut stream = connect(&client, "alterato.prova").unwrap();
    stream.write_all(b"prova").unwrap();
    let error = stream.read(&mut answer).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let mut stream = connect(&client, "tagliato.prova").unwrap();
    stream.write_all(b"prova").unwrap();
    stream.read_exact(&mut answer[..5]).unwrap();
    let error = stream.read(&mut answer).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnexpectedEof, "{error}");
    println!("Connessioni cifrate provate");
    check_archives();
}

/// Un archivio con il certificato revocato non riceve nemmeno la richiesta. Il server la rimanda indietro: agli altri si
/// arriva, ma la risposta non è quella di un archivio.
fn check_archives() {
    let get = |name: &str| {
        let address = Address::parse(&format!("https://{name}")).unwrap();
        let address = address.trusting(AUTHORITY);
        let end = Instant::now() + TIMEOUT;
        loop {
            let error = address.get("indice").err().unwrap();
            // Come in `connect_to`: il router sta ancora chiudendo le connessioni di prima.
            let is_busy = matches!(&error, Error::Network(error) if error.kind() == ErrorKind::ConnectionRefused);
            if !is_busy || Instant::now() >= end {
                return error;
            }
            thread::sleep(Duration::from_millis(50));
        }
    };
    let error = get("revocato.prova");
    assert!(
        matches!(&error, Error::Network(error) if error.kind() == ErrorKind::InvalidData),
        "{error:?}"
    );
    for name in ["garantito.prova", "tls.prova"] {
        let error = get(name);
        assert!(matches!(error, Error::Response), "{name}: {error:?}");
    }
    println!("Archivio con il certificato revocato rifiutato");
}
