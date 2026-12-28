//! Una cartella del sistema in cui il recupero scrive i file.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use nova_vfs::{Error, FileSystem, Info, Kind, Name, Node, Position, Space};

/// Contiene solo ciò che è stato creato da qui: il recupero parte da una cartella vuota.
pub(crate) struct Folder<'a> {
    root: PathBuf,
    /// Quando diventa vero ogni operazione dà errore: il recupero considera i settori illeggibili come zeri, e senza
    /// questo continuerebbe a creare file vuoti.
    must_stop: &'a AtomicBool,
    /// Elementi creati, con la cartella che li contiene. Il numero di un elemento è la sua posizione più uno.
    elements: Vec<(Node, Box<str>)>,
    /// Ultimo file usato: di solito se ne scrivono molte parti di seguito.
    open: Option<(Node, File)>,
}

const ROOT: Node = Node(0);

impl<'a> Folder<'a> {
    pub(crate) fn new(root: PathBuf, must_stop: &'a AtomicBool) -> Self {
        Self {
            root,
            must_stop,
            elements: Vec::new(),
            open: None,
        }
    }

    fn path(&self, node: Node) -> Result<PathBuf, Error> {
        self.check()?;
        let mut names = Vec::new();
        let mut node = node;
        while node != ROOT {
            let element = self.elements.get(node.0 as usize - 1);
            let (parent, name) = element.ok_or(Error::NotFound)?;
            names.push(&**name);
            node = *parent;
        }
        let mut path = self.root.clone();
        path.extend(names.into_iter().rev());
        Ok(path)
    }

    fn child(&self, folder: Node, name: Name<'_>) -> Result<(PathBuf, Box<str>), Error> {
        // La libreria standard accetta solo nomi in UTF-8: il recupero ne sceglie un altro.
        let name = str::from_utf8(name.bytes()).map_err(|_| Error::Invalid)?;
        Ok((self.path(folder)?.join(name), name.into()))
    }

    fn check(&self) -> Result<(), Error> {
        if self.must_stop.load(Ordering::Relaxed) {
            return Err(Error::Device);
        }
        Ok(())
    }

    fn file(&mut self, node: Node) -> Result<&mut File, Error> {
        self.check()?;
        if self.open.as_ref().is_none_or(|(open, _)| *open != node) {
            let mut options = OpenOptions::new();
            let file = options.read(true).write(true).open(self.path(node)?);
            self.open = Some((node, file.map_err(|error| convert(&error))?));
        }
        let (_, file) = self.open.as_mut().ok_or(Error::NotFound)?;
        Ok(file)
    }
}

fn convert(error: &std::io::Error) -> Error {
    match error.kind() {
        ErrorKind::NotFound => Error::NotFound,
        ErrorKind::AlreadyExists => Error::Exists,
        ErrorKind::NotADirectory => Error::NotDirectory,
        ErrorKind::IsADirectory => Error::IsDirectory,
        ErrorKind::DirectoryNotEmpty => Error::NotEmpty,
        ErrorKind::InvalidInput | ErrorKind::InvalidFilename => Error::Invalid,
        ErrorKind::FileTooLarge => Error::TooLarge,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Error::Full,
        ErrorKind::OutOfMemory => Error::Memory,
        ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => Error::ReadOnly,
        ErrorKind::Unsupported => Error::Unsupported,
        _ => Error::Device,
    }
}

