//! Copia una nuova versione del sistema mentre la finestra resta utilizzabile.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use nova_file_choice::Parts;
use nova_system_image::{PREFIX, declared_version, head_length};
use nova_update_client::{Error, Installer, Refusal, Request, Updates};

use crate::{Installation, UpdateError, UpdateFile};

/// Scrivere un blocco su un disco lento può richiedere tempo.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

impl From<Error> for UpdateError {
    fn from(error: Error) -> Self {
        match error {
            Error::Refused(Refusal::Denied) => Self::Expired,
            Error::Refused(refusal) => Self::Refused(refusal),
            Error::Call(_) | Error::Protocol => Self::Unavailable,
        }
    }
}

/// Ciò che il file dichiara, da controllare durante l'installazione.
pub(crate) fn describe(file: &Parts) -> Result<UpdateFile, UpdateError> {
    let mut prefix = [0; PREFIX];
    let count = file.read(0, &mut prefix).ok_or(UpdateError::Unreadable)?;
    if count < PREFIX || head_length(&prefix).is_err() {
        return Err(UpdateError::Format);
    }
    Ok(UpdateFile {
        name: file.name.clone(),
        length: file.length,
        version: declared_version(&prefix).map_err(|_| UpdateError::Format)?,
    })
}

#[derive(Default)]
struct Shared {
    copied: AtomicU64,
    must_stop: AtomicBool,
}

pub(crate) struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<Result<(), UpdateError>>>,
}

impl Worker {
    /// `administrator` è un canale di amministrazione.
    pub(crate) fn start(file: Parts, administrator: Updates) -> Result<Self, UpdateError> {
        let shared = Arc::new(Shared::default());
        let copy = shared.clone();
        let thread = Builder::new()
            .name("installazione".into())
            .spawn(move || install(&file, &administrator, &copy));
        Ok(Self {
            shared,
            thread: Some(thread.map_err(|_| UpdateError::Unavailable)?),
        })
    }

    pub(crate) fn stop(&self) {
        self.shared.must_stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn state(&mut self) -> Installation {
        if let Some(thread) = self.thread.take_if(|thread| thread.is_finished()) {
            return Installation::Ended(thread.join().unwrap_or(Err(UpdateError::Unavailable)));
        }
        Installation::Running(self.shared.copied.load(Ordering::Relaxed))
    }
}

/// Il servizio ripete ogni controllo: un file che cambia nel frattempo viene rifiutato. Se qualcosa va storto la chiusura
/// del canale annulla l'installazione.
fn install(file: &Parts, administrator: &Updates, shared: &Shared) -> Result<(), UpdateError> {
    let mut block = vec![0; Installer::CHUNK];
    let read = |offset, block: &mut [u8]| file.read(offset, block).ok_or(UpdateError::Unreadable);
    let count = read(0, &mut block)?;
    let prefix = block[..count].first_chunk().ok_or(UpdateError::Format)?;
    let length = head_length(prefix).map_err(|_| UpdateError::Format)?;
    let head = block[..count].get(..length).ok_or(UpdateError::Format)?;
    let installer = administrator.installer(TIMEOUT)?;
    installer.begin(head, TIMEOUT)?;
    let mut offset = length as u64;
    loop {
        shared.copied.store(offset, Ordering::Relaxed);
        if shared.must_stop.load(Ordering::Relaxed) {
            administrator.perform(&Request::Cancel, TIMEOUT)?;
            return Err(UpdateError::Stopped);
        }
        let count = read(offset, &mut block)?;
        if count == 0 {
            break;
        }
        installer.send(&block[..count], TIMEOUT)?;
        offset += count as u64;
    }
    Ok(administrator.perform(&Request::Commit, TIMEOUT)?)
}
