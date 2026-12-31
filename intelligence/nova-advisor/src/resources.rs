//! Processore e memoria: contano solo le situazioni che durano.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use crate::{About, Advice, Weight};

/// Quanto si ricorda.
const HISTORY: Duration = Duration::from_secs(120);
/// Per quanto deve durare un lavoro intenso: aprire una pagina o un'applicazione dura meno.
const LASTING: Duration = Duration::from_secs(60);
/// Oltre questa pausa, per esempio una sospensione, si ricomincia.
const GAP: Duration = Duration::from_secs(15);
/// Misure tenute al massimo.
const MOST: usize = 256;
/// Parte di tutto il computer che si considera intera.
const FULL: f32 = 0.9;
/// Parte di un solo processore: chi non riposa mai lo divide comunque con altri.
const BUSY: f32 = 0.8;
/// Parte delle misure dell'ultimo minuto che conta come tutte: disegnare una finestra può togliere un attimo a chiunque.
const ALMOST_ALL: f32 = 0.9;
/// Una crescita minore è normale.
const GROWTH: u64 = 64 << 20;

/// Memoria che resta alle applicazioni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Normal,
    Scarce,
    AlmostFull,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// Mai riusato nella stessa sessione.
    pub id: u32,
    pub title: String,
    /// Parte di tutti i processori, da zero a uno.
    pub processor: Option<f32>,
    /// Byte.
    pub memory: u64,
}

/// Misure prese nello stesso momento.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Da un istante qualunque, sempre lo stesso.
    pub time: Duration,
    pub processors: u64,
    /// Parte di tutti i processori usata da tutto il computer, e da ciò che non è un'applicazione.
    pub total: Option<f32>,
    pub system: Option<f32>,
    pub level: Option<Level>,
    pub programs: Vec<Program>,
}

/// Le ultime misure.
#[derive(Clone, Debug, Default)]
pub struct Resources {
    samples: VecDeque<Sample>,
}

impl Resources {
    pub fn add(&mut self, sample: Sample) {
        if let Some(last) = self.samples.back()
            && !(last.time..=last.time + GAP).contains(&sample.time)
        {
            self.samples.clear();
        }
        let start = sample.time.saturating_sub(HISTORY);
        self.samples.push_back(sample);
        while self.samples.len() > MOST || self.samples.front().is_some_and(|old| old.time < start)
        {
            self.samples.pop_front();
        }
    }

