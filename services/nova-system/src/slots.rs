//! Il disco del sistema e le due versioni che contiene: quale è in esecuzione e se ha superato la prova.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use nova_block_client::{DiskError, RemoteDisk};
use nova_boot_slots::{STATE_PARTITION, Slot, State, System};
use nova_partition::{Guid, Partition, SECTOR, Size, Table};
use nova_rt::ipc::Channel;
use nova_startup::Resources;

use crate::Problem;
use crate::devices::Devices;

/// Tempo concesso a un disco USB per comparire: il controller lo riconosce dopo l'avvio, e una chiavetta può
/// richiedere secondi.
const USB_TIMEOUT: Duration = Duration::from_secs(20);
const USB_RETRY: Duration = Duration::from_millis(100);

impl From<DiskError> for Problem {
    fn from(DiskError: DiskError) -> Self {
        Self::DiskLost
    }
}

/// Versione in esecuzione.
pub(crate) struct Slots {
    state: State,
    current: Slot,
}

impl Slots {
    /// Riconosce la versione dalla partizione di avvio. `None` se sul disco non ce ne sono due.
    pub(crate) fn find(disk: &Disk, boot: Guid) -> Result<Option<Self>, Problem> {
        let Some(mut disk) = open_state(disk)? else {
            return Ok(None);
        };
        let state = State::read(|position, sector| disk.read(position, sector));
        let state = state.map_err(|error| match error {
            nova_boot_slots::Error::Disk(error) => error.into(),
            nova_boot_slots::Error::Damaged => Problem::Missing("stato delle versioni"),
        })?;
        Ok(state.find(boot).map(|current| Self { state, current }))
    }

    pub(crate) fn system(&self) -> &System {
        self.state.system(self.current)
    }

    /// Partizione con utenti, applicazioni e registri.
    pub(crate) fn data(&self) -> Guid {
        self.state.data
    }

    pub(crate) fn is_trial(&self) -> bool {
        self.state.is_trial(self.current)
    }

    /// Vedere [`State::failure`].
    pub(crate) fn failure(&self) -> Option<u64> {
        self.state.failure()
    }

    /// Da ora il computer avvia questa versione.
    pub(crate) fn confirm(&mut self, disk: &Disk) -> Result<(), Problem> {
        let mut state = self.state;
        state.confirm(self.current).map_err(|_| Problem::Reply)?;
        let mut disk = open_state(disk)?.ok_or(Problem::DiskLost)?;
        let (position, sector) = state.next_copy();
        disk.write(position, &sector)?;
        disk.flush()?;
        self.state = state;
        Ok(())
    }

    /// Ciò che serve per installare un'altra versione: stato, partizione di avvio e volume del posto che non
    /// è in esecuzione.
    pub(crate) fn free_partitions(&self, disk: &Disk) -> Result<[Channel; 3], Problem> {
        let System { boot, volume, .. } = *self.state.system(self.current.other());
        let share =
            |accept: &dyn Fn(&Partition) -> bool| disk.share(accept)?.ok_or(Problem::DiskLost);
        Ok([
            share(&|partition| partition.kind == STATE_PARTITION)?,
            share(&|partition| partition.id == boot)?,
            share(&|partition| partition.id == volume)?,
        ])
    }
}

fn open_state(disk: &Disk) -> Result<Option<RemoteDisk>, Problem> {
    let state = disk.share(&|partition| partition.kind == STATE_PARTITION)?;
    Ok(state.map(RemoteDisk::new).transpose()?)
}

/// Il disco con il sistema, da cui si ottengono canali limitati a una partizione.
pub(crate) struct Disk {
    disk: RemoteDisk,
    table: Box<Table>,
    /// È collegato a una porta USB.
    pub(crate) is_usb: bool,
}

