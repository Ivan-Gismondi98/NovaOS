//! Memoria della sessione che sta finendo.

use std::time::{Duration, Instant};

use nova_app_protocol::MemoryLevel;
use nova_rt::ipc::{Event, Handle, wait};
use nova_rt::{CallError, process};

use crate::display::Display;

/// Attesa per la memoria che i programmi liberano. Chi non risponde non deve fermare gli altri.
const PATIENCE: Duration = Duration::from_millis(300);

/// Livello della memoria, con l'avviso del kernel per il prossimo cambiamento.
pub(crate) struct Pressure {
    /// Assente se il kernel non può avvisare: resta il controllo a ogni avvio.
    changed: Option<Event>,
    level: MemoryLevel,
}

impl Pressure {
    pub(crate) fn new() -> Self {
        Self {
            changed: Event::new().ok(),
            level: MemoryLevel::default(),
        }
    }

    /// Da attendere insieme al resto: poi serve [`Self::update`].
    pub(crate) fn handle(&self) -> Option<&Handle> {
        self.changed.as_ref().map(|event| &event.0)
    }

    /// Pagine libere. Se sono meno di `needed` chiede a tutti i programmi con finestre di liberarne, e attende per poco.
    pub(crate) fn make_room(
        &mut self,
        needed: u64,
        display: Option<&mut Display>,
    ) -> Result<u64, CallError> {
        let usage = process::own_usage()?;
        let mut free = usage.limit.saturating_sub(usage.pages);
        let (Some(event), Some(display)) = (&self.changed, display) else {
            return Ok(free);
        };
        if free >= needed || usage.limit < needed {
            return Ok(free);
        }
        display.free_memory(true);
        let end = Instant::now() + PATIENCE;
        // Dopo, `update` torna ad attendere il cambiamento di livello.
        let enough = usage.limit - needed;
        while free < needed {
            process::watch_memory(event, enough + 1..=u64::MAX)?;
            let rest = end.saturating_duration_since(Instant::now());
            let result = wait(&[&event.0], Some(rest));
            free = usage.limit.saturating_sub(process::own_usage()?.pages);
            match result {
                Ok(_) => {}
                Err(CallError::TimedOut) => break,
                Err(error) => return Err(error),
            }
        }
        if free >= needed {
            let pages = usage.pages;
            eprintln!("Memoria liberata per un'altra applicazione, prima {pages} pagine in uso");
        }
        Ok(free)
    }

    /// Legge quanta memoria usa la sessione. Se ne resta meno di prima lo dice ai programmi con finestre: prima a chi non
    /// ne ha una in vista, e quando sta per finire a tutti.
    pub(crate) fn update(&mut self, display: Option<&mut Display>) {
        let Ok(usage) = process::own_usage() else {
            return;
        };
        let before = self.level;
        self.level = before.next(usage.pages, usage.limit);
        if self.level != before {
            let (pages, limit) = (usage.pages, usage.limit);
            let level = match self.level {
                MemoryLevel::Normal => "normale",
                MemoryLevel::Scarce => "scarsa",
                MemoryLevel::AlmostFull => "quasi piena",
            };
            eprintln!("Memoria della sessione: {level}, {pages} pagine in uso su {limit}");
        }
        if self.level > before
            && let Some(display) = display
        {
            display.free_memory(self.level == MemoryLevel::AlmostFull);
        }
        // Se intanto è già cambiata l'avviso arriva subito.
        if let Some(event) = &self.changed
            && process::watch_memory(event, self.level.range(usage.limit)).is_err()
        {
            self.changed = None;
        }
    }
}
