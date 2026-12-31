use crate::Title;

/// Genere di ciò che una finestra lascia uscire mentre l'utente lo trascina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Load {
    /// Un'applicazione installata, indicata dall'identificativo.
    Application = 1,
    /// Una cartella dei documenti, indicata dal percorso a partire da lì.
    Folder,
    /// Altri elementi, che hanno un significato solo per la finestra da cui partono.
    Items,
    /// Un testo, che la finestra di un altro programma può ricevere.
    Text,
    /// Documenti, che la finestra di un altro programma può ricevere. Come [`Self::Items`], possono anche finire nel
    /// Cestino. Il contenuto è un percorso per riga, a partire dalla cartella dei documenti.
    Files,
    /// Qualcosa che capiscono solo le altre finestre dello stesso programma.
    Private,
}

impl Load {
    const ALL: [Self; 6] = [
        Self::Application,
        Self::Folder,
        Self::Items,
        Self::Text,
        Self::Files,
        Self::Private,
    ];

    /// La finestra di un altro programma lo può ricevere, vedere [`crate::EventKind::CargoOver`].
    #[must_use]
    pub fn is_for_windows(self) -> bool {
        matches!(self, Self::Text | Self::Files)
    }

    fn has_name(self) -> bool {
        matches!(self, Self::Application | Self::Folder)
    }

    pub(crate) fn decode(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|load| *load as u8 == code)
    }
}

/// Ciò che una finestra lascia uscire. Chi lo riceve sa subito il genere, e il nome solo dopo che l'utente lo ha lasciato
/// e se lo chiede, vedere [`crate::Request::TakeCargo`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cargo {
    pub load: Load,
    pub name: Title,
}

impl Cargo {
    /// Elementi che si possono solo buttare: il nome resta alla finestra.
    #[must_use]
    pub fn items() -> Self {
        Self::unnamed(Load::Items)
    }

    /// Un testo, che si chiede solo dopo che l'utente lo ha lasciato, con [`crate::EventKind::CargoWanted`].
    #[must_use]
    pub fn text() -> Self {
        Self::unnamed(Load::Text)
    }

    /// Come [`Self::text`], per dei documenti.
    #[must_use]
    pub fn files() -> Self {
        Self::unnamed(Load::Files)
    }

    #[must_use]
    pub fn private() -> Self {
        Self::unnamed(Load::Private)
    }

    fn unnamed(load: Load) -> Self {
        Self {
            load,
            name: Title::new(""),
        }
    }

    /// `None` se il nome è vuoto, troppo lungo o contiene caratteri non ammessi: tagliato indicherebbe altro.
    #[must_use]
    pub fn named(load: Load, name: &str) -> Option<Self> {
        let title = Title::new(name);
        let is_whole = !name.is_empty() && title.as_str() == name;
        is_whole.then_some(Self { load, name: title })
    }

    pub(crate) fn encode(&self, put: &mut impl FnMut(&[u8])) {
        put(&[self.load as u8]);
        put(self.name.as_bytes());
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (load, name) = data.split_first()?;
        let load = Load::decode(*load)?;
        let name = Title::decode(name)?;
        let is_valid = load.has_name() != name.as_str().is_empty();
        is_valid.then_some(Self { load, name })
    }
}

/// Dove la scrivania mette ciò che l'utente ha lasciato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Destination {
    /// Il nome arriva con [`crate::News::Cargo`].
    Dock,
    /// La finestra di partenza riceve [`crate::EventKind::CargoDiscarded`] e fa ciò che serve: la scrivania non può
    /// eliminare nulla.
    Trash,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_never_cut() {
        assert!(Cargo::named(Load::Folder, "Viaggi/Lisbona").is_some());
        let long = str::from_utf8(&[b'a'; Title::MAX_LENGTH + 1]).unwrap();
        for name in ["", "a\nb", "a\u{202e}b", long] {
            assert_eq!(Cargo::named(Load::Folder, name), None);
        }
        assert_eq!(Cargo::decode(&[3, b'a']), None);
        assert_eq!(Cargo::decode(&[1]), None);
        assert_eq!(Cargo::decode(&[0]), None);
        assert_eq!(Cargo::decode(&[4, b'a']), None);
        assert_eq!(Cargo::decode(&[4]), Some(Cargo::text()));
        assert_eq!(Cargo::decode(&[5]), Some(Cargo::files()));
        assert_eq!(Cargo::decode(&[6]), Some(Cargo::private()));
        assert_eq!(Cargo::decode(&[7]), None);
        assert_eq!(Cargo::decode(&[]), None);
    }
}
