//! Il motore qui è la prova stessa: chiede ciò che vuole, anche ciò che non dovrebbe.

use std::io::{PipeReader, PipeWriter, pipe};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use nova_engine_client::{Command, Event, Link, MAX_PART, Reply, WINDOW};
use nova_engine_protocol::{receive, send};
use nova_net_simulator::hidden;
use nova_net_simulator::sites::{
    ANCIENT, BANK, CHECKED, HOME, LISTS, OLD, REVOKED, SHOP, Sites, UNCERTAIN,
};
use nova_net_simulator::tls::{self, REFUSED};

use super::*;

const LIMIT: Duration = Duration::from_secs(10);

struct Motor {
    events: PipeWriter,
    commands: Receiver<Command>,
    /// Risposte arrivate per altre connessioni.
    waiting: Vec<(u32, Reply)>,
    reports: Receiver<Report>,
    _link: Link,
}

fn answers(mut source: PipeReader) -> Receiver<Command> {
    let (sender, commands) = channel();
    thread::spawn(move || {
        while let Ok(command) = receive(&mut source) {
            if sender.send(command).is_err() {
                return;
            }
        }
    });
    commands
}

impl Motor {
    fn new(system: Local) -> Self {
        let (source, events) = pipe().unwrap();
        let (commands, target) = pipe().unwrap();
        let (sender, reports) = channel();
        let connect = |replies| {
            let report = move |report| {
                let _ = sender.send(report);
            };
            let (handle, _) = start(system, &[tls::AUTHORITY], replies, report)?;
            Ok(handle)
        };
        let link = Link::new(source, target, LIMIT, || {}, connect).unwrap();
        Self {
            events,
            commands: answers(commands),
            waiting: Vec::new(),
            reports,
            _link: link,
        }
    }

    fn say(&mut self, connection: u32, request: Request) {
        send(&Event::Link(connection, request), &mut self.events).unwrap();
    }

    fn connect(&mut self, connection: u32, host: &str, port: u16) {
        self.say(
            connection,
            Request::Connect {
                host: host.into(),
                port,
                is_encrypted: port == 443,
                can_multiplex: port == 443,
            },
        );
    }

    /// Prossima risposta per una connessione, se arriva in tempo.
    fn answer(&mut self, connection: u32, limit: Duration) -> Option<Reply> {
        let end = Instant::now() + limit;
        loop {
            let mut waiting = self.waiting.iter();
            if let Some(index) = waiting.position(|(number, _)| *number == connection) {
                return Some(self.waiting.remove(index).1);
            }
            let left = end.saturating_duration_since(Instant::now());
            if let Command::Link(number, reply) = self.commands.recv_timeout(left).ok()? {
                self.waiting.push((number, reply));
            }
        }
    }

    fn expect(&mut self, connection: u32, expected: &Reply) {
        let reply = self.answer(connection, LIMIT);
        assert_eq!(reply.as_ref(), Some(expected), "{connection}");
    }

    fn get(&mut self, connection: u32, host: &str) {
        let text = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
        self.say(connection, Request::Data(text.clone().into()));
        self.expect(connection, &Reply::Sent(text.len() as u32));
        let mut page = String::new();
        let mut length = usize::MAX;
        while page.len() < length {
            let Some(Reply::Data(data)) = self.answer(connection, LIMIT) else {
                panic!("risposta interrotta");
            };
            self.say(connection, Request::Read(data.len() as u32));
            page.push_str(str::from_utf8(&data).unwrap());
            if let Some((head, _)) = page.split_once("\r\n\r\n") {
                let (_, rest) = head.split_once("Content-Length: ").unwrap();
                length = head.len() + 4 + rest.lines().next().unwrap().parse::<usize>().unwrap();
            }
        }
        assert!(page.starts_with("HTTP/1.1 200"));
        self.say(connection, Request::Close);
    }

    fn report(&self) -> Report {
        self.reports.recv_timeout(LIMIT).unwrap()
    }
}

const PLAIN: Reply = Reply::Connected {
    is_multiplexed: false,
};

fn server(host: &str, port: u16) -> Server {
    Server {
        host: host.into(),
        port,
    }
}

fn sites() -> (Sites, Local) {
    with(Sites::start().unwrap())
}

