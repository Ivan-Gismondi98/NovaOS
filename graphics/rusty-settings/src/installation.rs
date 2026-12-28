//! Copia una nuova versione del sistema, o un'applicazione, mentre la finestra resta utilizzabile.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use nova_file_choice::Parts;
use nova_package::{MAX_HEAD, Package};
use nova_package_client as packages;
use nova_system_image::{PREFIX, declared_version, head_length};
use nova_update_client::{Error, Installer, Refusal, Request, Updates};

use crate::updates::InstallError;
use crate::{Installation, PackageError, PackageFile, UpdateError, UpdateFile};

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

impl From<packages::Error> for PackageError {
    fn from(error: packages::Error) -> Self {
        match error {
            packages::Error::Refused(packages::Refusal::Denied) => Self::Expired,
            packages::Error::Refused(refusal) => Self::Refused(refusal),
            packages::Error::Call(_) | packages::Error::Protocol => Self::Unavailable,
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

/// Un'applicazione da installare. L'intestazione è quella mostrata all'utente, anche se il file cambia.
pub(crate) struct PackageSource {
    file: Parts,
    head: Vec<u8>,
    key: nova_package::PublicKey,
}

/// Legge e controlla l'intestazione del file.
pub(crate) fn open_package(file: Parts) -> Result<(PackageSource, PackageFile), PackageError> {
    let mut prefix = [0; nova_package::PREFIX];
    let count = file.read(0, &mut prefix).ok_or(PackageError::Unreadable)?;
    let length = nova_package::head_length(&prefix).ok();
    let length = length.filter(|length| count == prefix.len() && *length <= MAX_HEAD);
    let mut head = vec![0; length.ok_or(PackageError::Format)?];
    let mut offset = 0;
    while offset < head.len() {
        let count = file.read(offset as u64, &mut head[offset..]);
        match count.ok_or(PackageError::Unreadable)? {
            0 => return Err(PackageError::Format),
            count => offset += count,
        }
    }
    let package = Package::parse(&head).map_err(|_| PackageError::Format)?;
    if file.length != head.len() as u64 + package.content_length() {
        return Err(PackageError::Format);
    }
    let described = PackageFile {
        name: file.name.clone(),
        length: file.length,
        key: package.key,
        manifest: package.manifest,
    };
    let key = package.key;
    Ok((PackageSource { file, head, key }, described))
}

#[derive(Default)]
struct Shared {
    copied: AtomicU64,
    must_stop: AtomicBool,
}

pub(crate) struct Worker<R> {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<Result<(), InstallError<R>>>>,
}

impl Worker<Refusal> {
    /// `administrator` è un canale di amministrazione.
    pub(crate) fn update(file: Parts, administrator: Updates) -> Result<Self, UpdateError> {
        Self::start(move |shared| install(&file, &administrator, shared))
    }
}

impl Worker<packages::Refusal> {
    /// `administrator` è un canale di amministrazione.
    pub(crate) fn package(
        source: PackageSource,
        administrator: packages::Packages,
    ) -> Result<Self, PackageError> {
        Self::start(move |shared| install_package(&source, &administrator, shared))
    }
}

impl<R: Send + 'static> Worker<R> {
    fn start(
        install: impl FnOnce(&Shared) -> Result<(), InstallError<R>> + Send + 'static,
    ) -> Result<Self, InstallError<R>> {
        let shared = Arc::new(Shared::default());
        let copy = shared.clone();
        let thread = Builder::new()
            .name("installazione".into())
            .spawn(move || install(&copy));
        Ok(Self {
            shared,
            thread: Some(thread.map_err(|_| InstallError::Unavailable)?),
        })
    }

    pub(crate) fn stop(&self) {
        self.shared.must_stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn state(&mut self) -> Installation<InstallError<R>> {
        if let Some(thread) = self.thread.take_if(|thread| thread.is_finished()) {
            return Installation::Ended(thread.join().unwrap_or(Err(InstallError::Unavailable)));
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

/// Come [`install`]: anche il servizio dei pacchetti ripete ogni controllo.
fn install_package(
    source: &PackageSource,
    administrator: &packages::Packages,
    shared: &Shared,
) -> Result<(), PackageError> {
    let installer = administrator.installer(TIMEOUT)?;
    installer.begin(&source.head, TIMEOUT)?;
    let mut block = vec![0; Installer::CHUNK.min(packages::Installer::CHUNK)];
    let mut offset = source.head.len() as u64;
    loop {
        shared.copied.store(offset, Ordering::Relaxed);
        if shared.must_stop.load(Ordering::Relaxed) {
            administrator.perform(&packages::Request::Cancel, TIMEOUT)?;
            return Err(PackageError::Stopped);
        }
        let count = source.file.read(offset, &mut block);
        let count = count.ok_or(PackageError::Unreadable)?;
        if count == 0 {
            break;
        }
        installer.send(&block[..count], TIMEOUT)?;
        offset += count as u64;
    }
    Ok(administrator.perform(&packages::Request::Commit(source.key), TIMEOUT)?)
}
