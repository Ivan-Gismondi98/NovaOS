//! Lo stato del computer, a parole.

use std::fmt::Write;
use std::time::Duration;

use nova_abi::Usage;
use nova_app_protocol::MemoryLevel;

const PAGE: u64 = 4096;
/// Applicazioni descritte, al massimo.
const MAX_PROGRAMS: usize = 8;
/// Due misure più vicine non direbbero nulla.
const SHORTEST: Duration = Duration::from_millis(200);

/// Misure prese nello stesso momento.
#[derive(Clone, Debug, Default)]
pub struct Measures {
    /// Tempo trascorso da un istante qualunque, sempre lo stesso.
    pub time: Duration,
    pub machine: Usage,
    pub level: MemoryLevel,
    /// Numero, nome per l'utente e uso di ogni applicazione aperta.
    pub programs: Vec<(u32, String, Usage)>,
}

/// I processori si misurano tra `before` e `now`.
#[must_use]
pub fn describe(before: Option<&Measures>, now: &Measures) -> String {
    let processors = now.machine.processors.max(1);
    let elapsed = before.map(|before| now.time.saturating_sub(before.time));
    let elapsed = elapsed.filter(|elapsed| *elapsed >= SHORTEST);
    let percent = |now: Usage, before: Option<Usage>| {
        let worked = now
            .processor
            .saturating_sub(before.map_or(0, |usage| usage.processor));
        let available = elapsed?.as_nanos() * u128::from(processors);
        Some((u128::from(worked) * 100).div_ceil(available).min(100))
    };
    let mut text = format!("Processori: {processors}");
    if let Some(used) = percent(now.machine, before.map(|before| before.machine)) {
        let seconds = elapsed.unwrap_or_default().as_secs().max(1);
        let _ = write!(text, ", usati al {used}% negli ultimi {seconds} secondi");
    }
    let state = match now.level {
        MemoryLevel::Normal => "quella libera basta",
        MemoryLevel::Scarce => "quella libera è poca",
        MemoryLevel::AlmostFull => "quella libera è quasi finita",
    };
    let [used, total] = [now.machine.pages, now.machine.limit].map(size);
    let _ = writeln!(text, ".\nMemoria: {used} in uso su {total}, {state}.");
    let mut programs: Vec<_> = now.programs.iter().collect();
    programs.sort_by_key(|(_, _, usage)| std::cmp::Reverse(usage.pages));
    if programs.is_empty() {
        text += "Applicazioni aperte: nessuna.\n";
        return text;
    }
    text += "Applicazioni aperte, da quella che usa più memoria:\n";
    for (id, title, usage) in programs.iter().take(MAX_PROGRAMS) {
        let _ = write!(text, "- {title}: {}", size(usage.pages));
        let previous = before.and_then(|before| {
            let mut programs = before.programs.iter();
            programs.find(|(other, ..)| other == id)
        });
        if let Some(used) = percent(*usage, previous.map(|(_, _, usage)| *usage)) {
            let _ = write!(text, ", {used}% dei processori");
        }
        text.push('\n');
    }
    if let Some(others) = programs.len().checked_sub(MAX_PROGRAMS).filter(|n| *n > 0) {
        let _ = writeln!(text, "- altre {others}");
    }
    text
}

fn size(pages: u64) -> String {
    let megabytes = pages * PAGE / 1_000_000;
    if megabytes < 1000 {
        return format!("{megabytes} MB");
    }
    format!("{},{} GB", megabytes / 1000, megabytes % 1000 / 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(milliseconds: u64, pages: u64) -> Usage {
        Usage {
            processor: milliseconds * 1_000_000,
            pages,
            limit: 2_000_000,
            processors: 2,
        }
    }

    fn measures(seconds: u64, machine: Usage, programs: &[(u32, &str, Usage)]) -> Measures {
        Measures {
            time: Duration::from_secs(seconds),
            machine,
            level: MemoryLevel::Normal,
            programs: programs
                .iter()
                .map(|(id, title, usage)| (*id, (*title).into(), *usage))
                .collect(),
        }
    }

    #[test]
    fn the_computer_is_described_in_words() {
        let before = measures(0, usage(0, 500_000), &[(1, "Appunti", usage(100, 5000))]);
        // In dieci secondi due processori offrono 20.000 ms.
        let programs = [
            (1, "Appunti", usage(300, 5000)),
            (2, "Ricette", usage(4000, 50_000)),
        ];
        let now = measures(10, usage(5000, 600_000), &programs);
        assert_eq!(
            describe(Some(&before), &now),
            "Processori: 2, usati al 25% negli ultimi 10 secondi.\n\
             Memoria: 2,4 GB in uso su 8,1 GB, quella libera basta.\n\
             Applicazioni aperte, da quella che usa più memoria:\n\
             - Ricette: 204 MB, 20% dei processori\n\
             - Appunti: 20 MB, 1% dei processori\n"
        );
    }

    #[test]
    fn a_single_measure_says_nothing_about_the_processors() {
        let now = measures(10, usage(5000, 100), &[]);
        for before in [None, Some(&now)] {
            assert_eq!(
                describe(before, &now),
                "Processori: 2.\nMemoria: 0 MB in uso su 8,1 GB, quella libera basta.\n\
                 Applicazioni aperte: nessuna.\n"
            );
        }
        let many: Vec<_> = (0..10).map(|id| (id, "Una", usage(0, 1000))).collect();
        let text = describe(None, &measures(1, usage(0, 0), &many));
        assert_eq!(text.lines().last(), Some("- altre 2"));
    }
}
