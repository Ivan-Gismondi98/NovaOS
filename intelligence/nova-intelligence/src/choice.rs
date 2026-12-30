//! Le scelte dell'utente, da conservare.

/// Senza una scelta è tutto spento.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub is_enabled: bool,
    /// Identificativo del pacchetto. Può non essere più installato.
    pub model: Option<String>,
}

const ENABLED: &str = "accesa";
const DISABLED: &str = "spenta";

impl Choice {
    /// Una riga per lo stato e, se c'è, una per il modello. Un testo errato vale come nessuna scelta.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        let is_enabled = match lines.next() {
            Some(ENABLED) => true,
            Some(DISABLED) => false,
            _ => return Self::default(),
        };
        let model = lines.next().filter(|name| !name.is_empty());
        Self {
            is_enabled,
            model: model.map(String::from),
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        let state = if self.is_enabled { ENABLED } else { DISABLED };
        format!("{state}\n{}\n", self.model.as_deref().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_survives_the_disk() {
        for is_enabled in [false, true] {
            for model in [None, Some("qwen".into())] {
                let choice = Choice { is_enabled, model };
                assert_eq!(Choice::parse(&choice.text()), choice);
            }
        }
        for text in ["", "sì\nqwen\n", "ACCESA"] {
            assert_eq!(Choice::parse(text), Choice::default());
        }
    }
}
