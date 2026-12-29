//! Servizio avviato da questo programma, che fa le veci del gestore dei servizi.

use core::array;
use core::time::Duration;

use nova_rt::ipc::{Channel, Message, wait};
use nova_rt::process::{Launch, Limits, Outcome, Priority, Process, Program};
use nova_supervision::{
    CLIENT, CONNECT, GROUP, MAX_NAME, PROTOCOL, READY, RENEW, RESOURCES, UNAVAILABLE,
};

use crate::ipc::ok;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Risorsa che raggruppa i driver dei dispositivi di un tipo, al massimo uno.
pub(crate) fn group(driver: Option<Channel>) -> Channel {
    let [near, far] = ok(Channel::pair());
    let mut message = Message {
        protocol: PROTOCOL,
        kind: GROUP,
        data: &[driver.is_some().into()],
        handles: [driver.map(|driver| driver.0), None, None, None],
    };
    ok(near.send(&mut message, None));
    far
}

pub(crate) struct Running {
    owner: Channel,
    pub(crate) process: Process,
}

impl Running {
    /// Avvia un servizio con le sue risorse, di solito i canali verso i driver.
    pub(crate) fn start<const N: usize>(
        resources: [Option<Channel>; N],
        program: &Program,
        priority: Priority,
    ) -> Self {
        Self::start_with(resources, program, priority, 1500)
    }

    /// Come [`Self::start`], con un'altra quantità di memoria.
    pub(crate) fn start_with<const N: usize>(
        resources: [Option<Channel>; N],
        program: &Program,
        priority: Priority,
        pages: u64,
    ) -> Self {
        let [owner, far] = ok(Channel::pair());
        let launch = Launch {
            pages,
            limits: Limits {
                priority,
                ..Limits::NONE
            },
            ..Launch::ORDINARY
        };
        let process = ok(program.start_with(&launch, Some(far.0)));
        let running = Self { owner, process };
        running.give(resources);
        let mut name = [0; MAX_NAME];
        let received = loop {
            let received = ok(running.owner.receive(&mut name, Some(TIMEOUT)));
            if (received.protocol, received.kind) != (PROTOCOL, CONNECT) {
                break received;
            }
            // Non ci sono altri servizi.
            running.send(UNAVAILABLE, []);
        };
        assert!(
            (received.protocol, received.kind) == (PROTOCOL, READY),
            "servizio non pronto"
        );
        running
    }

    fn send<const N: usize>(&self, kind: u32, channels: [Option<Channel>; N]) {
        let mut channels = channels.into_iter();
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            handles: array::from_fn(|_| Some(channels.next()??.0)),
            ..Message::default()
        };
        ok(self.owner.send(&mut message, None));
    }

    /// Consegna al servizio le risorse disponibili, anche nessuna.
    pub(crate) fn give<const N: usize>(&self, resources: [Option<Channel>; N]) {
        self.send(RESOURCES, resources);
    }

    /// Attende che il servizio chieda di nuovo il suo dispositivo.
    pub(crate) fn wait_request(&self) {
        let received = ok(self.owner.receive(&mut [], Some(TIMEOUT)));
        assert!(
            (received.protocol, received.kind) == (PROTOCOL, RENEW),
            "messaggio inatteso"
        );
    }

    pub(crate) fn connect(&self) -> Channel {
        let [near, far] = ok(Channel::pair());
        self.send(CLIENT, [Some(far)]);
        near
    }

    pub(crate) fn end(&self) -> Option<Outcome> {
        ok(wait(&[&self.process.0], Some(TIMEOUT)));
        ok(self.process.outcome())
    }
}