fn with(sites: Sites) -> (Sites, Local) {
    let mut system = Local::default();
    let names = [
        SHOP, OLD, BANK, ANCIENT, HOME, REVOKED, CHECKED, UNCERTAIN, LISTS,
    ];
    for name in names.into_iter().chain(REFUSED) {
        system.servers.insert((name.to_owned(), 80), sites.plain);
        system
            .servers
            .insert((name.to_owned(), 443), sites.encrypted);
    }
    (sites, system)
}

#[test]
fn verifies_every_site() {
    let (sites, system) = sites();
    let mut motor = Motor::new(system);
    for (number, name) in [(1, "Negozio.Prova"), (2, OLD)] {
        motor.connect(number, name, 443);
        motor.expect(number, &PLAIN);
        let name = name.to_lowercase();
        assert_eq!(motor.report(), Report::Verified(server(&name, 443)));
        motor.get(number, &name);
    }
    // In chiaro nulla è dimostrato.
    motor.connect(3, SHOP, 80);
    motor.expect(3, &PLAIN);
    motor.get(3, SHOP);
    let seen = sites.seen.all().len();
    for (number, name) in (10..).zip(REFUSED.into_iter().chain([ANCIENT])) {
        motor.connect(number, name, 443);
        motor.expect(number, &Reply::Broken);
        let report = motor.report();
        assert!(
            matches!(&report, Report::Failed(failed, Reason::Unsafe(_)) if failed.host == name),
            "{report:?}"
        );
    }
    let after = sites.seen.all();
    assert!(
        after[seen..]
            .iter()
            .all(|line| line.starts_with("rifiutato"))
    );
}

#[test]
fn refuses_revoked_certificates() {
    let (sites, system) = sites();
    let mut motor = Motor::new(system);
    for number in 1..3 {
        motor.connect(number, REVOKED, 443);
        motor.expect(number, &Reply::Broken);
        let expected = Reason::Unsafe(Refusal::Revoked);
        assert_eq!(
            motor.report(),
            Report::Failed(server(REVOKED, 443), expected)
        );
    }
    for (number, name) in [(3, CHECKED), (4, CHECKED), (5, UNCERTAIN)] {
        motor.connect(number, name, 443);
        motor.expect(number, &PLAIN);
        assert_eq!(motor.report(), Report::Verified(server(name, 443)));
        motor.get(number, name);
    }
    // Una domanda per ogni certificato, e nulla al sito revocato.
    assert_eq!(sites.seen.with(LISTS).len(), 2, "{:?}", sites.seen.all());
    let seen = sites.seen.with(REVOKED);
    assert!(
        seen.iter().all(|line| line.starts_with("rifiutato")),
        "{seen:?}"
    );
}

/// Chi non risponde non deve fermare i siti: la pagina attende poco.
#[test]
fn a_silent_authority_does_not_stop_a_site() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (_sites, mut system) = sites();
    let address = listener.local_addr().unwrap();
    system.servers.insert((LISTS.to_owned(), 80), address);
    let mut motor = Motor::new(system);
    let start = Instant::now();
    motor.connect(1, REVOKED, 443);
    motor.expect(1, &PLAIN);
    assert!(start.elapsed() >= Duration::from_secs(3));
    motor.get(1, REVOKED);
}

#[test]
fn hides_the_name_of_a_site() {
    let (sites, mut system) = sites();
    system.keys.insert(SHOP.to_owned(), hidden::published());
    let mut motor = Motor::new(system);
    for (number, name) in [(1, SHOP), (2, SHOP), (3, OLD)] {
        motor.connect(number, name, 443);
        motor.expect(number, &PLAIN);
        assert_eq!(motor.report(), Report::Verified(server(name, 443)));
        motor.get(number, name);
    }
    let public = format!("visibile {}", hidden::PUBLIC);
    let hidden = format!("nascosto {SHOP}");
    let old = format!("visibile {OLD}");
    assert_eq!(
        sites.names.all(),
        [&*public, &hidden, &public, &hidden, &old]
    );
}

/// Chi ospita il sito non nasconde più i nomi e lo dimostra: ci si ricollega, e da allora non ci si prova più.
#[test]
fn follows_a_site_that_stopped_hiding() {
    let (sites, mut system) = sites();
    system.keys.insert(BANK.to_owned(), hidden::forgotten());
    let mut motor = Motor::new(system);
    for number in 1..3 {
        motor.connect(number, BANK, 443);
        motor.expect(number, &PLAIN);
        motor.get(number, BANK);
    }
    let public = format!("visibile {}", hidden::PUBLIC);
    let bank = format!("visibile {BANK}");
    assert_eq!(sites.names.all(), [&*public, &bank, &bank]);
}

