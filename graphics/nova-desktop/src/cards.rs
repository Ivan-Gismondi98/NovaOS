//! Avvisi sulle schede collegate a computer acceso. Si decide nelle Impostazioni, dove si scrive la password.

use nova_device_access_protocol::{Card, Kind, State as CardState, kinds};

use crate::State;
use crate::installed::SETTINGS;

/// Avviso ancora valido su una scheda.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Warned {
    card: u32,
    state: CardState,
    /// Numero della notifica.
    number: u32,
}

/// Per esempio `Disco, porte USB`.
fn name(card: &Card) -> String {
    let names: Vec<_> = kinds(&card.functions).map(Kind::name).collect();
    let mut name = names.join(", ");
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

/// Titolo e testo, se la scheda ha bisogno dell'utente.
fn warning(state: CardState) -> Option<(&'static str, &'static str)> {
    match state {
        CardState::Waiting => Some((
            "Nuova scheda collegata",
            "resta ferma finché un amministratore non la autorizza.",
        )),
        CardState::NotIsolated => Some((
            "Scheda che non si può usare",
            "questo computer non può limitare la memoria che raggiungerebbe.",
        )),
        CardState::Stuck => Some((
            "Una scheda non finisce di chiudersi",
            "un disco ha ancora modifiche da scrivere. Non toglierla.",
        )),
        CardState::Refused | CardState::Allowed | CardState::Closing => None,
    }
}

impl State {
    /// Vero per il numero di un avviso ancora valido su una scheda.
    pub(crate) fn is_about_card(&self, number: u32) -> bool {
        self.warned.iter().any(|warned| warned.number == number)
    }

    /// L'elenco delle schede è cambiato. Un avviso che non serve più scompare.
    pub fn cards_read(&mut self, cards: &[Card]) {
        let (valid, old): (Vec<_>, Vec<_>) = self.warned.iter().partition(|warned| {
            let mut cards = cards.iter();
            cards.any(|card| (card.id, card.state) == (warned.card, warned.state))
        });
        self.warned = valid;
        for warned in old {
            self.received.remove(warned.number);
        }
        for card in cards {
            let is_known = self.warned.iter().any(|warned| warned.card == card.id);
            let Some((title, text)) = warning(card.state).filter(|_| !is_known) else {
                continue;
            };
            let text = format!("{}: {text}", name(card));
            let number = self.warn(title.into(), &text, Some(SETTINGS.into()));
            self.warned.push(Warned {
                card: card.id,
                state: card.state,
                number,
            });
        }
    }
}
