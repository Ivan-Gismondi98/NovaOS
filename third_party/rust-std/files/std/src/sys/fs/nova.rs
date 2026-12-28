//! File e cartelle, tramite il servizio dei file.
//!
//! Un programma raggiunge solo le cartelle che ha ricevuto. Ogni percorso si risolve qui, senza
//! consultare il disco: `..` toglie l'ultimo nome.

use nova_program::files::{
    Access, Bytes, Error, Info, Kind, Lock, Options, Position, Refusal, Scope, entries,
};
use nova_rt::ipc::Handle;

use crate::ffi::OsString;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Component, Path, PathBuf};
use crate::sync::{Arc, Mutex};
pub use crate::sys::fs::common::{Dir, copy, exists, remove_dir_all};
use crate::sys::pal::{Folder, environment, file_error, open_folder};
use crate::sys::time::SystemTime;
use crate::sys::unsupported;
use crate::time::Duration;
use crate::{fmt, thread, vec};

/// Percorso assoluto senza `.` né `..`. `base` deve già esserlo.
pub(crate) fn normalize(base: &Path, path: &Path) -> PathBuf {
    let mut result = base.to_path_buf();
    for part in path.components() {
        match part {
            Component::RootDir => result = PathBuf::from("/"),
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(name) => result.push(name),
            Component::CurDir | Component::Prefix(_) => {}
        }
    }
    result
}

fn absolute(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(normalize(&environment().directory.read().unwrap(), path))
}

/// Cartella concessa che contiene `path`, con il percorso al suo interno. Se più d'una lo contiene
/// vale la più interna.
fn locate(path: &Path) -> Option<(Arc<Folder>, &[u8])> {
    let folders = environment().folders.read().unwrap();
    folders
        .iter()
        .filter_map(|folder| Some((folder, path.strip_prefix(&folder.path).ok()?)))
        .min_by_key(|(_, inner)| inner.as_os_str().len())
        .map(|(folder, inner)| (folder.clone(), inner.as_os_str().as_encoded_bytes()))
}

fn find(path: &Path) -> io::Result<(Arc<Folder>, &[u8])> {
    locate(path).ok_or(io::const_error!(
        io::ErrorKind::PermissionDenied,
        "path is outside the folders granted to this program",
    ))
}

/// Aggiunge una cartella a quelle accessibili.
pub(crate) fn attach(path: &Path, handle: Handle) -> io::Result<()> {
    let path = normalize(Path::new("/"), path);
    // La richiesta al servizio dei file non trattiene le altre operazioni.
    let files = Mutex::new(open_folder(handle).map_err(file_error)?);
    let mut folders = environment().folders.write().unwrap();
    if folders.iter().any(|folder| folder.path == path) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    folders.push(Arc::new(Folder { path, files }));
    Ok(())
}

/// Toglie una cartella da quelle accessibili. I file già aperti restano utilizzabili.
pub(crate) fn detach(path: &Path) -> io::Result<()> {
    let path = normalize(Path::new("/"), path);
    let mut folders = environment().folders.write().unwrap();
    let index = folders.iter().position(|folder| folder.path == path);
    let folder = folders.swap_remove(index.ok_or(io::ErrorKind::NotFound)?);
    drop(folders);
    drop(folder);
    Ok(())
}

/// Canale per una cartella accessibile, da concedere a un altro programma.
pub(crate) fn share(path: &Path, access: Access) -> io::Result<Handle> {
    let path = absolute(path)?;
    let (folder, inner) = find(&path)?;
    let mut files = folder.files.lock().unwrap();
    files.share(access, inner).map(|channel| channel.0).map_err(file_error)
}

