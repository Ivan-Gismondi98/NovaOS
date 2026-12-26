//! Manifesto di un'applicazione.

use nova_permissions::{Resource, Resources};

/// Byte del motivo di un permesso.
const MAX_REASON: usize = 200;

/// Ciò che un'applicazione dichiara di sé. Non le dà alcun diritto.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub permissions: Vec<Permission>,
}

/// Risorsa richiesta, con il motivo da mostrare all'utente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub resource: Resource,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// Riga, contata da 1, che non si può interpretare.
    Line(usize),
    /// Risorsa ripetuta, alla riga indicata.
    Repeated(usize),
}

impl Manifest {
    /// Legge righe nella forma `permesso = risorsa: motivo`. Quelle vuote o che iniziano con `#` si
    /// ignorano; una chiave sconosciuta è un errore.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let mut manifest = Self::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let permission = permission(line).ok_or(ManifestError::Line(index + 1))?;
            if manifest.declared().contains(permission.resource) {
                return Err(ManifestError::Repeated(index + 1));
            }
            manifest.permissions.push(permission);
        }
        Ok(manifest)
    }

    /// Risorse richieste.
    #[must_use]
    pub fn declared(&self) -> Resources {
        let permissions = self.permissions.iter();
        permissions.map(|permission| permission.resource).collect()
    }
}

fn permission(line: &str) -> Option<Permission> {
    let (key, value) = line.split_once('=')?;
    let (resource, reason) = value.split_once(':')?;
    let reason = reason.trim();
    // Il motivo comparirà in una finestra del sistema: niente caratteri che ne cambino l'aspetto.
    let is_plain = |character: char| {
        !character.is_control()
            && !matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let is_valid = key.trim_end() == "permesso"
        && !reason.is_empty()
        && reason.len() <= MAX_REASON
        && reason.chars().all(is_plain);
    is_valid.then_some(Permission {
        resource: Resource::from_name(resource.trim())?,
        reason: reason.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_lists_permissions_and_reasons() {
        let text = "# Editor\n\npermesso = documenti: Aprire i tuoi file\r\n\
                    permesso=rete : Controllare: aggiornamenti\n";
        let manifest = Manifest::parse(text).unwrap();
        let expected = [
            (Resource::Documents, "Aprire i tuoi file"),
            (Resource::Network, "Controllare: aggiornamenti"),
        ];
        let expected = expected.map(|(resource, reason)| Permission {
            resource,
            reason: reason.into(),
        });
        assert_eq!(manifest.permissions, expected);
        assert_eq!(
            manifest.declared(),
            [Resource::Network, Resource::Documents]
                .into_iter()
                .collect()
        );
        assert!(Manifest::parse("").unwrap().declared().is_empty());
    }

    #[test]
    fn mistakes_are_refused() {
        let long = format!("permesso = rete: {}", "a".repeat(MAX_REASON + 1));
        for line in [
            "permesso",
            "permesso = rete",
            "permesso = rete:",
            "permesso = tutto: Serve",
            "profilo = sistema: Serve",
            "permesso = rete: Serve\u{202e}oivvA",
            "permesso = rete: a\u{1b}[2J",
            &long,
        ] {
            let text = format!("\n{line}\n");
            assert_eq!(
                Manifest::parse(&text),
                Err(ManifestError::Line(2)),
                "{line}"
            );
        }
        let line = "permesso = rete: Serve\n";
        assert_eq!(
            Manifest::parse(&line.repeat(2)),
            Err(ManifestError::Repeated(2))
        );
    }
}