impl FileSystem for Folder<'_> {
    fn root(&self) -> Node {
        ROOT
    }

    /// La libreria standard non dice quanto spazio c'è: un file che non ci sta viene tolto mentre lo si copia.
    fn space(&self) -> Space {
        Space {
            total: u64::MAX,
            free: u64::MAX,
        }
    }

    fn info(&mut self, node: Node) -> Result<Info, Error> {
        let data = fs::metadata(self.path(node)?).map_err(|error| convert(&error))?;
        let modified = data.modified().ok();
        let modified = modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        Ok(Info {
            node,
            kind: if data.is_dir() {
                Kind::Directory
            } else {
                Kind::File
            },
            length: data.len(),
            modified: modified.map_or(0, |time| time.as_secs()),
        })
    }

    fn find(&mut self, _: Node, _: Name<'_>) -> Result<Info, Error> {
        Err(Error::Unsupported)
    }

    fn list(
        &mut self,
        _: Node,
        _: Position,
        _: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
        Err(Error::Unsupported)
    }

    fn create(&mut self, folder: Node, name: Name<'_>, kind: Kind) -> Result<Info, Error> {
        let (path, name) = self.child(folder, name)?;
        let node = Node(self.elements.len() as u64 + 1);
        match kind {
            Kind::File => {
                let mut options = OpenOptions::new();
                let options = options.read(true).write(true).create_new(true);
                let file = options.open(path).map_err(|error| convert(&error))?;
                self.open = Some((node, file));
            }
            Kind::Directory => fs::create_dir(path).map_err(|error| convert(&error))?,
            Kind::Other => return Err(Error::Unsupported),
        }
        self.elements.push((folder, name));
        Ok(Info {
            node,
            kind,
            length: 0,
            modified: 0,
        })
    }

    /// Il contenuto non resta utilizzabile: chi toglie un file, qui, non lo legge più.
    fn remove(&mut self, folder: Node, name: Name<'_>) -> Result<Option<Node>, Error> {
        let (path, _) = self.child(folder, name)?;
        self.open = None;
        fs::remove_file(path).map_err(|error| convert(&error))?;
        Ok(None)
    }

    fn rename(&mut self, _: (Node, Name<'_>), _: (Node, Name<'_>)) -> Result<Option<Node>, Error> {
        Err(Error::Unsupported)
    }

    fn release(&mut self, _: Node) -> Result<(), Error> {
        Ok(())
    }

    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        let file = self.file(node)?;
        let mut read = || {
            file.seek(SeekFrom::Start(position))?;
            let mut count = 0;
            while count < target.len() {
                match file.read(&mut target[count..])? {
                    0 => break,
                    more => count += more,
                }
            }
            Ok(count)
        };
        read().map_err(|error| convert(&error))
    }

    fn write(&mut self, node: Node, position: u64, source: &[u8]) -> Result<(), Error> {
        let file = self.file(node)?;
        let written = file.seek(SeekFrom::Start(position));
        let written = written.and_then(|_| file.write_all(source));
        written.map_err(|error| convert(&error))
    }

    fn set_length(&mut self, node: Node, length: u64) -> Result<(), Error> {
        let file = self.file(node)?;
        file.set_len(length).map_err(|error| convert(&error))
    }

    /// Su NOVA OS rende permanenti tutte le modifiche al volume, non solo quelle di un file.
    fn sync(&mut self) -> Result<(), Error> {
        self.open = None;
        sync(&self.root).map_err(|error| convert(&error))
    }
}

/// Rende permanente il contenuto di una cartella.
pub(crate) fn sync(folder: &Path) -> std::io::Result<()> {
    File::open(folder)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_keep_their_place() {
        let root = std::env::temp_dir().join(format!("nova-riparazione-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let must_stop = AtomicBool::new(false);
        let mut folder = Folder::new(root.clone(), &must_stop);
        let name = |text: &'static str| Name::new(text.as_bytes()).unwrap();
        let inner = folder
            .create(ROOT, name("interna"), Kind::Directory)
            .unwrap();
        let first = folder.create(inner.node, name("uno"), Kind::File).unwrap();
        let second = folder.create(ROOT, name("uno"), Kind::File).unwrap();
        assert_eq!(
            folder.create(ROOT, name("uno"), Kind::File),
            Err(Error::Exists)
        );
        let invalid = Name::new(b"\xff").unwrap();
        assert_eq!(
            folder.create(ROOT, invalid, Kind::File),
            Err(Error::Invalid)
        );
        folder.write(first.node, 3, b"primo").unwrap();
        folder.write(second.node, 0, b"secondo").unwrap();
        folder.set_length(first.node, 10).unwrap();
        folder.sync().unwrap();
        let mut data = [1; 12];
        assert_eq!(folder.read(first.node, 0, &mut data), Ok(10));
        assert_eq!(&data[..10], b"\0\0\0primo\0\0");
        assert_eq!(folder.info(first.node).unwrap().length, 10);
        assert_eq!(fs::read(root.join("uno")).unwrap(), b"secondo");
        assert_eq!(folder.remove(ROOT, name("uno")), Ok(None));
        assert!(!root.join("uno").exists());
        assert!(folder.read(second.node, 0, &mut data).is_err());
        must_stop.store(true, Ordering::Relaxed);
        assert_eq!(folder.read(first.node, 0, &mut data), Err(Error::Device));
        fs::remove_dir_all(root).unwrap();
    }
}
