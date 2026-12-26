//! Versioni nella forma `MAGGIORE.MINORE.CORREZIONE`.

use core::fmt;

/// Si confronta numero per numero: 1.10.0 viene dopo 1.9.0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Accetta una sola scrittura per ogni versione: niente zeri iniziali, segni o spazi.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(number);
        let version = Self {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
        };
        parts.next().is_none().then_some(version)
    }

    /// Può sostituire `required` senza che chi ne ha bisogno se ne accorga: la versione maggiore è la
    /// stessa. Prima della 1.0.0 deve coincidere anche quella minore.
    #[must_use]
    pub fn satisfies(self, required: Self) -> bool {
        let is_compatible = if required.major == 0 {
            (self.major, self.minor) == (0, required.minor)
        } else {
            self.major == required.major
        };
        is_compatible && self >= required
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn number(text: &str) -> Option<u32> {
    let is_canonical =
        text.bytes().all(|byte| byte.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    is_canonical.then(|| text.parse().ok())?
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_ordered_by_number() {
        let ordered = ["0.0.0", "0.0.9", "0.1.0", "1.9.0", "1.10.0", "2.0.0"];
        assert!(ordered.map(version).is_sorted());
        for text in ordered {
            assert_eq!(version(text).to_string(), text);
        }
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.",
            "01.2.3",
            "+1.2.3",
            "1.2.3 ",
            "1.2.x",
            "1.2.4294967296",
        ] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn only_compatible_versions_satisfy_a_requirement() {
        for (available, required, expected) in [
            ("1.2.3", "1.2.3", true),
            ("1.3.0", "1.2.3", true),
            ("1.2.2", "1.2.3", false),
            ("2.0.0", "1.2.3", false),
            ("0.2.5", "0.2.3", true),
            ("0.3.0", "0.2.3", false),
            ("1.0.0", "0.2.3", false),
        ] {
            let result = version(available).satisfies(version(required));
            assert_eq!(result, expected, "{available} per {required}");
        }
    }
}