/// Nomi che portano da `path` alle cartelle concesse. Le cartelle intermedie, come `/`, non esistono
/// su alcun disco: si possono solo elencare.
fn inner_names(path: &Path) -> Vec<OsString> {
    let folders = environment().folders.read().unwrap();
    let mut names: Vec<OsString> = folders
        .iter()
        .filter_map(|folder| match folder.path.strip_prefix(path).ok()?.components().next()? {
            Component::Normal(name) => Some(name.to_owned()),
            _ => None,
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

#[derive(Clone, Copy, Debug)]
pub struct FileAttr {
    kind: FileType,
    length: u64,
    modified: Option<u64>,
}

impl From<Info> for FileAttr {
    fn from(info: Info) -> Self {
        Self { kind: info.kind.into(), length: info.length, modified: Some(info.modified) }
    }
}

impl FileAttr {
    const VIRTUAL: Self = Self { kind: FileType::Directory, length: 0, modified: None };

    pub fn size(&self) -> u64 {
        self.length
    }

    pub fn perm(&self) -> FilePermissions {
        FilePermissions { readonly: false }
    }

    pub fn file_type(&self) -> FileType {
        self.kind
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified.map_or_else(unsupported, |seconds| Ok(SystemTime::from_seconds(seconds)))
    }

    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }

    pub fn created(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileType {
    File,
    Directory,
    Other,
}

impl From<Kind> for FileType {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::File => Self::File,
            Kind::Directory => Self::Directory,
            Kind::Other => Self::Other,
        }
    }
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        *self == Self::Directory
    }

    pub fn is_file(&self) -> bool {
        *self == Self::File
    }

    pub fn is_symlink(&self) -> bool {
        false
    }
}

/// I file non hanno permessi propri: decide la cartella concessa al programma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePermissions {
    readonly: bool,
}

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.readonly
    }

    pub fn set_readonly(&mut self, readonly: bool) {
        self.readonly = readonly;
    }

    /// Riesce solo se non cambia nulla, come nella copia di un file.
    fn apply(&self) -> io::Result<()> {
        if self.readonly { unsupported() } else { Ok(()) }
    }
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {}

impl FileTimes {
    pub fn set_accessed(&mut self, _: SystemTime) {}
    pub fn set_modified(&mut self, _: SystemTime) {}
}

#[derive(Clone, Debug)]
pub struct OpenOptions(Options);

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions(Options { access: Access { read: false, write: false }, ..Options::READ })
    }

    pub fn read(&mut self, read: bool) {
        self.0.access.read = read;
    }

    pub fn write(&mut self, write: bool) {
        self.0.access.write = write;
    }

    pub fn append(&mut self, append: bool) {
        self.0.append = append;
    }

    pub fn truncate(&mut self, truncate: bool) {
        self.0.truncate = truncate;
    }

    pub fn create(&mut self, create: bool) {
        self.0.create = create;
    }

    pub fn create_new(&mut self, create_new: bool) {
        self.0.create_new = create_new;
    }

    /// Applica le regole descritte in `std::fs::OpenOptions`.
    fn checked(&self) -> io::Result<Options> {
        let Options { access, create, create_new, truncate, append } = self.0;
        let writes = access.write || append;
        let is_valid = (access.read || writes)
            && (writes || !(create || create_new || truncate))
            && !(append && truncate && !create_new);
        if !is_valid {
            return Err(io::const_error!(io::ErrorKind::InvalidInput, "invalid open options"));
        }
        Ok(Options { access: Access { read: access.read, write: writes }, ..self.0 })
    }
}

#[derive(Clone)]
pub struct File(Arc<OpenFile>);

struct OpenFile {
    folder: Arc<Folder>,
    number: u32,
    append: bool,
    /// Comune alle copie del file, come negli altri sistemi.
    position: Mutex<u64>,
}

impl OpenFile {
    fn open(path: &Path, options: Options) -> io::Result<(Self, FileAttr)> {
        let (folder, inner) = find(path)?;
        let (number, info) =
            folder.files.lock().unwrap().open(options, inner).map_err(file_error)?;
        let file = Self {
            folder,
            number,
            append: options.append,
            position: Mutex::new(0),
        };
        Ok((file, info.into()))
    }

