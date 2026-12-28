//! Schede collegate a computer acceso, come nello scenario `impostazioni-schede`. Le collega `tools/nova-dev`,
//! `hotplug.rs`.

use nova_device_access_protocol::{Card, Failure, Function, Known, MAX_FUNCTIONS, State};
use rusty_settings::{CardChange, CardError, CardList};

/// Una scheda di rete, che ha un numero di serie, e un disco che non lo ha.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Model {
    Network,
    Disk,
}

impl Model {
    /// Nome che ne dà `tools/nova-dev`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Network => "rete",
            Self::Disk => "disco",
        }
    }

    fn functions(self) -> [Option<Function>; MAX_FUNCTIONS] {
        let (vendor, model, class, subclass) = match self {
            Self::Network => (0x8086, 0x10d3, 2, 0),
            Self::Disk => (0x1b36, 0x0010, 1, 8),
        };
        let mut functions = [None; MAX_FUNCTIONS];
        functions[0] = Some(Function {
            vendor,
            model,
            class,
            subclass,
        });
        functions
    }
}

#[derive(Default)]
pub(crate) struct Cards {
    pub(crate) list: CardList,
    last: u32,
    have_changed: bool,
}

impl Cards {
    pub(crate) fn plug(&mut self, model: Model) {
        self.last += 1;
        let functions = model.functions();
        let is_known = self
            .list
            .known
            .iter()
            .any(|known| known.functions == functions);
        self.list.connected.push(Card {
            id: self.last,
            state: if is_known {
                State::Allowed
            } else {
                State::Waiting
            },
            has_serial: model == Model::Network,
            is_known,
            is_system: false,
            functions,
        });
        self.have_changed = true;
    }

    pub(crate) fn unplug(&mut self, model: Model) {
        let functions = model.functions();
        self.list
            .connected
            .retain(|card| card.functions != functions);
        self.have_changed = true;
    }

    pub(crate) fn have_changed(&mut self) -> bool {
        std::mem::take(&mut self.have_changed)
    }

    /// `now` è in secondi. La chiusura dei dischi dura un istante, e qui non si vede.
    pub(crate) fn change(&mut self, change: CardChange, now: u64) -> Result<(), CardError> {
        let CardList { connected, known } = &mut self.list;
        let id = match change {
            CardChange::Forget(serial) => {
                known.retain(|known| known.serial != serial);
                return Ok(());
            }
            CardChange::Allow { card, .. }
            | CardChange::Refuse(card)
            | CardChange::Revoke(card)
            | CardChange::Stop(card) => card,
        };
        let card = connected.iter_mut().find(|card| card.id == id);
        let card = card.ok_or(CardError::Refused(Failure::NotFound))?;
        card.state = State::Refused;
        if let CardChange::Allow { is_permanent, .. } = change {
            card.state = State::Allowed;
            card.is_known = is_permanent;
        } else if card.is_known {
            card.is_known = false;
            known.retain(|known| known.functions != card.functions);
        }
        if card.is_known {
            known.push(Known {
                serial: 1,
                added: now,
                functions: card.functions,
            });
        }
        self.have_changed = true;
        Ok(())
    }
}
