//! Il disco del sistema e le due versioni che contiene: quale è in esecuzione e se ha superato la prova.

use alloc::boxed::Box;
use alloc::vec::Vec;

use nova_block_client::{DiskError, RemoteDisk};
use nova_boot_slots::{STATE_PARTITION, Slot, State, System};
use nova_partition::{Guid, Partition, SECTOR, Size, Table};
use nova_rt::ipc::Channel;

use crate::Problem;
use crate::devices::Devices;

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
}

impl Disk {
    /// Lo riconosce da una sua partizione: nel computer possono esserci altri dischi, anche con un'altra
    /// installazione.
    pub(crate) fn find(devices: &Devices, partition: Guid) -> Result<Self, Problem> {
        let disks = devices.connect_disks()?;
        let mut is_empty = disks.is_empty();
        if let Some(disk) = Self::search(disks, partition)? {
            return Ok(disk);
        }
        // Preparare questi può richiedere secondi: si attendono solo se servono.
        let disks = devices.connect_controllers()?;
        is_empty &= disks.is_empty();
        Self::search(disks, partition)?.ok_or(if is_empty {
            Problem::NoDisk
        } else {
            Problem::Missing("disco con il volume del sistema")
        })
    }

    fn search(disks: Vec<Channel>, partition: Guid) -> Result<Option<Self>, Problem> {
        for channel in disks {
            let mut disk = RemoteDisk::new(channel)?;
            let description = disk.description();
            let size = Size {
                sectors: description.sectors,
                block: description.block,
            };
            let read = |sector, data: &mut [u8; SECTOR]| disk.read(sector, data);
            let Ok(table) = nova_partition::read(size, read).map(Box::new) else {
                continue;
            };
            let mut partitions = table.partitions.iter().flatten();
            if partitions.any(|found| found.id == partition) {
                return Ok(Some(Self { disk, table }));
            }
        }
        Ok(None)
    }

    /// Canale verso tutto il disco.
    pub(crate) fn share_all(&self) -> Result<Channel, Problem> {
        Ok(self.disk.share(0, self.disk.description().sectors)?)
    }

    fn share(&self, accept: &dyn Fn(&Partition) -> bool) -> Result<Option<Channel>, Problem> {
        let mut partitions = self.table.partitions.iter().flatten();
        let Some(found) = partitions.find(|partition| accept(partition)) else {
            return Ok(None);
        };
        Ok(Some(self.disk.share(found.first, found.sectors)?))
    }
}