    fn info(&self) -> io::Result<FileAttr> {
        let info = self.folder.files.lock().unwrap().info(self.number);
        info.map(FileAttr::from).map_err(file_error)
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        let _ = self.folder.files.lock().unwrap().close(self.number);
    }
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        let (file, _) = OpenFile::open(&absolute(path)?, opts.checked()?)?;
        Ok(File(Arc::new(file)))
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        self.0.info()
    }

    pub fn fsync(&self) -> io::Result<()> {
        self.0.folder.files.lock().unwrap().sync().map_err(file_error)
    }

    pub fn datasync(&self) -> io::Result<()> {
        self.fsync()
    }

    /// Un blocco appartiene al file aperto e finisce con la sua chiusura. È un avviso per chi ne chiede un altro.
    fn set_lock(&self, lock: Lock) -> Result<(), TryLockError> {
        let whole = Bytes { start: 0, end: u64::MAX };
        let mut files = self.0.folder.files.lock().unwrap();
        files.lock(self.0.number, lock, whole, Scope::File).map_err(|error| match error {
            Error::Refused(Refusal::Busy) => TryLockError::WouldBlock,
            error => TryLockError::Error(file_error(error)),
        })
    }

    /// Il servizio dei file non avvisa quando un blocco finisce: si riprova dopo poco.
    fn wait_lock(&self, lock: Lock) -> io::Result<()> {
        loop {
            match self.set_lock(lock) {
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(20)),
                Err(TryLockError::Error(error)) => return Err(error),
                Ok(()) => return Ok(()),
            }
        }
    }

    pub fn lock(&self) -> io::Result<()> {
        self.wait_lock(Lock::Exclusive)
    }

    pub fn lock_shared(&self) -> io::Result<()> {
        self.wait_lock(Lock::Shared)
    }

    pub fn try_lock(&self) -> Result<(), TryLockError> {
        self.set_lock(Lock::Exclusive)
    }

    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        self.set_lock(Lock::Shared)
    }

    pub fn unlock(&self) -> io::Result<()> {
        self.wait_lock(Lock::Free)
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        let mut files = self.0.folder.files.lock().unwrap();
        files.set_length(self.0.number, size).map_err(file_error)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut position = self.0.position.lock().unwrap();
        let mut files = self.0.folder.files.lock().unwrap();
        let count = files.read(self.0.number, *position, buf).map_err(file_error)?;
        *position += count as u64;
        Ok(count)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|buf| self.read(buf), cursor)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut position = self.0.position.lock().unwrap();
        let mut files = self.0.folder.files.lock().unwrap();
        let count = files.write(self.0.number, *position, buf).map_err(file_error)?;
        // Il servizio ha scritto in fondo, che può essere più avanti se scrivono anche altri.
        *position = if self.0.append {
            files.info(self.0.number).map_err(file_error)?.length
        } else {
            *position + count as u64
        };
        Ok(count)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|buf| self.write(buf), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn seek(&self, target: SeekFrom) -> io::Result<u64> {
        let mut position = self.0.position.lock().unwrap();
        let target = match target {
            SeekFrom::Start(target) => Some(target),
            SeekFrom::Current(offset) => position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.0.info()?.length.checked_add_signed(offset),
        };
        *position = target.ok_or(io::const_error!(
            io::ErrorKind::InvalidInput,
            "invalid seek to a negative or overflowing position",
        ))?;
        Ok(*position)
    }

    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(self.0.info().map(|info| info.length))
    }

    pub fn tell(&self) -> io::Result<u64> {
        Ok(*self.0.position.lock().unwrap())
    }

    pub fn duplicate(&self) -> io::Result<File> {
        Ok(self.clone())
    }

    pub fn set_permissions(&self, perm: FilePermissions) -> io::Result<()> {
        perm.apply()
    }

    pub fn set_times(&self, _: FileTimes) -> io::Result<()> {
        unsupported()
    }
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("File").field("number", &self.0.number).finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct DirBuilder {}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }

    pub fn mkdir(&self, path: &Path) -> io::Result<()> {
        let path = absolute(path)?;
        match find(&path) {
            Ok((folder, inner)) => {
                folder.files.lock().unwrap().create_directory(inner).map_err(file_error)
            }
            // Serve a `create_dir_all`, che prova anche le cartelle superiori.
            Err(_) if is_virtual(&path) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(error) => Err(error),
        }
    }
}

/// Elenco già letto per intero.
pub struct ReadDir {
    directory: Arc<PathBuf>,
    entries: vec::IntoIter<(OsString, FileType)>,
}

