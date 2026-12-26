//! Collegamento al servizio delle preferenze, che dimentica gli utenti eliminati.

use core::time::Duration;

use nova_preferences_client::{Request, SERVICE, Settings};
use nova_service::Manager;

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Falso se il servizio non c'è o non è riuscito. Il canale serve di rado, quindi non si conserva.
pub(crate) fn delete(manager: &mut Manager, user: u32) -> bool {
    let settings = manager.connect(SERVICE).ok().flatten().map(Settings);
    settings.is_some_and(|settings| settings.perform(&Request::Delete(user), TIMEOUT).is_ok())
}
