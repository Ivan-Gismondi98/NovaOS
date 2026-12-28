//! Prove del gestore dei dispositivi, con il driver vero e con driver difettosi.

use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;

use nova_driver::{Driver, Error, MAX_MESSAGE, Reply, Request};
use nova_driver_manifest::{
    ABANDONED, ADD_DEVICE, ADD_DRIVER, CONNECT, CONNECTED, MAX_MANIFEST, MAX_NAME, Manifest, Match,
    PROTOCOL, UNAVAILABLE,
};
use nova_random_driver::{DATA, GET, MANIFEST, PROTOCOL as RANDOM, REFUSED, RandomDriver};
use nova_rt::device::{Control, Device};
use nova_rt::ipc::{Channel, Handle, Message, Received, wait};
use nova_rt::process::{Launch, Limits, Outcome, Priority, Process, Program};
use nova_rt::{CallError, Rights};

use crate::behavior::Behavior;
use crate::ipc::{channel, ok, one_handle, text};

/// Difetti dei driver di prova.
const CRASH: u64 = 0;
const HANG: u64 = 1;
const EXIT: u64 = 2;
const NEVER_READY: u64 = 3;
/// Richieste servite da un driver difettoso prima di interrompersi o bloccarsi.
const SERVED: u64 = 4;

static FAULT: AtomicU64 = AtomicU64::new(CRASH);

struct FaultyDriver {
    driver: RandomDriver,
    served: u64,
}

impl Driver for FaultyDriver {
    const PROTOCOL: u32 = RANDOM;

    fn start(control: Control) -> Result<Self, Error> {
        match FAULT.load(Ordering::Relaxed) {
            EXIT => return Err(Error::TimedOut),
            NEVER_READY => hang(),
            _ => {}
        }
        Ok(Self {
            driver: RandomDriver::start(control)?,
            served: 0,
        })
    }

    fn handle(&mut self, request: Request, buffer: &mut [u8; MAX_MESSAGE]) -> Result<Reply, Error> {
        self.served += 1;
        if self.served > SERVED {
            assert!(FAULT.load(Ordering::Relaxed) == HANG, "errore di prova");
            hang();
        }
        self.driver.handle(request, buffer)
    }
}

fn hang() -> ! {
    loop {
        let _ = nova_rt::sleep(Duration::MAX);
    }
}

pub(crate) fn run_faulty(handle: u64, fault: u64) -> ! {
    FAULT.store(fault, Ordering::Relaxed);
    nova_driver::run::<FaultyDriver>(handle)
}

/// Gestore in corso.
pub(crate) struct Session {
    owner: Channel,
    process: Process,
}

/// Ciò che il kernel consegna alla prova.
struct Resources {
    manager: Program,
    random: Program,
    faulty: Program,
    device: Device,
}

impl Resources {
    fn receive(handle: u64) -> Self {
        let mut handles = ok(channel(handle).receive(&mut [], None))
            .handles
            .into_iter()
            .flatten();
        let mut next = || match handles.next() {
            Some(handle) => handle,
            None => panic!("risorsa assente"),
        };
        Self {
            manager: Program(next()),
            random: Program(next()),
            faulty: Program(next()),
            device: Device(next()),
        }
    }

    fn start(&self) -> Session {
        Session::start(&self.manager, &self.device)
    }

    fn copy(program: &Program) -> Handle {
        ok(program.0.duplicate(Rights::START | Rights::TRANSFER))
    }
}

impl Session {
    /// Avvia il gestore con un solo dispositivo.
    pub(crate) fn start(manager: &Program, device: &Device) -> Self {
        Self::start_with(manager, device, Priority::Inherited)
    }

    pub(crate) fn start_with(manager: &Program, device: &Device, priority: Priority) -> Self {
        let [near, far] = ok(Channel::pair());
        let launch = Launch {
            pages: 1300,
            limits: Limits {
                priority,
                ..Limits::NONE
            },
            ..Launch::ORDINARY
        };
        let process = ok(manager.start_with(&launch, Some(far.0)));
        let session = Self {
            owner: near,
            process,
        };
        let rights = Rights::OPEN | Rights::USE_MEMORY | Rights::DUPLICATE | Rights::TRANSFER;
        let device = ok(device.0.duplicate(rights));
        session.send(ADD_DEVICE, &[0; 5], Some(device));
        session
    }

