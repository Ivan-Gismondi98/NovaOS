//! Applicazioni installate, che la shell apre per nome. Le apre la scrivania, come quando si scelgono nel dock: la shell
//! non ne riceve i permessi, e non sa quando si chiudono.

use std::io;
use std::os::nova::take_service;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use nova_app_client::{Applications, Error, Refusal, Request, SERVICE};
use nova_rt::ipc::{Channel, Handle};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Assente se chi ha avviato la shell non le permette di aprire applicazioni, come per uno script avviato da un'altra
/// shell, o se il gestore non risponde più.
static LINK: LazyLock<Mutex<Option<Applications>>> = LazyLock::new(|| {
    let channel = take_service(SERVICE).and_then(Handle::from_raw);
    Mutex::new(channel.map(|channel| Applications::new(Channel(channel))))
});

/// Restituisce [`io::ErrorKind::NotFound`] se nessuna applicazione ha questo nome.
pub(crate) fn open(name: &str) -> io::Result<()> {
    let mut link = LINK.lock().unwrap_or_else(PoisonError::into_inner);
    let applications = link.as_mut().ok_or(io::ErrorKind::NotFound)?;
    let result = applications.perform(&Request::Open(name), TIMEOUT);
    match result {
        Ok(()) => Ok(()),
        Err(Error::Refused(Refusal::NotFound | Refusal::Request) | Error::Protocol) => {
            Err(io::ErrorKind::NotFound.into())
        }
        Err(Error::Refused(refusal)) => Err(io::Error::other(reason(refusal))),
        Err(Error::Call(_)) => {
            // La risposta potrebbe arrivare più tardi, e sembrare quella di un'altra richiesta.
            *link = None;
            Err(io::Error::other("la scrivania non risponde"))
        }
    }
}

fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Forbidden => "si apre solo dalla scrivania",
        Refusal::Signature => "i suoi file sono stati modificati, va installata di nuovo",
        Refusal::Application => "non è installata correttamente",
        _ => "la scrivania non può aprirla",
    }
}
