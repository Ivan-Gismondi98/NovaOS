//! Partizione concessa a questo servizio, raggiunta tramite il driver del disco.

use nova_block_client::RemoteDisk;
use nova_filesystem::{Disk, DiskError};

pub(crate) struct Partition(pub(crate) RemoteDisk);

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
