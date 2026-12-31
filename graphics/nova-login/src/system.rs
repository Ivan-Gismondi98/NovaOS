//! Collega la schermata al servizio delle identità e a chi avvia il sistema.

use std::os::nova::take_service;
use std::process::exit;
use std::time::Duration;

use nova_display_client::Door;
use nova_file_protocol::owner::Locked;
use nova_identity_client::{
    Error, Identity, Refusal as Refused, Reply, Request as Question, Ticket,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system;
use zeroize::Zeroizing;

use crate::{Accounts, BORDER, End, Login, Purpose, Refusal, Request};

const NOW: Option<Duration> = Some(Duration::ZERO);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(10));

struct System {
    /// Assente finché i dati sono cifrati.
    identity: Option<Identity>,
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
        identity: service(nova_identity_client::SERVICE).ok().map(Identity),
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
        if (received.protocol, received.kind) == (system::PROTOCOL, system::ASK_PHRASE) {
            return Ok(Purpose::OpenData);
        }
        let is_known = (received.protocol, received.kind) == (system::PROTOCOL, system::LOG_IN);
        if !is_known {
            return Err("programma iniziale: richiesta sconosciuta".into());
        }
        let name = str::from_utf8(&data[..received.length]).map_err(|error| error.to_string())?;
        if !name.is_empty() {
            return Ok(Purpose::Unlock(name.into()));
        }
        let identity = self
            .identity
            .as_ref()
            .ok_or("servizio delle identità assente")?;
        match identity.ask(&Question::Status, TIMEOUT) {
            Ok((Reply::Answer(true), _)) => Ok(Purpose::LogIn),
            Ok((Reply::Answer(false), _)) => Ok(Purpose::SetUp),
            other => Err(format!("servizio delle identità: {other:?}")),
        }
    }

    fn ask_system(&mut self, kind: u32, data: &[u8]) {
        let mut message = Message {
            protocol: system::PROTOCOL,
            kind,
            data,
            ..Message::default()
        };
        let is_sent = self.system.send(&mut message, TIMEOUT).is_ok();
        self.failure = (!is_sent).then_some(Refusal::Unavailable);
    }

    /// Esito della frase. Se è giusta chi avvia il sistema chiude questo programma.
    fn phrase_answer(&self) -> Option<Result<(), Refusal>> {
        let mut result = [0];
        match self.system.receive(&mut result, NOW) {
            Err(CallError::TimedOut) => None,
            Ok(received) if received.kind == system::PHRASE_CHECKED => {
                Some(match (result[0], Locked::from_byte(result[0])) {
                    (0, _) => Ok(()),
                    (_, Some(Locked::Secret)) => Err(Refusal::Phrase),
                    (_, Some(Locked::Damaged)) => Err(Refusal::Damaged),
                    (_, Some(Locked::Unsupported)) => Err(Refusal::Unsupported),
                    (_, Some(Locked::Memory)) => Err(Refusal::Memory),
                    _ => Err(Refusal::Unavailable),
                })
            }
            _ => exit(1),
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
            Request::OpenData { phrase } => {
                return self.ask_system(system::PHRASE, phrase.as_bytes());
            }
            Request::ChangePhrase { current, new } => {
                let mut data = Zeroizing::new(Vec::with_capacity(system::MAX_PHRASE));
                // I campi non accettano testi più lunghi.
                data.push(u8::try_from(current.len()).unwrap_or_default());
                data.extend_from_slice(current.as_bytes());
                data.extend_from_slice(new.as_bytes());
                return self.ask_system(system::CHANGE_PHRASE, &data);
            }
            Request::SetUp { name, password } => Question::SetUp { name, password },
            Request::LogIn { name, password } => Question::LogIn { name, password },
            Request::Guest => Question::LogInAsGuest,
        };
        let identity = self.identity.as_ref();
        let is_sent = identity.is_some_and(|identity| identity.send(&question, TIMEOUT).is_ok());
        self.failure = (!is_sent).then_some(Refusal::Unavailable);
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        if let Some(failure) = self.failure.take() {
            return Some(Err(failure));
        }
        let Some(identity) = &self.identity else {
            return self.phrase_answer();
        };
        let refusal = match identity.receive(NOW) {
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
