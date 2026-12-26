//! Collegamento al servizio dei segreti, che riceve le chiavi ricavate dalle password.

use core::time::Duration;

use nova_secrets_client::{Error, Refusal, Request, SERVICE, Secrets};
use nova_service::Manager;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

#[derive(Default)]
pub(crate) struct Link(Option<Secrets>);

impl Link {
    /// Invia una richiesta e ne attende l'esito. `None` se il servizio non è disponibile.
    pub(crate) fn send(
        &mut self,
        manager: &mut Manager,
        request: &Request<'_>,
    ) -> Option<Result<(), Refusal>> {
        // Se il servizio è ripartito serve un canale nuovo.
        for _ in 0..2 {
            if self.0.is_none() {
                self.0 = manager.connect(SERVICE).ok().flatten().map(Secrets);
            }
            match self.0.as_ref()?.perform(request, TIMEOUT) {
                Ok(()) => return Some(Ok(())),
                Err(Error::Refused(refusal)) => return Some(Err(refusal)),
                Err(_) => self.0 = None,
            }
        }
        None
    }
}
