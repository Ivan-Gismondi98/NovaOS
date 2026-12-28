//! Ciò che serve alle prove delle schede: un amministratore e l'elenco.

use std::os::nova::take_service;
use std::time::Duration;

use nova_device_access_client::{Card, Cards, SERVICE, State};
use nova_identity_client::{Identity, Reply, Request};
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_supervision::system;

const TIMEOUT: Duration = Duration::from_secs(20);
const PASSWORD: &str = "una frase lunga";

fn service(name: &str) -> Option<Channel> {
    take_service(name).and_then(Handle::from_raw).map(Channel)
}

fn identity() -> Identity {
    Identity(service(nova_identity_client::SERVICE).expect("servizio di identità assente"))
}

/// Crea l'amministratore ed entra. La seconda volta la prova è finita.
pub(crate) fn log_in() {
    let identity = identity();
    let timeout = Some(TIMEOUT);
    let Ok((Reply::Answer(false), _)) = identity.ask(&Request::Status, timeout) else {
        return;
    };
    let request = Request::SetUp {
        name: "ada",
        password: PASSWORD,
    };
    let Ok((Reply::Ticket(ticket), _)) = identity.ask(&request, timeout) else {
        panic!("utente non creato");
    };
    let mut message = Message {
        protocol: system::PROTOCOL,
        kind: system::OPEN_SESSION,
        data: &ticket.0,
        ..Message::default()
    };
    let system = service(system::SERVICE).expect("programma iniziale assente");
    system.send(&mut message, timeout).unwrap();
}

pub(crate) struct Desk {
    pub(crate) cards: Cards,
    pub(crate) news: Event,
    administration: Identity,
}

impl Desk {
    /// `None` se il sistema non può avere schede da autorizzare.
    pub(crate) fn open() -> Option<Self> {
        let cards = service(SERVICE).map(Cards)?;
        let news = cards.watch().unwrap();
        let request = Request::Administer { password: PASSWORD };
        let Ok((Reply::Shared, Some(administration))) = identity().ask(&request, Some(TIMEOUT))
        else {
            panic!("amministrazione rifiutata");
        };
        Some(Self {
            cards,
            news,
            administration,
        })
    }

    pub(crate) fn ticket(&self, request: &Request<'_>) -> [u8; 16] {
        let Ok((Reply::Ticket(ticket), _)) = self.administration.ask(request, Some(TIMEOUT)) else {
            panic!("biglietto non ottenuto");
        };
        ticket.0
    }

    pub(crate) fn list(&self) -> Vec<Card> {
        let cards = (0..).map_while(|index| self.cards.card(index).unwrap());
        cards.collect()
    }

    pub(crate) fn state(&self, id: u32) -> Option<State> {
        let mut cards = self.list().into_iter();
        cards.find(|card| card.id == id).map(|card| card.state)
    }

    /// Attende un cambiamento nell'elenco.
    pub(crate) fn wait(&self) {
        wait(&[&self.news.0], Some(TIMEOUT)).unwrap();
    }
}

pub(crate) fn model(card: &Card) -> u16 {
    card.functions[0].expect("scheda senza dispositivi").model
}
