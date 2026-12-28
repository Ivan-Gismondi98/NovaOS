//! Dischi esterni per RustyDisks: le stesse immagini della macchina virtuale, che qui un altro esemplare del vero servizio
//! esamina e ripara. Così ciò che si vede non va scritto due volte.

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nova_disk_repair::protocol::{Destination, Failure, Reply, Request, Target};
use nova_disk_repair::{Places, Service};
use nova_vfs::{Disk, DiskError};
use rusty_disks::{Disks, Volume};

use crate::Outcome;

/// Li conosce anche `tools/nova-dev/src/repairs.rs`.
const NAMES: [&str; 3] = ["FOTO", "COPIE", "PICCOLO"];
/// Primo byte delle partizioni.
const FIRST: u64 = 1 << 20;
const SECTOR: u64 = 512;

fn path(folder: &Path, index: usize) -> PathBuf {
    folder.join(format!("esterno{index}.img"))
}

fn target(index: usize) -> Target {
    Target {
        id: [index as u8 + 1; 16],
        connection: 1,
    }
}

/// Copia le immagini della macchina virtuale, che da allora qui cambiano per conto loro.
pub(crate) fn copy(output: &Path) -> Outcome<PathBuf> {
    let folder = output.join("dischi");
    if !folder.exists() {
        let source = output.parent().ok_or("mancano i dischi")?;
        fs::create_dir_all(&folder)?;
        for index in 0..NAMES.len() {
            fs::copy(path(source, index), path(&folder, index))?;
        }
    }
    Ok(folder)
}

/// Dischi e servizio per la finestra.
pub(crate) struct Images {
    volumes: Vec<Volume>,
    service: Service,
}

impl Images {
    /// In `documents` finiscono i rapporti e ciò che si recupera.
    pub(crate) fn new(folder: PathBuf, documents: PathBuf) -> Outcome<Self> {
        let mut volumes = Vec::new();
        for (index, name) in NAMES.into_iter().enumerate() {
            volumes.push(Volume {
                name: name.into(),
                target: target(index),
                disk: index as u32,
                size: fs::metadata(path(&folder, index))?.len() - FIRST,
                is_supported: true,
            });
        }
        let service = Service::new(Folders { folder, documents })?;
        Ok(Self { volumes, service })
    }
}

impl Disks for Images {
    fn volumes(&mut self) -> Vec<Volume> {
        self.volumes.clone()
    }

    fn ask(&mut self, request: &Request) -> Option<Reply> {
        self.service.answer(request)
    }
}

struct Folders {
    folder: PathBuf,
    documents: PathBuf,
}

impl Places for Folders {
    type Disk = Partition;

    fn take(&mut self, wanted: &Target) -> Result<Partition, Failure> {
        let mut indices = 0..NAMES.len();
        let index = indices.find(|index| target(*index) == *wanted);
        let path = path(&self.folder, index.ok_or(Failure::Missing)?);
        let file = OpenOptions::new().read(true).write(true).open(path);
        file.map(Partition).map_err(|_| Failure::Missing)
    }

    fn release(&mut self) {}

    fn open(&mut self, destination: &Destination) -> Result<PathBuf, Failure> {
        match destination {
            Destination::Documents => Ok(self.documents.clone()),
            Destination::Volume(_) => Err(Failure::Destination),
        }
    }

    fn close(&mut self) -> Result<(), Failure> {
        Ok(())
    }

    fn reports(&self) -> PathBuf {
        self.documents.clone()
    }
}

struct Partition(File);

impl Disk for Partition {
    fn sectors(&self) -> u64 {
        let length = self.0.metadata().map_or(0, |data| data.len());
        length.saturating_sub(FIRST) / SECTOR
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn block(&self) -> u32 {
        SECTOR as u32
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let place = FIRST + sector * SECTOR;
        self.0.read_exact_at(target, place).map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let place = FIRST + sector * SECTOR;
        self.0.write_all_at(source, place).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.sync_data().map_err(|_| DiskError)
    }
}

/// Ciò che RustyFiles chiede di aprire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Disks,
    /// Percorso di un'immagine, che parte dai documenti.
    Picture(String),
}

/// RustyFiles vede gli stessi dischi, che in questa prova non apre, e chiede di aprire RustyDisks.
#[derive(Clone, Default)]
pub(crate) struct Opener(Rc<RefCell<Option<Asked>>>);

impl Opener {
    pub(crate) fn ask(&self, asked: Asked) {
        *self.0.borrow_mut() = Some(asked);
    }

    /// L'ultima richiesta di RustyFiles, una volta sola.
    pub(crate) fn take(&self) -> Option<Asked> {
        self.0.take()
    }
}

impl rusty_files::Disks for Opener {
    fn look(&mut self) -> Vec<rusty_files::Disk> {
        let disks = NAMES.map(|name| rusty_files::Disk {
            name: name.into(),
            path: Path::new("/dischi").join(name),
            is_writable: true,
            content: rusty_files::Content::Files,
        });
        disks.into()
    }

    fn open(&mut self, _disk: &rusty_files::Disk) -> Result<(), String> {
        Err("In questa prova non si apre.".into())
    }

    fn change(&mut self, _disk: &rusty_files::Disk) -> Result<(), String> {
        Ok(())
    }

    fn save(&mut self, _disk: &rusty_files::Disk) -> Result<(), String> {
        Ok(())
    }

    fn prepare(&mut self, _disk: &rusty_files::Disk) -> Result<(), String> {
        Ok(())
    }

    fn can_repair(&self) -> bool {
        true
    }

    fn repair(&mut self) -> Result<(), String> {
        self.ask(Asked::Disks);
        Ok(())
    }

    fn has_lost_changes(&mut self) -> bool {
        false
    }

    fn close(&mut self, _disk: &rusty_files::Disk) {}
}
