//! Ingressi al servizio grafico: uno per la scrivania e uno per ogni applicazione.
//!
//! Chi chiede un canale ne riceve uno nuovo con i diritti stabiliti all'avvio, anche dopo che il servizio si
//! è interrotto.

use std::time::Duration;

use nova_display_client::{Control, Door, Error, Program, Wish, answer_door};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::{CallError, Rights};

/// Ingresso consegnato a un programma, visto da qui.
pub(crate) struct Entrance {
    channel: Channel,
    program: Program,
}

/// Servizio grafico della sessione.
pub(crate) struct Display {
    door: Door,
    /// Assente finché nessuno mostra finestre, e dopo un'interruzione.
    control: Option<Control>,
}

impl Display {
    pub(crate) fn new(door: Door) -> Self {
        Self {
            door,
            control: None,
        }
    }

    /// Chiede ai programmi con finestre di liberare memoria. Senza un servizio non ce ne sono.
    pub(crate) fn free_memory(&mut self, is_for_all: bool) {
        self.control.take_if(|control| {
            let result = control.free_memory(is_for_all, Some(Duration::ZERO));
            // Se è occupato la richiesta va persa: chi avvia un'applicazione controlla comunque la memoria.
            result.is_err_and(|error| error != CallError::TimedOut)
        });
    }

    /// `process` serve a sapere quale applicazione l'utente sta usando.
    fn open(&mut self, program: Program, process: Option<&Handle>) -> Result<Channel, Error> {
        // Senza diritti: chi lo riceve non può né fermare né misurare il programma.
        let process = || process.and_then(|process| process.duplicate(Rights::TRANSFER).ok());
        if let Some(control) = &self.control {
            match control.share_application(program, process()) {
                // Il servizio si è interrotto dall'ultima volta.
                Err(Error::Closed) => self.control = None,
                result => return result,
            }
        }
        let control = Control(self.door.open()?);
        let channel = control.share_application(program, process());
        self.control = Some(control);
        channel
    }
}

impl Entrance {
    /// Crea un ingresso e restituisce anche la parte da consegnare al programma.
    pub(crate) fn new(program: Program) -> Option<(Self, Channel)> {
        let [channel, far] = Channel::pair().ok()?;
        Some((Self { channel, program }, far))
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.channel.0
    }

    /// Nome del programma per l'utente.
    pub(crate) fn name(&self) -> &str {
        self.program.name.as_str()
    }

    /// Risponde al programma, se ha chiesto qualcosa: finestre, o con `choose` un file, vero se da salvare. Falso se
    /// l'ingresso non serve più. `process` è il programma, se è un'applicazione.
    pub(crate) fn answer(
        &self,
        display: &mut Display,
        process: Option<&Handle>,
        choose: impl FnOnce(bool) -> Result<Channel, Error>,
    ) -> bool {
        answer_door(&self.channel, |wish| match wish {
            Wish::Display => display.open(self.program, process),
            Wish::File => choose(false),
            Wish::Place => choose(true),
        })
    }
}
