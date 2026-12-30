//! Che cosa l'utente permette di leggere, e fino a quando.

use nova_intelligence_protocol::{Access, Grant, Source};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Permit {
    grant: Grant,
    /// Secondi dal 1970.
    since: u64,
}

impl Permit {
    /// Secondi che restano. `None` se non scade.
    fn left(self, now: u64) -> Option<u64> {
        let length = match self.grant {
            Grant::Never => 0,
            Grant::Hour => HOUR,
            Grant::Day => 24 * HOUR,
            Grant::Always => return None,
        };
        // Se l'orologio è tornato indietro non si sa quanto tempo è passato: il permesso finisce.
        let passed = now.checked_sub(self.since).unwrap_or(length);
        Some(length.saturating_sub(passed))
    }
}

/// Senza una scelta è tutto vietato.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permits([Permit; Source::ALL.len()]);

/// Come si scrive ogni durata sul disco, nell'ordine di [`Grant::ALL`].
const GRANTS: [&str; Grant::ALL.len()] = ["mai", "ora", "giorno", "sempre"];
/// Nell'ordine di [`Source::ALL`].
const SOURCES: [&str; Source::ALL.len()] = ["computer", "documenti", "domande"];

impl Permits {
    /// Una riga per ogni fonte permessa. Una riga errata non permette nulla.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut permits = Self::default();
        for line in text.lines() {
            let mut words = line.split(' ');
            let mut find = |names: &[&str]| {
                let word = words.next()?;
                names.iter().position(|name| *name == word)
            };
            let (source, grant) = (find(&SOURCES), find(&GRANTS));
            let since = words.next().and_then(|word| word.parse().ok());
            if let (Some(source), Some(grant), Some(since), None) =
                (source, grant, since, words.next())
            {
                permits.0[source] = Permit {
                    grant: Grant::ALL[grant],
                    since,
                };
            }
        }
        permits
    }

    #[must_use]
    pub fn text(&self) -> String {
        let lines = self.0.iter().zip(SOURCES);
        lines
            .filter(|(permit, _)| permit.grant != Grant::Never)
            .map(|(permit, source)| {
                let grant = GRANTS[permit.grant as usize];
                format!("{source} {grant} {}\n", permit.since)
            })
            .collect()
    }

    pub(crate) fn set(&mut self, source: Source, grant: Grant, now: u64) {
        self.0[source as usize] = Permit { grant, since: now };
    }

    /// Il permesso in vigore adesso.
    #[must_use]
    pub fn access(&self, source: Source, now: u64) -> Access {
        let permit = self.0[source as usize];
        match permit.left(now) {
            None => Access {
                grant: permit.grant,
                minutes: 0,
            },
            Some(0) => Access::default(),
            Some(left) => Access {
                grant: permit.grant,
                minutes: left.div_ceil(MINUTE) as u32,
            },
        }
    }

    #[must_use]
    pub fn allows(&self, source: Source, now: u64) -> bool {
        self.access(source, now).grant != Grant::Never
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_permit_ends_when_it_should() {
        let mut permits = Permits::default();
        for source in Source::ALL {
            assert!(!permits.allows(source, 0));
        }
        permits.set(Source::Computer, Grant::Hour, 1000);
        permits.set(Source::Documents, Grant::Day, 1000);
        permits.set(Source::History, Grant::Always, 1000);
        let allowed = |now| Source::ALL.map(|source| permits.allows(source, now));
        assert_eq!(allowed(1000 + HOUR - 1), [true, true, true]);
        assert_eq!(allowed(1000 + HOUR), [false, true, true]);
        assert_eq!(allowed(1000 + 24 * HOUR), [false, false, true]);
        // Con l'orologio indietro restano solo quelli che non scadono.
        assert_eq!(allowed(999), [false, false, true]);
        let access = permits.access(Source::Computer, 1001);
        assert_eq!((access.grant, access.minutes), (Grant::Hour, 60));
    }

    #[test]
    fn permits_survive_the_disk() {
        let mut permits = Permits::default();
        permits.set(Source::Computer, Grant::Hour, 7);
        permits.set(Source::History, Grant::Always, 9);
        assert_eq!(Permits::parse(&permits.text()), permits);
        for text in [
            "",
            "computer",
            "computer sempre",
            "computer sempre x",
            "computer sempre 1 2",
            "tutto sempre 1",
            "computer tutto 1",
        ] {
            assert_eq!(Permits::parse(text), Permits::default(), "{text}");
        }
    }
}