    /// Vero quando le misure bastano per ogni regola sul processore.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.lasting().is_some()
    }

    /// Le misure dell'ultimo minuto, se ce n'è uno intero.
    fn lasting(&self) -> Option<impl Iterator<Item = &Sample> + Clone> {
        let start = self.samples.back()?.time.checked_sub(LASTING)?;
        let first = self
            .samples
            .iter()
            .rposition(|sample| sample.time <= start)?;
        Some(self.samples.iter().skip(first))
    }

    /// La parte media nell'ultimo minuto, se in quasi tutte le misure è stata almeno `least`.
    fn steady(&self, least: f32, share: impl Fn(&Sample) -> Option<f32>) -> Option<f32> {
        let (mut sum, mut steady, mut count) = (0.0, 0_u8, 0_u8);
        // La prima misura riguarda il tempo che la precede.
        for sample in self.lasting()?.skip(1) {
            let share = share(sample)?;
            sum += share;
            steady = steady.saturating_add((share >= least).into());
            count = count.saturating_add(1);
        }
        let count = f32::from(count);
        (count > 0.0 && f32::from(steady) >= ALMOST_ALL * count).then(|| sum / count)
    }

    /// Dal più importante.
    #[must_use]
    pub fn advice(&self) -> Vec<Advice> {
        let Some(now) = self.samples.back() else {
            return Vec::new();
        };
        let mut list = Vec::new();
        list.extend(memory(now));
        let busy = self.busy(now);
        let is_one = busy.iter().any(|(_, share)| *share >= 0.5);
        list.extend(busy.into_iter().map(|(advice, _)| advice));
        if !is_one {
            list.extend(self.whole(now));
        }
        list.extend(
            now.programs
                .iter()
                .filter_map(|program| self.growing(program)),
        );
        list.sort_by_key(|advice| advice.weight);
        list
    }

    /// Applicazioni che occupano un processore intero, con la parte di tutto il computer.
    fn busy(&self, now: &Sample) -> Vec<(Advice, f32)> {
        let least = BUSY / now.processors.max(1) as f32;
        let programs = now.programs.iter().filter_map(|program| {
            let share = self.steady(least, |sample| find(sample, program.id)?.processor)?;
            let title = &program.title;
            let advice = Advice {
                rule: "applicazione-occupata",
                weight: Weight::Useful,
                about: About::Application(program.id),
                title: format!("«{title}» lavora senza sosta"),
                text: "Se aspetti un suo risultato, come un video o una copia, è normale. Altrimenti chiudila: le altre applicazioni saranno più veloci e il computer consumerà meno.".into(),
                reason: format!(
                    "Nell'ultimo minuto ha usato in media il {} del computer, e quasi sempre almeno un processore intero.",
                    percent(share)
                ),
                date: None,
            };
            Some((advice, share))
        });
        programs.collect()
    }

    /// Tutto il computer è occupato, e non per colpa di una sola applicazione.
    fn whole(&self, now: &Sample) -> Option<Advice> {
        let share = self.steady(FULL, |sample| sample.total)?;
        let system = self.steady(0.5, |sample| sample.system);
        let (rule, title, text) = if system.is_some() {
            (
                "sistema-occupato",
                "Il sistema lavora molto",
                "Può preparare un aggiornamento o una copia di sicurezza, oppure servire un'applicazione che chiede molto. Se dura più di dieci minuti salva il lavoro e riavvia il computer.".into(),
            )
        } else {
            let mut programs: Vec<_> = now.programs.iter().collect();
            programs.sort_by(|first, second| {
                let share = |program: &Program| program.processor.unwrap_or_default();
                share(second).total_cmp(&share(first))
            });
            let names = names(&programs);
            (
                "computer-occupato",
                "Il computer lavora al massimo",
                format!(
                    "Più applicazioni insieme usano tutti i processori{names}. Chiudi quelle che non ti servono adesso."
                ),
            )
        };
        Some(Advice {
            rule,
            weight: Weight::Useful,
            about: About::Computer,
            title: title.into(),
            text,
            reason: match system {
                Some(system) => format!(
                    "Nell'ultimo minuto i processori sono stati occupati al {}, di cui {} dal sistema.",
                    percent(share),
                    percent(system)
                ),
                None => format!(
                    "Nell'ultimo minuto i processori sono stati occupati al {}.",
                    percent(share)
                ),
            },
            date: None,
        })
    }

    /// La memoria di un'applicazione è cresciuta in ogni parte degli ultimi due minuti.
    fn growing(&self, program: &Program) -> Option<Advice> {
        const PARTS: usize = 4;
        let first = self.samples.front()?;
        let last = self.samples.back()?;
        if last.time.saturating_sub(first.time) < HISTORY * 9 / 10 {
            return None;
        }
        let sizes: Option<Vec<_>> = self
            .samples
            .iter()
            .map(|sample| Some(find(sample, program.id)?.memory))
            .collect();
        let sizes = sizes?;
        if sizes.len() < 2 * PARTS {
            return None;
        }
        let ends = (0..=PARTS).map(|part| sizes[(sizes.len() - 1) * part / PARTS]);
        let ends: Vec<_> = ends.collect();
        let grows = ends.windows(2).all(|pair| pair[1] > pair[0] + GROWTH / 16);
        let (before, after) = (ends[0], ends[PARTS]);
        if !grows || after < before + (before / 4).max(GROWTH) {
            return None;
        }
        let title = &program.title;
        Some(Advice {
            rule: "memoria-in-crescita",
            weight: Weight::Useful,
            about: About::Application(program.id),
            title: format!("«{title}» usa sempre più memoria"),
            text: "Se non hai aperto altro, forse non restituisce quella che ha finito di usare. Se il computer rallenta salva il lavoro, chiudila e riaprila.".into(),
            reason: format!(
                "In due minuti è passata da {} a {}, crescendo senza pause.",
                size(before),
                size(after)
            ),
            date: None,
        })
    }
}

fn find(sample: &Sample, id: u32) -> Option<&Program> {
    sample.programs.iter().find(|program| program.id == id)
}

