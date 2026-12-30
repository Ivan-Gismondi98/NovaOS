//! Filesystem ext4, tramite `rsext4`.
//!
//! Riceve un disco da [`Disk`] e offre l'interfaccia comune [`nova_vfs::FileSystem`].

#![no_std]
#![forbid(unsafe_code)]

pub use nova_vfs::{Disk, DiskError, SECTOR};
use nova_vfs::{Error, FileSystem, Info, Kind, Name, Node, Position, Space};
use rsext4::crc32c::{crc32c_append, crc32c_init};
use rsext4::{
    BlockIo, Clock, DeviceCapabilities, DeviceGeometry, DirectoryCursor, DirectoryEntryType, Ext4,
    Ext4Error, Ext4ErrorKind, Ext4Result, Ext4Timestamp, FileName, FilePermissions, InodeInfo,
    InodeNumber, MkfsOptions, MountOptions, MountServices, MountedServices, MutationContext,
    NoopObserver, RenameOptions, SectorId, UnlinkOutcome,
};

/// Secondi dal 1970.
pub type Now = fn() -> u64;

/// Byte del nome di un volume, al massimo.
const VOLUME_NAME: usize = 16;

/// Nome del volume, completato con zeri, senza controllare il resto del filesystem. Assente se il formato è un altro.
pub fn volume_name(disk: &mut impl Disk) -> Result<Option<[u8; VOLUME_NAME]>, Error> {
    // La descrizione comincia dopo 1024 byte.
    let mut data = [0; SECTOR];
    disk.read(2, &mut data).map_err(|_| Error::Device)?;
    let name = data[120..].first_chunk();
    Ok(name.copied().filter(|_| data[56..58] == [0x53, 0xef]))
}

struct Device<D>(D);

impl<D: Disk> Device<D> {
    /// Primo settore, se il disco contiene tutta la parte indicata.
    fn check(&self, sector: SectorId, length: usize) -> Ext4Result<u64> {
        let sector = sector.as_usize()? as u64;
        let end = sector.checked_add(length.div_ceil(SECTOR) as u64);
        if length.is_multiple_of(SECTOR) && end.is_some_and(|end| end <= self.0.sectors()) {
            Ok(sector)
        } else {
            Err(Ext4Error::new(Ext4ErrorKind::Corrupted))
        }
    }
}

impl<D: Disk> BlockIo for Device<D> {
    fn write(&mut self, buffer: &[u8], sector: SectorId, _count: u32) -> Ext4Result<()> {
        let sector = self.check(sector, buffer.len())?;
        self.0.write(sector, buffer).map_err(|_| Ext4Error::io())
    }

    fn read(&mut self, buffer: &mut [u8], sector: SectorId, _count: u32) -> Ext4Result<()> {
        let sector = self.check(sector, buffer.len())?;
        self.0.read(sector, buffer).map_err(|_| Ext4Error::io())
    }

    fn flush(&mut self) -> Ext4Result<()> {
        self.0.flush().map_err(|_| Ext4Error::io())
    }

    fn geometry(&self) -> DeviceGeometry {
        DeviceGeometry::new(SECTOR as u32, self.0.sectors())
    }

    fn capabilities(&self) -> DeviceCapabilities {
        DeviceCapabilities {
            read_only: self.0.is_read_only(),
            flush: true,
            ..DeviceCapabilities::default()
        }
    }
}

struct Time(Now);

impl Clock for Time {
    fn now(&self) -> Ext4Result<Ext4Timestamp> {
        let seconds = i64::try_from((self.0)()).unwrap_or(i64::MAX);
        Ok(Ext4Timestamp::new(seconds, 0))
    }
}

/// Proprietario di ciò che si crea: i permessi di NOVA OS non dipendono da questi campi.
const OWNER: MutationContext = MutationContext::new(0, 0, 0, 0);
const FILE_MODE: u16 = 0o644;
const DIRECTORY_MODE: u16 = 0o755;
/// Blocchi della struttura modificati che possono attendere un salvataggio. Di ognuno c'è una copia in memoria, e ogni
/// operazione le duplica tutte: la memoria di chi usa il filesystem è poca.
const MAX_WAITING: usize = 64;

type Mounted<D> = Ext4<Device<D>, MountedServices<(), NoopObserver>>;

pub struct Ext4FileSystem<D: Disk>(Mounted<D>);

