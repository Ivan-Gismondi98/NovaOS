//! Componente avviato da questo programma.

use core::time::Duration;

use nova_rt::ipc::{Channel, Handle, Message, Received, wait};
use nova_rt::process::{Launch, Limits, Outcome, Priority, Process, Program};

use crate::Error;

const NOW: Option<Duration> = Some(Duration::ZERO);
/// Attesa massima di una risposta. Comprende la preparazione di un disco lento.
const ANSWER_TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Tempo per fermarsi dopo la richiesta forzata.
const KILL_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Quando si elimina, il componente si chiude: prima con le buone, poi viene fermato.
pub struct Child {
    name: &'static str,
    process: Process,
    /// Assente solo durante la chiusura.
    channel: Option<Channel>,
    protocol: u32,
    /// Tempo concesso per concludere il lavoro.
    close_timeout: Duration,
}

impl Child {
    pub fn start(
        name: &'static str,
        program: &Program,
        (pages, stack_pages): (u64, u32),
        priority: Priority,
        protocol: u32,
        close_timeout: Duration,
    ) -> Result<Self, Error> {
        let [near, far] = Channel::pair()?;
        let launch = Launch {
            pages,
            stack_pages,
            limits: Limits {
                priority,
                ..Limits::NONE
            },
            ..Launch::ORDINARY
        };
        let process = program.start_with(&launch, Some(far.0))?;
        Ok(Self {
            name,
            process,
            channel: Some(near),
            protocol,
            close_timeout,
        })
    }

    /// Un processo già avviato, che riceve i messaggi su `channel`.
    #[must_use]
    pub fn adopt(
        name: &'static str,
        process: Process,
        channel: Channel,
        protocol: u32,
        close_timeout: Duration,
    ) -> Self {
        Self {
            name,
            process,
            channel: Some(channel),
            protocol,
            close_timeout,
        }
    }

    fn channel(&self) -> &Channel {
        match &self.channel {
            Some(channel) => channel,
            None => unreachable!("il canale manca solo durante la chiusura"),
        }
    }

    pub fn handles(&self) -> [&Handle; 2] {
        [&self.process.0, &self.channel().0]
    }

    pub fn send(&self, kind: u32, data: &[u8], handle: Option<Handle>) -> Result<(), Error> {
        self.send_all(&mut Message {
            protocol: self.protocol,
            kind,
            data,
            handles: [handle, None, None, None],
        })
    }

    pub fn send_all(&self, message: &mut Message<'_>) -> Result<(), Error> {
        let result = self.channel().send(message, ANSWER_TIMEOUT);
        result.map_err(|error| self.explain(error.into()))
    }

    pub fn receive(&self, buffer: &mut [u8]) -> Result<Received, Error> {
        let received = self.channel().receive(buffer, ANSWER_TIMEOUT);
        let received = received.map_err(|error| self.explain(error.into()))?;
        if received.protocol != self.protocol {
            return Err(Error::Reply);
        }
        Ok(received)
    }

    /// Esito, se il componente è finito.
    pub fn outcome(&self) -> Result<Option<Outcome>, Error> {
        Ok(self.process.outcome()?)
    }

    /// Messaggio arrivato senza una richiesta, se c'è. Fallisce se il componente è finito.
    pub fn news(&self, buffer: &mut [u8]) -> Result<Option<Received>, Error> {
        if let Some(outcome) = self.process.outcome()? {
            return Err(Error::Ended(self.name, outcome));
        }
        match self.channel().receive(buffer, NOW) {
            Ok(received) => Ok(Some(received)),
            Err(nova_rt::CallError::TimedOut) => Ok(None),
            Err(error) => Err(self.explain(error.into())),
        }
    }

    /// Se il componente è finito, conta il suo esito più dell'errore del canale.
    fn explain(&self, problem: Error) -> Error {
        // Un canale si chiude poco prima della fine del processo.
        let ended = wait(&[&self.process.0], Some(Duration::from_millis(100)));
        match (ended, self.process.outcome()) {
            (Ok(_), Ok(Some(outcome))) => Error::Ended(self.name, outcome),
            _ => problem,
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // Per tutti i componenti indica di concludere il lavoro e terminare.
        self.channel = None;
        if wait(&[&self.process.0], Some(self.close_timeout)).is_err() {
            crate::log(format_args!("{} non si chiude, viene fermato", self.name));
            stop(&self.process);
        }
    }
}

/// Ferma un processo e ne attende la fine.
pub fn stop(process: &Process) {
    let _ = process.stop();
    if wait(&[&process.0], KILL_TIMEOUT).is_err() {
        crate::log(format_args!("Un processo è ancora attivo"));
    }
}
