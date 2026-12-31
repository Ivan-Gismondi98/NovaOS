use alloc::collections::VecDeque;
use alloc::vec::Vec;

use nova_display_protocol::{
    Appearance, Event, EventKind, KeyboardLayout, MAX_EVENTS, Pointing, WindowId,
};

/// Eventi di input in attesa, al massimo, per ogni programma.
pub const MAX_WAITING: usize = 512;

/// Eventi non ancora inviati a un programma.
///
/// Quelli che non dipendono dall'input non si perdono mai: il protocollo ne limita il numero.
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    events: VecDeque<Event>,
    /// Il programma è rimasto indietro: l'input si ferma finché non ha letto tutto.
    is_full: bool,
}

impl Outbox {
    pub(crate) fn push(&mut self, event: Event) {
        self.events.push_back(event);
    }

    /// Conta solo l'ultimo aspetto: chi non legge non ne accumula.
    pub(crate) fn style(&mut self, appearance: Appearance) {
        self.events
            .retain(|event| !matches!(event.kind, EventKind::Styled(_)));
        self.push(Event {
            window: WindowId(0),
            kind: EventKind::Styled(appearance),
        });
    }

    /// Anche di questo conta solo l'ultimo.
    pub(crate) fn set_pointing(&mut self, pointing: Pointing) {
        self.events
            .retain(|event| !matches!(event.kind, EventKind::PointingSet(_)));
        self.push(Event {
            window: WindowId(0),
            kind: EventKind::PointingSet(pointing),
        });
    }

    pub(crate) fn set_keyboard(&mut self, layout: KeyboardLayout, other: Option<KeyboardLayout>) {
        self.events
            .retain(|event| !matches!(event.kind, EventKind::KeyboardSet { .. }));
        self.push(Event {
            window: WindowId(0),
            kind: EventKind::KeyboardSet { layout, other },
        });
    }

    /// Chi non ha ancora letto la richiesta precedente non ne riceve un'altra.
    pub(crate) fn free_memory(&mut self) {
        let event = Event {
            window: WindowId(0),
            kind: EventKind::MemoryLow,
        };
        if !self.contains(event) {
            self.push(event);
        }
    }

    /// L'evento va perso se il programma è rimasto indietro.
    pub(crate) fn push_input(&mut self, event: Event) {
        if self.is_full || self.events.len() >= MAX_WAITING {
            self.is_full = true;
            return;
        }
        // Di più movimenti consecutivi conta solo l'ultimo.
        let is_moving = |kind| {
            matches!(
                kind,
                EventKind::PointerMoved { .. } | EventKind::CargoOver { .. }
            )
        };
        if is_moving(event.kind)
            && let Some(last) = self.events.back_mut()
            && last.window == event.window
            && core::mem::discriminant(&last.kind) == core::mem::discriminant(&event.kind)
        {
            *last = event;
            return;
        }
        self.events.push_back(event);
    }

    pub(crate) fn length(&self) -> usize {
        self.events.len()
    }

    pub(crate) fn contains(&self, event: Event) -> bool {
        self.events.contains(&event)
    }

    pub(crate) fn next(&self) -> Vec<Event> {
        self.events.iter().take(MAX_EVENTS).copied().collect()
    }

    /// Restituisce `true` se il programma ha recuperato dopo aver perso input.
    pub(crate) fn sent(&mut self, count: usize) -> bool {
        self.events.drain(..count.min(self.events.len()));
        self.events.is_empty() && core::mem::take(&mut self.is_full)
    }
}