    fn send(&self, kind: u32, data: &[u8], handle: Option<Handle>) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data,
            handles: [handle, None, None, None],
        };
        ok(self.owner.send(&mut message, None));
    }

    pub(crate) fn add_driver(
        &self,
        manifest: &Manifest<'_>,
        program: &Program,
        arguments: [u64; 2],
    ) {
        let mut buffer = [0; MAX_MANIFEST];
        let Some(manifest) = manifest.encode(&mut buffer) else {
            panic!("dichiarazione non valida");
        };
        let mut data = [0; 16 + MAX_MANIFEST];
        data[..8].copy_from_slice(&arguments[0].to_le_bytes());
        data[8..16].copy_from_slice(&arguments[1].to_le_bytes());
        let length = 16 + manifest.len();
        data[16..length].copy_from_slice(manifest);
        self.send(ADD_DRIVER, &data[..length], Some(Resources::copy(program)));
    }

    fn add_faulty(&self, resources: &Resources, fault: u64, response_limit: u16) {
        let manifest = Manifest {
            response_limit,
            // Il driver difettoso è questo programma, più grande di quello vero.
            pages: 400,
            ..MANIFEST
        };
        let arguments = [Behavior::FaultyDriver as u64, fault];
        self.add_driver(&manifest, &resources.faulty, arguments);
    }

    fn receive(&self, buffer: &mut [u8]) -> Received {
        ok(self.owner.receive(buffer, Some(Duration::from_secs(20))))
    }

    /// Collega un client al driver, appena è pronto.
    pub(crate) fn connect(&self, name: &str) -> Channel {
        for _ in 0..1000 {
            let received = self.ask(0, name);
            if received.kind == CONNECTED {
                return Channel(one_handle(received));
            }
            assert!(received.kind == UNAVAILABLE, "risposta inattesa");
            ok(nova_rt::sleep(Duration::from_millis(10)));
        }
        panic!("driver mai pronto")
    }

    /// Chiede un canale verso un driver con questo nome, dopo averne saltati alcuni.
    fn ask(&self, skipped: u8, name: &str) -> Received {
        let mut data = [skipped; 1 + MAX_NAME];
        data[1..=name.len()].copy_from_slice(name.as_bytes());
        self.send(CONNECT, &data[..=name.len()], None);
        // Il numero del dispositivo.
        self.receive(&mut [0; 4])
    }

    /// Attende che il gestore rinunci al driver.
    fn wait_abandoned(&self) -> Outcome {
        let mut data = [0; 64];
        let received = self.receive(&mut data);
        assert!(received.kind == ABANDONED, "messaggio inatteso");
        let (outcome, name) = data[..received.length].split_at(8);
        assert!(name == MANIFEST.name.as_bytes(), "nome errato");
        match outcome.try_into().map(u64::from_le_bytes) {
            Ok(value) => match Outcome::decode(value) {
                Some(outcome) => outcome,
                None => panic!("esito non valido"),
            },
            Err(_) => panic!("esito troppo corto"),
        }
    }

    /// Chiude il gestore e controlla che il dispositivo torni libero.
    pub(crate) fn close(self, device: &Device) {
        drop(self.owner);
        ok(wait(&[&self.process.0], Some(Duration::from_secs(10))));
        assert!(
            ok(self.process.outcome()) == Some(Outcome::Exited(0)),
            "gestore interrotto"
        );
        drop(ok(device.open()));
    }
}

/// Chiede numeri casuali e restituisce il tipo della risposta.
fn ask(client: &Channel, length: u32, buffer: &mut [u8]) -> Result<Received, CallError> {
    let data = length.to_le_bytes();
    let mut request = Message {
        protocol: RANDOM,
        kind: GET,
        data: &data,
        ..Message::default()
    };
    client.send(&mut request, None)?;
    client.receive(buffer, Some(Duration::from_secs(20)))
}

fn check_random(client: &Channel, length: usize) -> Result<(), CallError> {
    let mut buffer = [0; MAX_MESSAGE];
    let received = ask(client, length as u32, &mut buffer)?;
    assert!(
        received.kind == DATA && received.length == length,
        "risposta errata"
    );
    assert!(
        length < 16 || buffer[..length].iter().any(|byte| *byte != 0),
        "dati assenti"
    );
    Ok(())
}