pub struct DirEntry {
    directory: Arc<PathBuf>,
    name: OsString,
    kind: FileType,
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // This will only be called from std::fs::ReadDir, which will add a "ReadDir()" frame.
        // Thus the result will be e g 'ReadDir("/home")'
        fmt::Debug::fmt(&*self.directory, f)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        let (name, kind) = self.entries.next()?;
        Some(Ok(DirEntry { directory: self.directory.clone(), name, kind }))
    }
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.directory.join(&self.name)
    }

    pub fn file_name(&self) -> OsString {
        self.name.clone()
    }

    pub fn metadata(&self) -> io::Result<FileAttr> {
        stat(&self.path())
    }

    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.kind)
    }
}

pub fn readdir(path: &Path) -> io::Result<ReadDir> {
    let absolute = absolute(path)?;
    let entries = if locate(&absolute).is_none() && is_virtual(&absolute) {
        let names = inner_names(&absolute).into_iter();
        names.map(|name| (name, FileType::Directory)).collect()
    } else {
        list(&absolute)?
    };
    Ok(ReadDir { directory: Arc::new(path.to_path_buf()), entries: entries.into_iter() })
}

fn list(path: &Path) -> io::Result<Vec<(OsString, FileType)>> {
    let (directory, info) = OpenFile::open(path, Options::READ)?;
    if !info.kind.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut files = directory.folder.files.lock().unwrap();
    let mut entries = Vec::new();
    let mut buffer = vec![0; 16 * 1024];
    let mut position = Position::Start;
    while position != Position::End {
        let length =
            files.list(directory.number, &mut position, &mut buffer).map_err(file_error)?;
        let mut data = &buffer[..length];
        while let Some((name, _, kind, rest)) = entries::decode(data) {
            // SAFETY: su questo sistema `OsString` contiene byte qualsiasi.
            let name = unsafe { OsString::from_encoded_bytes_unchecked(name.to_vec()) };
            entries.push((name, kind.into()));
            data = rest;
        }
    }
    // `directory` si chiude usando la stessa cartella.
    drop(files);
    Ok(entries)
}

/// Cartella che esiste solo perché ne contiene altre concesse al programma.
fn is_virtual(path: &Path) -> bool {
    path == Path::new("/") || !inner_names(path).is_empty()
}

pub fn unlink(path: &Path) -> io::Result<()> {
    remove(path, Kind::File)
}

pub fn rmdir(path: &Path) -> io::Result<()> {
    remove(path, Kind::Directory)
}

fn remove(path: &Path, kind: Kind) -> io::Result<()> {
    let path = absolute(path)?;
    let (folder, inner) = find(&path)?;
    folder.files.lock().unwrap().remove(kind, inner).map_err(file_error)
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let (old, new) = (absolute(old)?, absolute(new)?);
    let ((folder, from), (other, to)) = (find(&old)?, find(&new)?);
    if !Arc::ptr_eq(&folder, &other) {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    folder.files.lock().unwrap().rename(from, to).map_err(file_error)
}

pub fn stat(path: &Path) -> io::Result<FileAttr> {
    let path = absolute(path)?;
    if locate(&path).is_none() && is_virtual(&path) {
        return Ok(FileAttr::VIRTUAL);
    }
    OpenFile::open(&path, Options::READ).map(|(_, info)| info)
}

pub fn lstat(path: &Path) -> io::Result<FileAttr> {
    stat(path)
}

/// I collegamenti non sono previsti, quindi basta che il percorso esista.
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    stat(path)?;
    absolute(path)
}

pub fn set_perm(path: &Path, perm: FilePermissions) -> io::Result<()> {
    stat(path)?;
    perm.apply()
}

pub fn set_perm_nofollow(path: &Path, perm: FilePermissions) -> io::Result<()> {
    set_perm(path, perm)
}

pub fn set_times(_: &Path, _: FileTimes) -> io::Result<()> {
    unsupported()
}

pub fn set_times_nofollow(_: &Path, _: FileTimes) -> io::Result<()> {
    unsupported()
}

pub fn readlink(path: &Path) -> io::Result<PathBuf> {
    stat(path)?;
    Err(io::const_error!(io::ErrorKind::InvalidInput, "not a symbolic link"))
}

pub fn symlink(_: &Path, _: &Path) -> io::Result<()> {
    unsupported()
}

pub fn link(_: &Path, _: &Path) -> io::Result<()> {
    unsupported()
}
