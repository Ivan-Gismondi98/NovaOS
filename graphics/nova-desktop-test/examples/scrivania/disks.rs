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
/// Il secondo volume si può allungare: lunghezza all'inizio e massima.
const ROOMY: usize = 1;
const SHORT: u64 = 48 << 20;
const LONGEST: u64 = 126 << 20;
/// File con la lunghezza che ha preso, assente finché non cambia. Vale anche per chi entra dopo.
const LENGTH: &str = "lunghezza.txt";

fn path(folder: &Path, index: usize) -> PathBuf {
    folder.join(format!("esterno{index}.img"))
}

fn length(folder: &Path, index: usize) -> Outcome<u64> {
    if index != ROOMY {
        return Ok(fs::metadata(path(folder, index))?.len() - FIRST);
    }
    let changed = fs::read_to_string(folder.join(LENGTH));
    changed.map_or(Ok(SHORT), |text| Ok(text.parse()?))
}

fn volume(folder: &Path, index: usize) -> Outcome<Volume> {
    let size = length(folder, index)?;
    let is_longer = index == ROOMY && size != SHORT;
    Ok(Volume {
        name: NAMES[index].into(),
        target: Target {
            id: [index as u8 + 1; 16],
            // Allungandolo si ricollega.
            connection: 1 + u32::from(is_longer),
        },
        disk: index as u32,
        size,
        is_supported: true,
    })
}

fn volumes(folder: &Path) -> Outcome<Vec<Volume>> {
    (0..NAMES.len())
        .map(|index| volume(folder, index))
        .collect()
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
    folder: PathBuf,
    service: Service,
}

impl Images {
    /// In `documents` finiscono i rapporti e ciò che si recupera.
    pub(crate) fn new(folder: PathBuf, documents: PathBuf) -> Outcome<Self> {
        let service = Service::new(Folders {
            folder: folder.clone(),
            documents,
        })?;
        Ok(Self { folder, service })
    }
}

impl Disks for Images {
    fn volumes(&mut self) -> Vec<Volume> {
        volumes(&self.folder).unwrap_or_default()
    }

    fn room(&mut self, target: &Target) -> Option<u64> {
        // Gli altri dischi hanno una tabella di un formato più vecchio, che non lo permette.
        (target.id[0] as usize == ROOMY + 1).then_some(LONGEST)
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
        let volumes = volumes(&self.folder).map_err(|_| Failure::Missing)?;
        let index = volumes.iter().position(|volume| volume.target == *wanted);
        let index = index.ok_or(Failure::Missing)?;
        let path = path(&self.folder, index);
        let file = OpenOptions::new().read(true).write(true).open(path);
        Ok(Partition {
            file: file.map_err(|_| Failure::Missing)?,
            length: volumes[index].size,
        })
    }

    fn extend(&mut self, disk: Partition, sectors: u64) -> Result<Partition, Failure> {
        let length = sectors * SECTOR;
        if length > LONGEST {
            return Err(Failure::Request);
        }
        fs::write(self.folder.join(LENGTH), length.to_string()).map_err(|_| Failure::Disk)?;
        Ok(Partition { length, ..disk })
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

struct Partition {
    file: File,
    length: u64,
}

impl Disk for Partition {
    fn sectors(&self) -> u64 {
        self.length / SECTOR
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn block(&self) -> u32 {
        SECTOR as u32
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let place = FIRST + sector * SECTOR;
        self.file
            .read_exact_at(target, place)
            .map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let place = FIRST + sector * SECTOR;
        self.file.write_all_at(source, place).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.file.sync_data().map_err(|_| DiskError)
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
