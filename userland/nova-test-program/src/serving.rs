//! Servizio avviato da questo programma, che fa le veci del gestore dei servizi.

use core::time::Duration;

use nova_rt::ipc::{Channel, Message, wait};
use nova_rt::process::{Outcome, Process, Program};
use nova_supervision::{CLIENT, PROTOCOL, READY, RESOURCES};

use crate::ipc::ok;

const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Running {
    owner: Channel,
    pub(crate) process: Process,
}

impl Running {
    /// Avvia un servizio che usa un dispositivo, raggiunto da `driver`.
    pub(crate) fn start(driver: Channel, program: &Program) -> Self {
        let [owner, far] = ok(Channel::pair());
        let process = ok(program.start(1500, [0; 2], Some(far.0)));
        let running = Self { owner, process };
        running.send(RESOURCES, driver);
        let received = ok(running.owner.receive(&mut [], Some(TIMEOUT)));
        assert!(
            (received.protocol, received.kind) == (PROTOCOL, READY),
            "servizio non pronto"
        );
        running
    }

    fn send(&self, kind: u32, channel: Channel) {
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            handles: [Some(channel.0), None, None, None],
            ..Message::default()
        };
        ok(self.owner.send(&mut message, None));
    }

    pub(crate) fn connect(&self) -> Channel {
        let [near, far] = ok(Channel::pair());
        self.send(CLIENT, far);
        near
    }

    pub(crate) fn end(&self) -> Option<Outcome> {
        ok(wait(&[&self.process.0], Some(TIMEOUT)));
        ok(self.process.outcome())
    }
}