fn memory(now: &Sample) -> Option<Advice> {
    let (rule, weight, title, text) = match now.level? {
        Level::Normal => return None,
        Level::Scarce => (
            "memoria-scarsa",
            Weight::Useful,
            "La memoria comincia a mancare",
            "Le applicazioni nascoste liberano già ciò che possono preparare di nuovo. Chiudi quelle che non ti servono",
        ),
        Level::AlmostFull => (
            "memoria-quasi-piena",
            Weight::Now,
            "La memoria è quasi piena",
            "Salva il lavoro e chiudi ciò che non ti serve: un'applicazione senza memoria può interrompersi",
        ),
    };
    let mut programs: Vec<_> = now.programs.iter().collect();
    programs.sort_by_key(|program| core::cmp::Reverse(program.memory));
    let largest = programs.first().copied();
    let sizes: Vec<_> = programs
        .iter()
        .take(2)
        .map(|program| format!("«{}» {}", program.title, size(program.memory)))
        .collect();
    let reason = if sizes.is_empty() {
        "Nessuna applicazione aperta ne usa: la occupano sistema e scrivania.".into()
    } else {
        format!("Ne usano di più: {}.", sizes.join(", "))
    };
    Some(Advice {
        rule,
        weight,
        about: largest.map_or(About::Computer, |program| About::Application(program.id)),
        title: title.into(),
        text: format!("{text}{}.", names(&programs)),
        reason,
        date: None,
    })
}

/// Le prime due, per esempio «, per esempio «Ricette» o «Appunti»».
fn names(programs: &[&Program]) -> String {
    match programs {
        [] => String::new(),
        [one] => format!(", per esempio «{}»", one.title),
        [one, two, ..] => format!(", per esempio «{}» o «{}»", one.title, two.title),
    }
}

fn percent(share: f32) -> String {
    format!("{}%", (share * 100.0 + 0.5) as u32)
}

fn size(bytes: u64) -> String {
    const MIB: u64 = 1 << 20;
    match bytes / MIB {
        0 => "meno di 1 MB".into(),
        mebibytes @ 1..1024 => format!("{mebibytes} MB"),
        mebibytes => format!("{},{} GB", mebibytes / 1024, mebibytes % 1024 * 10 / 1024),
    }
}

#[cfg(test)]
mod tests {
    use std::vec;

    use super::*;

    const MIB: u64 = 1 << 20;

    fn program(id: u32, processor: f32, memory: u64) -> Program {
        Program {
            id,
            title: format!("P{id}"),
            processor: Some(processor),
            memory: memory * MIB,
        }
    }

    fn sample(seconds: u64, programs: Vec<Program>) -> Sample {
        let used: f32 = programs
            .iter()
            .filter_map(|program| program.processor)
            .sum();
        Sample {
            time: Duration::from_secs(seconds),
            processors: 4,
            total: Some(used),
            system: Some(0.0),
            level: Some(Level::Normal),
            programs,
        }
    }

    /// Una misura ogni due secondi.
    fn history(seconds: u64, programs: impl Fn(u64) -> Vec<Program>) -> Resources {
        let mut resources = Resources::default();
        for time in (0..=seconds).step_by(2) {
            resources.add(sample(1000 + time, programs(time)));
        }
        resources
    }

