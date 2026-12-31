//! Servizi: programmi senza finestra che lavorano per altre applicazioni.
//!
//! Un pacchetto con `tipo = servizio` in `applicazione.txt` non si apre: parte insieme alla prima applicazione che lo
//! richiede, con una riga come `richiede = conta-parole 0.1.0`, e finisce dopo l'ultima. Ce n'è uno solo per ogni utente,
//! con dati e permessi propri. L'applicazione gli fa domande con [`connect`], e il servizio risponde con [`serve`]. Che
//! cosa contengono domande e risposte lo decide chi scrive il servizio.
//!
//! **Un servizio lavora per chiunque lo richieda.** Se può fare qualcosa che le altre applicazioni non possono, come usare
//! la rete, deve controllare che cosa gli chiedono: una domanda può essere sbagliata o ingannevole.

use std::time::Duration;

use crate::Error;

/// Byte di una domanda o di una risposta.
pub const MAX_LENGTH: usize = 64 << 10;

/// Un servizio di un altro pacchetto.
#[derive(Debug)]
pub struct Service {
    #[cfg(target_os = "nova")]
    service: std::sync::Mutex<nova_app_service::Service>,
    /// Altrove non se ne può avere uno.
    #[cfg(not(target_os = "nova"))]
    never: std::convert::Infallible,
}

/// Collega al servizio del pacchetto `package`, che `applicazione.txt` richiede. Vale una volta sola per ogni avvio
/// dell'applicazione: il risultato va conservato. [`Error::Denied`] se il pacchetto non è tra quelli richiesti, non è un
/// servizio, o è già stato collegato.
pub fn connect(package: &str) -> Result<Service, Error> {
    #[cfg(target_os = "nova")]
    return crate::system::connect_service(package).map(|service| Service {
        service: std::sync::Mutex::new(service),
    });
    #[cfg(not(target_os = "nova"))]
    {
        let _ = package;
        Err(Error::NotNova)
    }
}

impl Service {
    /// Fa una domanda, fino a [`MAX_LENGTH`] byte, e attende la risposta al massimo per `limit`. La finestra intanto non
    /// risponde: per un lavoro lungo serve un altro thread. Le domande di più thread aspettano il proprio turno.
    ///
    /// Se il servizio si è interrotto l'errore è [`Error::Unavailable`], e resta tale finché l'applicazione non si riapre.
    pub fn ask(&self, question: &[u8], limit: Duration) -> Result<Vec<u8>, Error> {
        if question.len() > MAX_LENGTH {
            return Err(Error::Invalid);
        }
        #[cfg(target_os = "nova")]
        {
            let service = self.service.lock();
            let mut service = service.unwrap_or_else(std::sync::PoisonError::into_inner);
            service.ask(question, limit).map_err(|_| Error::Unavailable)
        }
        #[cfg(not(target_os = "nova"))]
        {
            let _ = limit;
            match self.never {}
        }
    }
}

/// Risponde alle applicazioni che richiedono questo servizio, una domanda alla volta. Finisce dopo l'ultima.
///
/// `answer` riceve l'identificativo di chi chiede, garantito dal sistema, e la domanda. La risposta può avere fino a
/// [`MAX_LENGTH`] byte: con una più lunga chi ha chiesto perde il servizio.
pub fn serve(answer: impl FnMut(&str, &[u8]) -> Vec<u8>) -> Result<(), Error> {
    #[cfg(target_os = "nova")]
    return crate::system::serve(answer);
    #[cfg(not(target_os = "nova"))]
    {
        let _ = answer;
        Err(Error::NotNova)
    }
}

// La libreria dei messaggi esiste solo su NOVA OS.
#[cfg(target_os = "nova")]
const _: () = assert!(MAX_LENGTH == nova_app_service::MAX_LENGTH);
