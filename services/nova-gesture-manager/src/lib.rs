//! NOVA Gesture Manager: riconosce i gesti di sistema.
//!
//! Il servizio grafico gli invia i movimenti delle dita e riceve ciò che significano. Se si arresta, clic, tasti e
//! tocchi continuano a funzionare e il gestore dei servizi lo riavvia: per questo è un processo a parte.
#![no_std]

use nova_gestures::{Gestures, PROTOCOL, REPLY, Request};
use nova_interaction::Problem;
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
    type Client = Gestures;
    type Error = Problem;

    fn start(_: &mut Manager, _: Resources) -> Result<Self, Problem> {
        Gestures::new()?;
        Ok(Self)
    }

    fn connect(&mut self, name: &str) -> Option<Gestures> {
        (name == DISPLAY).then(Gestures::new)?.ok()
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        gestures: &mut Gestures,
        request: nova_service::Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<Gestures>, Problem> {
        let data = &buffer[..request.length];
        let Some(request) = Request::decode(request.kind, data) else {
            return Ok(Reply::new(REFUSED));
        };
        let length = gestures.handle(&request).encode(buffer);
        Ok(Reply {
            length,
            ..Reply::new(REPLY)
        })
    }
}
