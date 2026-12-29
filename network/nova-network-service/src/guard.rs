//! Regole del firewall, lette dal servizio dei permessi.
//!
//! Una modifica vale subito. Se quel servizio si interrompe restano le ultime regole lette.

use core::time::Duration;

use nova_permissions_client::firewall::{Firewall, Place, Traffic};
use nova_permissions_client::{Error, Permissions, Refusal, Reply, Request, SERVICE};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle};
use nova_service::Manager;

/// Il servizio dei permessi può essere appena partito, o stare salvando un file.
const FIRST_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Intanto la rete è ferma.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(1));
/// Attesa prima di riprovare.
const RETRY: Duration = Duration::from_secs(5);

struct Link {
    permissions: Permissions,
    /// Riceve un messaggio a ogni modifica.
    changes: Channel,
}

pub(crate) struct Guard {
    link: Option<Link>,
    /// `None` finché non sono state lette.
    firewall: Option<Firewall>,
    /// Quando riprovare. `None` se il servizio dei permessi non c'è.
    retry: Option<Duration>,
}

impl Guard {
    pub(crate) fn new(manager: &mut Manager) -> Result<Self, CallError> {
        let mut guard = Self {
            link: None,
            firewall: None,
            retry: Some(Duration::ZERO),
        };
        guard.connect(manager, FIRST_TIMEOUT)?;
        Ok(guard)
    }

    /// Da attendere insieme al resto; poi va chiamato [`Self::refresh`].
    pub(crate) fn object(&self) -> Option<&Handle> {
        self.link.as_ref().map(|link| &link.changes.0)
    }

    pub(crate) fn time_left(&self, now: Duration) -> Option<Duration> {
        let retry = self.retry.filter(|_| self.link.is_none())?;
        Some(retry.saturating_sub(now))
    }

    /// Rilegge le regole se sono cambiate. In quel caso restituisce `true`.
    pub(crate) fn refresh(&mut self, manager: &mut Manager) -> Result<bool, CallError> {
        let Some(link) = &self.link else {
            if self.retry.is_none_or(|retry| nova_rt::now() < retry) {
                return Ok(false);
            }
            return self.connect(manager, TIMEOUT);
        };
        let mut has_changed = false;
        loop {
            match link.changes.receive(&mut [], Some(Duration::ZERO)) {
                Ok(_) => has_changed = true,
                Err(CallError::TimedOut) => break,
                Err(_) => {
                    // Si è interrotto: riparte tra poco.
                    self.link = None;
                    self.retry = Some(nova_rt::now());
                    return Ok(false);
                }
            }
        }
        Ok(has_changed && self.read(TIMEOUT))
    }

    fn connect(
        &mut self,
        manager: &mut Manager,
        timeout: Option<Duration>,
    ) -> Result<bool, CallError> {
        let Some(channel) = manager.connect(SERVICE)? else {
            self.retry = None;
            return Ok(false);
        };
        let permissions = Permissions(channel);
        if let Ok(changes) = permissions.watch(timeout) {
            self.link = Some(Link {
                permissions,
                changes,
            });
        }
        Ok(self.read(timeout))
    }

    /// Senza una risposta si riprova più tardi, da capo.
    fn read(&mut self, timeout: Option<Duration>) -> bool {
        let link = self.link.as_ref();
        match link.map(|link| read_all(&link.permissions, timeout)) {
            Some(Ok(firewall)) => {
                let has_changed = self.firewall.as_ref() != Some(&firewall);
                self.firewall = Some(firewall);
                has_changed
            }
            _ => {
                self.link = None;
                self.retry = Some(nova_rt::now() + RETRY);
                false
            }
        }
    }

    pub(crate) fn firewall(&self) -> Option<&Firewall> {
        self.firewall.as_ref()
    }

    /// Vero se non si sa ancora che cosa vuole l'amministratore. Senza il servizio dei permessi, come nelle prove della
    /// sola rete, non c'è nulla da sapere.
    pub(crate) fn is_unknown(&self) -> bool {
        self.firewall.is_none() && self.retry.is_some()
    }

    /// Vero se il traffico non deve passare. Senza regole le applicazioni non usano la rete.
    pub(crate) fn blocks(&self, traffic: &Traffic<'_>) -> bool {
        match &self.firewall {
            Some(firewall) => firewall.blocks(traffic),
            None => traffic.application.is_some(),
        }
    }
}

fn read_all(permissions: &Permissions, timeout: Option<Duration>) -> Result<Firewall, Error> {
    let mut firewall = Firewall::default();
    // Se cambiano mentre si leggono arriva un altro messaggio, e si rileggono.
    for index in 0.. {
        match permissions.ask(&Request::GetRule(index), timeout) {
            Ok((Reply::Rule(rule, is_permanent), _)) => {
                let _ = firewall.add(rule, is_permanent);
            }
            Err(Error::Refused(Refusal::NotFound)) => break,
            Err(error) => return Err(error),
            Ok(_) => return Err(Error::Protocol),
        }
    }
    for index in 0.. {
        match permissions.ask(&Request::GetNetwork(index), timeout) {
            Ok((Reply::Network(router), _)) => {
                let _ = firewall.set_place(router, Place::Private);
            }
            Err(Error::Refused(Refusal::NotFound)) => break,
            Err(error) => return Err(error),
            Ok(_) => return Err(Error::Protocol),
        }
    }
    match permissions.ask(&Request::GetNames, timeout) {
        Ok((Reply::Names(server), _)) => firewall.set_names(Some(server)),
        Err(Error::Refused(Refusal::NotFound)) => {}
        Err(error) => return Err(error),
        Ok(_) => return Err(Error::Protocol),
    }
    Ok(firewall)
}
