//! Prove del driver della scheda di rete, avviato dal gestore dei dispositivi, dei protocolli e del
//! servizio di rete.
//!
//! La rete è simulata da QEMU, senza contatti con quella del computer. Risponde come farebbe un router
//! all'indirizzo 10.0.2.2.

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use nova_ethernet::{Address, HEADER, MAX_PACKET, PORT_LENGTH, PROTOCOL, SLOTS, reply};
use nova_ethernet_driver::MANIFEST;
use nova_ethernet_port::{Interface, InterfaceError, Port};
use nova_net_stack::{Connection, Link, Stack, State};
use nova_rt::CallError;
use nova_rt::device::Device;
use nova_rt::ipc::{Event, Message, wait};
use nova_rt::memory::SharedMemory;
use nova_rt::process::Program;

use crate::drivers::Session;
use crate::ipc::{channel, ok};

mod service;

// Lo stesso valore è in tools/nova-dev, `vm.rs`: vanno cambiati insieme.
const ADDRESS: Address = Address([0x52, 0x54, 0, 0x4e, 0x4f, 0x56]);
const LOCAL: [u8; 4] = [10, 0, 2, 15];
const ROUTER: [u8; 4] = [10, 0, 2, 2];
const TIMEOUT: Duration = Duration::from_secs(10);
/// Tempo entro cui una risposta arriva di sicuro, se arriva.
const SILENCE: Duration = Duration::from_millis(200);
/// Eco TCP realizzata da QEMU. Lo stesso valore è in tools/nova-dev, `vm.rs`: vanno cambiati insieme.
const ECHO: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 2, 100)), 7);
/// Quantità di dati e numero di richieste nelle misure con TCP.
const LENGTH: usize = 256 * 1024;
const REQUESTS: u32 = 64;
const BROADCAST: [u8; 6] = [0xff; 6];

fn done<T, E>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("scheda di rete non utilizzabile"),
    }
}

fn send(port: &mut Port, packet: &[u8]) {
    let end = nova_rt::now() + TIMEOUT;
    while !done(port.send(packet)) {
        let left = end.saturating_sub(nova_rt::now());
        ok(port.notify());
        ok(wait(&[port.event()], Some(left)));
    }
}

/// Attende il prossimo pacchetto accettato da `filter`.
fn receive(
    port: &mut Port,
    timeout: Duration,
    mut filter: impl FnMut(&[u8]) -> bool,
) -> Option<([u8; MAX_PACKET], usize)> {
    let end = nova_rt::now() + timeout;
    let mut packet = [0; MAX_PACKET];
    loop {
        while let Some(length) = done(port.receive(&mut packet)) {
            if filter(&packet[..length]) {
                ok(port.notify());
                return Some((packet, length));
            }
        }
        ok(port.notify());
        let left = end.saturating_sub(nova_rt::now());
        if left.is_zero() || wait(&[port.event()], Some(left)).is_err() {
            return None;
        }
    }
}

