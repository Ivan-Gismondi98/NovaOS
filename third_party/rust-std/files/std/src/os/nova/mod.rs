//! Estensioni proprie di NOVA OS. **Provvisorie.**

#![stable(feature = "nova_services", since = "1.100.0")]

use crate::ffi::OsStr;
use crate::sys::environment;

/// Consegna il canale verso un servizio ricevuto da chi ha avviato il programma, come numero di un
/// handle che ora appartiene al chiamante. La seconda richiesta dello stesso nome non trova nulla.
///
/// I programmi avviati da questo non lo ricevono.
#[stable(feature = "nova_services", since = "1.100.0")]
pub fn take_service(name: &str) -> Option<u64> {
    environment().services.lock().unwrap().remove(OsStr::new(name))
}
