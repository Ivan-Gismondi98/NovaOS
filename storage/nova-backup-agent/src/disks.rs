//! Accesso ai dischi esterni di NOVA OS e alla chiave dell'archivio.

use std::error::Error;
use std::fmt;
use std::io;
use std::mem::ManuallyDrop;
use std::os::nova::{CommandExt, attach_folder, detach_folder};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use nova_backup::{Archive, Key, RecoveryKey};
use nova_backup_control::{Failure, RESTORED};
use nova_external_disks::{ExternalDisks, Id, State, Volume};
use nova_partition::LINUX_DATA;
use nova_permissions::{Application, Profile};
use nova_rt::ipc::Channel;
use nova_secrets_client::{Refusal, Request, Secrets};
use nova_system_sounds_client::SystemSounds;
use zeroize::Zeroizing;

pub type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Dove il programma vede il disco che sta usando.
const DISK: &str = "/esterno";
/// Nome della chiave tra i segreti delle copie.
const KEY: &str = "chiave";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
/// Tempo concesso a un disco lento per rendere permanenti le modifiche.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// Il programma sul disco.
const PROGRAM: &str = "/programmi/copie";
const HOME: &str = "/dati";
/// Dove il programma vede la cartella di ciò che ripristina.
pub const RESTORE: &str = "/ripristino";
/// Basta per l'elenco di molte migliaia di file.
const MEMORY: u64 = 64 << 20;

/// Segreti delle copie, separati da quelli delle applicazioni. `secrets` è il canale di una sessione.
pub fn secrets(secrets: &Secrets) -> Result<Secrets> {
    let application = Application {
        name: "copie",
        profile: Profile::System,
    };
    let shared = secrets.share(&Request::ShareApplication(application), TIMEOUT);
    shared.map_err(|error| SecretsError(error).into())
}

