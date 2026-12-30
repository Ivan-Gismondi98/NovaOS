//! Partizione concessa a questo servizio, raggiunta tramite il driver del disco.

use nova_block_client::RemoteDisk;
use nova_filesystem::{Disk, DiskError};
use nova_rt::log_format;
use nova_sealed_volume::{Altered, Seal, SealedDisk};

/// La partizione com'è.
pub(crate) struct Direct(pub(crate) RemoteDisk);

pub(crate) enum Partition {
    Plain(Direct),
    /// Ciò che si legge corrisponde alle impronte ricevute.
    Sealed(SealedDisk<Direct>),
}

impl Partition {
    pub(crate) fn sealed(disk: RemoteDisk, seal: &Seal) -> Result<Self, nova_vfs::Error> {
        let disk = SealedDisk::new(Direct(disk), seal, report);
        disk.map(Self::Sealed).map_err(|_| nova_vfs::Error::Device)
    }
}

fn report(altered: Altered) {
    let _ = match altered {
        Altered::List => log_format(format_args!(
            "Volume del sistema alterato: elenco delle impronte"
        )),
        Altered::Block(number) => {
            log_format(format_args!("Volume del sistema alterato: blocco {number}"))
        }
    };
}

impl Disk for Direct {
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

impl Disk for Partition {
    fn sectors(&self) -> u64 {
        match self {
            Self::Plain(disk) => disk.sectors(),
            Self::Sealed(disk) => disk.sectors(),
        }
    }

    fn is_read_only(&self) -> bool {
        match self {
            Self::Plain(disk) => disk.is_read_only(),
            Self::Sealed(disk) => disk.is_read_only(),
        }
    }

    fn block(&self) -> u32 {
        match self {
            Self::Plain(disk) => disk.block(),
            Self::Sealed(disk) => disk.block(),
        }
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.read(sector, target),
            Self::Sealed(disk) => disk.read(sector, target),
        }
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.write(sector, source),
            Self::Sealed(disk) => disk.write(sector, source),
        }
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => disk.flush(),
            Self::Sealed(disk) => disk.flush(),
        }
    }
}
