//! I servizi veri.

use std::time::Duration;

use nova_app_client::{Applications, Reply, Request};
use nova_audit_log::{LINES, MAX_LINES, PROTOCOL, READ, Record};
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Role,
};
use nova_permissions::firewall::Router;
use nova_permissions_client::{
    Error as PermissionError, Permissions, Refusal as PermissionRefusal, Reply as PermissionReply,
    Request as PermissionRequest,
};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Message};
use nova_ui::Options;
use nova_update_client::Updates;

use crate::protections::Firewall;
use crate::{Computer, Entry, Facts, MINIMUM, Refusal, SIZE, TITLE, Viewer};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(10));
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Finestra di RustySecurity.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Un servizio che non risponde più diventa assente: una risposta in ritardo si confonderebbe con quella a un'altra
/// richiesta.
pub struct System {
    applications: Option<Applications>,
    identity: Option<Identity>,
    firewall: Option<Permissions>,
    updates: Option<Updates>,
    /// Da qui si può soltanto leggere.
    log: Option<Channel>,
}

impl System {
    #[must_use]
    pub fn new(service: impl Fn(&str) -> Option<Channel>) -> Self {
        Self {
            applications: service(nova_app_client::SERVICE).map(Applications::new),
            identity: service(nova_identity_client::SERVICE).map(Identity),
            firewall: service(nova_permissions_client::SERVICE).map(Permissions),
            updates: service(nova_update_client::SERVICE).map(Updates),
            log: None,
        }
    }

    fn read_firewall(&mut self) -> Option<Firewall> {
        let firewall = self.firewall.as_ref()?;
        let rules = list(firewall, PermissionRequest::GetRule)?.len();
        let networks = list(firewall, PermissionRequest::GetNetwork)?;
        let applications = self.applications.as_mut()?;
        let is_private = match applications.ask(&Request::GetNetwork, TIMEOUT) {
            Ok(Reply::Network(status)) => {
                let router = status.and_then(|status| status.router_card);
                router.map(|card| networks.contains(&PermissionReply::Network(Router(card))))
            }
            _ => None,
        };
        Some(Firewall { rules, is_private })
    }
}

/// Risposte alle domande con un numero, fino all'ultima.
fn list(
    firewall: &Permissions,
    request: impl Fn(u32) -> PermissionRequest<'static>,
) -> Option<Vec<PermissionReply>> {
    let mut replies = Vec::new();
    for index in 0.. {
        match firewall.ask(&request(index), TIMEOUT) {
            Ok((reply, _)) => replies.push(reply),
            Err(PermissionError::Refused(PermissionRefusal::NotFound)) => break,
            Err(_) => return None,
        }
    }
    Some(replies)
}

/// Il canale che legge il registro, chiesto da chi ha appena scritto la password.
fn open_log(administration: &Identity) -> Result<Channel, Refusal> {
    match administration.ask(&IdentityRequest::OpenLog, TIMEOUT) {
        Ok((IdentityReply::Shared, Some(Identity(log)))) => Ok(log),
        _ => Err(Refusal::Unavailable),
    }
}

impl Computer for System {
    fn facts(&mut self) -> Facts {
        let firewall = self.read_firewall();
        if firewall.is_none() {
            self.firewall = None;
        }
        let versions = self.updates.as_ref();
        let versions = versions.and_then(|updates| updates.versions(TIMEOUT).ok());
        if versions.is_none() {
            self.updates = None;
        }
        let secure_boot = self.applications.as_mut().and_then(|applications| {
            match applications.ask(&Request::GetSecureBoot, TIMEOUT) {
                Ok(Reply::SecureBoot(is_active)) => is_active,
                _ => None,
            }
        });
        let is_encrypted = self.applications.as_mut().and_then(|applications| {
            match applications.ask(&Request::GetEncryption, TIMEOUT) {
                Ok(Reply::Encryption(is_encrypted)) => is_encrypted,
                _ => None,
            }
        });
        Facts {
            firewall,
            versions,
            secure_boot,
            is_encrypted,
        }
    }

    fn viewer(&mut self) -> Option<Viewer> {
        let answer = self
            .identity
            .as_ref()?
            .ask(&IdentityRequest::WhoAmI, TIMEOUT);
        let Ok((IdentityReply::User(user), _)) = answer else {
            self.identity = None;
            return None;
        };
        Some(match user.role {
            Role::Administrator => Viewer::Administrator,
            _ => Viewer::Other,
        })
    }

    fn unlock(&mut self, password: &str) {
        let request = IdentityRequest::Administer { password };
        // Se non parte, `answer` risponde che il servizio non c'è.
        let identity = self.identity.take();
        self.identity = identity.filter(|identity| identity.send(&request, TIMEOUT).is_ok());
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        let Some(identity) = &self.identity else {
            return Some(Err(Refusal::Unavailable));
        };
        Some(match identity.receive(NOW) {
            Err(IdentityError::Call(CallError::TimedOut)) => return None,
            // Il permesso di gestire gli utenti finisce qui: serve solo il registro.
            Ok((IdentityReply::Shared, Some(administration))) => {
                open_log(&administration).map(|log| self.log = Some(log))
            }
            Err(IdentityError::Refused(IdentityRefusal::Wrong)) => Err(Refusal::Wrong),
            Err(IdentityError::Refused(IdentityRefusal::Blocked(seconds))) => {
                Err(Refusal::Blocked(seconds))
            }
            Err(IdentityError::Refused(_)) => Err(Refusal::Unavailable),
            _ => {
                self.identity = None;
                Err(Refusal::Unavailable)
            }
        })
    }

    fn read(&mut self, mut is_restart: bool) -> Option<Vec<Entry>> {
        loop {
            match read(self.log.as_ref()?, is_restart) {
                None => {
                    self.log = None;
                    return None;
                }
                // Solo righe rovinate: più indietro può esserci dell'altro.
                Some((false, entries)) if entries.is_empty() => is_restart = false,
                Some((_, entries)) => return Some(entries),
            }
        }
    }
}

/// Vero se il registro è finito, e le operazioni dalla più recente.
fn read(log: &Channel, is_restart: bool) -> Option<(bool, Vec<Entry>)> {
    let mut message = Message {
        protocol: PROTOCOL,
        kind: READ,
        data: &[is_restart.into()],
        ..Message::default()
    };
    log.send(&mut message, TIMEOUT).ok()?;
    let mut data = [0; MAX_LINES];
    let received = log.receive(&mut data, TIMEOUT).ok()?;
    if (received.protocol, received.kind) != (PROTOCOL, LINES) {
        return None;
    }
    let lines = data[..received.length].split_inclusive(|byte| *byte == b'\n');
    let entries = lines.rev().filter_map(Record::parse).map(|record| Entry {
        number: record.number,
        date: record.date.map(|date| date.as_secs()),
        origin: record.origin.into(),
        action: record.action.into(),
        subject: record.subject.into(),
        result: record.result,
    });
    Some((received.length == 0, entries.collect()))
}
