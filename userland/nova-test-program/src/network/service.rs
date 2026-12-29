//! Prove del servizio di rete. Questo programma fa le veci del gestore dei servizi.

use core::net::{Ipv4Addr, SocketAddr};
use core::time::Duration;

use nova_ethernet_driver::MANIFEST;
use nova_net_client::{Access, Error, Network, Stream};
use nova_net_protocol::stream::{CAPACITY, LENGTH as MEMORY};
use nova_net_protocol::{PROTOCOL, Refusal, encode_address, reply};
use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Message};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{Priority, Program};

use super::{ECHO, LENGTH, LOCAL, REQUESTS, TIMEOUT, content, report};
use crate::drivers::Session;
use crate::ipc::ok;
use crate::serving::{Running, group};

/// Connessioni concesse a ogni client e in tutto.
const PER_CLIENT: usize = 32;
const TOTAL: usize = 48;
/// Memoria del servizio, la stessa di `network/nova-network-service/servizio.txt`.
const PAGES: u64 = 3600;

/// L'errore indica la riga della prova che ha chiamato questa funzione.
#[track_caller]
fn done<T>(result: Result<T, Error>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            let _ = nova_rt::log_format(format_args!("Errore del servizio di rete: {error:?}"));
            panic!("servizio di rete non utilizzabile")
        }
    }
}

fn open(network: &Network) -> Stream {
    done(network.connect(ECHO, Some(TIMEOUT)))
}

/// Attende che si liberi un posto.
fn open_when_possible(network: &Network) -> Stream {
    let end = nova_rt::now() + TIMEOUT;
    loop {
        match network.connect(ECHO, Some(TIMEOUT)) {
            Err(Error::Refused(Refusal::Full)) if nova_rt::now() < end => {
                ok(nova_rt::sleep(Duration::from_millis(5)));
            }
            stream => return done(stream),
        }
    }
}

/// Invia dati all'eco e controlla che tornino uguali.
fn echo(stream: &mut Stream, length: usize) {
    // Meno di quanto entra nella memoria condivisa: il programma non si blocca inviando.
    const WINDOW: usize = CAPACITY as usize / 2;
    let (mut sent, mut received) = (0, 0);
    while received < length {
        while sent < length && sent - received < WINDOW {
            let count = (length - sent).min(1000);
            let data: [u8; 1000] = core::array::from_fn(|index| content(sent + index));
            sent += done(stream.send(&data[..count], Some(TIMEOUT)));
        }
        let mut data = [0; 1000];
        let count = done(stream.receive(&mut data, Some(TIMEOUT)));
        assert!(count > 0, "connessione conclusa");
        for byte in &data[..count] {
            assert!(*byte == content(received), "eco diversa");
            received += 1;
        }
    }
}

pub(super) fn check(session: Session, program: &Program, card: &Device) {
    let service = Running::start_with(
        [Some(group(Some(session.connect(MANIFEST.name))))],
        program,
        Priority::Inherited,
        PAGES,
    );
    let network = Network(service.connect());
    configure(&network);
    measure(&network);
    conclude(&network);
    let _ = nova_rt::log("Servizio di rete provato");
    fill(&service, &network);
    let _ = nova_rt::log("Limiti delle connessioni provati");
    misbehave(&service);
    let _ = nova_rt::log("Client difettosi del servizio provati");

    // Il servizio si interrompe: chi lo usa lo viene a sapere, e un altro ne prende il posto.
    let mut stream = open_when_possible(&network);
    ok(service.process.stop());
    assert!(service.end().is_some(), "servizio ancora attivo");
    let lost = stream.receive(&mut [0; 8], Some(TIMEOUT));
    assert!(lost == Err(Error::Unavailable), "fine non segnalata");
    assert!(network.status() == Err(Error::Unavailable));
    let start = nova_rt::now();
    let service = Running::start_with(
        [Some(group(Some(session.connect(MANIFEST.name))))],
        program,
        Priority::Inherited,
        PAGES,
    );
    let network = Network(service.connect());
    configure(&network);
    echo(&mut open(&network), 1000);
    let _ = nova_rt::log_format(format_args!(
        "Rete di nuovo utilizzabile dopo {} millisecondi",
        (nova_rt::now() - start).as_millis()
    ));

    // Senza scheda il servizio continua, come con un cavo scollegato: il computer comunica ancora con sé stesso.
    let _stream = open(&network);
    session.close(card);
    let end = nova_rt::now() + TIMEOUT;
    while done(network.status()).is_connected {
        assert!(nova_rt::now() < end, "scheda ancora in uso");
        ok(nova_rt::sleep(Duration::from_millis(5)));
    }
    talk_to_itself(&network);
    let outcome = ok(service.process.outcome());
    assert!(outcome.is_none(), "servizio interrotto senza scheda");
    ok(service.process.stop());
}

