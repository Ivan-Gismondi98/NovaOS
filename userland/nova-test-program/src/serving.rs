//! Servizio avviato da questo programma, che fa le veci del gestore dei servizi.

use core::time::Duration;

use nova_rt::ipc::{Channel, Message, wait};
use nova_rt::process::{Launch, Limits, Outcome, Priority, Process, Program};
use nova_supervision::{CLIENT, CONNECT, MAX_NAME, PROTOCOL, READY, RENEW, RESOURCES, UNAVAILABLE};

use crate::ipc::ok;

const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Running {
    owner: Channel,
    pub(crate) process: Process,
}

impl Running {
    /// Avvia un servizio che usa un dispositivo, raggiunto da `driver`.
    pub(crate) fn start(driver: Channel, program: &Program, priority: Priority) -> Self {
        let [owner, far] = ok(Channel::pair());
        let launch = Launch {
            pages: 1500,
            limits: Limits {
                priority,
                ..Limits::NONE
            },
            ..Launch::ORDINARY
        };
        let process = ok(program.start_with(&launch, Some(far.0)));
        let running = Self { owner, process };
        running.give(Some(driver));
        let mut name = [0; MAX_NAME];
        let received = loop {
            let received = ok(running.owner.receive(&mut name, Some(TIMEOUT)));
            if (received.protocol, received.kind) != (PROTOCOL, CONNECT) {
                break received;
            }
            // Non ci sono altri servizi.
            running.send(UNAVAILABLE, None);
        };
        assert!(
            (received.protocol, received.kind) == (PROTOCOL, READY),
            "servizio non pronto"
        );
        running
    }

    fn send(&self, kind: u32, channel: Option<Channel>) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            handles: [channel.map(|channel| channel.0), None, None, None],
            ..Message::default()
        };
        ok(self.owner.send(&mut message, None));
    }

    /// Consegna al servizio un dispositivo, o nessuno.
    pub(crate) fn give(&self, driver: Option<Channel>) {
        self.send(RESOURCES, driver);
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
        self.send(CLIENT, Some(far));
        near
    }

    pub(crate) fn end(&self) -> Option<Outcome> {
        ok(wait(&[&self.process.0], Some(TIMEOUT)));
        ok(self.process.outcome())
    }
}
