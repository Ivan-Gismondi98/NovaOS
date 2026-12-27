//! Schede collegate a computer acceso: restano ferme finché un amministratore non le autorizza.
//!
//! `tools/nova-dev`, `hotplug.rs`, le collega e controlla nel registro che nessun driver sia partito prima.

use std::os::nova::take_service;
use std::thread::sleep;
use std::time::Duration;

use nova_device_access_client::{Card, Cards, Error, Failure, SERVICE, State};
use nova_identity_client::{Identity, Reply, Request};
use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
use nova_supervision::system;

const TIMEOUT: Duration = Duration::from_secs(20);
/// Tempo in cui un driver partirebbe.
const PAUSE: Duration = Duration::from_secs(1);
const PASSWORD: &str = "una frase lunga";
/// Un generatore di numeri casuali: resta in attesa finché viene tolto.
const IGNORED: u16 = 0x1044;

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

struct Desk {
    cards: Cards,
    news: Event,
    administration: Identity,
}

impl Desk {
    fn ticket(&self, request: &Request<'_>) -> [u8; 16] {
        let Ok((Reply::Ticket(ticket), _)) = self.administration.ask(request, Some(TIMEOUT)) else {
            panic!("biglietto non ottenuto");
        };
        ticket.0
    }

    fn list(&self) -> Vec<Card> {
        let cards = (0..).map_while(|index| self.cards.card(index).unwrap());
        cards.collect()
    }

    fn state(&self, id: u32) -> Option<State> {
        let mut cards = self.list().into_iter();
        cards.find(|card| card.id == id).map(|card| card.state)
    }

    fn allow(&self, card: &Card) {
        let ticket = self.ticket(&Request::AuthorizeDevice);
        self.cards.allow(ticket, card.id).unwrap();
        assert_eq!(self.state(card.id), Some(State::Allowed));
        println!("Scheda autorizzata: {:04x}", model(card));
    }

    /// Tutto ciò che non deve attivare una scheda.
    fn check_refusals(&self, id: u32) {
        let refused = |failure| Err(Error::Refused(failure));
        assert_eq!(self.cards.allow([1; 16], id), refused(Failure::Denied));
        let other = self.ticket(&Request::AuthorizeClock);
        assert_eq!(self.cards.allow(other, id), refused(Failure::Denied));
        let ticket = self.ticket(&Request::AuthorizeDevice);
        assert_eq!(
            self.cards.allow(ticket, id + 1000),
            refused(Failure::NotFound)
        );
        // Il biglietto è già stato usato.
        assert_eq!(self.cards.allow(ticket, id), refused(Failure::Denied));
        assert_eq!(self.state(id), Some(State::Waiting));
        self.cards.refuse(id).unwrap();
        sleep(PAUSE);
        assert_eq!(self.state(id), Some(State::Refused));
        println!("Scheda rifiutata");
    }
}

fn model(card: &Card) -> u16 {
    card.functions[0].expect("scheda senza dispositivi").model
}

/// Autorizza ogni scheda che arriva. Torna subito se il sistema non ne può avere.
pub(crate) fn authorize() {
    let Some(cards) = service(SERVICE).map(Cards) else {
        return;
    };
    let news = cards.watch().unwrap();
    let request = Request::Administer { password: PASSWORD };
    let Ok((Reply::Shared, Some(administration))) = identity().ask(&request, Some(TIMEOUT)) else {
        panic!("amministrazione rifiutata");
    };
    let desk = Desk {
        cards,
        news,
        administration,
    };

    // Un disco qualsiasi e quello del sistema, che c'erano già all'avvio.
    let initial = desk.list();
    let states: Vec<_> = initial.iter().map(|card| card.state).collect();
    if states == [State::NotIsolated, State::Allowed] {
        let ticket = desk.ticket(&Request::AuthorizeDevice);
        assert_eq!(
            desk.cards.allow(ticket, initial[0].id),
            Err(Error::Refused(Failure::NotIsolated))
        );
        println!("Scheda non isolata rifiutata");
        std::process::exit(0);
    }
    assert_eq!(states, [State::Waiting, State::Allowed]);
    println!("Schede presenti all'avvio provate");

    let mut known: Vec<u32> = initial.iter().map(|card| card.id).collect();
    let mut is_first = true;
    let mut waiting = None;
    loop {
        for card in desk.list() {
            if known.contains(&card.id) {
                continue;
            }
            known.push(card.id);
            assert_eq!(card.state, State::Waiting);
            println!("Scheda in attesa: {:04x}", model(&card));
            if model(&card) == IGNORED {
                waiting = Some(card.id);
                continue;
            }
            if std::mem::take(&mut is_first) {
                sleep(PAUSE);
                desk.check_refusals(card.id);
            }
            desk.allow(&card);
        }
        if waiting.is_some_and(|id| desk.state(id).is_none()) {
            waiting = None;
            println!("Scheda tolta prima della decisione");
        }
        wait(&[&desk.news.0], None).unwrap();
    }
}