/// Domanda "chi ha l'indirizzo del router?".
fn question() -> [u8; 42] {
    let mut packet = [0; 42];
    packet[..6].copy_from_slice(&BROADCAST);
    packet[6..12].copy_from_slice(&ADDRESS.0);
    // ARP, Ethernet, IPv4, lunghezze degli indirizzi, domanda.
    packet[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
    packet[22..28].copy_from_slice(&ADDRESS.0);
    packet[28..32].copy_from_slice(&LOCAL);
    packet[38..42].copy_from_slice(&ROUTER);
    packet
}

fn is_answer(packet: &[u8]) -> bool {
    packet.len() >= 42
        && packet[..6] == ADDRESS.0
        && packet[12..14] == [8, 6]
        && packet[20..22] == [0, 2]
        && packet[28..32] == ROUTER
}

/// Indirizzo della scheda del router.
fn find_router(port: &mut Port) -> [u8; 6] {
    send(port, &question());
    match receive(port, TIMEOUT, is_answer) {
        Some((packet, _)) => core::array::from_fn(|index| packet[22 + index]),
        None => panic!("nessuna risposta dal router"),
    }
}

fn checksum(data: &[u8]) -> [u8; 2] {
    let (pairs, rest) = data.as_chunks::<2>();
    let mut sum: u32 = pairs
        .iter()
        .map(|pair| u32::from(u16::from_be_bytes(*pair)))
        .sum();
    if let [last] = rest {
        sum += u32::from(*last) << 8;
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    (!(sum as u16)).to_be_bytes()
}

/// Richiesta di eco al router, lunga `length` byte in tutto.
fn echo(router: [u8; 6], number: u16, length: usize) -> [u8; MAX_PACKET] {
    let mut packet = [0; MAX_PACKET];
    packet[..6].copy_from_slice(&router);
    packet[6..12].copy_from_slice(&ADDRESS.0);
    packet[12..14].copy_from_slice(&[8, 0]);
    let ip = &mut packet[HEADER..length];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&((length - HEADER) as u16).to_be_bytes());
    ip[8] = 64;
    // ICMP.
    ip[9] = 1;
    ip[12..16].copy_from_slice(&LOCAL);
    ip[16..20].copy_from_slice(&ROUTER);
    let sum = checksum(&ip[..20]);
    ip[10..12].copy_from_slice(&sum);
    let icmp = &mut ip[20..];
    icmp[0] = 8;
    icmp[6..8].copy_from_slice(&number.to_be_bytes());
    for (index, byte) in icmp[8..].iter_mut().enumerate() {
        *byte = (index * 7 + usize::from(number)) as u8;
    }
    let sum = checksum(icmp);
    icmp[2..4].copy_from_slice(&sum);
    packet
}

const ECHO_NUMBER: usize = HEADER + 26;
const ECHO_DATA: usize = HEADER + 28;

fn is_echo(packet: &[u8]) -> bool {
    packet.len() >= ECHO_DATA && packet[12..14] == [8, 0] && packet[23] == 1 && packet[34] == 0
}

pub(crate) fn use_network(handle: u64) {
    let received = ok(channel(handle).receive(&mut [], None));
    let [Some(manager), Some(driver), Some(card), Some(service)] = received.handles else {
        panic!("risorse assenti");
    };
    let (manager, driver, card) = (Program(manager), Program(driver), Device(card));
    let session = Session::start(&manager, &card);
    session.add_driver(&MANIFEST, &driver, [0; 2]);
    let interface = Interface::new(session.connect(MANIFEST.name));
    let end = nova_rt::now() + TIMEOUT;
    loop {
        let description = done(interface.describe());
        assert!(description.address == ADDRESS, "indirizzo errato");
        if description.connected {
            break;
        }
        // Una scheda fisica concorda prima la velocità con l'altro capo del cavo.
        assert!(nova_rt::now() < end, "cavo scollegato");
        ok(nova_rt::sleep(Duration::from_millis(10)));
    }

    let mut port = done(interface.open());
    let router = find_router(&mut port);
    exchange(&mut port, router);
    let _ = nova_rt::log("Pacchetti scambiati");
    flood(&mut port, router);
    let _ = nova_rt::log("Pacchetti in eccesso provati");
    let port = replace(&session, &interface, port);
    let _ = nova_rt::log("Porte sostituite");
    misbehave(&session, &interface, port);
    let _ = nova_rt::log("Client difettosi provati");
    // Il driver può accorgersi dopo questa richiesta che il client precedente non c'è più.
    let mut port = loop {
        match interface.open() {
            Err(InterfaceError::Busy) => ok(nova_rt::sleep(Duration::from_millis(1))),
            port => break done(port),
        }
    };
    find_router(&mut port);
    measure(&mut port, router);
    use_protocols(port);
    drop(interface);
    service::check(session, &Program(service), &card);
}

/// Pacchetti di ogni lunghezza tornano uguali.
fn exchange(port: &mut Port, router: [u8; 6]) {
    let lengths = [
        ECHO_DATA,
        ECHO_DATA + 1,
        60,
        61,
        513,
        MAX_PACKET - 1,
        MAX_PACKET,
    ];
    for (number, length) in lengths.into_iter().enumerate() {
        let request = echo(router, number as u16, length);
        send(port, &request[..length]);
        let Some((answer, received)) = receive(port, TIMEOUT, is_echo) else {
            panic!("nessuna eco");
        };
        // Un pacchetto corto può arrivare allungato fino al minimo di Ethernet.
        assert!(received >= length, "eco troppo corta");
        assert!(answer[..6] == ADDRESS.0 && answer[6..12] == router);
        assert!(
            answer[ECHO_NUMBER..length] == request[ECHO_NUMBER..length],
            "eco diversa dalla richiesta"
        );
    }
}

/// Più pacchetti di quanti la porta ne contenga. Chi non legge perde i pacchetti ma non ferma nulla.
fn flood(port: &mut Port, router: [u8; 6]) {
    const COUNT: u16 = 5 * SLOTS as u16;
    for number in 0..COUNT {
        send(port, &echo(router, number, 100)[..100]);
    }
    ok(port.notify());
    ok(nova_rt::sleep(SILENCE));
    let mut received = 0;
    let mut next = 0;
    while receive(port, SILENCE, |packet| {
        is_echo(packet) && {
            let number = u16::from_be_bytes([packet[ECHO_NUMBER], packet[ECHO_NUMBER + 1]]);
            assert!(number >= next && number < COUNT, "ordine errato");
            next = number + 1;
            true
        }
    })
    .is_some()
    {
        received += 1;
    }
    assert!(received >= SLOTS, "pacchetti mancanti");
    find_router(port);
}

/// Una sola porta alla volta, che passa al client successivo quando il precedente la lascia.
fn replace(session: &Session, interface: &Interface, port: Port) -> Port {
    let other = Interface::new(session.connect(MANIFEST.name));
    assert!(done(other.describe()).address == ADDRESS);
    assert!(other.open().err() == Some(InterfaceError::Busy));
    // Una nuova porta dello stesso client toglie valore alla vecchia.
    let mut old = port;
    let mut port = done(interface.open());
    done(old.send(&question()));
    ok(old.notify());
    assert!(receive(&mut old, SILENCE, is_answer).is_none());
    drop(old);
    find_router(&mut port);
    assert!(other.open().err() == Some(InterfaceError::Busy));

    drop((other, port));
    let mut port = done(interface.open());
    for _ in 0..20 {
        port = done(interface.open());
    }
    find_router(&mut port);
    port
}

/// Richieste e porte errate non interrompono il driver.
fn misbehave(session: &Session, interface: &Interface, port: Port) {
    drop(port);
    for (kind, data) in [(0, &[][..]), (1, &[0]), (2, &[0]), (3, &[]), (99, &[1; 40])] {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        ok(interface.channel().send(&mut message, None));
        let received = ok(interface.channel().receive(&mut [], Some(TIMEOUT)));
        assert!(
            received.kind == reply::REFUSED,
            "richiesta errata accettata"
        );
    }
    // Contatori impossibili, poi lunghezze impossibili, scritti direttamente nella memoria.
    for (offset, value) in [(0, SLOTS + 1), (0, u32::MAX), (192, 1), (0, 1)] {
        let mut message = Message {
            protocol: PROTOCOL,
            kind: nova_ethernet::OPEN,
            ..Message::default()
        };
        ok(interface.channel().send(&mut message, None));
        let received = ok(interface.channel().receive(&mut [], Some(TIMEOUT)));
        let [Some(memory), Some(wake), Some(_), None] = received.handles else {
            panic!("porta non concessa");
        };
        let memory = ok(SharedMemory(memory).map(true));
        assert!(memory.length() == PORT_LENGTH, "memoria errata");
        memory.store(offset, value);
        ok(Event(wake).signal());
        // Il driver risponde ancora.
        done(interface.describe());
    }
    // Una porta usata male si chiude: un altro client ne può aprire una.
    let other = Interface::new(session.connect(MANIFEST.name));
    find_router(&mut done(other.open()));
}

/// Tempi a scopo informativo: in una macchina emulata non provano nulla sull'hardware.
fn measure(port: &mut Port, router: [u8; 6]) {
    const REQUESTS: u16 = 64;
    let [short, long] = [60, MAX_PACKET].map(|length| {
        let start = nova_rt::now();
        for number in 0..REQUESTS {
            send(port, &echo(router, number, length)[..length]);
            assert!(receive(port, TIMEOUT, is_echo).is_some(), "nessuna eco");
        }
        (nova_rt::now() - start).as_micros() / u128::from(REQUESTS)
    });
    let _ = nova_rt::log_format(format_args!(
        "Microsecondi per un'eco: {short} con 60 byte, {long} con {MAX_PACKET}"
    ));
}

/// Contenuto delle eco TCP.
fn content(index: usize) -> u8 {
    ((index * 31) >> 3) as u8
}

struct Card(Port);

impl Link for Card {
    fn has_room(&self) -> bool {
        done(self.0.has_room())
    }

    fn send(&mut self, packet: &[u8]) {
        assert!(done(self.0.send(packet)), "fila piena");
    }

    fn receive(&mut self, target: &mut [u8; MAX_PACKET]) -> Option<usize> {
        done(self.0.receive(target))
    }
}

/// Protocolli nello stesso programma che li usa, senza altri passaggi.
struct Local {
    card: Card,
    stack: Stack,
}

impl Local {
    /// Lavora finché `action` non restituisce un valore.
    fn run_until<T>(&mut self, mut action: impl FnMut(&mut Stack) -> Option<T>) -> T {
        let end = nova_rt::now() + TIMEOUT;
        loop {
            let now = nova_rt::now();
            assert!(now < end, "rete senza risposta");
            self.stack.poll(now, &mut self.card);
            if let Some(value) = action(&mut self.stack) {
                // Invia subito ciò che l'azione ha preparato.
                self.stack.poll(now, &mut self.card);
                ok(self.card.0.notify());
                return value;
            }
            self.stack.poll(now, &mut self.card);
            ok(self.card.0.notify());
            let next = self.stack.next_poll(now, &self.card);
            let timeout = next.unwrap_or(TIMEOUT).min(TIMEOUT);
            match wait(&[self.card.0.event()], Some(timeout)) {
                Ok(_) | Err(CallError::TimedOut) => {}
                Err(_) => panic!("attesa non riuscita"),
            }
        }
    }

    /// Invia dati all'eco e controlla che tornino uguali.
    fn echo(&mut self, connection: &Connection, length: usize) {
        let (mut sent, mut received) = (0, 0);
        self.run_until(|stack| {
            while sent < length {
                let count = (length - sent).min(1000);
                let data: [u8; 1000] = core::array::from_fn(|index| content(sent + index));
                match stack.send(connection, &data[..count]) {
                    Ok(0) => break,
                    Ok(count) => sent += count,
                    Err(_) => panic!("connessione interrotta"),
                }
            }
            let mut data = [0; 1000];
            loop {
                match stack.receive(connection, &mut data) {
                    Ok(0) => break,
                    Ok(count) => {
                        for byte in &data[..count] {
                            assert!(*byte == content(received), "eco diversa");
                            received += 1;
                        }
                    }
                    Err(_) => panic!("connessione interrotta"),
                }
            }
            (received == length).then_some(())
        });
    }
}

/// Indirizzo assegnato dal router simulato ed eco TCP, realizzata da QEMU.
fn use_protocols(port: Port) {
    let mut seed = [0; 32];
    ok(nova_rt::random(&mut seed));
    let mut card = Card(port);
    let stack = Stack::new(ADDRESS, seed, [1; 8], nova_rt::now(), &mut card);
    let mut local = Local { card, stack };
    let configuration = local.run_until(|stack| stack.configuration().copied());
    assert!(
        configuration.address.octets() == LOCAL && configuration.prefix == 24,
        "indirizzo assegnato errato"
    );
    // Una rete chiusa non ha un router verso l'esterno: QEMU non lo indica.
    assert!(configuration.router.is_none(), "router inatteso");
    let _ = nova_rt::log("Indirizzo ricevuto dalla rete");

    let connection = done(local.stack.connect(ECHO));
    local.run_until(|stack| (stack.state(&connection) == State::Established).then_some(()));
    local.echo(&connection, 1);
    let start = nova_rt::now();
    for _ in 0..REQUESTS {
        local.echo(&connection, 1);
    }
    let short = nova_rt::now() - start;
    let start = nova_rt::now();
    local.echo(&connection, LENGTH);
    let long = nova_rt::now() - start;
    local.stack.close(connection);
    let _ = nova_rt::log("Connessione TCP provata");
    report("nello stesso programma", short, long);
}

/// Tempi di [`REQUESTS`] eco di un byte e di una lunga [`LENGTH`].
fn report(place: &str, short: Duration, long: Duration) {
    let _ = nova_rt::log_format(format_args!(
        "Eco TCP {place}: {} microsecondi per un byte, {} KiB al secondo",
        short.as_micros() / u128::from(REQUESTS),
        LENGTH as u128 * 1_000_000 / 1024 / long.as_micros().max(1)
    ));
}