/// Se chi traduce i nomi risponde a tutto tranne che alla domanda sulle chiavi, il nome resta nel computer.
#[test]
fn never_shows_a_name_without_asking_first() {
    let (sites, mut system) = sites();
    system.silent = Some(SHOP.to_owned());
    let mut motor = Motor::new(system);
    motor.connect(1, SHOP, 443);
    motor.expect(1, &Reply::Broken);
    let expected = Report::Failed(server(SHOP, 443), Reason::Silent);
    assert_eq!(motor.report(), expected);
    assert!(sites.names.all().is_empty());
}

#[test]
fn never_reaches_the_home_network() {
    let (sites, system) = sites();
    let mut motor = Motor::new(system);
    let hosts = [
        HOME,
        "localhost",
        "LocalHost",
        "a.localhost",
        "127.0.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "::1",
        "::ffff:10.0.0.1",
        "fd00::1",
    ];
    for (number, host) in (1..).zip(hosts) {
        motor.connect(number, host, 80);
        motor.expect(number, &Reply::Broken);
        let expected = Report::Failed(server(&host.to_lowercase(), 80), Reason::Local);
        assert_eq!(motor.report(), expected);
    }
    motor.connect(100, "inventato.prova", 443);
    motor.expect(100, &Reply::Broken);
    let expected = Report::Failed(server("inventato.prova", 443), Reason::Unknown);
    assert_eq!(motor.report(), expected);
    assert!(sites.seen.all().is_empty());
}

/// Quante di queste connessioni si aprono in poco tempo.
fn opened(motor: &mut Motor, numbers: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut numbers: Vec<u32> = numbers.into_iter().collect();
    numbers.retain(|number| {
        let reply = motor.answer(*number, Duration::from_millis(100));
        assert!(reply.is_none() || reply == Some(PLAIN));
        reply.is_some()
    });
    numbers
}

#[test]
fn opens_few_connections_at_once() {
    // Accetta e non dice nulla.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut system = Local::default();
    for index in 0..60 {
        system.servers.insert((format!("sito{index}"), 80), address);
    }
    let mut motor = Motor::new(system.clone());
    for index in 0..40 {
        motor.connect(index, &format!("sito{index}"), 80);
    }
    assert_eq!(opened(&mut motor, 0..36), (0..28).collect::<Vec<_>>());
    // Chi ha finito lascia il posto al primo che attende.
    motor.say(3, Request::Close);
    assert_eq!(opened(&mut motor, 28..32), [28]);
    // Anche chi non riceve nulla da tanto.
    motor.expect(29, &PLAIN);
    drop(motor);

    let mut motor = Motor::new(system);
    for number in 0..10 {
        motor.connect(number, "sito0", 80);
    }
    motor.connect(10, "sito1", 80);
    assert_eq!(opened(&mut motor, [10]), [10]);
    assert_eq!(opened(&mut motor, 0..10), (0..6).collect::<Vec<_>>());
    // Quelle chieste oltre il limite si rifiutano subito.
    for number in 11..1024 {
        motor.connect(number, "sito2", 80);
    }
    motor.connect(1024, "sito3", 80);
    motor.expect(1024, &Reply::Broken);
}

/// Una connessione HTTP/2 basta a chi ne ha chiesta una prima che ci fosse. Chi ne chiede un'altra dopo non può più usarla:
/// succede quando il server invita a passare a una nuova.
#[test]
fn replaces_a_connection_that_the_motor_cannot_use() {
    let (_, system) = with(Sites::start_multiplexed().unwrap());
    let multiplexed = Reply::Connected {
        is_multiplexed: true,
    };
    let mut motor = Motor::new(system);
    for number in 1..4 {
        motor.connect(number, SHOP, 443);
    }
    motor.expect(1, &multiplexed);
    // Il motore intanto può usare la prima.
    motor.expect(2, &Reply::Useless);
    motor.expect(3, &Reply::Useless);
    motor.connect(4, SHOP, 443);
    motor.expect(4, &multiplexed);
}

