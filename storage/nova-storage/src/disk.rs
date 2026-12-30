//! Partizione concessa a questo servizio, raggiunta tramite il driver del disco.

use nova_block_client::RemoteDisk;
use nova_filesystem::{Disk, DiskError};
use nova_rt::log_format;
use nova_sealed_volume::{Altered, Seal, SealedDisk};

pub(crate) enum Partition {
    Plain(RemoteDisk),
    /// Ciò che si legge corrisponde alle impronte ricevute.
    Sealed(SealedDisk<RemoteDisk>),
}

impl Partition {
    pub(crate) fn sealed(disk: RemoteDisk, seal: &Seal) -> Result<Self, nova_vfs::Error> {
        let disk = SealedDisk::new(disk, seal, report);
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
            Self::Plain(disk) => Disk::read(disk, sector, target),
            Self::Sealed(disk) => disk.read(sector, target),
        }
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => Disk::write(disk, sector, source),
            Self::Sealed(disk) => disk.write(sector, source),
        }
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        match self {
            Self::Plain(disk) => Disk::flush(disk),
            Self::Sealed(disk) => disk.flush(),
        }
    }
}
