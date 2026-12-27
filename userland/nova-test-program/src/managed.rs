//! Prove del gestore dei servizi, con servizi validi e difettosi.

use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, wait};
use nova_rt::process::{Outcome, Process, Program};
use nova_rt::{CallError, Rights};
use nova_supervision::{
    Activation, CLIENT, CONNECT, CONNECTED, DEFINE, Definition, ENDED, GIVE, MAX_DEFINITION,
    MAX_NAME, NEED, PING, PONG, PROTOCOL, READY, REFUSED, RENEW, RESOURCES, REST, Refusal, Restart,
    UNAVAILABLE,
};

use crate::behavior::Behavior;
use crate::ipc::{NOW, PROTOCOL as TEST, REPLY, REQUEST, channel, fail, ok, one_handle};

/// Pagine del gestore e di tutti i servizi.
const MANAGER_PAGES: u64 = 6000;
/// Il programma di prova occupa da solo circa 300 pagine, a cui si aggiungono le tabelle: con un margine stretto la
/// posizione casuale in memoria decide se parte.
const PAGES: u64 = 512;
const LIMIT: Option<Duration> = Some(Duration::from_secs(30));
/// Richieste dopo le quali il servizio `eco` si interrompe.
const SERVED: u64 = 30;
const REQUESTS: u64 = 40;

/// Che cosa fa un servizio di prova.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
enum Role {
    /// Risponde ai client. Dopo [`SERVED`] richieste si interrompe.
    Echo,
    /// Come sopra, ma dopo una sola richiesta chiede di fermarsi.
    EchoOnce,
    /// Invia [`REQUESTS`] richieste a `eco`.
    Client,
    /// Cerca servizi che non può usare.
    Intruder,
    Crash,
    /// Non annuncia mai di essere pronto.
    Mute,
    /// Smette di rispondere dopo essere stato pronto.
    Stuck,
    /// Chiude il canale verso il gestore, ma resta attivo.
    Runaway,
    /// Usa la risorsa ricevuta per annunciare inizio e fine.
    Resourceful,
}

const ROLES: [Role; 9] = [
    Role::Echo,
    Role::EchoOnce,
    Role::Client,
    Role::Intruder,
    Role::Crash,
    Role::Mute,
    Role::Stuck,
    Role::Runaway,
    Role::Resourceful,
];

fn definition(name: &'static str, role: Role) -> Definition<'static> {
    Definition {
        restart: Restart::Never,
        response_limit: 5000,
        arguments: [Behavior::ManagedService as u64, role as u64],
        ..Definition::new(name, PAGES)
    }
}

/// Gestore in esecuzione.
struct Manager<'a> {
    owner: Channel,
    process: Process,
    service: &'a Program,
}

struct Answer {
    kind: u32,
    data: [u8; 8 + MAX_NAME],
    length: usize,
    handle: Option<Handle>,
}

impl<'a> Manager<'a> {
    fn start(program: &Program, service: &'a Program) -> Self {
        let [near, far] = ok(Channel::pair());
        Self {
            owner: near,
            process: ok(program.start(MANAGER_PAGES, [0; 2], Some(far.0))),
            service,
        }
    }

    fn send(&self, kind: u32, data: &[u8], handle: Option<Handle>) {
        let mut message = Message {
            handles: [handle, None, None, None],
            ..message(kind, data)
        };
        ok(self.owner.send(&mut message, LIMIT));
    }

    fn receive(&self) -> Answer {
        let mut data = [0; 8 + MAX_NAME];
        let received = ok(self.owner.receive(&mut data, LIMIT));
        assert!(received.protocol == PROTOCOL, "protocollo errato");
        let [handle, ..] = received.handles;
        Answer {
            kind: received.kind,
            data,
            length: received.length,
            handle,
        }
    }

    fn program(&self) -> Handle {
        ok(self.service.0.duplicate(Rights::START | Rights::TRANSFER))
    }

    fn define(&self, definition: &Definition<'_>) {
        let mut buffer = [0; MAX_DEFINITION];
        let Some(data) = definition.encode(&mut buffer) else {
            panic!("definizione non valida");
        };
        self.send(DEFINE, data, Some(self.program()));
    }

    #[track_caller]
    fn expect_refusal(&self, reason: Refusal, name: &str) {
        let answer = self.receive();
        let data = &answer.data[..answer.length];
        assert!(
            answer.kind == REFUSED && data[0] == reason as u8 && &data[1..] == name.as_bytes(),
            "rifiuto atteso"
        );
    }

