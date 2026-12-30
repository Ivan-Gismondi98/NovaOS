//! Richieste al servizio Wi-Fi, da un thread a parte come per la VPN.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use nova_rt::CallError;
use nova_rt::ipc::{Channel, Handle, Message};
use nova_wifi_client::{Door, Link, Security};

use crate::{Wifi, WifiChange};

const NOW: Option<Duration> = Some(Duration::ZERO);

pub(crate) struct Answer {
    pub(crate) wifi: Option<Wifi>,
    /// Falso se la modifica non è riuscita.
    pub(crate) is_done: bool,
}

pub(crate) struct WifiLink {
    /// Una modifica, o la sola lettura.
    orders: Sender<Option<WifiChange>>,
    answers: Receiver<Answer>,
    /// Si legge quando c'è una risposta.
    wake: Channel,
}

fn answer(link: &mut Link, change: Option<&WifiChange>) -> Answer {
    let result = link.perform(|wifi| match change {
        Some(WifiChange::Search) => wifi.search(),
        Some(WifiChange::Connect(ssid)) => wifi.connect_saved(ssid),
        Some(WifiChange::Disconnect) => wifi.disconnect(),
        None => Ok(()),
    });
    let wifi = link.perform(|wifi| {
        let state = wifi.state()?;
        let saved = wifi.saved().unwrap_or_default();
        let mut known = Vec::new();
        for network in wifi.networks()? {
            // Con lo stesso nome di una conservata, una rete aperta è un'altra.
            let is_safe = matches!(network.security, Security::Wpa2 | Security::Wpa3);
            if is_safe && saved.iter().any(|saved| saved.ssid == network.ssid) {
                known.push(network.ssid);
            }
        }
        Ok(Wifi {
            phase: state.phase,
            failure: state.failure,
            ssid: state.ssid,
            known,
        })
    });
    Answer {
        wifi: wifi.ok(),
        // Senza una scheda la ricerca non riesce, ma non è una scelta dell'utente.
        is_done: result.is_ok() || change == Some(&WifiChange::Search),
    }
}

impl WifiLink {
    pub(crate) fn start(door: Door) -> Result<Self, CallError> {
        let [wake, far] = Channel::pair()?;
        let (orders, received) = channel();
        let (sender, answers) = channel();
        thread::spawn(move || {
            let mut link = Link::new(door);
            for change in received {
                let change: Option<WifiChange> = change;
                if sender.send(answer(&mut link, change.as_ref())).is_err() {
                    return;
                }
                // Se non entra, la scrivania ha già un avviso da leggere.
                let _ = far.send(&mut Message::default(), NOW);
            }
        });
        Ok(Self {
            orders,
            answers,
            wake,
        })
    }

    pub(crate) fn ask(&self, change: Option<WifiChange>) {
        // Il thread finisce solo con la scrivania.
        let _ = self.orders.send(change);
    }

    pub(crate) fn handle(&self) -> &Handle {
        &self.wake.0
    }

    pub(crate) fn answer(&self) -> Option<Answer> {
        while self.wake.receive(&mut [], NOW).is_ok() {}
        self.answers.try_recv().ok()
    }
}
