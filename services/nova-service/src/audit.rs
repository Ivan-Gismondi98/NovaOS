//! Accesso al registro delle operazioni.

use core::time::Duration;

use nova_audit_log::{
    Event, MAX_EVENT, OPEN, OPENED, PROTOCOL, RECORD, RECORDED, Result as Outcome, SERVICE,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};

use crate::Manager;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Registro delle operazioni, che il servizio deve dichiarare tra le dipendenze.
#[derive(Default)]
pub struct Audit(Option<Channel>);

impl Audit {
    /// Registra un'operazione e attende la conferma. Un guasto del registro non ferma il servizio:
    /// l'operazione compare allora nel registro del kernel.
    pub fn record(&mut self, manager: &mut Manager, action: &str, subject: &str, result: Outcome) {
        let event = Event {
            action,
            subject,
            result,
        };
        // Se il registro è ripartito serve un canale nuovo.
        for _ in 0..2 {
            if self.0.is_none() {
                self.0 = manager.connect(SERVICE).ok().flatten();
            }
            let Some(channel) = &self.0 else {
                break;
            };
            match send(channel, &event) {
                Ok(true) => return,
                Ok(false) => break,
                Err(_) => self.0 = None,
            }
        }
        let _ = nova_rt::log_format(format_args!(
            "Operazione non registrata: {action} {subject} {result:?}"
        ));
    }

    /// Canale da cui si può leggere il registro. Lo ottiene solo [`nova_audit_log::READERS`].
    pub fn open(&mut self, manager: &mut Manager) -> Option<Channel> {
        for _ in 0..2 {
            if self.0.is_none() {
                self.0 = manager.connect(SERVICE).ok().flatten();
            }
            match open(self.0.as_ref()?) {
                Ok(reader) => return reader,
                Err(_) => self.0 = None,
            }
        }
        None
    }
}

fn open(channel: &Channel) -> Result<Option<Channel>, CallError> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN,
        ..Message::default()
    };
    channel.send(&mut message, TIMEOUT)?;
    let received = channel.receive(&mut [0; 8], TIMEOUT)?;
    let [handle, ..] = received.handles;
    let is_opened = (received.protocol, received.kind) == (PROTOCOL, OPENED);
    Ok(handle.filter(|_| is_opened).map(Channel))
}

/// Falso se il registro rifiuta l'operazione.
fn send(channel: &Channel, event: &Event<'_>) -> Result<bool, CallError> {
    let mut data = [0; MAX_EVENT];
    let mut message = Message {
        protocol: PROTOCOL,
        kind: RECORD,
        // Un nome non valido arriva vuoto e il registro lo rifiuta.
        data: event.encode(&mut data).unwrap_or_default(),
        ..Message::default()
    };
    channel.send(&mut message, TIMEOUT)?;
    let received = channel.receive(&mut [0; 8], TIMEOUT)?;
    Ok((received.protocol, received.kind) == (PROTOCOL, RECORDED))
}
