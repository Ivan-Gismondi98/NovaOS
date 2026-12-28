//! Elenco delle schede collegate a computer acceso, letto da un thread a parte: chi risponde può avere altro da fare.

use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use nova_device_access_client::{Card, Cards, Error};
use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message, wait};

const NOW: Option<Duration> = Some(Duration::ZERO);

pub(crate) struct CardsLink {
    lists: Receiver<Vec<Card>>,
    /// Si legge quando c'è un elenco.
    wake: Channel,
}

fn read(cards: &Cards) -> Result<Vec<Card>, Error> {
    let mut list = Vec::new();
    while let Some(card) = cards.card(list.len() as u32)? {
        list.push(card);
    }
    Ok(list)
}

impl CardsLink {
    pub(crate) fn start(cards: Cards) -> Result<Self, CallError> {
        let [wake, far] = Channel::pair()?;
        let (sender, lists) = channel();
        thread::spawn(move || {
            let Ok(news) = cards.watch() else {
                return;
            };
            while let Ok(list) = read(&cards) {
                if sender.send(list).is_err() {
                    return;
                }
                // Se non entra, la scrivania ha già un avviso da leggere.
                let _ = far.send(&mut Message::default(), NOW);
                if wait(&[&news.0], None).is_err() {
                    return;
                }
            }
        });
        Ok(Self { lists, wake })
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.wake.0
    }

    /// L'ultimo elenco arrivato.
    pub(crate) fn list(&self) -> Option<Vec<Card>> {
        while self.wake.receive(&mut [], NOW).is_ok() {}
        self.lists.try_iter().last()
    }
}
