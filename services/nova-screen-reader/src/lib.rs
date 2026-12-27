//! Lettore dello schermo: dice il componente in uso, per chi non lo vede.
//!
//! È un processo a parte. Riceve frasi già pronte dal servizio grafico, solo della finestra che riceve la tastiera, e le
//! passa a una [`Voice`]. Se si arresta, il computer continua a funzionare e il gestore dei servizi lo riavvia.
//!
//! La voce non è ancora stata scelta, quindi nessun programma del sistema usa questo servizio: lo provano gli scenari di
//! `tools/nova-dev`, con una voce che scrive nel registro ciò che direbbe.
#![no_std]

use core::fmt::Debug;

use nova_display_protocol::Title;
use nova_display_protocol::reader::{PROTOCOL, SAY, STOP, reply};
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

/// Il solo servizio che conosce il componente in uso.
const DISPLAY: &str = "display";

/// Trasforma un testo in suono. Non attende di aver finito.
pub trait Voice: Sized {
    type Error: Debug;

    fn new() -> Result<Self, Self::Error>;

    /// Smette ciò che stava dicendo e dice un testo. Falso se ora non può.
    fn say(&mut self, text: &str) -> bool;

    fn stop(&mut self);
}

pub struct ScreenReader<V>(V);

impl<V: Voice> Service for ScreenReader<V> {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = false;
    type Client = ();
    type Error = V::Error;

    fn start(_: &mut Manager, _: Resources) -> Result<Self, V::Error> {
        V::new().map(Self)
    }

    fn connect(&mut self, name: &str) -> Option<()> {
        (name == DISPLAY).then_some(())
    }

    fn handle(
        &mut self,
        _: &mut Manager,
        (): &mut (),
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<()>, V::Error> {
        let text = str::from_utf8(&buffer[..request.length]).ok();
        let kind = match (request.kind, text) {
            (SAY, Some(text)) if text.len() <= Title::MAX_LENGTH => {
                if self.0.say(text) {
                    reply::DONE
                } else {
                    reply::SILENT
                }
            }
            (STOP, Some("")) => {
                self.0.stop();
                reply::DONE
            }
            _ => reply::REFUSED,
        };
        Ok(Reply::new(kind))
    }

    /// Senza il servizio grafico nessuno sa più che cosa c'è sullo schermo.
    fn disconnect(&mut self, (): ()) {
        self.0.stop();
    }
}