impl Disk {
    /// Lo riconosce da una sua partizione: nel computer possono esserci altri dischi, anche con un'altra
    /// installazione. Quelli USB si guardano solo se il sistema non è su uno interno.
    ///
    /// Le schede che si possono togliere restano ferme finché qualcuno non le autorizza, tranne quella da cui è partito il
    /// computer: per trovarla si provano una alla volta, e solo se il sistema non è altrove.
    pub(crate) fn find(
        devices: &mut Devices,
        resources: &Resources,
        partition: Guid,
    ) -> Result<Self, Problem> {
        // Finché il canale di un disco è aperto il driver non lo consegna di nuovo. Alla fine tornano liberi, e quelli
        // USB passano al gestore dei dischi esterni.
        let mut others = Vec::new();
        for is_usb in [false, true] {
            loop {
                let disk = if is_usb {
                    Self::find_usb(devices, partition, &mut others)?
                } else {
                    Self::find_internal(devices, partition, &mut others)?
                };
                if let Some(disk) = disk {
                    devices.end_search();
                    return Ok(Self { is_usb, ..disk });
                }
                if !devices.search_next(resources, is_usb)? {
                    break;
                }
            }
        }
        Err(if others.is_empty() {
            Problem::NoDisk
        } else {
            Problem::Missing("disco con il volume del sistema")
        })
    }

    fn find_internal(
        devices: &Devices,
        partition: Guid,
        others: &mut Vec<RemoteDisk>,
    ) -> Result<Option<Self>, Problem> {
        if let Some(disk) = Self::search(devices.connect_disks()?, partition, others) {
            return Ok(Some(disk));
        }
        // Preparare questi può richiedere secondi: si attendono solo se servono.
        Ok(Self::search(
            devices.connect_controllers()?,
            partition,
            others,
        ))
    }

    fn find_usb(
        devices: &Devices,
        partition: Guid,
        others: &mut Vec<RemoteDisk>,
    ) -> Result<Option<Self>, Problem> {
        let end = nova_rt::now() + USB_TIMEOUT;
        while devices.usb_controllers() > 0 && nova_rt::now() < end {
            if let Some(disk) = Self::search(devices.take_usb_disks()?, partition, others) {
                log!("Il sistema è su un disco USB");
                return Ok(Some(disk));
            }
            nova_rt::sleep(USB_RETRY)?;
        }
        Ok(None)
    }

    /// Mette tra `others` i dischi che non sono quello cercato. Uno che non risponde non impedisce di usare gli altri.
    fn search(disks: Vec<Channel>, partition: Guid, others: &mut Vec<RemoteDisk>) -> Option<Self> {
        for channel in disks {
            let Ok(mut disk) = RemoteDisk::new(channel) else {
                continue;
            };
            let description = disk.description();
            let size = Size {
                sectors: description.sectors,
                block: description.block,
            };
            let read = |sector, data: &mut [u8; SECTOR]| disk.read(sector, data);
            if let Ok(table) = nova_partition::read(size, read).map(Box::new) {
                let mut partitions = table.partitions.iter().flatten();
                if partitions.any(|found| found.id == partition) {
                    return Some(Self {
                        disk,
                        table,
                        is_usb: false,
                    });
                }
            }
            others.push(disk);
        }
        None
    }

    /// Canale verso tutto il disco.
    pub(crate) fn share_all(&self) -> Result<Channel, Problem> {
        Ok(self.disk.share(0, self.disk.description().sectors)?)
    }

    /// Canale verso una partizione, in sola lettura.
    pub(crate) fn share_to_read(&self, id: Guid) -> Result<Channel, Problem> {
        let mut partitions = self.table.partitions.iter().flatten();
        let found = partitions.find(|partition| partition.id == id);
        let found = found.ok_or(Problem::DiskLost)?;
        Ok(self.disk.share_read_only(found.first, found.sectors)?)
    }

    /// Canale verso una partizione, anche per scrivere.
    pub(crate) fn share_to_write(&self, id: Guid) -> Result<Channel, Problem> {
        self.share(&|partition| partition.id == id)?
            .ok_or(Problem::DiskLost)
    }

    fn share(&self, accept: &dyn Fn(&Partition) -> bool) -> Result<Option<Channel>, Problem> {
        let mut partitions = self.table.partitions.iter().flatten();
        let Some(found) = partitions.find(|partition| accept(partition)) else {
            return Ok(None);
        };
        Ok(Some(self.disk.share(found.first, found.sectors)?))
    }
}
