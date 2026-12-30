//! Dalle misure alle righe da mostrare.

use std::time::Duration;

use nova_abi::Usage;
use nova_advisor::{Level, Sample};
use nova_app_protocol::MemoryLevel;

/// Byte di una pagina.
const PAGE: u64 = 4096;

/// Da dove vengono le misure, o le loro veci nelle prove.
pub trait Computer {
    /// Lo stesso orologio delle misure.
    fn time(&self) -> Duration;

    fn read(&mut self) -> Reading;

    /// Ferma subito un'applicazione. L'errore è una frase per l'utente.
    fn stop(&mut self, id: u32) -> Result<(), String>;
}

/// Misure prese nello stesso momento.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// Tempo trascorso da un istante qualunque, sempre lo stesso.
    pub time: Duration,
    pub machine: Option<Usage>,
    pub desktop: Option<Usage>,
    /// Memoria che resta alle applicazioni.
    pub level: Option<MemoryLevel>,
    pub programs: Vec<Program>,
}

/// Applicazione aperta.
#[derive(Clone, Debug)]
pub struct Program {
    /// Mai riusato nella stessa sessione.
    pub id: u32,
    /// Identificativo dell'applicazione.
    pub name: String,
    /// Nome per l'utente.
    pub title: String,
    pub usage: Usage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// Kernel, driver e servizi.
    System,
    Desktop,
    Application(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) owner: Owner,
    pub(crate) name: String,
    pub(crate) title: String,
    /// Parte di tutti i processori, da zero a uno. Assente finché non ci sono due misure.
    pub(crate) processor: Option<f32>,
    /// Byte.
    pub(crate) memory: u64,
}

/// Che cosa hanno fatto computer e applicazioni tra due letture.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Summary {
    pub(crate) processors: u64,
    pub(crate) processor: Option<f32>,
    /// Byte in uso e in tutto. Assenti se il sistema non li comunica.
    pub(crate) memory: Option<(u64, u64)>,
    pub(crate) level: Option<MemoryLevel>,
    pub(crate) rows: Vec<Row>,
}

impl Summary {
    pub(crate) fn new(before: Option<&Reading>, now: &Reading) -> Self {
        let elapsed = before.map(|before| now.time.saturating_sub(before.time));
        // Troppo vicine darebbero una misura senza senso.
        let elapsed = elapsed.filter(|elapsed| elapsed.as_millis() >= 100);
        let processors = now.machine.map_or(1, |machine| machine.processors.max(1));
        let share = |time: u64| {
            let available = elapsed?.as_nanos() as f64 * processors as f64;
            Some((time as f64 / available).min(1.0) as f32)
        };
        // Un'applicazione appena aperta ha lavorato soltanto in questo intervallo.
        let worked = |now: Usage, before: Option<Usage>| {
            now.processor
                .saturating_sub(before.map_or(0, |usage| usage.processor))
        };
        let mut rows = Vec::new();
        let mut time = 0;
        let mut pages = 0;
        let mut add = |owner, name: &str, title: &str, usage: Usage, previous: Option<Usage>| {
            let own = worked(usage, previous);
            time += own;
            pages += usage.pages;
            rows.push(Row {
                owner,
                name: name.into(),
                title: title.into(),
                processor: share(own),
                memory: usage.pages * PAGE,
            });
        };
        for program in &now.programs {
            let previous = before.and_then(|before| {
                let mut programs = before.programs.iter();
                programs.find(|other| other.id == program.id)
            });
            let previous = previous.map(|program| program.usage);
            let Program { name, title, .. } = program;
            let owner = Owner::Application(program.id);
            add(owner, name, title, program.usage, previous);
        }
        if let Some(desktop) = now.desktop {
            let previous = before.and_then(|before| before.desktop);
            // Se è ripartita conta da capo.
            let previous = previous.filter(|usage| usage.processor <= desktop.processor);
            add(Owner::Desktop, "", "Scrivania", desktop, previous);
        }
        let mut summary = Self {
            processors,
            processor: None,
            memory: None,
            level: now.level,
            rows: Vec::new(),
        };
        if let Some(machine) = now.machine {
            let total = worked(machine, before.and_then(|before| before.machine));
            summary.processor = share(total);
            summary.memory = Some((machine.pages * PAGE, machine.limit * PAGE));
            rows.push(Row {
                owner: Owner::System,
                name: String::new(),
                title: "Sistema".into(),
                processor: share(total.saturating_sub(time)),
                memory: machine.pages.saturating_sub(pages) * PAGE,
            });
        }
        summary.rows = rows;
        summary
    }

