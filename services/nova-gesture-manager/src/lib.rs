//! NOVA Gesture Manager: riconosce i gesti di sistema.
//!
//! Il servizio grafico gli invia i movimenti delle dita e riceve ciò che significano. Se si arresta, clic, tasti e
//! tocchi continuano a funzionare e il gestore dei servizi lo riavvia: per questo è un processo a parte.
#![no_std]

use nova_gestures::{PROTOCOL, REPLY, Recognizer, Request};
use nova_preferences::{Error, Gestures};
use nova_service::{MAX_MESSAGE, Manager, Reply, Resources, Service};

/// Il solo servizio che conosce le dita.
const DISPLAY: &str = "display";
/// Risposta a una richiesta errata.
const REFUSED: u32 = 101;

pub struct GestureManager;

impl Service for GestureManager {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = false;
    /// Il gesto in corso di chi invia le dita.
    type Client = Recognizer;
    type Error = Error;

    fn start(_: &mut Manager, _: Resources) -> Result<Self, Error> {
        Recognizer::new(&Gestures::default())?;
        Ok(Self)
    }

    fn connect(&mut self, name: &str) -> Option<Recognizer> {
        // Le scelte dell'utente arrivano come prima richiesta.
        (name == DISPLAY)
            .then(|| Recognizer::new(&Gestures::default()))?
            .ok()
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        recognizer: &mut Recognizer,
        request: nova_service::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Recognizer>, Error> {
        let data = &buffer[..request.length];
        let Some(request) = Request::decode(request.kind, data) else {
            return Ok(Reply::new(REFUSED));
        };
        let length = recognizer.handle(&request).encode(buffer);
        Ok(Reply {
            length,
            ..Reply::new(REPLY)
        })
    }
}
