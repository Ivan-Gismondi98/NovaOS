//! Interfaccia comune dei filesystem.
//!
//! Chi usa i file dipende da [`FileSystem`], mai da un formato su disco. Percorsi, permessi e file
//! aperti sono compito di chi la usa.

#![no_std]
#![forbid(unsafe_code)]

/// Lunghezza massima di un nome, in byte.
pub const MAX_NAME: usize = 255;

/// Byte di un settore.
pub const SECTOR: usize = 512;

/// Il disco non ha eseguito la richiesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskError;

/// Disco, o parte di esso, che contiene il filesystem. I dati sono sempre settori interi.
pub trait Disk {
    fn sectors(&self) -> u64;
    fn is_read_only(&self) -> bool;
    /// Settori che il disco scrive insieme, una potenza di due. Le altre scritture riescono, ma sono più lente e
    /// un'interruzione può rovinare i settori vicini.
    fn block(&self) -> u32 {
        1
    }
    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError>;
    /// La scrittura può restare nella memoria del disco fino a [`Self::flush`].
    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError>;
    fn flush(&mut self) -> Result<(), DiskError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    Exists,
    NotDirectory,
    IsDirectory,
    NotEmpty,
    /// Nome, posizione o lunghezza non validi.
    Invalid,
    TooLarge,
    /// Lo spazio sul disco è esaurito.
    Full,
    /// La memoria del programma è esaurita.
    Memory,
    ReadOnly,
    /// Il formato o la funzione non sono previsti.
    Unsupported,
    /// Il contenuto del disco non è coerente.
    Damaged,
    /// Il disco non risponde o segnala un errore. Dopo una modifica o un [`FileSystem::sync`] non
    /// riusciti il filesystem va riaperto.
    Device,
}

/// Nome di un elemento in una cartella: byte qualsiasi, tranne zero e `/`. I nomi `.` e `..` non sono
/// validi, così un percorso non può uscire dalla cartella da cui parte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name<'a>(&'a [u8]);

impl<'a> Name<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        let is_valid = !matches!(bytes, b"" | b"." | b"..")
            && bytes.len() <= MAX_NAME
            && !bytes.iter().any(|byte| matches!(byte, 0 | b'/'));
        if is_valid {
            Ok(Self(bytes))
        } else {
            Err(Error::Invalid)
        }
    }

    #[must_use]
    pub fn bytes(self) -> &'a [u8] {
        self.0
    }
}

/// File o cartella di un filesystem. Dopo la rimozione il numero può passare a un altro elemento.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Node(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    /// Presente sul disco ma non utilizzabile, come un collegamento simbolico.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub node: Node,
    pub kind: Kind,
    /// Byte del file.
    pub length: u64,
    /// Ultima modifica del contenuto, in secondi dal 1970.
    pub modified: u64,
}

/// Spazio di un filesystem, in byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Space {
    pub total: u64,
    pub free: u64,
}

/// Punto da cui continuare l'elenco di una cartella. Vale finché il filesystem è in uso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    #[default]
    Start,
    /// Il significato dei valori è del filesystem.
    At([u64; 2]),
    End,
}

/// Filesystem in uso.
///
/// Le modifiche diventano permanenti con [`Self::sync`]. Dopo un'interruzione il filesystem torna a
/// uno stato coerente: contiene tutto ciò che precede l'ultimo `sync` riuscito e, forse, una parte di
/// ciò che segue.
pub trait FileSystem {
    fn root(&self) -> Node;
    fn space(&self) -> Space;
    fn info(&mut self, node: Node) -> Result<Info, Error>;
    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error>;

    /// Consegna a `visit` gli elementi di una cartella, `.` e `..` esclusi, a partire da `position`.
    /// Si ferma quando `visit` restituisce falso, e quell'elemento sarà il primo della volta dopo.
    ///
    /// Un elemento aggiunto o rimosso durante l'elenco può comparire oppure no.
    fn list(
        &mut self,
        directory: Node,
        position: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error>;

    /// Crea un file vuoto o una cartella.
    fn create(&mut self, directory: Node, name: Name<'_>, kind: Kind) -> Result<Info, Error>;

    /// Toglie un file, o una cartella vuota, dalla cartella che lo contiene. Il contenuto resta
    /// utilizzabile fino a [`Self::release`], da chiamare quando nessuno lo usa più: l'elemento è nel
    /// risultato solo se non ha altri nomi.
    fn remove(&mut self, directory: Node, name: Name<'_>) -> Result<Option<Node>, Error>;

    /// Sposta o rinomina. Un file esistente con il nuovo nome viene sostituito in un solo passo e
    /// restituito come da [`Self::remove`].
    fn rename(
        &mut self,
        from: (Node, Name<'_>),
        to: (Node, Name<'_>),
    ) -> Result<Option<Node>, Error>;

    /// Libera lo spazio di un elemento rimosso.
    fn release(&mut self, node: Node) -> Result<(), Error>;

    /// Legge da `position` e restituisce i byte letti: meno di quelli chiesti solo alla fine.
    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error>;

    /// Scrive tutti i byte, allungando il file se serve. Lo spazio saltato contiene zeri. Dopo un
    /// errore può averne scritta una parte.
    fn write(&mut self, node: Node, position: u64, source: &[u8]) -> Result<(), Error>;

    /// Accorcia il file o lo allunga con zeri.
    fn set_length(&mut self, node: Node, length: u64) -> Result<(), Error>;

    /// Rende permanenti le modifiche già concluse.
    fn sync(&mut self) -> Result<(), Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_their_directory() {
        for name in [&b""[..], b".", b"..", b"a/b", b"/", b"a\0", &[b'a'; 256]] {
            assert_eq!(Name::new(name), Err(Error::Invalid));
        }
        for name in [
            &b"a"[..],
            b"...",
            b"..a",
            b" ",
            "perché".as_bytes(),
            &[0xff],
            &[b'a'; 255],
        ] {
            assert_eq!(Name::new(name).map(Name::bytes), Ok(name));
        }
    }
}
