//! Programma che chiede la password, per entrare o per sbloccare lo schermo.

use core::time::Duration;

use nova_identity_client::{Reply, Request, Ticket};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_rt::{CallError, process};
use nova_supervision::system;

use crate::session::{self, Launch, Session};
use crate::{LOGIN_THREADS, Problem, System, lock};

const NOW: Option<Duration> = Some(Duration::ZERO);

/// Che cosa ha chiesto prima di terminare.
pub(crate) enum Answer {
    Ticket(Ticket),
    Restart,
    Nothing,
}

pub(crate) struct Guard {
    program: Session,
    channel: Channel,
    /// Ingresso al servizio grafico. Assente quando il programma non può più usarlo.
    door: Option<Channel>,
}

impl Guard {
    /// Avvia il programma, o restituisce `None` se non è sul disco. `name` è chi ha bloccato lo schermo, vuoto se
    /// chiunque può entrare.
    pub(crate) fn start(
        system: &mut System<'_>,
        name: &str,
        pages: u64,
    ) -> Result<Option<Self>, Problem> {
        let request = Request::ShareLogin;
        let (reply, identity) = system.services.ask_identity(&system.base, &request)?;
        let (Reply::Shared, Some(identity)) = (reply, identity) else {
            return Err(Problem::Reply);
        };
        let [channel, far] = Channel::pair()?;
        let mut message = Message {
            protocol: system::PROTOCOL,
            kind: system::LOG_IN,
            data: name.as_bytes(),
            ..Message::default()
        };
        channel.send(&mut message, NOW)?;
        let [door, display] = Channel::pair()?;
        let has_display = system.services.has_display;
        let launch = Launch {
            name: session::LOGIN,
            pages,
            threads: LOGIN_THREADS,
            home: None,
            services: [
                Some((nova_identity_protocol::SERVICE, identity.0)),
                Some((system::SERVICE, far)),
                has_display.then_some((nova_display_client::SERVICE, display)),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
        };
        let program = Session::start(&system.base.volumes, launch)?;
        Ok(program.map(|program| Self {
            program,
            channel,
            door: has_display.then_some(door),
        }))
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        let door = self.door.as_ref().map(|door| &door.0);
        self.program.handles().chain(door)
    }

    pub(crate) fn update(&mut self, system: &mut System<'_>) -> Result<(), Problem> {
        if let Some(door) = &self.door
            && !lock::answer_door(&mut system.services, &system.base, door)?
        {
            self.door = None;
        }
        self.program.log_output();
        Ok(())
    }

    /// Come è finito e che cosa ha chiesto, o `None` se è ancora in esecuzione.
    pub(crate) fn outcome(&self) -> Result<Option<(process::Outcome, Answer)>, Problem> {
        let Some(outcome) = self.program.outcome() else {
            return Ok(None);
        };
        let mut data = [0; 16];
        let received = match self.channel.receive(&mut data, NOW) {
            Ok(received) => received,
            Err(CallError::Closed) => return Ok(Some((outcome, Answer::Nothing))),
            Err(error) => return Err(error.into()),
        };
        let answer = match (received.protocol, received.kind, received.length) {
            (system::PROTOCOL, system::RESTART, 0) => Answer::Restart,
            (system::PROTOCOL, system::OPEN_SESSION, 16) => Answer::Ticket(Ticket(data)),
            _ => return Err(Problem::Reply),
        };
        Ok(Some((outcome, answer)))
    }
}
