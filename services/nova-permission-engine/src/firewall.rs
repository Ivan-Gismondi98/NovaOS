//! Regole del firewall e fiducia nelle reti. Le modifica solo un amministratore che ha ripetuto la password.

use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Ticket,
};
use nova_permissions::firewall::{Error, Firewall, Place, Rule};
use nova_permissions::{ADMINISTRATION, PROTOCOL, Refusal, Reply as Answer, Request as Question};
use nova_rt::ipc::{Channel, Message};
use nova_service::Manager;

use crate::files::FIREWALL;
use crate::{Client, Engine, Outcomes, Problem};

/// Nome del servizio di identità.
const IDENTITY: &str = "identita";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));
/// Oggetti delle operazioni nel registro.
const UNKNOWN: &str = "sconosciuto";
const EVERYONE: &str = "tutti";
const NETWORK: &str = "rete";

impl Engine {
    pub(crate) fn read_firewall(&self, question: &Question<'_>) -> Outcomes {
        let answer = match *question {
            Question::GetRule(index) => {
                let rule = self.firewall.rules().get(index as usize);
                rule.map(|(rule, is_permanent)| Answer::Rule(rule.clone(), *is_permanent))
            }
            Question::GetNetwork(index) => {
                let router = self.firewall.private().get(index as usize);
                router.copied().map(Answer::Network)
            }
            Question::GetNames => self.firewall.names().cloned().map(Answer::Names),
            _ => return Err(Refusal::Denied),
        };
        answer.map(|answer| (answer, None)).ok_or(Refusal::NotFound)
    }

    /// Restituisce il canale da consegnare a chi vuole sapere delle modifiche.
    pub(crate) fn watch(&mut self) -> Result<Channel, Refusal> {
        let [near, far] = Channel::pair().map_err(|_| Refusal::Limit)?;
        // Il servizio di rete è uno solo: se lo chiede di nuovo il canale precedente non serve più.
        self.watcher = Some(near);
        Ok(far)
    }

    fn tell_watcher(&self) {
        if let Some(watcher) = &self.watcher {
            let mut message = Message {
                protocol: PROTOCOL,
                ..Message::default()
            };
            // Se la coda è piena c'è già un messaggio da leggere, e poi si rilegge tutto. Se il canale è chiuso il
            // servizio di rete ne chiederà un altro.
            let _ = watcher.send(&mut message, Some(Duration::ZERO));
        }
    }

    /// Controlla l'autorizzazione con il servizio di identità.
    pub(crate) fn administer(&mut self, manager: &mut Manager, ticket: [u8; 16]) -> Outcomes {
        let identity = manager.connect(IDENTITY).ok().flatten().map(Identity);
        let identity = identity.ok_or(Refusal::Unavailable)?;
        let request = IdentityRequest::RedeemFirewall(Ticket(ticket));
        let result = match identity.ask(&request, TIMEOUT) {
            Ok((IdentityReply::User(user), _)) => Ok(user.name),
            Err(IdentityError::Refused(
                IdentityRefusal::Wrong | IdentityRefusal::Denied | IdentityRefusal::NotFound,
            )) => Err(Refusal::Denied),
            _ => Err(Refusal::Unavailable),
        };
        let subject = result.as_deref().unwrap_or(UNKNOWN);
        let outcome = match result {
            Ok(_) => Outcome::Success,
            Err(Refusal::Denied) => Outcome::Denied,
            Err(_) => Outcome::Failure,
        };
        self.audit
            .record(manager, "amministrazione-firewall", subject, outcome);
        result?;
        let until = nova_rt::now() + ADMINISTRATION;
        Ok((Answer::Administration, Some(Client::Administrator(until))))
    }

    pub(crate) fn answer_administrator(
        &mut self,
        manager: &mut Manager,
        until: Duration,
        question: Question<'_>,
    ) -> Result<Outcomes, Problem> {
        if nova_rt::now() >= until {
            return Ok(Err(Refusal::Denied));
        }
        let subject = |rule: &Rule| match &rule.application {
            Some(application) => application.name.clone(),
            None => EVERYONE.into(),
        };
        match question {
            Question::AddRule { rule, is_permanent } => {
                let subject = subject(&rule);
                self.change_firewall(manager, "firewall-blocca", &subject, |firewall| {
                    firewall.add(rule, is_permanent)
                })
            }
            Question::RemoveRule(rule) => {
                self.change_firewall(manager, "firewall-togli", &subject(&rule), |firewall| {
                    firewall.remove(&rule)
                })
            }
            Question::SetPlace(router, place) => {
                let action = match place {
                    Place::Public => "rete-pubblica",
                    Place::Private => "rete-privata",
                };
                self.change_firewall(manager, action, NETWORK, |firewall| {
                    firewall.set_place(router, place)
                })
            }
            Question::SetNames(server) => {
                let action = if server.is_some() {
                    "nomi-cifrati"
                } else {
                    "nomi-in-chiaro"
                };
                self.change_firewall(manager, action, NETWORK, |firewall| {
                    firewall.set_names(server);
                    Ok(())
                })
            }
            question => Ok(self.read_firewall(&question)),
        }
    }

    /// Una modifica vale solo dopo essere stata salvata, e resta nel registro delle operazioni.
    fn change_firewall(
        &mut self,
        manager: &mut Manager,
        action: &str,
        subject: &str,
        change: impl FnOnce(&mut Firewall) -> Result<(), Error>,
    ) -> Result<Outcomes, Problem> {
        let mut firewall = self.firewall.clone();
        let result = change(&mut firewall);
        if result.is_ok() && firewall != self.firewall {
            let content = firewall.write();
            if content != self.firewall.write() {
                self.files.save(&FIREWALL, &content)?;
            }
            self.firewall = firewall;
            self.tell_watcher();
        }
        let outcome = match result {
            Ok(()) => Outcome::Success,
            Err(_) => Outcome::Failure,
        };
        self.audit.record(manager, action, subject, outcome);
        Ok(result.map(|()| (Answer::Done, None)).map_err(Refusal::from))
    }
}
