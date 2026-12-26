//! Prove del servizio di rete. Questo programma fa le veci del gestore dei servizi.

use core::net::{Ipv4Addr, SocketAddr};
use core::time::Duration;

use nova_ethernet_driver::MANIFEST;
use nova_net_client::{Access, Error, Network, Stream};
use nova_net_protocol::stream::{CAPACITY, LENGTH as MEMORY};
use nova_net_protocol::{PROTOCOL, Refusal, encode_address, reply};
use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Event, Message, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::process::{Outcome, Process, Program};
use nova_supervision::{CLIENT, PROTOCOL as SUPERVISION, READY, RESOURCES};

use super::{ECHO, LENGTH, LOCAL, REQUESTS, TIMEOUT, content, report};
use crate::drivers::Session;
use crate::ipc::ok;

/// Connessioni concesse a ogni client e in tutto.
const PER_CLIENT: usize = 8;
const TOTAL: usize = 16;

struct Running {
    owner: Channel,
    process: Process,
}

impl Running {
    fn start(session: &Session, program: &Program) -> Self {
        let [owner, far] = ok(Channel::pair());
        let process = ok(program.start(1500, [0; 2], Some(far.0)));
        let running = Self { owner, process };
        running.send(RESOURCES, session.connect(MANIFEST.name));
        let received = ok(running.owner.receive(&mut [], Some(TIMEOUT)));
        assert!(
            (received.protocol, received.kind) == (SUPERVISION, READY),
            "servizio di rete non pronto"
        );
        running
    }

    fn send(&self, kind: u32, channel: Channel) {
        let mut message = Message {
            protocol: SUPERVISION,
            kind,
            handles: [Some(channel.0), None, None, None],
            ..Message::default()
        };
        ok(self.owner.send(&mut message, None));
    }

    fn connect(&self) -> Channel {
        let [near, far] = ok(Channel::pair());
        self.send(CLIENT, far);
        near
    }

    fn end(&self) -> Option<Outcome> {
        ok(wait(&[&self.process.0], Some(TIMEOUT)));
        ok(self.process.outcome())
    }
}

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
    let service = Running::start(&session, program);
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
    let service = Running::start(&session, program);
    let network = Network(service.connect());
    configure(&network);
    echo(&mut open(&network), 1000);
    let _ = nova_rt::log_format(format_args!(
        "Rete di nuovo utilizzabile dopo {} millisecondi",
        (nova_rt::now() - start).as_millis()
    ));

    // Senza driver il servizio termina, e segnala un errore perché il gestore lo riavvii.
    let mut stream = open(&network);
    session.close(card);
    assert!(
        service.end() == Some(Outcome::Exited(1)),
        "servizio attivo senza scheda"
    );
    assert!(stream.receive(&mut [0; 8], Some(TIMEOUT)) == Err(Error::Unavailable));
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
