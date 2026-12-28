//! Installazione di ciò che si scarica.

use std::io::{ErrorKind, Read};
use std::time::Duration;

use nova_system_image::Announcement;
use nova_update_client::{Error as ServiceError, Installer, Request, Updates};

use crate::{Error, Source};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Byte letti alla volta.
const CHUNK: usize = 256 << 10;

#[derive(Debug)]
pub enum InstallError {
    Download(Error),
    /// `progress` ha chiesto di smettere.
    Cancelled,
    /// Il servizio degli aggiornamenti ha rifiutato l'immagine o non risponde.
    Service(ServiceError),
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

/// Scarica e installa una versione, che si prova dal riavvio successivo. `administrator` è il canale da cui viene
/// `installer`. `progress` riceve i byte arrivati; se restituisce `false` si interrompe.
pub fn install(
    source: &Source,
    announcement: &Announcement,
    administrator: &Updates,
    installer: &Installer<'_>,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<(), InstallError> {
    let mut download = source.download(announcement)?;
    installer.begin(&download.head, TIMEOUT)?;
    let mut done = download.head.len() as u64;
    let mut buffer = vec![0; CHUNK];
    loop {
        if !progress(done) {
            administrator.perform(&Request::Cancel, TIMEOUT)?;
            return Err(InstallError::Cancelled);
        }
        let count = match download.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            // La connessione si è interrotta: si riprova da qui.
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => {
                administrator.perform(&Request::Cancel, TIMEOUT)?;
                return Err(Error::from(error).into());
            }
        };
        installer.send(&buffer[..count], TIMEOUT)?;
        done += count as u64;
    }
    Ok(administrator.perform(&Request::Commit, TIMEOUT)?)
}
