//! Collegamento al lettore dello schermo, che parla in un processo a parte.

use core::time::Duration;

use nova_display_protocol::Speech;
use nova_display_protocol::reader::{PROTOCOL, SAY, SERVICE, STOP, reply};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_service::Manager;

/// Attesa prima di cercare di nuovo il lettore, che intanto riparte.
const RETRY: Duration = Duration::from_millis(100);
const NOW: Option<Duration> = Some(Duration::ZERO);

/// Se il lettore non c'è, o non ha una voce, tutto il resto funziona lo stesso.
#[derive(Default)]
pub(crate) struct Reader {
    /// L'utente lo ha acceso.
    is_on: bool,
    channel: Option<Channel>,
    /// Quando cercarlo. `None` se è collegato, spento o non tornerà più.
    next_attempt: Option<Duration>,
    /// Ciò che c'è sullo schermo: chi accende il lettore deve sapere dov'è.
    text: Option<Speech>,
    /// Non ha ancora risposto all'ultima richiesta. Una alla volta: chi scrive in fretta sente l'ultimo carattere, invece
    /// di riempire la coda.
    is_busy: bool,
    /// Il testo va ancora inviato, o il silenzio se non c'è.
    is_waiting: bool,
}

impl Reader {
    pub(crate) fn handle(&self) -> Option<&Handle> {
        self.channel.as_ref().map(|channel| &channel.0)
    }

    pub(crate) fn next_attempt(&self) -> Option<Duration> {
        self.next_attempt
    }

    pub(crate) fn turn(&mut self, is_on: bool) {
        if self.is_on == is_on {
            return;
        }
        // Senza più questo canale il lettore tace.
        *self = Self {
            is_on,
            next_attempt: is_on.then_some(Duration::ZERO),
            ..Self::default()
        };
    }

    /// Cerca il lettore, se è il momento.
    pub(crate) fn connect(&mut self, manager: &mut Manager) -> Result<(), CallError> {
        let next = &mut self.next_attempt;
        if next.take_if(|next| *next <= nova_rt::now()).is_some() {
            self.channel = manager.connect(SERVICE)?;
            log!(
                "Lettore dello schermo {}",
                if self.channel.is_some() {
                    "pronto"
                } else {
                    "non disponibile"
                }
            );
            self.is_busy = false;
            self.is_waiting = self.text.is_some();
            self.send();
        }
        Ok(())
    }

    /// Dice un testo al posto di quello precedente.
    pub(crate) fn say(&mut self, text: Speech) {
        self.text = Some(text);
        self.is_waiting = true;
        self.send();
    }

    /// Smette, e dimentica ciò che c'era sullo schermo.
    pub(crate) fn stop(&mut self) {
        if self.text.take().is_some() {
            self.is_waiting = true;
            self.send();
        }
    }

    fn send(&mut self) {
        let Some(channel) = &self.channel else {
            return;
        };
        if self.is_busy || !self.is_waiting {
            return;
        }
        let (kind, text) = match &self.text {
            Some(text) => (SAY, text.as_str()),
            None => (STOP, ""),
        };
        let mut message = Message {
            protocol: PROTOCOL,
            kind,
            data: text.as_bytes(),
            ..Message::default()
        };
        // Un lettore che non legge non deve far attendere il puntatore.
        let result = channel.send(&mut message, NOW);
        self.is_waiting = false;
        self.is_busy = true;
        if result.is_err() {
            self.disconnect();
        }
    }

    fn disconnect(&mut self) {
        self.channel = None;
        if !self.is_waiting {
            // Se è stato questo testo a interromperlo, ripeterlo lo interromperebbe di nuovo.
            self.text = None;
        }
        self.next_attempt = Some(nova_rt::now() + RETRY);
        log!("Lettore dello schermo interrotto");
    }

    /// Legge le risposte arrivate, e invia ciò che nel frattempo è cambiato.
    pub(crate) fn read(&mut self) {
        while let Some(channel) = &self.channel {
            match channel.receive(&mut [], NOW) {
                Err(CallError::TimedOut) => return,
                Ok(received)
                    if received.protocol == PROTOCOL
                        && matches!(received.kind, reply::DONE | reply::SILENT) =>
                {
                    self.is_busy = false;
                    self.send();
                }
                _ => self.disconnect(),
            }
        }
    }
}