/// Comando con cui una sessione avvia le copie automatiche. Il programma legge la cartella personale, senza poterla
/// modificare, e può solo segnalare suoni. Si ferma con la sessione.
///
/// Con `control`, da cui arrivano le richieste delle Impostazioni, può anche ripristinare in una cartella a parte.
pub fn command(
    disks: &ExternalDisks,
    session: &Secrets,
    sounds: Option<&SystemSounds>,
    control: Option<Channel>,
) -> Result<Command> {
    let disks = disks.share().map_err(unavailable)?;
    let secrets = secrets(session)?;
    let mut command = Command::new(PROGRAM);
    command
        .env_clear()
        .stdin(Stdio::null())
        .folder(HOME, HOME, false)
        .max_memory(MEMORY)
        .in_background();
    if let Some(control) = control {
        // L'utente non la vede, e non può contenere altro.
        let restored = Path::new(HOME).join(RESTORED);
        std::fs::create_dir_all(&restored)?;
        command.folder(RESTORE, restored, true);
        command.service(
            nova_backup_control::SERVICE,
            ManuallyDrop::new(control).0.raw(),
        );
    }
    for (name, channel) in [
        (nova_external_disks::SERVICE, disks.0),
        (nova_secrets_client::SERVICE, secrets.0),
    ] {
        // Il canale passa al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    // Senza suoni le copie funzionano lo stesso.
    if let Some(Ok(sounds)) = sounds.map(|sounds| sounds.share_service(TIMEOUT)) {
        command.service(
            nova_system_sounds_client::SERVICE,
            ManuallyDrop::new(sounds.0).0.raw(),
        );
    }
    Ok(command)
}

/// Numeri casuali del sistema.
pub fn random(target: &mut [u8]) -> io::Result<()> {
    nova_rt::random(target).map_err(|error| io::Error::other(format!("{error:?}")))
}

/// Secondi dal 1970.
pub fn now() -> Result<u64> {
    Ok(SystemTime::UNIX_EPOCH.elapsed()?.as_secs())
}

/// Volumi dei dischi collegati su cui si possono fare copie.
pub fn volumes(disks: &ExternalDisks) -> Result<Vec<Volume>> {
    Ok(all_volumes(disks)?.0)
}

/// Come [`volumes`], con il numero degli altri.
pub fn all_volumes(disks: &ExternalDisks) -> Result<(Vec<Volume>, usize)> {
    let mut unsuitable = 0;
    let mut volumes = Vec::new();
    for index in 0.. {
        let Some(volume) = disks.volume(index).map_err(unavailable)? else {
            break;
        };
        if volume.kind == LINUX_DATA.0 {
            volumes.push(volume);
        } else {
            unsuitable += 1;
        }
    }
    Ok((volumes, unsuitable))
}

/// Usa un volume, poi lo chiude: da allora si può togliere. Se qualcuno lo usa già in sola lettura non si può
/// modificare, e con `can_change` è un errore.
pub fn with_volume<T>(
    disks: &ExternalDisks,
    id: &Id,
    can_change: bool,
    action: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let is_shared = is_open(disks, id)?;
    let folder = if can_change {
        disks.open_to_change(id)
    } else {
        disks.open(id)
    };
    let result = attach(folder.map_err(unavailable)?).and_then(|()| {
        let result = action(Path::new(DISK));
        detach_folder(DISK)?;
        result
    });
    // Un volume che altri stavano leggendo resta aperto.
    if can_change || !is_shared {
        close(disks, id)?;
    }
    result
}

fn attach(folder: Channel) -> Result {
    // Il canale passa alla libreria.
    let folder = ManuallyDrop::new(folder);
    Ok(attach_folder(DISK, folder.0.raw())?)
}

fn is_open(disks: &ExternalDisks, id: &Id) -> Result<bool> {
    let volumes = volumes(disks)?;
    let volume = volumes.iter().find(|volume| volume.id == *id);
    Ok(volume.is_some_and(|volume| matches!(volume.state, State::Active | State::Closing)))
}

fn close(disks: &ExternalDisks, id: &Id) -> Result {
    if !is_open(disks, id)? {
        // Il disco non c'è più, oppure il suo filesystem non si può usare.
        return Ok(());
    }
    disks.close(id).map_err(unavailable)?;
    let end = nova_rt::now() + CLOSE_TIMEOUT;
    while is_open(disks, id)? {
        if nova_rt::now() > end {
            return Err("il disco esterno non risponde".into());
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

fn unavailable(error: nova_external_disks::Error) -> DiskError {
    DiskError(error)
}

/// Chiave dell'archivio, se l'utente ha scelto un disco per le copie.
pub fn read_key(secrets: &Secrets) -> Result<Option<Key>> {
    let value = match secrets.get(KEY, TIMEOUT) {
        Ok(value) => value,
        Err(nova_secrets_client::Error::Refused(Refusal::NotFound)) => return Ok(None),
        Err(error) => return Err(SecretsError(error).into()),
    };
    let key = value.as_slice().try_into().map_err(|_| "chiave errata")?;
    Ok(Some(Zeroizing::new(key)))
}

/// Usa le copie che un disco contiene già, per esempio di un computer precedente.
pub fn adopt(
    disks: &ExternalDisks,
    id: &Id,
    recovery: &RecoveryKey,
    secrets: &Secrets,
) -> Result<()> {
    let key = with_volume(disks, id, false, |disk| {
        let archive = Archive::open(&crate::archive_folder(disk), recovery)?;
        Ok(archive.key().clone())
    })?;
    store_key(secrets, &key)
}

fn store_key(secrets: &Secrets, key: &Key) -> Result<()> {
    let request = Request::Put {
        name: KEY,
        value: key.as_slice(),
    };
    let stored = secrets.perform(&request, TIMEOUT);
    stored.map_err(|error| SecretsError(error).into())
}

/// Perché un'operazione non è riuscita, per l'utente.
#[must_use]
pub fn failure(error: &(dyn Error + 'static)) -> Failure {
    if let Some(error) = error.downcast_ref() {
        return crate::control::failure(error);
    }
    if error.is::<SecretsError>() {
        return Failure::Secrets;
    }
    match error.downcast_ref() {
        Some(DiskError(nova_external_disks::Error::Refused(
            nova_external_disks::Refusal::Busy,
        ))) => Failure::Busy,
        _ => Failure::Disk,
    }
}

#[derive(Debug)]
struct SecretsError(nova_secrets_client::Error);

impl fmt::Display for SecretsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "segreti: {:?}", self.0)
    }
}

impl Error for SecretsError {}

#[derive(Debug)]
struct DiskError(nova_external_disks::Error);

impl fmt::Display for DiskError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "dischi esterni: {:?}", self.0)
    }
}

impl Error for DiskError {}

/// Sceglie un disco per le copie: crea l'archivio e ne conserva la chiave tra i segreti. Quella di recupero va mostrata
/// all'utente, che non potrà vederla di nuovo.
pub fn choose(disks: &ExternalDisks, id: &Id, secrets: &Secrets) -> Result<RecoveryKey> {
    let (key, recovery) = with_volume(disks, id, true, |disk| {
        Ok(crate::create(disk, &mut random)?)
    })?;
    store_key(secrets, &key)?;
    Ok(recovery)
}