    /// Le stesse misure, per chi dà i consigli.
    pub(crate) fn sample(&self, time: Duration) -> Sample {
        let programs = self.rows.iter().filter_map(|row| {
            let Owner::Application(id) = row.owner else {
                return None;
            };
            Some(nova_advisor::Program {
                id,
                title: row.title.clone(),
                processor: row.processor,
                memory: row.memory,
            })
        });
        let system = self.rows.iter().find(|row| row.owner == Owner::System);
        Sample {
            time,
            processors: self.processors,
            total: self.processor,
            system: system.and_then(|row| row.processor),
            level: self.level.map(|level| match level {
                MemoryLevel::Normal => Level::Normal,
                MemoryLevel::Scarce => Level::Scarce,
                MemoryLevel::AlmostFull => Level::AlmostFull,
            }),
            programs: programs.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "nelle prove un errore deve interrompere"
    )]

    use super::*;

    fn usage(milliseconds: u64, pages: u64) -> Usage {
        Usage {
            processor: milliseconds * 1_000_000,
            pages,
            limit: 1000,
            processors: 2,
        }
    }

    fn reading(seconds: u64, machine: Usage, programs: &[(u32, Usage)]) -> Reading {
        Reading {
            time: Duration::from_secs(seconds),
            machine: Some(machine),
            desktop: None,
            level: None,
            programs: programs
                .iter()
                .map(|(id, usage)| Program {
                    id: *id,
                    name: "prova".into(),
                    title: "Prova".into(),
                    usage: *usage,
                })
                .collect(),
        }
    }

    #[test]
    fn shares_cover_every_processor() {
        let before = reading(1, usage(1000, 500), &[(1, usage(100, 40))]);
        // In un secondo due processori offrono 2000 ms: ne sono stati usati 1000.
        let programs = [(1, usage(600, 50)), (2, usage(200, 10))];
        let now = reading(2, usage(2000, 600), &programs);
        let summary = Summary::new(Some(&before), &now);
        assert_eq!(summary.processor, Some(0.5));
        assert_eq!(summary.memory, Some((600 * PAGE, 1000 * PAGE)));
        let rows: Vec<_> = summary.rows.iter().map(|row| row.processor).collect();
        assert_eq!(rows, [Some(0.25), Some(0.1), Some(0.15)]);
        let system = summary.rows.last().unwrap();
        assert_eq!((system.owner, system.memory), (Owner::System, 540 * PAGE));
    }

    #[test]
    fn one_measure_is_not_enough_for_the_processor() {
        let now = reading(2, usage(2000, 600), &[(1, usage(600, 50))]);
        for before in [None, Some(&now)] {
            let summary = Summary::new(before, &now);
            assert_eq!(summary.processor, None);
            assert!(summary.rows.iter().all(|row| row.processor.is_none()));
            assert_eq!(summary.rows[0].memory, 50 * PAGE);
        }
    }

    #[test]
    fn a_restarted_desktop_starts_again() {
        let with = |seconds, desktop| Reading {
            desktop: Some(desktop),
            ..reading(seconds, usage(seconds * 100, 600), &[])
        };
        let summary = Summary::new(Some(&with(1, usage(900, 5))), &with(2, usage(20, 5)));
        assert_eq!(summary.rows[0].processor, Some(0.01));
    }
}
