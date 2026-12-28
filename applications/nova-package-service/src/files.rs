//! Cartella delle applicazioni, tramite il servizio dei file.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

use nova_package::PublicKey;
use nova_packages::Storage;
use nova_program::files::{
    Access, Error, FileError, Folder, Kind, Options, Position, Refusal, entries,
};
use nova_rt::ipc::{Channel, Handle};

/// Byte di ogni trasferimento.
const TRANSFER: usize = 256 << 10;
/// Chiave pubblica del progetto NOVA OS, che ogni versione del sistema porta con sé.
const KEY: &str = "chiave.txt";
const KEY_LENGTH: usize = 64;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Chiave del progetto nella cartella degli aggiornamenti. `None` se manca o non è una chiave.
    pub(crate) fn read_key(folder: Handle) -> Result<Option<PublicKey>, Error> {
        let content = Self::open(folder)?.read(KEY, KEY_LENGTH)?;
        let text = content.and_then(|content| String::from_utf8(content).ok());
        Ok(text.and_then(|text| PublicKey::parse(&text)))
    }

    fn kind(&mut self, path: &str) -> Result<Option<Kind>, Error> {
        let Some((file, info)) = found(self.0.open(Options::READ, path.as_bytes()))? else {
            return Ok(None);
        };
        self.0.close(file)?;
        Ok(Some(info.kind))
    }

    fn elements(&mut self, path: &str) -> Result<Vec<(String, Kind)>, Error> {
        let Some((directory, _)) = found(self.0.open(Options::READ, path.as_bytes()))? else {
            return Ok(Vec::new());
        };
        let mut elements = Vec::new();
        let mut position = Position::Start;
        let mut data = vec![0; 64 * entries::MAX_ENTRY];
        while position != Position::End {
            let length = self.0.list(directory, &mut position, &mut data)?;
            let mut rest = &data[..length];
            while let Some((name, _, kind, next)) = entries::decode(rest) {
                rest = next;
                if let Ok(name) = str::from_utf8(name)
                    && !matches!(name, "." | "..")
                {
                    elements.push((name.into(), kind));
                }
            }
        }
        self.0.close(directory)?;
        Ok(elements)
    }
}

/// `None` se l'elemento non esiste.
fn found<T>(result: Result<T, Error>) -> Result<Option<T>, Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Error::Refused(Refusal::File(FileError::NotFound))) => Ok(None),
        Err(error) => Err(error),
    }
}

impl Storage for Files {
    type Error = Error;

    fn exists(&mut self, path: &str) -> Result<bool, Error> {
        Ok(self.kind(path)?.is_some())
    }

    fn read(&mut self, path: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
        let Some((file, info)) = found(self.0.open(Options::READ, path.as_bytes()))? else {
            return Ok(None);
        };
        self.0.close(file)?;
        let length = usize::try_from(info.length).ok();
        let Some(length) = length.filter(|length| info.kind == Kind::File && *length <= limit)
        else {
            return Ok(None);
        };
        let mut content = vec![0; length];
        let read = self.0.read_whole(path.as_bytes(), &mut content)?;
        Ok(read.map(|length| {
            content.truncate(length);
            content
        }))
    }

    fn read_parts(&mut self, path: &str, take: &mut dyn FnMut(&[u8])) -> Result<(), Error> {
        let Some((file, info)) = found(self.0.open(Options::READ, path.as_bytes()))? else {
            return Ok(());
        };
        if info.kind != Kind::File {
            return self.0.close(file);
        }
        let mut part = vec![0; TRANSFER];
        let mut position = 0;
        let mut result = Ok(());
        loop {
            match self.0.read(file, position, &mut part) {
                Ok(0) => break,
                Ok(count) => {
                    take(&part[..count]);
                    position += count as u64;
                }
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        // Un errore di lettura non deve lasciare un file aperto.
        self.0.close(file)?;
        result
    }

    fn list(&mut self, path: &str) -> Result<Vec<String>, Error> {
        let elements = self.elements(path)?;
        Ok(elements.into_iter().map(|(name, _)| name).collect())
    }

    fn create_directory(&mut self, path: &str) -> Result<(), Error> {
        match self.0.create_directory(path.as_bytes()) {
            Err(Error::Refused(Refusal::File(FileError::Exists))) => Ok(()),
            result => result,
        }
    }

    fn append(&mut self, path: &str, data: &[u8]) -> Result<(), Error> {
        let options = Options {
            access: Access {
                read: false,
                write: true,
            },
            create: true,
            append: true,
            ..Options::READ
        };
        let (file, _) = self.0.open(options, path.as_bytes())?;
        let mut done = 0;
        let mut result = Ok(());
        while done < data.len() && result.is_ok() {
            match self.0.write(file, 0, &data[done..]) {
                Ok(0) => result = Err(Error::Refused(FileError::Full.into())),
                Ok(count) => done += count,
                Err(error) => result = Err(error),
            }
        }
        // Un disco pieno non deve lasciare file aperti.
        self.0.close(file)?;
        result
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), Error> {
        let temporary = format!("{path}.parziale");
        self.0.replace(path.as_bytes(), temporary.as_bytes(), data)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Error> {
        self.0.rename(from.as_bytes(), to.as_bytes())
    }

    fn remove(&mut self, path: &str) -> Result<(), Error> {
        let Some(kind) = self.kind(path)? else {
            return Ok(());
        };
        // Cartelle da svuotare: l'ultima è la più interna.
        let mut folders = Vec::new();
        if kind != Kind::Directory {
            return self.0.remove(kind, path.as_bytes());
        }
        folders.push(String::from(path));
        while let Some(folder) = folders.last().cloned() {
            let mut has_folders = false;
            for (name, kind) in self.elements(&folder)? {
                let path = format!("{folder}/{name}");
                if kind == Kind::Directory {
                    folders.push(path);
                    has_folders = true;
                } else {
                    self.0.remove(kind, path.as_bytes())?;
                }
            }
            if !has_folders {
                self.0.remove(Kind::Directory, folder.as_bytes())?;
                folders.pop();
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<(), Error> {
        self.0.sync()
    }
}