#[test]
fn receives_only_what_the_motor_can_hold() {
    let (_, system) = sites();
    let mut motor = Motor::new(system);
    motor.connect(1, SHOP, 443);
    motor.expect(1, &PLAIN);
    let text = b"GET /enorme HTTP/1.1\r\nHost: negozio.prova\r\n\r\n";
    motor.say(1, Request::Data(text.to_vec()));
    motor.expect(1, &Reply::Sent(text.len() as u32));
    let mut length = 0;
    while let Some(reply) = motor.answer(1, Duration::from_secs(1)) {
        let Reply::Data(data) = reply else {
            panic!("{reply:?}");
        };
        length += data.len();
    }
    assert_eq!(length, WINDOW as usize);
    motor.say(1, Request::Read(10));
    let reply = motor.answer(1, LIMIT);
    assert!(matches!(&reply, Some(Reply::Data(data)) if data.len() == 10));
}

/// Richieste senza senso, in ordine casuale. Nessuna interrompe le altre, né raggiunge ciò che non deve.
#[test]
fn survives_random_requests() {
    let (sites, system) = sites();
    let home = TcpListener::bind("127.0.0.1:0").unwrap();
    home.set_nonblocking(true).unwrap();
    let port = home.local_addr().unwrap().port();
    let mut motor = Motor::new(system);
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let hosts = [
        "127.0.0.1",
        "localhost",
        HOME,
        SHOP,
        "",
        "-",
        "a b",
        "é\0",
        "0x7f.1",
    ];
    for _ in 0..3000 {
        let request = match random(8) {
            0..3 => Request::Connect {
                host: hosts[random(hosts.len() as u64) as usize].into(),
                port: [0, 80, 443, port][random(4) as usize],
                is_encrypted: random(2) == 0,
                can_multiplex: random(2) == 0,
            },
            3 => Request::Data(vec![random(256) as u8; random(MAX_PART as u64) as usize]),
            4 => Request::Read(1 + random(WINDOW.into()) as u32),
            5 => Request::Finish,
            _ => Request::Close,
        };
        motor.say(random(40) as u32, request);
    }
    for number in 0..40 {
        motor.say(number, Request::Close);
    }
    motor.connect(1000, SHOP, 443);
    motor.expect(1000, &PLAIN);
    motor.get(1000, SHOP);
    assert!(home.accept().is_err());
    assert!(!sites.seen.all().iter().any(|line| line.contains(HOME)));
}

/// Una connessione già aperta non si accorge del cavo staccato: chi attende una risposta lo deve sapere.
#[test]
fn notices_a_missing_network() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut system = Local::default();
    let address = listener.local_addr().unwrap();
    system.servers.insert(("sito".into(), 80), address);
    let obstacle = Arc::clone(&system.obstacle);
    let mut motor = Motor::new(system);
    for number in [1, 2] {
        motor.connect(number, "sito", 80);
        motor.expect(number, &PLAIN);
    }
    motor.say(1, Request::Data(b"GET".to_vec()));
    motor.expect(1, &Reply::Sent(3));
    // Finché la rete c'è, il silenzio non basta.
    assert_eq!(motor.answer(1, Duration::from_secs(5)), None);
    *obstacle.lock().unwrap() = Some(Reason::Offline);
    motor.expect(1, &Reply::Broken);
    assert_eq!(
        motor.report(),
        Report::Failed(server("sito", 80), Reason::Offline)
    );
    // Chi non ha chiesto nulla può attendere che ritorni.
    assert_eq!(motor.answer(2, Duration::from_secs(1)), None);
}

#[test]
fn stops_everything_in_progress() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut system = Local::default();
    let address = listener.local_addr().unwrap();
    system.servers.insert(("sito".into(), 80), address);
    let (source, events) = pipe().unwrap();
    let (commands, target) = pipe().unwrap();
    let mut stopper = None;
    let connect = |replies| {
        let (handle, stop) = start(system, &[], replies, |_| {})?;
        stopper = Some(stop);
        Ok(handle)
    };
    let link = Link::new(source, target, LIMIT, || {}, connect).unwrap();
    let mut motor = Motor {
        events,
        commands: answers(commands),
        waiting: Vec::new(),
        reports: channel().1,
        _link: link,
    };
    motor.connect(1, "sito", 80);
    motor.expect(1, &PLAIN);
    stopper.unwrap().stop();
    motor.expect(1, &Reply::Stopped);
    motor.connect(2, "sito", 80);
    motor.expect(2, &PLAIN);
}