    fn rules(resources: &Resources) -> Vec<&'static str> {
        resources
            .advice()
            .iter()
            .map(|advice| advice.rule)
            .collect()
    }

    #[test]
    fn a_quiet_computer_needs_nothing() {
        assert!(Resources::default().advice().is_empty());
        let resources = history(300, |_| vec![program(1, 0.1, 500), program(2, 0.0, 20)]);
        assert!(resources.is_ready());
        assert_eq!(rules(&resources), [""; 0]);
    }

    #[test]
    fn a_whole_processor_for_a_minute_is_noticed() {
        let busy = |_| vec![program(1, 0.25, 50), program(2, 0.1, 50)];
        assert_eq!(rules(&history(58, busy)), [""; 0]);
        let resources = history(60, busy);
        let advice = resources.advice();
        assert_eq!(advice.len(), 1);
        assert_eq!(advice[0].rule, "applicazione-occupata");
        assert_eq!(advice[0].about, About::Application(1));
        assert!(advice[0].title.contains("«P1»"));
        assert!(advice[0].reason.contains("25%"), "{}", advice[0].reason);
        // Un attimo non basta a dire che riposa, dieci secondi sì, anche se poi lavora di più.
        let resting = |seconds: u64| {
            history(100, move |time: u64| {
                let is_resting = (60..60 + seconds).contains(&time);
                vec![program(1, if is_resting { 0.0 } else { 0.9 }, 50)]
            })
        };
        assert_eq!(rules(&resting(4)), ["applicazione-occupata"]);
        assert_eq!(rules(&resting(10)), [""; 0]);
        // Il numero di processori conta: qui un quarto non è un processore intero.
        let mut resources = Resources::default();
        for time in 0..70 {
            let mut sample = sample(time, busy(time));
            sample.processors = 2;
            resources.add(sample);
        }
        assert_eq!(rules(&resources), [""; 0]);
    }

    #[test]
    fn many_programs_together_are_the_computer() {
        let resources = history(70, |_| (1..=5).map(|id| program(id, 0.19, 50)).collect());
        let advice = resources.advice();
        assert_eq!(advice.len(), 1, "{advice:?}");
        assert_eq!(advice[0].rule, "computer-occupato");
        assert!(advice[0].text.contains("«P1» o «P2»"));
        // Se lo fa una sola applicazione si parla solo di quella.
        let resources = history(70, |_| vec![program(1, 0.95, 50)]);
        assert_eq!(rules(&resources), ["applicazione-occupata"]);
        // Oppure è il sistema.
        let mut resources = Resources::default();
        for time in 0..70 {
            let mut sample = sample(time, Vec::new());
            (sample.total, sample.system) = (Some(0.97), Some(0.95));
            resources.add(sample);
        }
        let advice = resources.advice();
        assert_eq!(advice[0].rule, "sistema-occupato");
        assert!(advice[0].reason.contains("97%") && advice[0].reason.contains("95%"));
    }

    #[test]
    fn memory_that_only_grows_is_noticed() {
        let resources = history(120, |time| {
            vec![
                program(1, 0.0, 100 + time),
                // Cresce una volta sola.
                program(2, 0.0, if time < 60 { 100 } else { 400 }),
                // Cresce poco.
                program(3, 0.0, 2000 + time),
            ]
        });
        let advice = resources.advice();
        assert_eq!(advice.len(), 1, "{advice:?}");
        assert_eq!(advice[0].rule, "memoria-in-crescita");
        assert!(advice[0].reason.contains("da 100 MB a 220 MB"));
        assert_eq!(
            rules(&history(90, |time| vec![program(1, 0.0, 100 + 5 * time)])),
            [""; 0]
        );
    }

    #[test]
    fn little_memory_names_the_largest() {
        let mut resources = Resources::default();
        let mut sample = sample(
            1,
            vec![
                program(1, 0.0, 30),
                program(2, 0.0, 1536),
                program(3, 0.0, 90),
            ],
        );
        sample.level = Some(Level::Scarce);
        resources.add(sample.clone());
        let advice = resources.advice();
        assert_eq!(
            (advice[0].rule, advice[0].weight),
            ("memoria-scarsa", Weight::Useful)
        );
        assert_eq!(advice[0].about, About::Application(2));
        assert_eq!(
            advice[0].reason,
            "Ne usano di più: «P2» 1,5 GB, «P3» 90 MB."
        );
        sample.level = Some(Level::AlmostFull);
        sample.programs.clear();
        resources.add(sample);
        let advice = resources.advice();
        assert_eq!(
            (advice[0].rule, advice[0].weight),
            ("memoria-quasi-piena", Weight::Now)
        );
        assert_eq!(advice[0].about, About::Computer);
    }

    #[test]
    fn a_suspension_starts_again() {
        let mut resources = history(120, |_| vec![program(1, 0.9, 50)]);
        assert_eq!(rules(&resources), ["applicazione-occupata"]);
        resources.add(sample(5000, vec![program(1, 0.9, 50)]));
        assert!(!resources.is_ready());
        assert_eq!(rules(&resources), [""; 0]);
        // Anche se il tempo torna indietro.
        resources.add(sample(10, vec![program(1, 0.9, 50)]));
        assert!(!resources.is_ready());
    }

    #[test]
    fn missing_measures_give_no_advice() {
        let mut resources = Resources::default();
        for time in 0..200 {
            resources.add(Sample {
                time: Duration::from_secs(time),
                processors: 0,
                total: None,
                system: None,
                level: None,
                programs: vec![Program {
                    processor: None,
                    ..program(1, 0.0, 50)
                }],
            });
        }
        assert!(resources.samples.len() <= MOST);
        assert_eq!(rules(&resources), [""; 0]);
    }
}
