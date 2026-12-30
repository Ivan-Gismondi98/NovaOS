//! File con utenti e gruppi.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use nova_accounts::Accounts;
use nova_program::files::{Error, FileError, Folder};
use nova_rt::ipc::{Channel, Handle};

const FILE: &[u8] = b"account.txt";
/// Copia completa che sostituisce il file in un solo passo.
const NEW: &[u8] = b"account.nuovo";
/// Amministratori che installano applicazioni senza riscrivere la password, un numero per riga.
const TRUSTED: &[u8] = b"senza-password.txt";
const NEW_TRUSTED: &[u8] = b"senza-password.nuovo";
/// Supera quella di un elenco con il numero massimo di elementi.
const MAX_LENGTH: usize = 64 << 10;
const TRANSFER: usize = 16 << 10;

pub(crate) struct Files(Folder);

impl Files {
    pub(crate) fn open(folder: Handle) -> Result<Self, Error> {
        Folder::new(Channel(folder), TRANSFER).map(Self)
    }

    /// Elenco salvato, vuoto solo se il file non esiste.
    pub(crate) fn load(&mut self) -> Result<Accounts, Error> {
        let mut content = vec![0; MAX_LENGTH];
        let Some(length) = self.0.read_whole(FILE, &mut content)? else {
            return Ok(Accounts::default());
        };
        let text = str::from_utf8(&content[..length]).ok();
        let accounts = text.and_then(Accounts::parse);
        accounts.ok_or(Error::Refused(FileError::Damaged.into()))
    }

    pub(crate) fn save(&mut self, accounts: &Accounts) -> Result<(), Error> {
        self.0.replace(FILE, NEW, accounts.write().as_bytes())
    }

    /// Vuoto anche se il file è alterato: allora la password torna a servire a tutti.
    pub(crate) fn load_trusted(&mut self) -> Result<Vec<u32>, Error> {
        let mut content = vec![0; MAX_LENGTH];
        let length = match self.0.read_whole(TRUSTED, &mut content) {
            Ok(length) => length.unwrap_or(0),
            Err(Error::Refused(_)) => 0,
            Err(error) => return Err(error),
        };
        let text = str::from_utf8(&content[..length]).unwrap_or_default();
        let users: Result<_, _> = text.lines().map(str::parse).collect();
        Ok(users.unwrap_or_default())
    }

    pub(crate) fn save_trusted(&mut self, users: &[u32]) -> Result<(), Error> {
        let lines: String = users.iter().map(|user| format!("{user}\n")).collect();
        self.0.replace(TRUSTED, NEW_TRUSTED, lines.as_bytes())
    }
}
