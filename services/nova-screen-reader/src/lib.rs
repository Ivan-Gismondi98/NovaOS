//! Lettore dello schermo: dice il componente in uso, per chi non lo vede.
//!
//! È un processo a parte. Riceve frasi già pronte dal servizio grafico, solo della finestra che riceve la tastiera, e le
//! passa a una [`Voice`]. Se si arresta, il computer continua a funzionare e il gestore dei servizi lo riavvia.
//!
//! La voce del sistema è `voice/nova-voice`. Alcuni scenari di `tools/nova-dev` ne usano una che scrive nel registro ciò
//! che direbbe.
#![no_std]

use core::fmt::Debug;
use core::iter;
use core::time::Duration;

use nova_display_protocol::Speech;
use nova_display_protocol::reader::{PROTOCOL, SAY, STOP, reply};
use nova_rt::ipc::Handle;
use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};

/// Il solo servizio che conosce il componente in uso.
const DISPLAY: &str = "display";

/// Trasforma un testo in suono. Non attende di aver finito.
pub trait Voice: Sized {
    /// Vero se la dichiarazione del servizio prevede delle cartelle.
    const HAS_RESOURCES: bool = false;
    type Error: Debug;

    fn new(resources: Resources) -> Result<Self, Self::Error>;

    /// Smette ciò che stava dicendo e dice un testo. Falso se ora non può.
    fn say(&mut self, manager: &mut Manager, text: &str) -> bool;

    fn stop(&mut self);

    /// Oggetti da attendere mentre parla. Quando uno cambia si chiama [`Self::advance`].
    fn events(&self) -> impl Iterator<Item = &Handle> {
        iter::empty()
    }

    /// Tempo massimo prima della prossima chiamata a [`Self::advance`], se non succede altro.
    fn timeout(&self) -> Option<Duration> {
        None
    }

    /// Prosegue ciò che sta dicendo.
    fn advance(&mut self) {}
}

pub struct ScreenReader<V>(V);

impl<V: Voice> Service for ScreenReader<V> {
    const PROTOCOL: u32 = PROTOCOL;
    const HAS_RESOURCES: bool = V::HAS_RESOURCES;
    type Client = ();
    type Error = V::Error;

    fn start(_: &mut Manager, resources: Resources) -> Result<Self, V::Error> {
        V::new(resources).map(Self)
    }

    fn connect(&mut self, name: &str) -> Option<()> {
        (name == DISPLAY).then_some(())
    }

    fn events(&self) -> impl Iterator<Item = &Handle> {
        self.0.events()
    }

    fn timeout(&mut self) -> Option<Duration> {
        self.0.timeout()
    }

    fn update(&mut self, _: &mut Manager) -> Result<(), V::Error> {
        self.0.advance();
        Ok(())
    }

    fn handle(
        &mut self,
        manager: &mut Manager,
        (): &mut (),
        request: Request,
        buffer: &mut [u8; MAX_MESSAGE],
    ) -> Result<Reply<()>, V::Error> {
        let text = str::from_utf8(&buffer[..request.length]).ok();
        let kind = match (request.kind, text) {
            (SAY, Some(text)) if text.len() <= Speech::MAX_LENGTH => {
                if self.0.say(manager, text) {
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
