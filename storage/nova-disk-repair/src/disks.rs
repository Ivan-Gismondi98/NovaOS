//! Dischi esterni e cartelle di NOVA OS.

use std::fs;
use std::mem::ManuallyDrop;
use std::os::nova::{attach_folder, detach_folder};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use nova_block_client::RemoteDisk;
use nova_external_disks::{Error, ExternalDisks, Id, Refusal, State, Volume};
use nova_rt::ipc::Channel;
use nova_vfs::{Disk, DiskError};

use crate::Places;
use crate::protocol::{Destination, Failure, Target};

/// Cartella personale in cui il servizio può scrivere.
pub(crate) const DOCUMENTS: &str = "/riparazioni";
/// Dove il programma vede il disco su cui copia.
const OUTSIDE: &str = "/esterno";
/// Tempo concesso a un disco lento per rendere permanenti le modifiche.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(60);
/// Tempo in cui il gestore si accorge che un volume non è più preso.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(50);

/// Volume preso dal gestore.
struct Taken {
    /// Disco che lo contiene.
    disk: u32,
    id: Id,
    /// Il gestore attende che si chiuda.
    _end: Channel,
}

pub struct System {
    disks: ExternalDisks,
    taken: Option<Taken>,
    /// Volume su cui si sta copiando.
    outside: Option<Id>,
}

impl System {
    #[must_use]
    pub fn new(disks: ExternalDisks) -> Self {
        Self {
            disks,
            taken: None,
            outside: None,
        }
    }

    fn find(&self, target: &Target) -> Result<Volume, Failure> {
        for index in 0.. {
            let Some(volume) = self.disks.volume(index).map_err(convert)? else {
                break;
            };
            if (volume.id, volume.connection) == (target.id, target.connection) {
                return Ok(volume);
            }
        }
        Err(Failure::Missing)
    }

    fn volume(&self, id: &Id) -> Result<Option<Volume>, Failure> {
        for index in 0.. {
            let Some(volume) = self.disks.volume(index).map_err(convert)? else {
                break;
            };
            if volume.id == *id {
                return Ok(Some(volume));
            }
        }
        Ok(None)
    }

    fn take_volume(&mut self, volume: &Volume) -> Result<Partition, Failure> {
        let repair = self.disks.repair(volume).map_err(convert)?;
        let disk = RemoteDisk::new(repair.partition).map_err(|_| Failure::Disk)?;
        self.taken = Some(Taken {
            disk: volume.disk,
            id: volume.id,
            _end: repair.end,
        });
        Ok(Partition(disk))
    }
}

fn convert(error: Error) -> Failure {
    match error {
        Error::Refused(Refusal::Missing) => Failure::Missing,
        Error::Refused(Refusal::Busy | Refusal::Limit) => Failure::Busy,
        Error::Refused(Refusal::Unsupported) => Failure::Unsupported,
        Error::Refused(Refusal::Request) => Failure::Request,
        Error::Refused(Refusal::Failed | Refusal::Table) | Error::Unavailable => Failure::Disk,
    }
}

impl Places for System {
    type Disk = Partition;

    fn take(&mut self, target: &Target) -> Result<Partition, Failure> {
        let volume = self.find(target)?;
        self.take_volume(&volume)
    }

    fn extend(&mut self, disk: Partition, sectors: u64) -> Result<Partition, Failure> {
        let id = self.taken.take().ok_or(Failure::Request)?.id;
        drop(disk);
        let end = nova_rt::now() + RELEASE_TIMEOUT;
        loop {
            let volume = self.volume(&id)?.ok_or(Failure::Missing)?;
            match self.disks.extend(&volume, sectors) {
                // Il gestore non ha ancora visto che il volume è libero.
                Err(Error::Refused(Refusal::Busy)) if nova_rt::now() < end => sleep(POLL),
                result => break result.map_err(convert)?,
            }
        }
        let volume = self.volume(&id)?.ok_or(Failure::Missing)?;
        self.take_volume(&volume)
    }

    fn release(&mut self) {
        self.taken = None;
    }

    fn open(&mut self, destination: &Destination) -> Result<PathBuf, Failure> {
        let Destination::Volume(target) = destination else {
            fs::create_dir_all(DOCUMENTS).map_err(|_| Failure::Destination)?;
            return Ok(DOCUMENTS.into());
        };
        let volume = self.find(target)?;
        let taken = self.taken.as_ref().ok_or(Failure::Request)?;
        if volume.disk == taken.disk {
            return Err(Failure::SameDisk);
        }
        let folder = self.disks.open_to_change(&volume.id);
        // Un disco che non si può modificare va distinto da quello da riparare.
        let folder = folder.map_err(|error| match convert(error) {
            Failure::Busy => Failure::Busy,
            _ => Failure::Destination,
        })?;
        self.outside = Some(volume.id);
        // Il canale passa alla libreria.
        let folder = ManuallyDrop::new(folder);
        if attach_folder(OUTSIDE, folder.0.raw()).is_err() {
            let _ = self.close();
            return Err(Failure::Destination);
        }
        Ok(OUTSIDE.into())
    }

    fn close(&mut self) -> Result<(), Failure> {
        let Some(id) = self.outside.take() else {
            return Ok(());
        };
        let _ = detach_folder(OUTSIDE);
        self.disks.close(&id).map_err(|_| Failure::Destination)?;
        let end = nova_rt::now() + CLOSE_TIMEOUT;
        loop {
            match self.volume(&id)?.map(|volume| volume.state) {
                Some(State::Active | State::Closing) if nova_rt::now() < end => sleep(POLL),
                Some(State::Idle) => return Ok(()),
                // Tolto, bloccato, oppure alcune modifiche non sono permanenti.
                _ => return Err(Failure::Destination),
            }
        }
    }

    fn reports(&self) -> PathBuf {
        DOCUMENTS.into()
    }
}

/// Partizione da riparare.
pub struct Partition(RemoteDisk);

impl Disk for Partition {
    fn sectors(&self) -> u64 {
        self.0.description().sectors
    }

    fn is_read_only(&self) -> bool {
        self.0.description().read_only
    }

    fn block(&self) -> u32 {
        self.0.description().block
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        self.0.read(sector, target).map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0.write(sector, source).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.0.flush().map_err(|_| DiskError)
    }
}
