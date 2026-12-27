//! Collega la schermata al servizio delle identità e a chi avvia il sistema.

use std::os::nova::take_service;
use std::process::exit;
use std::time::Duration;

use nova_display_client::Door;
use nova_identity_client::{
    Error, Identity, Refusal as Refused, Reply, Request as Question, Ticket,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system;

use crate::{Accounts, BORDER, End, Login, Purpose, Refusal, Request};

const NOW: Option<Duration> = Some(Duration::ZERO);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(10));

struct System {
    identity: Identity,
    /// Verso chi avvia il sistema.
    system: Channel,
    /// La richiesta non è partita.
    failure: Option<Refusal>,
    asked: fn(Request<'_>),
}

pub struct Options {
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
    /// Riceve ogni richiesta prima che parta: serve alle prove.
    pub asked: fn(Request<'_>),
}

/// Chiede la password e, quando è giusta, termina.
pub fn run(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let service = |name: &str| {
        let channel = take_service(name).and_then(Handle::from_raw).map(Channel);
        channel.ok_or_else(|| format!("servizio {name} assente"))
    };
    let door = Door(service(nova_display_client::SERVICE)?);
    let system = System {
        identity: Identity(service(nova_identity_client::SERVICE)?),
        system: service(system::SERVICE)?,
        failure: None,
        asked: options.asked,
    };
    let purpose = system.purpose()?;
    let mut login = Login::new(Box::new(system), purpose);
    let place = nova_ui::Center { border: BORDER };
    nova_ui::run_centered(&mut || door.open(), place, options.portable, &mut login)
}

impl System {
    /// Che cosa va chiesto: lo dicono chi avvia il sistema, se lo schermo è bloccato, e il servizio delle identità.
    fn purpose(&self) -> Result<Purpose, String> {
        let mut data = [0; system::MAX_USER];
        let failed = |error| format!("programma iniziale: {error:?}");
        let received = self.system.receive(&mut data, TIMEOUT).map_err(failed)?;
        let is_known = (received.protocol, received.kind) == (system::PROTOCOL, system::LOG_IN);
        if !is_known {
            return Err("programma iniziale: richiesta sconosciuta".into());
        }
        let name = str::from_utf8(&data[..received.length]).map_err(|error| error.to_string())?;
        if !name.is_empty() {
            return Ok(Purpose::Unlock(name.into()));
        }
        match self.identity.ask(&Question::Status, TIMEOUT) {
            Ok((Reply::Answer(true), _)) => Ok(Purpose::LogIn),
            Ok((Reply::Answer(false), _)) => Ok(Purpose::SetUp),
            other => Err(format!("servizio delle identità: {other:?}")),
        }
    }

    /// Consegna il biglietto, o la richiesta di riavviare, e termina: il resto spetta a chi avvia il sistema.
    fn finish(&self, kind: u32, data: &[u8]) -> ! {
        let mut message = Message {
            protocol: system::PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        let is_sent = self.system.send(&mut message, TIMEOUT).is_ok();
        exit(i32::from(!is_sent))
    }
}

impl Accounts for System {
    fn ask(&mut self, request: Request<'_>) {
        (self.asked)(request);
        let question = match request {
            Request::SetUp { name, password } => Question::SetUp { name, password },
            Request::LogIn { name, password } => Question::LogIn { name, password },
            Request::Guest => Question::LogInAsGuest,
        };
        let is_sent = self.identity.send(&question, TIMEOUT).is_ok();
        self.failure = (!is_sent).then_some(Refusal::Unavailable);
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        if let Some(failure) = self.failure.take() {
            return Some(Err(failure));
        }
        let refusal = match self.identity.receive(NOW) {
            Err(Error::Call(CallError::TimedOut)) => return None,
            Ok((Reply::Ticket(Ticket(ticket)), _)) => self.finish(system::OPEN_SESSION, &ticket),
            // Il servizio si è interrotto, e questo canale con lui: chi avvia il sistema ne darà un altro.
            Err(Error::Call(_)) => exit(1),
            Err(Error::Refused(Refused::Wrong)) => Refusal::Wrong,
            Err(Error::Refused(Refused::Blocked(seconds))) => Refusal::Blocked(seconds),
            Err(Error::Refused(Refused::Name)) => Refusal::Name,
            Err(Error::Refused(Refused::Password)) => Refusal::Password,
            Ok(_) | Err(_) => Refusal::Unavailable,
        };
        Some(Err(refusal))
    }

    fn end(&mut self, end: End) {
        match end {
            End::Restart => self.finish(system::RESTART, &[]),
            // Terminare senza un biglietto chiude il sistema.
            End::ShutDown => exit(0),
        }
    }
}
