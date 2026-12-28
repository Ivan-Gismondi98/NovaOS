//! Copie di sicurezza automatiche: quando farne una e quali eliminare. Le regole si provano anche su Linux.

#![forbid(unsafe_code)]

pub mod control;
#[cfg(target_os = "nova")]
pub mod disks;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nova_backup::{
    Archive, CopyId, Error, Existing, HEADER, Key, Kind, Random, RecoveryKey, Restored, Source,
    Totals,
};
use nova_backup_control::{Content, Item, ItemKind, PARTIAL, Saved, free_name};

use control::Listing;

/// Cartella dell'archivio, nella radice del disco esterno.
pub const FOLDER: &str = "Copie NOVA OS";
/// Tempo tra una copia e la successiva.
pub const INTERVAL: Duration = Duration::from_hours(24);
/// Nome della cartella personale nelle copie.
pub const HOME: &str = "dati";
/// La parte della cartella personale che l'utente vede: il resto sono i dati delle applicazioni.
const DOCUMENTS: &str = "documenti";

/// Archivio cifrato delle password, tra i dati delle applicazioni, e nome che riceve quando si ripristina: `RustyVault` lo
/// apre con la password principale di allora.
const PASSWORDS: [&str; 2] = [
    "applicazioni/standard/rustyvault/password.vault",
    "Password dalla copia.vault",
];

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

/// Che cosa contiene un disco, e le copie se si aprono con la chiave dell'utente. Non modifica nulla.
pub fn look(disk: &Path, key: Option<&Key>) -> Result<(Content, Vec<Saved>), Error> {
    let root = archive_folder(disk);
    if !root.join(HEADER).try_exists()? {
        return Ok((Content::Nothing, Vec::new()));
    }
    let Some(key) = key else {
        return Ok((Content::Other, Vec::new()));
    };
    let archive = match Archive::open_with(&root, key) {
        Ok(archive) => archive,
        // È l'archivio di un altro utente o di un altro computer.
        Err(Error::Key) => return Ok((Content::Other, Vec::new())),
        Err(error) => return Err(error),
    };
    // Una copia illeggibile non si può ripristinare.
    let copies = archive.copies()?.into_iter().filter_map(|copy| {
        let content = copy.content?;
        Some(Saved {
            id: copy.id.bytes(),
            time: content.time,
            files: content.files,
            bytes: content.bytes,
            skipped: content.skipped,
        })
    });
    Ok((Content::Own, copies.collect()))
}

/// Tempo che manca alla prossima copia su un disco che ne contiene già, zero se va fatta ora.
///
/// Conta anche una copia a cui manca qualche file: ripeterla subito non lo renderebbe leggibile. Un orologio tornato
/// indietro non rinvia le copie.
#[must_use]
pub fn time_left(copies: &[Saved], now: u64) -> Duration {
    let ages = copies.iter().filter_map(|copy| now.checked_sub(copy.time));
    ages.min().map_or(Duration::ZERO, |age| {
        INTERVAL.saturating_sub(Duration::from_secs(age))
    })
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

/// I documenti di una copia. Come in RustyFiles, ciò che ha un nome che inizia con un punto non si mostra.
pub fn list(disk: &Path, key: &Key, copy: CopyId) -> Result<Listing, Error> {
    let archive = Archive::open_with(&archive_folder(disk), key)?;
    let documents = format!("{HOME}/{DOCUMENTS}/");
    // I documenti ci sono sempre, anche vuoti.
    let mut listing = Listing::from([(String::new(), Vec::new())]);
    for entry in archive.entries(copy)? {
        let Some(path) = entry.path.strip_prefix(&documents) else {
            continue;
        };
        if path.split('/').any(|name| name.starts_with('.')) {
            continue;
        }
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let kind = match entry.kind {
            Kind::Folder => {
                listing.entry(path.into()).or_default();
                ItemKind::Folder
            }
            Kind::File { length } => ItemKind::File { bytes: length },
        };
        listing.entry(folder.into()).or_default().push(Item {
            name: name.into(),
            kind,
        });
    }
    for items in listing.values_mut() {
        items.sort_by_cached_key(|item| {
            let is_file = item.kind != ItemKind::Folder;
            (is_file, item.name.to_lowercase(), item.name.clone())
        });
    }
    Ok(listing)
}

/// Ripristina i documenti di una copia in `target`, in una cartella nuova che compare solo quando è completa. Accanto ai
/// documenti mette l'archivio delle password, se c'era.
pub fn restore(
    disk: &Path,
    key: &Key,
    copy: CopyId,
    target: &Path,
    folder: &str,
) -> Result<Restored, Error> {
    let documents = format!("{HOME}/{DOCUMENTS}");
    let [source, name] = PASSWORDS;
    let passwords = format!("{HOME}/{source}");
    let paths = [&*documents, &passwords];
    restore_with(disk, key, copy, target, &paths, |partial| {
        let passwords = partial.join(&passwords);
        let documents = partial.join(&documents);
        if passwords.try_exists()? {
            fs::rename(passwords, free_name(&documents, name)?)?;
        }
        fs::rename(documents, free_name(target, folder)?)
    })
}

/// Come [`restore`], ma nella cartella nuova c'è soltanto il file o la cartella in `path`, che parte dai documenti.
pub fn restore_item(
    disk: &Path,
    key: &Key,
    copy: CopyId,
    target: &Path,
    folder: &str,
    path: &str,
) -> Result<Restored, Error> {
    let source = format!("{HOME}/{DOCUMENTS}/{path}");
    let restored = restore_with(disk, key, copy, target, &[&source], |partial| {
        let restored = partial.join(&source);
        // Un file che la copia non contiene più per intero.
        if !restored.try_exists()? {
            return Ok(());
        }
        let new = partial.join("nuova");
        fs::create_dir(&new)?;
        let name = restored.file_name().unwrap_or_default();
        fs::rename(&restored, new.join(name))?;
        fs::rename(new, free_name(target, folder)?)
    })?;
    if restored.files == 0 && !restored.damaged.is_empty() {
        return Err(Error::Damaged);
    }
    Ok(restored)
}

/// Ripristina `paths` in una cartella provvisoria, che `finish` porta al suo posto. Il primo deve esserci.
fn restore_with(
    disk: &Path,
    key: &Key,
    copy: CopyId,
    target: &Path,
    paths: &[&str],
    finish: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<Restored, Error> {
    let archive = Archive::open_with(&archive_folder(disk), key)?;
    let partial = target.join(PARTIAL);
    // Di un ripristino interrotto.
    if fs::exists(&partial)? {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir(&partial)?;
    let mut result = Ok(Restored::default());
    for (number, path) in paths.iter().enumerate() {
        result = result.and_then(|mut all| {
            match archive.restore(copy, Some(path), &partial, Existing::Keep) {
                Ok(restored) => {
                    all.files += restored.files;
                    all.bytes += restored.bytes;
                    all.kept.extend(restored.kept);
                    all.damaged.extend(restored.damaged);
                }
                Err(Error::NotFound) if number > 0 => {}
                Err(error) => return Err(error),
            }
            Ok(all)
        });
    }
    let restored = result.and_then(|restored| {
        finish(&partial)?;
        Ok(restored)
    });
    // Se non è riuscito, lo spazio serve ad altro.
    let removed = fs::remove_dir_all(&partial);
    let restored = restored?;
    removed?;
    Ok(restored)
}

#[cfg(test)]
mod tests;
