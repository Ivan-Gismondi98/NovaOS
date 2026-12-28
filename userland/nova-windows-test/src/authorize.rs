//! Schede collegate a computer acceso: restano ferme finché un amministratore non le autorizza.
//!
//! `tools/nova-dev`, `hotplug.rs`, le collega e controlla nel registro che nessun driver sia partito prima.

use std::thread::sleep;
use std::time::Duration;

use nova_device_access_client::{Card, Error, Failure, State};
use nova_identity_client::Request;
use nova_rt::ipc::wait;

use crate::cards::{Desk, model};

/// Tempo in cui un driver partirebbe.
const PAUSE: Duration = Duration::from_secs(1);
/// Un generatore di numeri casuali: resta in attesa finché viene tolto.
const IGNORED: u16 = 0x1044;

fn allow(desk: &Desk, card: &Card) {
    let ticket = desk.ticket(&Request::AuthorizeDevice);
    desk.cards.allow(ticket, card.id, false).unwrap();
    assert_eq!(desk.state(card.id), Some(State::Allowed));
    println!("Scheda autorizzata: {:04x}", model(card));
}

/// Tutto ciò che non deve attivare una scheda.
fn check_refusals(desk: &Desk, id: u32) {
    let refused = |failure| Err(Error::Refused(failure));
    assert_eq!(
        desk.cards.allow([1; 16], id, false),
        refused(Failure::Denied)
    );
    let other = desk.ticket(&Request::AuthorizeClock);
    assert_eq!(desk.cards.allow(other, id, false), refused(Failure::Denied));
    let ticket = desk.ticket(&Request::AuthorizeDevice);
    assert_eq!(
        desk.cards.allow(ticket, id + 1000, false),
        refused(Failure::NotFound)
    );
    // Il biglietto è già stato usato.
    assert_eq!(
        desk.cards.allow(ticket, id, false),
        refused(Failure::Denied)
    );
    assert_eq!(desk.state(id), Some(State::Waiting));
    desk.cards.refuse(id).unwrap();
    sleep(PAUSE);
    assert_eq!(desk.state(id), Some(State::Refused));
    println!("Scheda rifiutata");
}

/// Autorizza ogni scheda che arriva. Torna subito se il sistema non ne può avere.
pub(crate) fn authorize() {
    let Some(desk) = Desk::open() else {
        return;
    };

    // Un disco qualsiasi e quello del sistema, che c'erano già all'avvio.
    let initial = desk.list();
    let states: Vec<_> = initial.iter().map(|card| card.state).collect();
    if states == [State::NotIsolated, State::Allowed] {
        let ticket = desk.ticket(&Request::AuthorizeDevice);
        assert_eq!(
            desk.cards.allow(ticket, initial[0].id, false),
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
                check_refusals(&desk, card.id);
            }
            allow(&desk, &card);
        }
        if waiting.is_some_and(|id| desk.state(id).is_none()) {
            waiting = None;
            println!("Scheda tolta prima della decisione");
        }
        wait(&[&desk.news.0], None).unwrap();
    }
}