fn talk_to_itself(network: &Network) {
    let local = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0);
    let listener = done(network.listen(local));
    let remote = SocketAddr::new(local.ip(), listener.port());
    let mut near = done(network.connect(remote, Some(TIMEOUT)));
    let mut accepted = done(listener.accept(Some(TIMEOUT)));
    assert!(done(near.send(b"locale", Some(TIMEOUT))) == 6);
    let mut data = [0; 6];
    let end = nova_rt::now() + TIMEOUT;
    while done(accepted.connection.receive(&mut data)).is_none() {
        assert!(nova_rt::now() < end, "dati locali non ricevuti");
        ok(nova_rt::sleep(Duration::from_millis(5)));
    }
    assert!(data == *b"locale");
}

/// Attende l'indirizzo. Fino ad allora le connessioni sono rifiutate.
fn configure(network: &Network) {
    let end = nova_rt::now() + TIMEOUT;
    let (address, prefix) = loop {
        assert!(nova_rt::now() < end, "indirizzo non assegnato");
        if let Some(address) = done(network.status()).address {
            break address;
        }
        ok(nova_rt::sleep(Duration::from_millis(5)));
    };
    assert!(
        address.octets() == LOCAL && prefix == 24,
        "indirizzo errato"
    );
}

fn measure(network: &Network) {
    let mut stream = open(network);
    echo(&mut stream, 1);
    let start = nova_rt::now();
    for _ in 0..REQUESTS {
        echo(&mut stream, 1);
    }
    let short = nova_rt::now() - start;
    let start = nova_rt::now();
    echo(&mut stream, LENGTH);
    report("tramite il servizio", short, nova_rt::now() - start);
}

/// Fine di una connessione, attese scadute e indirizzi non utilizzabili.
fn conclude(network: &Network) {
    let mut stream = open(network);
    let silence = stream.receive(&mut [0; 8], Some(Duration::from_millis(50)));
    assert!(silence == Err(Error::TimedOut), "dati inattesi");
    assert!(done(stream.send(b"ultimi dati", Some(TIMEOUT))) == 11);
    done(stream.finish());
    let mut received = 0;
    let mut data = [0; 32];
    // L'eco rimanda tutto e poi conclude a sua volta.
    loop {
        match done(stream.receive(&mut data[received..], Some(TIMEOUT))) {
            0 => break,
            count => received += count,
        }
    }
    assert!(data[..received] == *b"ultimi dati", "dati persi alla fine");

    for remote in [
        SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 80),
        SocketAddr::new(Ipv4Addr::BROADCAST.into(), 80),
        SocketAddr::new(ECHO.ip(), 0),
    ] {
        let refused = network.connect(remote, Some(TIMEOUT)).err();
        assert!(refused == Some(Error::Refused(Refusal::Address)));
    }
}

/// Limiti per client e in tutto. I posti si liberano quando il programma lascia le connessioni o il
/// servizio.
fn fill(service: &Running, network: &Network) {
    let full = Some(Error::Refused(Refusal::Full));
    let other = Network(service.connect());
    // Un canale ottenuto da un altro client ha limiti propri.
    let third = done(network.share(Access::ALL));
    let mut own: [Stream; PER_CLIENT] = core::array::from_fn(|_| open_when_possible(network));
    assert!(network.connect(ECHO, Some(TIMEOUT)).err() == full);
    let mut others: [Stream; TOTAL - PER_CLIENT] =
        core::array::from_fn(|_| open_when_possible(&other));
    assert!(third.connect(ECHO, Some(TIMEOUT)).err() == full);
    for stream in own.iter_mut().chain(&mut others) {
        echo(stream, 100);
    }
    drop(own);
    echo(&mut open_when_possible(&third), 100);
    // Senza il canale del client le sue connessioni si chiudono.
    drop(other);
    for stream in &mut others {
        let end = stream.receive(&mut [0; 8], Some(TIMEOUT));
        assert!(end == Err(Error::Unavailable), "connessione ancora aperta");
    }
}

/// Richieste e memorie errate danneggiano solo chi le usa.
fn misbehave(service: &Running) {
    let healthy = Network(service.connect());
    let mut witness = open_when_possible(&healthy);
    let channel = service.connect();
    let ask = |kind, data: &[u8]| {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        ok(channel.send(&mut message, None));
        ok(channel.receive(&mut [0; 64], Some(TIMEOUT)))
    };
    for (kind, data) in [
        (0, &[][..]),
        (1, &[0]),
        (2, &[0; 5]),
        (3, &[4]),
        (9, &[1; 40]),
    ] {
        assert!(
            ask(kind, data).kind == reply::REFUSED,
            "richiesta errata accettata"
        );
    }
    // Contatori, poi intenzioni del programma, con valori impossibili.
    for (offset, value) in [(0, CAPACITY + 1), (0, u32::MAX), (192, 1), (320, 3)] {
        let received = ask(2, &encode_address(ECHO));
        let [Some(memory), Some(wake), Some(life), None] = received.handles else {
            panic!("connessione non concessa");
        };
        let memory = ok(SharedMemory(memory).map(true));
        assert!(memory.length() == MEMORY, "memoria errata");
        memory.store(offset, value);
        ok(Event(wake).signal());
        // Il servizio lascia la connessione.
        let life = Channel(life);
        let end = loop {
            if let Err(error) = life.receive(&mut [], Some(TIMEOUT)) {
                break error;
            }
        };
        assert!(end == CallError::Closed, "connessione difettosa accettata");
        echo(&mut witness, 100);
    }
}