    /// I servizi indicati devono finire, in qualsiasi ordine, ciascuno con il proprio esito.
    #[track_caller]
    fn expect_ends(&self, expected: &[(&str, Outcome)]) {
        let mut found = 0_u32;
        for _ in expected {
            let answer = self.receive();
            assert!(answer.kind == ENDED, "fine attesa");
            let (outcome, name) = answer.data[..answer.length].split_at(8);
            let outcome = outcome.try_into().map(u64::from_le_bytes);
            let outcome = outcome.ok().and_then(Outcome::decode);
            let position = expected.iter().position(|(expected, expected_outcome)| {
                expected.as_bytes() == name && Some(*expected_outcome) == outcome
            });
            match position {
                Some(position) => found |= 1 << position,
                None => panic!("fine inattesa: {:?} {outcome:?}", str::from_utf8(name)),
            }
        }
        assert!(found == (1 << expected.len()) - 1, "fini ripetute");
    }

    fn stop(self) {
        drop(self.owner);
        ok(wait(&[&self.process.0], LIMIT));
        let outcome = ok(self.process.outcome());
        assert!(outcome == Some(Outcome::Exited(0)), "gestore interrotto");
    }
}

fn message(kind: u32, data: &[u8]) -> Message<'_> {
    Message {
        protocol: PROTOCOL,
        kind,
        data,
        ..Message::default()
    }
}

pub(crate) fn use_manager(handle: u64) {
    let [Some(program), Some(service), None, None] =
        ok(channel(handle).receive(&mut [], None)).handles
    else {
        panic!("programmi assenti");
    };
    let [program, service] = [program, service].map(Program);
    let start = || Manager::start(&program, &service);

    refuse_definitions(start());
    let _ = nova_rt::log("Definizioni errate rifiutate");
    connect_services(start());
    let _ = nova_rt::log("Servizi collegati e riavviati");
    abandon_services(start());
    let _ = nova_rt::log("Servizi difettosi abbandonati");
    start_on_demand(start());
    let _ = nova_rt::log("Avvio su richiesta provato");
    give_resources(start());
    let _ = nova_rt::log("Risorse dei servizi provate");
}

fn refuse_definitions(manager: Manager<'_>) {
    let mut buffer = [0; MAX_DEFINITION];
    manager.send(DEFINE, b"", Some(manager.program()));
    manager.expect_refusal(Refusal::Invalid, "");
    let valid = Definition {
        activation: Activation::OnDemand,
        ..definition("valido", Role::Echo)
    };
    let data = valid.encode(&mut buffer).unwrap_or_default();
    manager.send(DEFINE, data, None);
    manager.expect_refusal(Refusal::Invalid, "valido");
    manager.define(&valid);
    manager.define(&valid);
    manager.expect_refusal(Refusal::Duplicate, "valido");
    let mut orphan = definition("orfano", Role::Echo);
    orphan.dependencies = "valido assente";
    manager.define(&orphan);
    manager.expect_refusal(Refusal::Dependency, "orfano");
    // Richieste senza senso: il gestore le ignora e continua.
    manager.send(DEFINE + 100, b"altro", Some(manager.program()));
    manager.send(GIVE, b"assente", Some(manager.program()));
    manager.send(CONNECT, b"\xff", None);
    assert!(manager.receive().kind == UNAVAILABLE, "servizio inventato");
    manager.stop();
}

/// Due client completano le richieste mentre il servizio si interrompe e riparte.
fn connect_services(manager: Manager<'_>) {
    manager.define(&Definition {
        restart: Restart::OnFailure,
        ..definition("eco", Role::Echo)
    });
    for name in ["client-1", "client-2"] {
        manager.define(&Definition {
            dependencies: "eco",
            ..definition(name, Role::Client)
        });
    }
    manager.define(&definition("intruso", Role::Intruder));
    manager.expect_ends(&[
        ("client-1", Outcome::Exited(0)),
        ("client-2", Outcome::Exited(0)),
        ("intruso", Outcome::Exited(0)),
    ]);
    manager.stop();
}

fn abandon_services(manager: Manager<'_>) {
    let faulty = |name, role, response_limit| Definition {
        restart: Restart::OnFailure,
        response_limit,
        ..definition(name, role)
    };
    manager.define(&faulty("difettoso", Role::Crash, 5000));
    // Un servizio che dipende da uno abbandonato non può partire.
    manager.define(&Definition {
        dependencies: "difettoso",
        ..definition("orfano", Role::Echo)
    });
    manager.define(&faulty("muto", Role::Mute, 200));
    manager.define(&faulty("bloccato", Role::Stuck, 200));
    manager.define(&faulty("fuggitivo", Role::Runaway, 200));
    manager.expect_ends(&[
        ("difettoso", Outcome::Failed(13)),
        ("orfano", Outcome::Stopped),
        ("muto", Outcome::Stopped),
        ("bloccato", Outcome::Stopped),
        ("fuggitivo", Outcome::Stopped),
    ]);
    manager.send(CONNECT, b"difettoso", None);
    assert!(
        manager.receive().kind == UNAVAILABLE,
        "servizio abbandonato"
    );
    manager.stop();
}

