//! Ciò che il programma ha ricevuto da chi lo ha avviato.

use nova_program::files;
use nova_program::startup::{self, Kind, MAX_LENGTH};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::pipe::{Reader, Writer};

use crate::collections::BTreeMap;
use crate::ffi::OsString;
use crate::path::{Path, PathBuf};
use crate::sync::{Arc, Mutex, OnceLock, RwLock};
use crate::sys::fs::normalize;

/// Memoria per i trasferimenti con il servizio dei file, una per ogni cartella concessa.
const TRANSFER_LENGTH: usize = 64 * 1024;

/// Cartella concessa, con il percorso in cui il programma la vede.
pub(crate) struct Folder {
    pub(crate) path: PathBuf,
    pub(crate) files: Mutex<files::Folder>,
}

#[derive(Default)]
pub(crate) struct Environment {
    pub(crate) arguments: Vec<OsString>,
    pub(crate) variables: RwLock<BTreeMap<OsString, OsString>>,
    /// Anche quelle che il programma ha aggiunto da sé.
    pub(crate) folders: RwLock<Vec<Arc<Folder>>>,
    pub(crate) directory: RwLock<PathBuf>,
    pub(crate) input: Option<Reader>,
    pub(crate) output: Option<Writer>,
    pub(crate) error: Option<Writer>,
    /// Numeri degli handle dei servizi concessi, finché il programma non li chiede.
    pub(crate) services: Mutex<BTreeMap<OsString, u64>>,
}

static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();

pub(crate) fn environment() -> &'static Environment {
    ENVIRONMENT.get_or_init(Environment::empty)
}

/// Legge i dati di avvio. Un programma avviato senza ha un ambiente vuoto, e un servizio ha solo il canale del suo gestore.
#[cfg_attr(test, allow(dead_code))]
pub(super) fn init(kind: u64, channel: u64) {
    let environment = match Handle::from_raw(channel) {
        Some(handle) if kind == startup::SERVICE => {
            let mut environment = Environment::empty();
            environment.add(Kind::Service, startup::MANAGER.into(), Some(handle));
            environment
        }
        Some(handle) => Environment::receive(&Channel(handle)),
        None => Environment::empty(),
    };
    let _ = ENVIRONMENT.set(environment);
}

/// Cartella raggiunta tramite un canale con il protocollo dei file.
pub(crate) fn open_folder(handle: Handle) -> Result<files::Folder, files::Error> {
    files::Folder::new(Channel(handle), TRANSFER_LENGTH)
}

impl Environment {
    fn empty() -> Self {
        Self { directory: RwLock::new(PathBuf::from("/")), ..Self::default() }
    }

    fn receive(channel: &Channel) -> Self {
        let mut environment = Self::empty();
        let mut buffer = [0; MAX_LENGTH];
        let mut data = Vec::new();
        while let Some((kind, length, handle)) = startup::receive(channel, &mut buffer) {
            data.extend_from_slice(&buffer[..length]);
            match kind {
                Kind::Part => continue,
                Kind::End => break,
                _ => environment.add(kind, crate::mem::take(&mut data), handle),
            }
        }
        environment
    }

    /// Un dato non valido viene ignorato: il programma non lo troverà.
    fn add(&mut self, kind: Kind, data: Vec<u8>, handle: Option<Handle>) {
        // SAFETY: su questo sistema `OsString` contiene byte qualsiasi.
        let text = |data| unsafe { OsString::from_encoded_bytes_unchecked(data) };
        match (kind, handle) {
            (Kind::Argument, _) => self.arguments.push(text(data)),
            (Kind::Variable, _) => {
                // Il nome non è mai vuoto, ma può iniziare con `=`.
                let split = data.iter().skip(1).position(|byte| *byte == b'=');
                if let Some(split) = split {
                    let value = data[split + 2..].to_vec();
                    let name = data[..split + 1].to_vec();
                    self.variables.get_mut().unwrap().insert(text(name), text(value));
                }
            }
            (Kind::Folder, Some(handle)) => {
                let path = normalize(Path::new("/"), Path::new(&text(data)));
                if let Ok(files) = open_folder(handle) {
                    self.folders.get_mut().unwrap().push(Arc::new(Folder { path, files: Mutex::new(files) }));
                }
            }
            (Kind::Service, Some(handle)) => {
                // L'handle passa a chi lo chiederà.
                let handle = crate::mem::ManuallyDrop::new(handle);
                self.services.get_mut().unwrap().insert(text(data), handle.raw());
            }
            (Kind::Directory, _) => {
                let path = normalize(Path::new("/"), Path::new(&text(data)));
                *self.directory.get_mut().unwrap() = path;
            }
            (Kind::Input, Some(handle)) => self.input = Some(Reader(handle)),
            (Kind::Output, Some(handle)) => self.output = Some(Writer(handle)),
            (Kind::Error, Some(handle)) => self.error = Some(Writer(handle)),
            _ => {}
        }
    }
}
