//! Rapporto di un recupero.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use nova_vfs::Error;

/// Che cosa è successo a un file o a una cartella che non è stato copiato tale e quale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Copiato con un altro nome, perché il disco non accetta il suo o ne contiene già uno uguale.
    Renamed(String),
    /// Copiato in parte. Al posto di ciò che manca ci sono zeri.
    Damaged {
        /// Dimensione dichiarata, in byte. Assente se può essere sbagliata.
        size: Option<u64>,
        copied: u64,
    },
    /// Copiato, ma alcune parti appartengono anche ad altri file: il contenuto può essere sbagliato.
    Shared,
    /// Copiato per intero, ma la sua descrizione è cambiata: la dimensione di un file o i nomi in una cartella possono
    /// essere sbagliati.
    Altered,
    /// Una parte della cartella non si legge. Ciò che conteneva può trovarsi tra i file senza nome.
    Folder,
    /// Il nome non porta più a nulla, oppure a una cartella già copiata.
    Missing,
    /// Collegamento simbolico, non copiato. Contiene il percorso a cui porta.
    Link(Vec<u8>),
    /// Dispositivo, coda o socket, non copiato.
    Special,
    /// Il disco di destinazione non lo accetta.
    Refused(Error),
    /// Riletto dopo la copia, il contenuto è diverso.
    Unverified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Percorso originale, che può contenere qualunque byte. Se la posizione è persa comincia con `#` e un numero.
    pub path: Vec<u8>,
    pub fate: Fate,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rescued {
    /// File copiati, anche in parte.
    pub files: u64,
    pub folders: u64,
    /// Byte recuperati.
    pub bytes: u64,
    /// File e cartelle di cui si sono persi nome e posizione, tra quelli copiati.
    pub nameless: u64,
    /// File e cartelle non copiati perché non c'era più posto.
    pub too_large: u64,
    /// Le modifiche in sospeso erano tutte complete o completabili. Altrimenti le ultime possono mancare.
    pub is_current: bool,
    /// Il rapporto si trova anche accanto ai file.
    pub is_report_saved: bool,
    pub items: Vec<Item>,
    /// Ciò che non è in `items`, perché erano troppi.
    pub unlisted: u64,
}

impl Rescued {
    /// Tutto è stato copiato, ed è uguale all'originale.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.is_current && self.items.is_empty()
    }
}

/// Testo del rapporto, per l'utente.
impl fmt::Display for Rescued {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "Recupero dei file\n")?;
        writeln!(formatter, "File copiati: {}", self.files)?;
        writeln!(formatter, "Cartelle copiate: {}", self.folders)?;
        writeln!(formatter, "Byte recuperati: {}", self.bytes)?;
        writeln!(
            formatter,
            "File e cartelle senza più un nome: {}",
            self.nameless
        )?;
        if !self.is_current {
            writeln!(formatter, "Le ultime modifiche fatte sul disco mancano.")?;
        }
        if self.items.is_empty() {
            return Ok(());
        }
        writeln!(formatter, "\nDa controllare:")?;
        for item in &self.items {
            writeln!(formatter, "- {}: {}", Shown(&item.path), item.fate)?;
        }
        if self.unlisted > 0 {
            writeln!(formatter, "- altri {} non elencati", self.unlisted)?;
        }
        Ok(())
    }
}

impl fmt::Display for Fate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renamed(name) => write!(formatter, "copiato come «{name}»"),
            Self::Damaged {
                size: Some(size),
                copied,
            } => write!(formatter, "copiati {copied} byte su {size}"),
            Self::Damaged { size: None, copied } => write!(
                formatter,
                "copiati {copied} byte, la dimensione originale non è nota"
            ),
            Self::Shared => formatter.write_str(
                "copiato, ma alcune parti appartengono anche ad altri file e possono essere sbagliate",
            ),
            Self::Altered => {
                formatter.write_str("copiato, ma la sua descrizione sul disco era alterata")
            }
            Self::Folder => formatter.write_str("cartella leggibile solo in parte"),
            Self::Missing => formatter.write_str("resta solo il nome"),
            Self::Link(target) => {
                write!(
                    formatter,
                    "collegamento non copiato, porta a {}",
                    Shown(target)
                )
            }
            Self::Special => formatter.write_str("elemento speciale, non copiato"),
            Self::Refused(Error::Full) => {
                formatter.write_str("non copiato, lo spazio non è sufficiente")
            }
            Self::Refused(Error::TooLarge) => {
                formatter.write_str("non copiato, è troppo grande per il disco di destinazione")
            }
            Self::Refused(_) => {
                formatter.write_str("non copiato, il disco di destinazione non lo accetta")
            }
            Self::Unverified => formatter.write_str("la copia non corrisponde all'originale"),
        }
    }
}

/// Testo di un percorso. Un nome può contenere caratteri che cambiano il significato delle righe.
pub(crate) struct Shown<'a>(pub(crate) &'a [u8]);

impl fmt::Display for Shown<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for character in String::from_utf8_lossy(self.0).chars() {
            if character.is_control() {
                write!(formatter, "{}", character.escape_default())?;
            } else {
                write!(formatter, "{character}")?;
            }
        }
        Ok(())
    }
}