fn start_on_demand(manager: Manager<'_>) {
    manager.define(&Definition {
        activation: Activation::OnDemand,
        ..definition("a-richiesta", Role::EchoOnce)
    });
    for round in 0..3 {
        // Il servizio è fermo, ma il canale si può usare subito.
        manager.send(CONNECT, b"a-richiesta", None);
        let answer = manager.receive();
        let (CONNECTED, Some(service)) = (answer.kind, answer.handle) else {
            panic!("servizio non disponibile");
        };
        match ask(&Channel(service), round) {
            Ok(()) => {}
            Err(error) => fail(error),
        }
    }
    // Un servizio cercato può essere impossibile da avviare: il canale si chiude.
    let too_large = Definition {
        activation: Activation::OnDemand,
        ..Definition::new("enorme", 1 << 30)
    };
    manager.define(&too_large);
    manager.send(CONNECT, b"enorme", None);
    let Some(service) = manager.receive().handle else {
        panic!("servizio non disponibile");
    };
    manager.expect_ends(&[("enorme", Outcome::Stopped)]);
    let result = Channel(service).receive(&mut [], LIMIT);
    assert!(
        result.is_err_and(|error| error == CallError::Closed),
        "canale ancora aperto"
    );
    manager.stop();
}

/// Le risorse arrivano a ogni avvio, e alla chiusura chi dipende da un altro termina per primo.
fn give_resources(manager: Manager<'_>) {
    let expect = |kind, name: &str| {
        let answer = manager.receive();
        let data = &answer.data[..answer.length];
        assert!(
            answer.kind == kind && data == name.as_bytes(),
            "richiesta di risorse attesa"
        );
    };
    let expect_need = |name: &str| expect(NEED, name);
    let give = |name: &str| {
        let [near, far] = ok(Channel::pair());
        manager.send(GIVE, name.as_bytes(), Some(far.0));
        near
    };
    let first = Definition {
        restart: Restart::OnFailure,
        has_resources: true,
        ..definition("primo", Role::Resourceful)
    };
    manager.define(&first);
    expect_need("primo");
    // Per ora le risorse non ci sono: il gestore le chiede di nuovo.
    manager.send(GIVE, b"primo", None);
    expect_need("primo");
    // Il servizio perde la risorsa, si interrompe e ne riceve un'altra.
    drop(give("primo"));
    expect_need("primo");
    let resource = give("primo");
    receive_time(&resource);
    expect(RENEW, "primo");
    let resource = give("primo");
    receive_time(&resource);
    manager.define(&Definition {
        name: "secondo",
        dependencies: "primo",
        ..first
    });
    expect_need("secondo");
    let other = give("secondo");
    receive_time(&other);
    expect(RENEW, "secondo");
    let other = give("secondo");
    receive_time(&other);

    manager.stop();
    let end = receive_time(&resource);
    assert!(receive_time(&other) <= end, "ordine di chiusura errato");
}

fn receive_time(channel: &Channel) -> Duration {
    let mut data = [0; 8];
    ok(channel.receive(&mut data, LIMIT));
    Duration::from_nanos(u64::from_le_bytes(data))
}

fn send_time(channel: &Channel) {
    let data = (nova_rt::now().as_nanos() as u64).to_le_bytes();
    let mut message = Message {
        protocol: TEST,
        kind: REPLY,
        data: &data,
        ..Message::default()
    };
    ok(channel.send(&mut message, None));
}

/// Una richiesta al servizio `eco`, che risponde con gli stessi byte in ordine inverso.
fn ask(service: &Channel, number: u64) -> Result<(), CallError> {
    let mut request = Message {
        protocol: TEST,
        kind: REQUEST,
        data: &number.to_le_bytes(),
        ..Message::default()
    };
    service.send(&mut request, None)?;
    let mut buffer = [0; 8];
    service.receive(&mut buffer, None)?;
    assert!(buffer == number.to_be_bytes(), "risposta errata");
    Ok(())
}

