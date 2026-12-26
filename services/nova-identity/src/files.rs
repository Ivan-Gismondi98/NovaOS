//! File con utenti e gruppi.

use alloc::string::String;
use alloc::vec;

use nova_accounts::Accounts;
use nova_program::files::{Access, Error, FileError, Folder, Options, Refusal};
use nova_rt::ipc::{Channel, Handle};

const FILE: &[u8] = b"account.txt";
/// Copia completa che sostituisce il file in un solo passo.
const NEW: &[u8] = b"account.nuovo";
/// Supera quella di un elenco con il numero massimo di elementi.
const MAX_LENGTH: u64 = 64 << 10;
const TRANSFER: usize = 16 << 10;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Elenco salvato, vuoto solo se il file non esiste.
    pub(crate) fn load(&mut self) -> Result<Accounts, Error> {
        let damaged = Error::Refused(FileError::Damaged.into());
        let (file, info) = match self.0.open(Options::READ, FILE) {
            Ok(opened) => opened,
            Err(Error::Refused(Refusal::File(FileError::NotFound))) => {
                return Ok(Accounts::default());
            }
            Err(error) => return Err(error),
        };
        if info.length > MAX_LENGTH {
            return Err(damaged);
        }
        let mut content = vec![0; info.length as usize];
        let mut done = 0;
        while done < content.len() {
            match self.0.read(file, done as u64, &mut content[done..])? {
                0 => return Err(damaged),
                count => done += count,
            }
        }
        self.0.close(file)?;
        let text = String::from_utf8(content).map_err(|_| damaged)?;
        Accounts::parse(&text).ok_or(damaged)
    }

    /// Dopo un'interruzione resta l'elenco vecchio oppure quello nuovo, sempre per intero.
    pub(crate) fn save(&mut self, accounts: &Accounts) -> Result<(), Error> {
        let options = Options {
            access: Access::ALL,
            create: true,
            truncate: true,
            ..Options::READ
        };
        let (file, _) = self.0.open(options, NEW)?;
        let text = accounts.write();
        let mut done = 0;
        while done < text.len() {
            match self.0.write(file, done as u64, &text.as_bytes()[done..])? {
                0 => return Err(Error::Refused(FileError::Full.into())),
                count => done += count,
            }
        }
        self.0.close(file)?;
        self.0.sync()?;
        self.0.rename(NEW, FILE)?;
        self.0.sync()
    }
}
