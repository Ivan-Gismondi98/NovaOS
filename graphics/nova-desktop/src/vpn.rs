//! VPN nei controlli rapidi: un interruttore per collegarsi e scollegarsi. Il resto è nelle Impostazioni.

use nova_ui::core::{Node, TextRole, WidgetId};
use nova_vpn_protocol::{Failure, Phase, State as VpnState};

use crate::{Command, State};

const VPN: WidgetId = WidgetId::new("vpn");
/// VPN che si vedono qui. Con di più i controlli non entrerebbero in uno schermo piccolo.
const SHOWN: usize = 3;

/// Le VPN dell'utente e quella in uso.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vpns {
    /// Numero e nome.
    pub entries: Vec<(u32, String)>,
    pub state: VpnState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnChange {
    /// Inizia il collegamento.
    Connect(u32),
    Disconnect,
}

/// Ciò che si sa delle VPN.
#[derive(Debug, Default)]
pub(crate) struct Quick {
    /// La sessione può usare il servizio.
    is_offered: bool,
    /// Attende una risposta del servizio.
    is_waiting: bool,
    /// Attende l'esito di ciò che l'utente ha chiesto, non solo una lettura.
    is_changing: bool,
    /// Richiesta fatta durante una lettura: parte appena questa finisce.
    next: Option<VpnChange>,
    vpns: Vpns,
    /// Perché l'ultima richiesta non è riuscita.
    refused: Option<Failure>,
}

impl Quick {
    /// L'interruttore di ogni riga: nome, stato e ciò che si chiede toccandolo.
    fn switches(&self) -> Vec<(String, bool, VpnChange)> {
        let Vpns { entries, state } = &self.vpns;
        if state.phase == Phase::Idle {
            let entries = entries.iter().take(SHOWN);
            return entries
                .map(|(id, name)| (format!("VPN {name}"), false, VpnChange::Connect(*id)))
                .collect();
        }
        let active = entries.iter().find(|(id, _)| state.active == Some(*id));
        let name = active.map_or("VPN".into(), |(_, name)| format!("VPN {name}"));
        vec![(name, true, VpnChange::Disconnect)]
    }

    fn details(&self) -> Option<&'static str> {
        const STOPPED: &str =
            "La VPN non risponde e il suo traffico è fermo. Per usare la rete normale spegnila.";
        if self.refused.is_some() {
            return Some("La VPN non ha accettato la richiesta. Riprova dalle Impostazioni.");
        }
        match self.vpns.state.phase {
            Phase::Idle if self.vpns.state.failure.is_some() => {
                Some("La VPN non si è collegata: nelle Impostazioni c'è il motivo.")
            }
            Phase::Idle if self.vpns.entries.len() > SHOWN => {
                Some("Le altre VPN sono nelle Impostazioni.")
            }
            Phase::Idle | Phase::Connected => None,
            Phase::Searching | Phase::Connecting => Some("Collegamento in corso…"),
            Phase::Silent | Phase::Blocked => Some(STOPPED),
        }
    }
}

impl State {
    /// La sessione può usare le VPN.
    pub fn offer_vpns(&mut self) {
        self.vpn.is_offered = true;
    }

    /// Chiede di nuovo lo stato delle VPN.
    pub(crate) fn read_vpns(&mut self) {
        if self.vpn.is_offered && !self.vpn.is_waiting {
            self.vpn.is_waiting = true;
            self.commands.push(Command::ReadVpns);
        }
    }

    /// Risposta a [`Command::ReadVpns`] o a [`Command::ChangeVpn`]. Senza servizio non ci sono VPN.
    pub fn vpns_read(&mut self, vpns: Option<Vpns>) {
        self.vpn.is_waiting = false;
        self.vpn.is_changing = false;
        self.vpn.vpns = vpns.unwrap_or_default();
        if let Some(change) = self.vpn.next.take() {
            self.change_vpn(change);
        }
    }

    /// L'ultimo [`Command::ChangeVpn`] non è riuscito.
    pub fn vpn_refused(&mut self, failure: Failure) {
        self.vpn.refused = Some(failure);
    }

    pub(crate) fn forget_vpn_refusal(&mut self) {
        self.vpn.refused = None;
    }

    /// Falso se il pulsante non riguarda le VPN.
    pub(crate) fn switch_vpn(&mut self, id: WidgetId) -> bool {
        let mut switches = (0..).zip(self.vpn.switches());
        let Some((_, (_, _, change))) = switches.find(|(index, _)| id == VPN.item(*index)) else {
            return false;
        };
        if !self.vpn.is_waiting {
            self.change_vpn(change);
        } else if !self.vpn.is_changing {
            self.vpn.next = Some(change);
        }
        true
    }

    fn change_vpn(&mut self, change: VpnChange) {
        self.vpn.is_waiting = true;
        self.vpn.is_changing = true;
        self.vpn.refused = None;
        self.commands.push(Command::ChangeVpn(change));
    }

    /// Un traffico fermo si vede anche quando l'utente ha nascosto la rete.
    pub(crate) fn has_stopped_vpn(&self) -> bool {
        self.vpn.vpns.state.phase.is_stopped()
    }
}

pub(crate) fn rows(state: &State) -> Vec<Node> {
    let quick = &state.vpn;
    let switches = (0..).zip(quick.switches());
    let mut rows: Vec<Node> = switches
        .map(|(index, (name, is_on, _))| Node::switch(VPN.item(index), name, is_on))
        .collect();
    if !rows.is_empty() {
        let details = quick.details();
        rows.extend(details.map(|text| Node::paragraph(text, TextRole::Caption).secondary()));
    }
    rows
}
