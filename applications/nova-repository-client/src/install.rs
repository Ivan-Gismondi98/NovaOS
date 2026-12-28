//! Installazione di ciò che si scarica.

use std::io::{ErrorKind, Read};
use std::time::Duration;

use nova_package_client::{Error as ServiceError, Installer, Packages, Request};
use nova_repository::{Entry, Installed};

use crate::{Address, Error, download};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Byte letti alla volta.
const CHUNK: usize = 256 << 10;

#[derive(Debug)]
pub enum InstallError {
    Download(Error),
    /// Il servizio dei pacchetti ha rifiutato il pacchetto o non risponde.
    Service(ServiceError),
    /// L'ha fermata `progress`.
    Stopped,
}

impl From<Error> for InstallError {
    fn from(error: Error) -> Self {
        Self::Download(error)
    }
}

impl From<ServiceError> for InstallError {
    fn from(error: ServiceError) -> Self {
        Self::Service(error)
    }
}

/// Applicazioni installate, nella forma che serve a scegliere che cosa scaricare.
pub fn installed(packages: &Packages) -> Result<Vec<Installed>, ServiceError> {
    let mut installed = Vec::new();
    for index in 0.. {
        let Some(application) = packages.get(index, TIMEOUT)? else {
            break;
        };
        installed.push(Installed {
            name: application.name,
            version: application.version,
            key: application.key,
        });
    }
    Ok(installed)
}

/// Scarica e installa un pacchetto. `administrator` è il canale da cui viene `installer`, e `progress` riceve
/// i byte arrivati e risponde falso per fermarsi. L'utente deve avere già accettato l'editore indicato in `entry`.
pub fn install(
    address: &Address,
    entry: &Entry,
    administrator: &Packages,
    installer: &Installer<'_>,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let mut download = download(address, entry)?;
    installer.begin(&download.head, TIMEOUT)?;
    let mut done = download.head.len() as u64;
    let mut buffer = vec![0; CHUNK];
    loop {
        if !progress(done) {
            administrator.perform(&Request::Cancel, TIMEOUT)?;
            return Err(InstallError::Stopped);
        }
        let count = match download.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            // La connessione si è interrotta: si riprova da qui.
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => {
                administrator.perform(&Request::Cancel, TIMEOUT)?;
                return Err(Error::Network(error).into());
            }
        };
        installer.send(&buffer[..count], TIMEOUT)?;
        done += count as u64;
    }
    Ok(administrator.perform(&Request::Commit(entry.key), TIMEOUT)?)
}
