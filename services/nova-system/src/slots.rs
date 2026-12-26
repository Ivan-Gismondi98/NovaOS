//! Le due versioni del sistema sul disco: quale è in esecuzione e se ha superato la prova.

use alloc::boxed::Box;

use nova_block_client::{DiskError, RemoteDisk};
use nova_boot_slots::{STATE_PARTITION, Slot, State, System};
use nova_partition::{Guid, Partition, SECTOR, Table};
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
    pub(crate) fn find(devices: &Devices, boot: Guid) -> Result<Option<Self>, Problem> {
        let Some(mut disk) = open_state(devices)? else {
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

    /// Da ora il computer avvia questa versione.
    pub(crate) fn confirm(&mut self, devices: &Devices) -> Result<(), Problem> {
        let mut state = self.state;
        state.confirm(self.current).map_err(|_| Problem::Reply)?;
        let mut disk = open_state(devices)?.ok_or(Problem::DiskLost)?;
        let (position, sector) = state.next_copy();
        disk.write(position, &sector)?;
        disk.flush()?;
        self.state = state;
        Ok(())
    }

    /// Ciò che serve per installare un'altra versione: stato, partizione di avvio e volume del posto che non
    /// è in esecuzione.
    pub(crate) fn free_partitions(&self, devices: &Devices) -> Result<[Channel; 3], Problem> {
        let disk = Disk::open(devices)?.ok_or(Problem::DiskLost)?;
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

fn open_state(devices: &Devices) -> Result<Option<RemoteDisk>, Problem> {
    let Some(disk) = Disk::open(devices)? else {
        return Ok(None);
    };
    let state = disk.share(&|partition| partition.kind == STATE_PARTITION)?;
    Ok(state.map(RemoteDisk::new).transpose()?)
}

/// Il disco intero, da cui si ottengono canali limitati a una partizione.
struct Disk {
    disk: RemoteDisk,
    table: Box<Table>,
}

impl Disk {
    /// `None` se non ci sono partizioni utilizzabili: lo segnala il gestore dei volumi.
    fn open(devices: &Devices) -> Result<Option<Self>, Problem> {
        let mut disk = RemoteDisk::new(devices.connect_disk()?)?;
        let sectors = disk.description().sectors;
        let table = nova_partition::read(sectors, |sector, data: &mut [u8; SECTOR]| {
            disk.read(sector, data)
        });
        Ok(table.ok().map(|table| Self {
            disk,
            table: Box::new(table),
        }))
    }

    fn share(&self, accept: &dyn Fn(&Partition) -> bool) -> Result<Option<Channel>, Problem> {
        let mut partitions = self.table.partitions.iter().flatten();
        let Some(found) = partitions.find(|partition| accept(partition)) else {
            return Ok(None);
        };
        Ok(Some(self.disk.share(found.first, found.sectors)?))
    }
}
