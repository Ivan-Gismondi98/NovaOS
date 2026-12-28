//! Un utente vero: ciò che lascia un ospite si elimina, e l'immagine della pagina serve dopo la prova.

use std::os::nova::take_service;
use std::time::Duration;

use nova_identity_client::{Identity, Reply as Login, Request};
use nova_rt::ipc::{Channel, Handle, Message};
use nova_supervision::system::{OPEN_SESSION, PROTOCOL, SERVICE};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

fn service(name: &str) -> Channel {
    let channel = take_service(name).and_then(Handle::from_raw).map(Channel);
    channel.unwrap_or_else(|| panic!("servizio {name} assente"))
}

/// Crea l'utente ed entra una volta sola.
pub(crate) fn log_in() {
    let identity = Identity(service("identita"));
    let Ok((Login::Answer(false), _)) = identity.ask(&Request::Status, TIMEOUT) else {
        return;
    };
    let request = Request::SetUp {
        name: "prova",
        password: "una password lunga",
    };
    let Ok((Login::Ticket(ticket), _)) = identity.ask(&request, TIMEOUT) else {
        panic!("utente non creato");
    };
    let mut message = Message {
        protocol: PROTOCOL,
        kind: OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    service(SERVICE).send(&mut message, TIMEOUT).unwrap();
}