/// Crea un filesystem vuoto. **Cancella tutto il contenuto del disco.**
pub fn format<D: Disk>(disk: D, now: Now) -> Result<D, Error> {
    let device = rsext4::format(Device(disk), Time(now), MkfsOptions::default());
    device.map(|device| device.0).map_err(error)
}

/// Come [`format`], con un nome di al massimo 16 byte, che può essere vuoto.
pub fn format_named<D: Disk>(disk: D, name: &str, now: Now) -> Result<D, Error> {
    let mut label = [0; VOLUME_NAME];
    let place = label.get_mut(..name.len()).ok_or(Error::Invalid)?;
    place.copy_from_slice(name.as_bytes());
    let mut disk = format(disk, now)?;
    if name.is_empty() {
        return Ok(disk);
    }
    // Nella descrizione principale: le copie servono solo se questa si danneggia, e il nome non è indispensabile.
    let mut data = [0; 2 * SECTOR];
    disk.read(2, &mut data).map_err(|_| Error::Device)?;
    data[120..][..VOLUME_NAME].copy_from_slice(&label);
    // Il volume appena creato usa le somme di controllo.
    let sum = crc32c_append(crc32c_init(), &data[..1020]);
    data[1020..].copy_from_slice(&sum.to_le_bytes());
    disk.write(2, &data).map_err(|_| Error::Device)?;
    disk.flush().map_err(|_| Error::Device)?;
    Ok(disk)
}

impl<D: Disk> Ext4FileSystem<D> {
    /// Inizia a usare il filesystem. Se l'uso precedente si è interrotto completa le modifiche
    /// registrate. In sola lettura se il disco lo è, o se contiene errori già segnalati.
    pub fn mount(mut disk: D, now: Now) -> Result<Self, Error> {
        // `rsext4` descrive come errore del disco anche un disco con altro contenuto.
        if !is_present(&mut disk)? {
            return Err(Error::Damaged);
        }
        let read_only = disk.is_read_only();
        let services = MountServices::new(Time(now), (), NoopObserver);
        let mounted = if read_only {
            let options = MountOptions::read_only_no_journal_replay();
            Ext4::mount(Device(disk), services, options)
        } else {
            Ext4::mount_with_readonly_fallback(Device(disk), services)
        };
        mounted.map(Self).map_err(error)
    }

    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.0.options().readonly
    }

    /// Conclude l'uso e rende permanente ogni modifica.
    pub fn unmount(mut self) -> Result<(), Error> {
        self.0.unmount().map_err(error)
    }
}

/// Vero se il disco si presenta come un filesystem di questo tipo.
pub fn is_present<D: Disk>(disk: &mut D) -> Result<bool, Error> {
    // La descrizione del filesystem inizia al byte 1024.
    let mut sector = [0; SECTOR];
    if disk.sectors() <= 2 {
        return Ok(false);
    }
    disk.read(2, &mut sector).map_err(|_| Error::Device)?;
    Ok(sector[56..58] == [0x53, 0xef])
}

fn error(error: Ext4Error) -> Error {
    match error.kind() {
        Ext4ErrorKind::NotFound => Error::NotFound,
        Ext4ErrorKind::AlreadyExists => Error::Exists,
        Ext4ErrorKind::NotDirectory => Error::NotDirectory,
        Ext4ErrorKind::IsDirectory => Error::IsDirectory,
        Ext4ErrorKind::NotEmpty => Error::NotEmpty,
        Ext4ErrorKind::InvalidInput
        | Ext4ErrorKind::BadFileDescriptor
        | Ext4ErrorKind::Overflow => Error::Invalid,
        Ext4ErrorKind::FileTooLarge | Ext4ErrorKind::TooManyLinks => Error::TooLarge,
        Ext4ErrorKind::NoSpace | Ext4ErrorKind::QuotaExceeded => Error::Full,
        Ext4ErrorKind::NoMemory => Error::Memory,
        Ext4ErrorKind::ReadOnly | Ext4ErrorKind::PermissionDenied => Error::ReadOnly,
        Ext4ErrorKind::UnsupportedFeature
        | Ext4ErrorKind::UnsupportedCapability
        | Ext4ErrorKind::Unsupported => Error::Unsupported,
        Ext4ErrorKind::Corrupted
        | Ext4ErrorKind::ChecksumMismatch
        | Ext4ErrorKind::BadSuperblock
        | Ext4ErrorKind::InvalidMagic => Error::Damaged,
        // Dopo un errore di scrittura il registro si ferma.
        Ext4ErrorKind::Io
        | Ext4ErrorKind::JournalAborted
        | Ext4ErrorKind::Busy
        | Ext4ErrorKind::Timeout => Error::Device,
    }
}

