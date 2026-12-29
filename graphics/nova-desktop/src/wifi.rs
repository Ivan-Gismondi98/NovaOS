//! Wi-Fi nei controlli rapidi: la rete in uso, o quelle conservate che si sentono. Il resto è nelle Impostazioni.

use nova_ui::core::{Node, TextRole, WidgetId};
use nova_wifi_protocol::{Failure, Name, Phase};

use crate::controls::row;
use crate::{Command, State};

const WIFI: WidgetId = WidgetId::new("wifi");
/// Reti che si vedono qui, come per le VPN.
const SHOWN: usize = 3;

/// Ciò che si sa del Wi-Fi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wifi {
    pub phase: Phase,
    /// Perché l'ultimo collegamento non è riuscito.
    pub failure: Option<Failure>,
    /// Rete scelta; vuoto se non c'è.
    pub ssid: Vec<u8>,
    /// Reti conservate che si sentono, dal segnale più forte.
    pub known: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WifiChange {
    /// Cerca le reti vicine.
    Search,
    /// Si collega con la password conservata.
    Connect(Vec<u8>),
    Disconnect,
}

/// Ciò che la scrivania sa del Wi-Fi.
#[derive(Debug, Default)]
pub(crate) struct Quick {
    /// La sessione può usare il servizio.
    is_offered: bool,
    is_waiting: bool,
    /// Attende l'esito di ciò che l'utente ha chiesto, non solo una lettura.
    is_changing: bool,
    /// Richiesta fatta durante una lettura: parte appena questa finisce.
    next: Option<WifiChange>,
    /// Assente se manca la scheda, o se il servizio non risponde.
    wifi: Option<Wifi>,
    is_refused: bool,
}

impl Quick {
    /// L'interruttore di ogni riga: nome, stato e ciò che si chiede toccandolo.
    fn switches(&self) -> Vec<(String, bool, WifiChange)> {
        let Some(wifi) = &self.wifi else {
            return Vec::new();
        };
        let name = |ssid: &[u8]| format!("Wi-Fi {}", Name(ssid));
        if wifi.phase != Phase::Idle {
            return vec![(name(&wifi.ssid), true, WifiChange::Disconnect)];
        }
        let known = wifi.known.iter().take(SHOWN);
        known
            .map(|ssid| (name(ssid), false, WifiChange::Connect(ssid.clone())))
            .collect()
    }

    fn details(&self) -> Option<&'static str> {
        let wifi = self.wifi.as_ref()?;
        if self.is_refused {
            return Some("Il Wi-Fi non ha accettato la richiesta. Riprova dalle Impostazioni.");
        }
        match wifi.phase {
            Phase::Idle if wifi.failure.is_some() => {
                Some("Il Wi-Fi non si è collegato: nelle Impostazioni c'è il motivo.")
            }
            Phase::Idle => Some("Le altre reti Wi-Fi sono nelle Impostazioni."),
            Phase::Searching | Phase::Joining => Some("Collegamento in corso…"),
            Phase::Connected => None,
            Phase::Waiting => Some("La rete non si sente: il computer si ricollega appena torna."),
        }
    }
}

impl State {
    /// La sessione può usare il Wi-Fi.
    pub fn offer_wifi(&mut self) {
        self.wifi.is_offered = true;
    }

    /// I controlli si sono aperti: le reti vicine possono essere altre.
    pub(crate) fn search_wifi(&mut self) {
        self.wifi.is_refused = false;
        self.ask_wifi(Some(WifiChange::Search));
    }

    pub(crate) fn read_wifi(&mut self) {
        self.ask_wifi(None);
    }

    fn ask_wifi(&mut self, change: Option<WifiChange>) {
        if self.wifi.is_offered && !self.wifi.is_waiting {
            self.wifi.is_waiting = true;
            self.wifi.is_changing = matches!(
                change,
                Some(WifiChange::Connect(_) | WifiChange::Disconnect)
            );
            self.commands.push(Command::Wifi(change));
        }
    }

    /// Risposta a [`Command::Wifi`]. `is_done` è falso se la modifica non è riuscita.
    pub fn wifi_read(&mut self, wifi: Option<Wifi>, is_done: bool) {
        self.wifi.is_waiting = false;
        self.wifi.is_refused |= !is_done;
        self.wifi.wifi = wifi;
        if let Some(change) = self.wifi.next.take() {
            self.ask_wifi(Some(change));
        }
    }

    /// Falso se il pulsante non riguarda il Wi-Fi.
    pub(crate) fn switch_wifi(&mut self, id: WidgetId) -> bool {
        let mut switches = (0..).zip(self.wifi.switches());
        let Some((_, (_, _, change))) = switches.find(|(index, _)| id == WIFI.item(*index)) else {
            return false;
        };
        if !self.wifi.is_waiting {
            self.wifi.is_refused = false;
            self.ask_wifi(Some(change));
        } else if !self.wifi.is_changing {
            self.wifi.is_refused = false;
            self.wifi.next = Some(change);
        }
        true
    }

    /// C'è una scheda Wi-Fi: senza cavo la rete può arrivare da lì.
    pub(crate) fn has_wifi(&self) -> bool {
        self.wifi.wifi.is_some()
    }
}

pub(crate) fn rows(state: &State) -> Vec<Node> {
    let quick = &state.wifi;
    if quick.wifi.is_none() {
        return Vec::new();
    }
    let switches = (0..).zip(quick.switches());
    let mut rows: Vec<Node> = switches
        .map(|(index, (name, is_on, _))| Node::switch(WIFI.item(index), name, is_on))
        .collect();
    if rows.is_empty() {
        rows.push(row("wifi-off", "Wi-Fi", "Non collegato"));
    }
    let details = quick.details();
    rows.extend(details.map(|text| Node::paragraph(text, TextRole::Caption).secondary()));
    rows
}