pub(crate) fn play(handle: u64, role: u64) -> ! {
    let manager = channel(handle);
    let Some(role) = ROLES.into_iter().find(|known| *known as u64 == role) else {
        panic!("ruolo sconosciuto");
    };
    match role {
        Role::Crash => {
            // SAFETY: l'istruzione è vietata, quindi il processo termina qui.
            unsafe { core::arch::asm!("hlt") };
            nova_rt::exit(1)
        }
        Role::Mute => {
            // Una risposta non equivale all'annuncio.
            ok(manager.send(&mut message(PONG, &[]), None));
            hang()
        }
        _ => ok(manager.send(&mut message(READY, &[]), None)),
    }
    match role {
        Role::Client => request(&manager),
        Role::Intruder => {
            for name in ["eco", "intruso", "assente", ""] {
                assert!(connect(&manager, name).is_none(), "accesso non dichiarato");
            }
        }
        Role::Runaway => {
            drop(manager);
            hang()
        }
        Role::Stuck => hang(),
        Role::Resourceful => {
            let received = ok(manager.receive(&mut [], None));
            assert!(received.kind == RESOURCES, "risorsa attesa");
            let mut resource = Channel(one_handle(received));
            send_time(&resource);
            // Chiede una seconda risorsa senza fermarsi.
            ok(manager.send(&mut message(RENEW, &[]), None));
            while let Ok(received) = manager.receive(&mut [], None) {
                if received.kind == RESOURCES {
                    resource = Channel(one_handle(received));
                    send_time(&resource);
                    continue;
                }
                assert!(received.kind == PING, "messaggio inatteso");
                ok(manager.send(&mut message(PONG, &[]), None));
            }
            send_time(&resource);
        }
        _ => serve(&manager, role),
    }
    nova_rt::exit(0)
}

fn hang() -> ! {
    loop {
        let _ = nova_rt::sleep(Duration::MAX);
    }
}

const MAX_CLIENTS: usize = 4;

/// Termina quando il gestore chiude il canale. Se lo ha chiesto, prima conclude con i client.
fn serve(manager: &Channel, role: Role) {
    let mut clients = [const { None::<Channel> }; MAX_CLIENTS];
    let mut buffer = [0; 1024];
    let mut served = 0;
    let mut is_closing = false;
    while !is_closing || clients.iter().any(Option::is_some) {
        let mut handles = [&manager.0; 1 + MAX_CLIENTS];
        let mut count = usize::from(!is_closing);
        for client in clients.iter().flatten() {
            handles[count] = &client.0;
            count += 1;
        }
        ok(wait(&handles[..count], None));

        match manager.receive(&mut buffer, NOW) {
            Ok(received) if received.kind == CLIENT => {
                let name = &buffer[..received.length];
                let is_known = match role {
                    Role::Echo => name == b"client-1" || name == b"client-2",
                    _ => name.is_empty(),
                };
                assert!(is_known, "nome del client errato");
                let client = Channel(one_handle(received));
                // Senza posto il canale si chiude e il client lo viene a sapere.
                if let Some(slot) = clients.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(client);
                }
            }
            Ok(received) if received.kind == PING => {
                ok(manager.send(&mut message(PONG, &[]), None));
            }
            Ok(_) | Err(CallError::TimedOut) => {}
            Err(CallError::Closed) if role == Role::EchoOnce => is_closing = true,
            Err(CallError::Closed) => return,
            Err(error) => fail(error),
        }
        for slot in &mut clients {
            let Some(client) = slot else {
                continue;
            };
            let result = client.receive(&mut buffer, NOW).and_then(|received| {
                served += 1;
                assert!(served <= SERVED, "interruzione prevista dalla prova");
                buffer[..received.length].reverse();
                let mut reply = Message {
                    protocol: TEST,
                    kind: REPLY,
                    data: &buffer[..received.length],
                    ..Message::default()
                };
                client.send(&mut reply, NOW)
            });
            match result {
                Ok(()) if role == Role::EchoOnce && !is_closing => {
                    // Può essere già stato chiesto.
                    let _ = manager.send(&mut message(REST, &[]), NOW);
                }
                Ok(()) | Err(CallError::TimedOut) => {}
                Err(_) => *slot = None,
            }
        }
    }
}

/// Chiede un servizio al gestore.
fn connect(manager: &Channel, name: &str) -> Option<Channel> {
    ok(manager.send(&mut message(CONNECT, name.as_bytes()), None));
    loop {
        let received = ok(manager.receive(&mut [], None));
        match received.kind {
            CONNECTED => return Some(Channel(one_handle(received))),
            UNAVAILABLE => return None,
            PING => ok(manager.send(&mut message(PONG, &[]), None)),
            _ => panic!("risposta inattesa"),
        }
    }
}

fn request(manager: &Channel) {
    let connect = || match connect(manager, "eco") {
        Some(service) => service,
        None => panic!("servizio non disponibile"),
    };
    let mut service = connect();
    for number in 0..REQUESTS {
        // Se il servizio si interrompe la richiesta va ripetuta a quello nuovo.
        while let Err(error) = ask(&service, number) {
            if error != CallError::Closed {
                fail(error);
            }
            service = connect();
        }
    }
}
