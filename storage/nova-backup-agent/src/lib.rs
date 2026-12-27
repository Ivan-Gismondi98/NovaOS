//! Copie di sicurezza automatiche: quando farne una e quali eliminare. Le regole si provano anche su Linux.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
pub mod disks;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nova_backup::{Archive, Error, HEADER, Key, Random, RecoveryKey, Source, Totals};

/// Cartella dell'archivio, nella radice del disco esterno.
pub const FOLDER: &str = "Copie NOVA OS";
/// Tempo tra una copia e la successiva.
pub const INTERVAL: Duration = Duration::from_hours(24);
/// Nome della cartella personale nelle copie.
pub const HOME: &str = "dati";

/// Suoni dell'esito di una copia, dal catalogo di sistema.
pub const COMPLETED: &str = "file.backup-completato";
pub const FAILED: &str = "file.backup-fallito";

/// Dischi su cui l'ultima copia non è riuscita. Dopo un errore si riprova spesso, ma si avvisa una volta sola.
#[derive(Debug, Default)]
pub struct Failures<Id>(BTreeSet<Id>);

impl<Id: Ord> Failures<Id> {
    /// Vero se è il primo errore dopo una copia riuscita.
    pub fn record(&mut self, disk: Id) -> bool {
        self.0.insert(disk)
    }

    /// Una copia è riuscita: il prossimo errore si segnala di nuovo.
    pub fn clear(&mut self, disk: &Id) {
        self.0.remove(disk);
    }
}

/// Copia appena eseguita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    pub totals: Totals,
    /// Byte aggiunti all'archivio.
    pub added: u64,
    /// Copie scadute, eliminate.
    pub expired: usize,
}

/// Cartella di un disco in cui l'archivio c'è, o può essere creato.
#[must_use]
pub fn archive_folder(disk: &Path) -> PathBuf {
    disk.join(FOLDER)
}

/// Vero se il disco contiene un archivio, anche danneggiato o di qualcun altro.
#[must_use]
pub fn has_archive(disk: &Path) -> bool {
    archive_folder(disk).join(HEADER).exists()
}

/// Crea l'archivio su un disco scelto dall'utente. La chiave restituita va conservata tra i suoi segreti, quella di
/// recupero va mostrata una volta sola.
pub fn create(disk: &Path, random: Random<'_>) -> Result<(Key, RecoveryKey), Error> {
    let recovery = RecoveryKey::generate(random)?;
    let archive = Archive::create(&archive_folder(disk), &recovery, random)?;
    Ok((archive.key().clone(), recovery))
}

/// Tempo che manca alla prossima copia su questo disco, zero se va fatta ora. `None` se il disco non contiene
/// l'archivio di questa chiave. Non modifica nulla.
///
/// Conta anche una copia a cui manca qualche file: ripeterla subito non lo renderebbe leggibile. Un orologio tornato indietro non rinvia le copie.
pub fn time_left(disk: &Path, key: &Key, now: u64) -> Result<Option<Duration>, Error> {
    let root = archive_folder(disk);
    if !root.join(HEADER).try_exists()? {
        return Ok(None);
    }
    let archive = match Archive::open_with(&root, key) {
        Ok(archive) => archive,
        // È l'archivio di un altro utente o di un altro computer.
        Err(Error::Key) => return Ok(None),
        Err(error) => return Err(error),
    };
    let copies = archive.copies()?;
    let contents = copies.iter().filter_map(|copy| copy.content);
    let ages = contents.filter_map(|content| now.checked_sub(content.time));
    let left = ages.min().map_or(Duration::ZERO, |age| {
        INTERVAL.saturating_sub(Duration::from_secs(age))
    });
    Ok(Some(left))
}

/// Copia la cartella personale ed elimina le copie scadute. Prima si copia, poi si elimina: se manca lo spazio, le
/// copie precedenti restano.
pub fn back_up(
    disk: &Path,
    home: &Path,
    key: &Key,
    now: u64,
    random: Random<'_>,
) -> Result<Done, Error> {
    let mut archive = Archive::open_with(&archive_folder(disk), key)?;
    let source = Source {
        name: HOME,
        path: home,
    };
    let report = archive.back_up(&[source], now, random)?;
    let expired = archive.expired(now)?;
    for copy in &expired {
        archive.remove(*copy)?;
    }
    if !expired.is_empty() {
        archive.clean()?;
    }
    Ok(Done {
        totals: report.totals,
        added: report.added,
        expired: expired.len(),
    })
}

#[cfg(test)]
mod tests;
