//! Dischi esterni per RustyDisks: le stesse immagini della macchina virtuale, che qui un altro esemplare del vero servizio
//! esamina e ripara. Così ciò che si vede non va scritto due volte.

use std::cell::{Cell, RefCell};
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nova_disk_repair::protocol::{Destination, Failure, Reply, Request, Target};
use nova_disk_repair::{Places, Service};
use nova_vfs::DiskError;
use rusty_disks::{Area, Contents, Disk, DiskState, Disks, Drive, Format, Label, Volume};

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
/// File con la lunghezza e il nome del volume creato dopo, sullo stesso disco. Per RustyDisks non è riparabile.
const SECOND: &str = "secondo.txt";
const SECOND_ID: [u8; 16] = [9; 16];
/// Il disco intero, che finisce con la seconda copia della tabella.
const WHOLE: u64 = 128 << 20;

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
    let mut volumes: Vec<_> = (0..NAMES.len())
        .map(|index| volume(folder, index))
        .collect::<Outcome<_>>()?;
    if let Some((size, name)) = second(folder) {
        // Per il gestore dei dischi è arrivato dopo gli altri.
        volumes.push(Volume {
            name,
            target: Target {
                id: SECOND_ID,
                connection: 1,
            },
            disk: ROOMY as u32,
            size,
            is_supported: false,
        });
    }
    Ok(volumes)
}

/// Lunghezza e nome, che manca se l'utente non ne ha scelto uno.
fn second(folder: &Path) -> Option<(u64, String)> {
    let text = fs::read_to_string(folder.join(SECOND)).ok()?;
    let (size, name) = text.split_once('\n')?;
    let size = size.parse().ok()?;
    let name = if name.is_empty() {
        format!("Disco da {}", nova_ui::size(size))
    } else {
        name.into()
    };
    Some((size, name))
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
    /// Ciò che anche RustyFiles deve vedere.
    opener: Opener,
}

impl Images {
    /// In `documents` finiscono i rapporti e ciò che si recupera.
    pub(crate) fn new(folder: PathBuf, documents: PathBuf, opener: Opener) -> Outcome<Self> {
        let service = Service::new(Folders {
            folder: folder.clone(),
            documents,
        })?;
        let images = Self {
            folder,
            service,
            opener,
        };
        images.tell();
        Ok(images)
    }
}

impl Images {
    fn tell(&self) {
        let second = second(&self.folder);
        let is_new = *self.opener.second.borrow() != second;
        self.opener.second.replace(second);
        self.opener.is_new.set(is_new);
    }
}

impl Disks for Images {
    fn drives(&mut self) -> Vec<Drive> {
        let drive = |index| -> Outcome<Drive> {
            let whole = fs::metadata(path(&self.folder, index))?.len();
            let is_roomy = index == ROOMY;
            let taken =
                length(&self.folder, index)? + second(&self.folder).map_or(0, |(size, _)| size);
            let area = Area {
                first: (FIRST + taken) / SECTOR,
                sectors: LONGEST.saturating_sub(taken) / SECTOR,
            };
            Ok(Drive {
                disk: Disk {
                    number: index as u32,
                    connection: 1,
                    sectors: if is_roomy { WHOLE } else { whole } / SECTOR,
                    state: DiskState::Readable,
                },
                free: is_roomy.then(|| vec![area]),
            })
        };
        let drives = (0..NAMES.len()).map(drive).collect::<Outcome<_>>();
        drives.unwrap_or_default()
    }

    /// È pronto subito, e ne basta uno.
    fn create(&mut self, _: &Disk, area: &Area, _: Format, label: &Label) -> Result<(), Failure> {
        let text = format!("{}\n{}", area.sectors * SECTOR, label.as_str());
        fs::write(self.folder.join(SECOND), text).map_err(|_| Failure::Disk)?;
        self.tell();
        Ok(())
    }

    fn delete(&mut self, target: &Target) -> Result<(), Failure> {
        if target.id != SECOND_ID {
            return Err(Failure::Unsupported);
        }
        fs::remove_file(self.folder.join(SECOND)).map_err(|_| Failure::Disk)?;
        self.tell();
        Ok(())
    }

    fn contents(&mut self, _: &Target) -> Contents {
        Contents::Files {
            names: Vec::new(),
            count: 0,
            has_backups: false,
        }
    }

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

impl nova_vfs::Disk for Partition {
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
pub(crate) struct Opener {
    asked: Rc<RefCell<Option<Asked>>>,
    /// Dimensione e nome del volume creato con RustyDisks.
    second: Rc<RefCell<Option<(u64, String)>>>,
    is_new: Rc<Cell<bool>>,
}

impl Opener {
    pub(crate) fn ask(&self, asked: Asked) {
        *self.asked.borrow_mut() = Some(asked);
    }

    /// L'ultima richiesta di RustyFiles, una volta sola.
    pub(crate) fn take(&self) -> Option<Asked> {
        self.asked.take()
    }

    /// Vero, una sola volta, se i dischi sono cambiati.
    pub(crate) fn has_new_disks(&self) -> bool {
        self.is_new.take()
    }
}

impl rusty_files::Disks for Opener {
    fn look(&mut self) -> Vec<rusty_files::Disk> {
        let mut names: Vec<String> = NAMES.map(Into::into).into();
        if let Some((_, name)) = &*self.second.borrow() {
            names.push(name.clone());
        }
        let disks = names.into_iter().map(|name| rusty_files::Disk {
            path: Path::new("/dischi").join(&name),
            name,
            is_writable: true,
            content: rusty_files::Content::Files,
        });
        disks.collect()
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

    fn prepare(&mut self, _disk: &rusty_files::Disk, _label: &Label) -> Result<(), String> {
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