pub(crate) fn manage(handle: u64) {
    let resources = Resources::receive(handle);
    use_real_driver(&resources);
    let _ = nova_rt::log("Driver vero provato");
    recover(&resources, CRASH, 500);
    recover(&resources, HANG, 300);
    let _ = nova_rt::log("Driver interrotti e bloccati provati");

    // Driver che non riescono mai a partire.
    for (fault, limit, expected) in [
        (EXIT, 500, Outcome::Exited(1)),
        (NEVER_READY, 100, Outcome::Stopped),
    ] {
        let session = resources.start();
        session.add_faulty(&resources, fault, limit);
        assert!(session.wait_abandoned() == expected, "esito errato");
        session.close(&resources.device);
    }
    // Chi non dichiara di usare la memoria non la ottiene.
    let session = resources.start();
    let manifest = Manifest {
        memory_access: false,
        is_realtime: false,
        ..MANIFEST
    };
    session.add_driver(&manifest, &resources.random, [0; 2]);
    let outcome = session.wait_abandoned();
    assert!(outcome == Outcome::Exited(1), "accesso non dichiarato");
    session.close(&resources.device);
    let _ = nova_rt::log("Driver abbandonati provati");
}

fn use_real_driver(resources: &Resources) {
    let session = resources.start();
    // Richieste che il gestore deve ignorare.
    ok(session.owner.send(&mut text(b"altro"), None));
    let copy = || Some(Resources::copy(&resources.random));
    session.send(ADD_DRIVER, &[1; 40], copy());
    session.send(ADD_DRIVER, &[], None);
    session.send(ADD_DEVICE, &[0; 5], copy());
    let other_framework = Manifest {
        framework: 9,
        ..MANIFEST
    };
    session.add_driver(&other_framework, &resources.random, [0; 2]);

    // Adatto a tutta la classe: quello che indica il modello ha la precedenza.
    let generic = Manifest {
        name: "generico",
        devices: [
            Some(Match::Class {
                class: 0,
                subclass: 0xff,
            }),
            None,
            None,
            None,
        ],
        ..MANIFEST
    };
    // Il dispositivo resta senza driver finché non arriva quello giusto.
    assert!(
        session.ask(0, MANIFEST.name).kind == UNAVAILABLE,
        "driver assente"
    );
    session.add_driver(&MANIFEST, &resources.random, [0; 2]);
    session.add_driver(&generic, &resources.faulty, [0; 2]);

    let client = session.connect(MANIFEST.name);
    let other = session.connect(MANIFEST.name);
    for length in [1, 16, 100, MAX_MESSAGE] {
        ok(check_random(&client, length));
        ok(check_random(&other, length));
    }
    for length in [0, MAX_MESSAGE as u32 + 1, u32::MAX] {
        let received = ok(ask(&client, length, &mut []));
        assert!(received.kind == REFUSED, "richiesta errata accettata");
    }
    // Un protocollo diverso chiude quel client, non gli altri.
    ok(client.send(&mut text(b"altro"), None));
    assert!(
        client.receive(&mut [], None).err() == Some(CallError::Closed),
        "client ancora collegato"
    );
    ok(check_random(&other, 32));
    session.close(&resources.device);
}

/// Il driver si interrompe o si blocca ogni [`SERVED`] richieste: le altre devono riuscire.
fn recover(resources: &Resources, fault: u64, limit: u16) {
    let session = resources.start();
    session.add_faulty(resources, fault, limit);
    let mut client = session.connect(MANIFEST.name);
    // Supera senza interruzioni alcuni controlli periodici.
    ok(nova_rt::sleep(Duration::from_millis(1500)));
    let mut failures = 0;
    for _ in 0..3 * SERVED {
        while let Err(error) = check_random(&client, 64) {
            assert!(error == CallError::Closed, "errore inatteso");
            failures += 1;
            client = session.connect(MANIFEST.name);
        }
    }
    assert!(failures == 2, "interruzioni diverse da quelle attese");
    session.close(&resources.device);
}
