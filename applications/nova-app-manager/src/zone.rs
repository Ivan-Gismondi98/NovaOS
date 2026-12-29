//! Il fuso orario dell'utente, per i programmi che mostrano pagine.

use std::time::{Duration, Instant};

use nova_preferences_client::{Error, MAX_TEXT, Preferences, Reply, Request, SERVICE, Settings};
use nova_rt::CallError;

use crate::relay::{OWN, Relay};

/// Attesa più lunga della risposta: intanto il gestore non fa altro.
const PATIENCE: Duration = Duration::from_secs(1);
/// Ogni quanto si inoltrano intanto le richieste degli altri programmi.
const TICK: Option<Duration> = Some(Duration::from_millis(5));

/// Nome del fuso orario scelto nelle impostazioni. Se il servizio non risponde è quello iniziale, che anche l'orologio
/// mostra in quel caso.
pub(crate) fn name(relays: &mut [Relay]) -> &'static str {
    let relay = relays.iter_mut().find(|relay| relay.name() == SERVICE);
    let preferences = relay.and_then(|relay| {
        let preferences = read(relay);
        relay.close(OWN);
        preferences
    });
    if preferences.is_none() {
        eprintln!("Fuso orario non letto: vale quello iniziale");
    }
    preferences.unwrap_or_default().time_zone.name()
}

fn read(relay: &mut Relay) -> Option<Preferences> {
    let end = Instant::now() + PATIENCE;
    let (_, channel) = relay.open(OWN).ok()??;
    let settings = Settings(channel);
    settings.send(&Request::Read, Some(Duration::ZERO)).ok()?;
    loop {
        relay.forward();
        match settings.receive(&mut [0; MAX_TEXT], TICK) {
            Ok((Reply::Text(text), _)) => return Preferences::parse(text).ok(),
            Err(Error::Call(CallError::TimedOut)) if Instant::now() < end => {}
            _ => return None,
        }
    }
}