fn inode(node: Node) -> Result<InodeNumber, Error> {
    InodeNumber::from_u64(node.0).map_err(|_| Error::Invalid)
}

fn node(inode: InodeNumber) -> Node {
    Node(inode.raw().into())
}

fn file_name(name: Name<'_>) -> Result<FileName<'_>, Error> {
    FileName::new(name.bytes()).map_err(error)
}

fn kind(kind: DirectoryEntryType) -> Kind {
    match kind {
        DirectoryEntryType::RegularFile => Kind::File,
        DirectoryEntryType::Directory => Kind::Directory,
        _ => Kind::Other,
    }
}

fn info(inode: &InodeInfo) -> Info {
    Info {
        node: node(inode.number),
        kind: kind(inode.file_type()),
        length: inode.size,
        modified: inode.mtime.into(),
    }
}

fn removed(outcome: UnlinkOutcome) -> Option<Node> {
    outcome.requires_reap().then(|| node(outcome.inode))
}

/// Distingue le posizioni delle cartelle con indice da quelle semplici.
const INDEXED: u64 = 1 << 32;

fn cursor(position: Position) -> Result<DirectoryCursor, Error> {
    let [first, second] = match position {
        Position::Start => return Ok(DirectoryCursor::Start),
        Position::End => return Ok(DirectoryCursor::End),
        Position::At(values) => values,
    };
    match second {
        0 => Ok(DirectoryCursor::Linear { offset: first }),
        INDEXED..=0x1_ffff_ffff => Ok(DirectoryCursor::HTree {
            major: (first >> 32) as u32,
            minor: first as u32,
            collision: second as u32,
        }),
        _ => Err(Error::Invalid),
    }
}

fn position(cursor: DirectoryCursor) -> Position {
    match cursor {
        DirectoryCursor::Start => Position::Start,
        DirectoryCursor::Linear { offset } => Position::At([offset, 0]),
        DirectoryCursor::HTree {
            major,
            minor,
            collision,
        } => Position::At([
            u64::from(major) << 32 | u64::from(minor),
            INDEXED | u64::from(collision),
        ]),
        DirectoryCursor::End => Position::End,
    }
}

impl<D: Disk> Ext4FileSystem<D> {
    /// Lo spazio di ciò che si elimina torna disponibile dopo un [`FileSystem::sync`]: se manca, lo si
    /// recupera e si riprova una volta.
    fn with_space<T>(
        &mut self,
        mut operation: impl FnMut(&mut Mounted<D>) -> Ext4Result<T>,
    ) -> Result<T, Error> {
        self.save_excess()?;
        match operation(&mut self.0).map_err(error) {
            Err(Error::Full) => {
                self.0.sync().map_err(error)?;
                operation(&mut self.0).map_err(error)
            }
            result => result,
        }
    }

    /// Da chiamare prima di ogni modifica. Salva le precedenti se sono molte: tra un'operazione e l'altra il filesystem è
    /// sempre coerente.
    fn save_excess(&mut self) -> Result<(), Error> {
        if self.0.uncommitted_blocks() > MAX_WAITING {
            self.0.sync().map_err(error)?;
        }
        Ok(())
    }

    fn inspect(&mut self, node: Node) -> Result<InodeInfo, Error> {
        self.0.inode(inode(node)?).map_err(error)
    }

    fn directory(&mut self, node: Node) -> Result<InodeNumber, Error> {
        let inode = self.inspect(node)?;
        if inode.is_directory() {
            Ok(inode.number)
        } else {
            Err(Error::NotDirectory)
        }
    }

    fn file(&mut self, node: Node) -> Result<InodeInfo, Error> {
        let inode = self.inspect(node)?;
        match kind(inode.file_type()) {
            Kind::File => Ok(inode),
            Kind::Directory => Err(Error::IsDirectory),
            Kind::Other => Err(Error::Unsupported),
        }
    }
}

impl<D: Disk> FileSystem for Ext4FileSystem<D> {
    fn root(&self) -> Node {
        node(self.0.root_inode())
    }

    fn space(&self) -> Space {
        let space = self.0.statfs();
        Space {
            total: space.total_blocks.saturating_mul(space.block_size),
            free: space.free_blocks.saturating_mul(space.block_size),
        }
    }

    fn info(&mut self, node: Node) -> Result<Info, Error> {
        self.inspect(node).map(|inode| info(&inode))
    }

    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error> {
        let directory = self.directory(directory)?;
        let found = self.0.lookup_child(directory, file_name(name)?);
        found
            .map_err(error)?
            .map(|inode| info(&inode))
            .ok_or(Error::NotFound)
    }

    fn list(
        &mut self,
        directory: Node,
        start: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
        const BATCH: usize = 32;
        let directory = self.directory(directory)?;
        let mut cursor = cursor(start)?;
        while cursor != DirectoryCursor::End {
            let entries = self.0.read_directory(directory, cursor, BATCH);
            let entries = entries.map_err(error)?;
            if entries.is_empty() {
                break;
            }
            for entry in entries {
                if entry.name != b"." && entry.name != b".." {
                    // Un nome che non si può indicare rivela una cartella danneggiata.
                    let name = Name::new(&entry.name).map_err(|_| Error::Damaged)?;
                    if !visit(name, node(entry.inode), kind(entry.file_type)) {
                        return Ok(position(cursor));
                    }
                }
                cursor = entry.next_cursor;
            }
        }
        Ok(Position::End)
    }

    fn create(&mut self, directory: Node, name: Name<'_>, kind: Kind) -> Result<Info, Error> {
        let directory = self.directory(directory)?;
        let name = file_name(name)?;
        let permissions = |mode| FilePermissions::new(mode).map_err(error);
        let mode = match kind {
            Kind::File => permissions(FILE_MODE)?,
            Kind::Directory => permissions(DIRECTORY_MODE)?,
            Kind::Other => return Err(Error::Unsupported),
        };
        let created = self.with_space(|volume| match kind {
            Kind::Directory => volume.create_directory(OWNER, directory, name, mode),
            _ => volume.create_regular_file(OWNER, directory, name, mode),
        })?;
        Ok(info(&created))
    }

    fn remove(&mut self, directory: Node, name: Name<'_>) -> Result<Option<Node>, Error> {
        self.save_excess()?;
        let found = self.find(directory, name)?;
        let (directory, name) = (inode(directory)?, file_name(name)?);
        let outcome = if found.kind == Kind::Directory {
            self.0.remove_empty_directory(directory, name)
        } else {
            self.0.unlink(directory, name)
        };
        outcome.map(removed).map_err(error)
    }

    fn rename(
        &mut self,
        from: (Node, Name<'_>),
        to: (Node, Name<'_>),
    ) -> Result<Option<Node>, Error> {
        let old = self.directory(from.0)?;
        let new = self.directory(to.0)?;
        let (old_name, new_name) = (file_name(from.1)?, file_name(to.1)?);
        let outcome = self.with_space(|volume| {
            volume.rename(old, old_name, new, new_name, RenameOptions::REPLACE)
        })?;
        Ok(outcome.replaced.and_then(removed))
    }

    fn release(&mut self, node: Node) -> Result<(), Error> {
        self.save_excess()?;
        self.0.reap_unlinked_inode(inode(node)?).map_err(error)
    }

    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        let file = self.file(node)?;
        let left = file.size.saturating_sub(position);
        let length = target
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        let mut done = 0;
        while done < length {
            let count = self
                .0
                .read_inode(
                    file.number,
                    position + done as u64,
                    &mut target[done..length],
                )
                .map_err(error)?;
            if count == 0 {
                return Err(Error::Damaged);
            }
            done += count;
        }
        Ok(done)
    }

    fn write(&mut self, node: Node, position: u64, source: &[u8]) -> Result<(), Error> {
        let file = self.file(node)?;
        if source.is_empty() {
            return Ok(());
        }
        self.with_space(|volume| volume.write_inode(file.number, position, source))
    }

    fn set_length(&mut self, node: Node, length: u64) -> Result<(), Error> {
        self.save_excess()?;
        let file = self.file(node)?;
        self.0.truncate_inode(file.number, length).map_err(error)
    }

    fn sync(&mut self) -> Result<(), Error> {
        self.0.sync().map_err(error)
    }
}
