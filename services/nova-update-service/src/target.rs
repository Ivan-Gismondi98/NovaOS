//! Partizioni raggiunte tramite il driver del disco.

use nova_block_client::{DiskError, RemoteDisk};
use nova_boot_slots::Sector;
use nova_rt::ipc::{Channel, Handle};
use nova_system_image::{BLOCK, Target};

const SECTORS_PER_BLOCK: u64 = (BLOCK / nova_block_client::SECTOR) as u64;

pub(crate) struct Partitions {
    state: RemoteDisk,
    /// Avvio e programmi del posto libero.
    parts: [RemoteDisk; 2],
}

impl Partitions {
    pub(crate) fn open([state, boot, volume]: [Handle; 3]) -> Result<Self, DiskError> {
        let open = |handle| RemoteDisk::new(Channel(handle));
        Ok(Self {
            state: open(state)?,
            parts: [open(boot)?, open(volume)?],
        })
    }
}

impl Target for Partitions {
    type Error = DiskError;

    fn read_state(&mut self, sector: u64, data: &mut Sector) -> Result<(), DiskError> {
        self.state.read(sector, data)
    }

    fn write_state(&mut self, sector: u64, data: &Sector) -> Result<(), DiskError> {
        self.state.write(sector, data)?;
        self.state.flush()
    }

    fn blocks(&self, part: usize) -> u32 {
        let sectors = self.parts[part].description().sectors;
        u32::try_from(sectors / SECTORS_PER_BLOCK).unwrap_or(u32::MAX)
    }

    fn read(&mut self, part: usize, block: u32, data: &mut [u8]) -> Result<(), DiskError> {
        self.parts[part].read(u64::from(block) * SECTORS_PER_BLOCK, data)
    }

    fn write(&mut self, part: usize, block: u32, data: &[u8]) -> Result<(), DiskError> {
        self.parts[part].write(u64::from(block) * SECTORS_PER_BLOCK, data)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.parts.iter_mut().try_for_each(RemoteDisk::flush)
    }
}
