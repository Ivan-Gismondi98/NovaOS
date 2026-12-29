//! Il fuso orario dell'utente, per i programmi che mostrano pagine.

use std::time::{Duration, Instant};

use nova_preferences_client::{Error, MAX_TEXT, Reply, Request, SERVICE, Settings};
use nova_rt::CallError;
use nova_rt::ipc::Channel;

use crate::relay::{OWN, Relay};

/// Attesa più lunga di ognuna delle due risposte: intanto il gestore non fa altro.
const PATIENCE: Duration = Duration::from_secs(1);
/// Ogni quanto si inoltrano intanto le richieste degli altri programmi.
const TICK: Option<Duration> = Some(Duration::from_millis(5));

/// Nome del fuso orario scelto nelle impostazioni. Se il servizio non risponde è quello iniziale, che anche l'orologio
/// mostra in quel caso.
pub(crate) fn name(relays: &mut [Relay]) -> &'static str {
    let relay = relays.iter_mut().find(|relay| relay.name() == SERVICE);
    let settings = relay.and_then(|relay| {
        let settings = open(relay);
        relay.close(OWN);
        settings
    });
    let preferences = settings.and_then(|settings| settings.read(Some(PATIENCE)).ok());
    if preferences.is_none() {
        eprintln!("Fuso orario non letto: vale quello iniziale");
    }
    preferences.unwrap_or_default().time_zone.name()
}

/// Come [`nova_preferences_client::Door::open`], inoltrando intanto le richieste.
fn open(relay: &mut Relay) -> Option<Settings> {
    let end = Instant::now() + PATIENCE;
    let (_, door) = relay.open(OWN).ok()??;
    let door = Settings(door);
    door.send(&Request::Renew, Some(Duration::ZERO)).ok()?;
    loop {
        relay.forward();
        match door.receive(&mut [0; MAX_TEXT], TICK) {
            Ok((Reply::Shared, Some(handle))) => return Some(Settings(Channel(handle))),
            Err(Error::Call(CallError::TimedOut)) if Instant::now() < end => {}
            _ => return None,
        }
    }
}
