//! Cartelle personali degli utenti, che la sessione vede come `/dati`.

use alloc::string::ToString;
use alloc::vec::Vec;

use nova_identity_protocol::{Role, User};
use nova_program::files::{
    Access, Error, FileError, Folder, Kind, Options, Position, Refusal, entries,
};
use nova_rt::ipc::Channel;

use crate::Problem;
use crate::volumes::Volumes;

/// Cartella che contiene quelle di tutti gli utenti, ognuna con il numero del proprietario.
const HOMES: &str = "utenti";
const GUEST: &[u8] = b"ospite";
/// Cartelle da eliminare.
const REMOVED: &[u8] = b"eliminate";
const TRANSFER: usize = 16 << 10;

/// Prepara la cartella di un utente e ne restituisce il canale. Quella dell'ospite è sempre vuota.
pub(crate) fn open(volumes: &Volumes, user: &User) -> Result<Channel, Problem> {
    let mut homes = Homes::open(volumes)?;
    let id = user.id.to_string();
    let name = match user.role {
        Role::Guest => {
            homes.discard_guest()?;
            GUEST
        }
        Role::Standard | Role::Administrator => id.as_bytes(),
    };
    homes.create(name)?;
    Ok(homes.0.share(Access::ALL, name)?)
}

/// Elimina ciò che l'ospite ha lasciato.
pub(crate) fn close(volumes: &Volumes, user: &User) -> Result<(), Problem> {
    if user.role == Role::Guest {
        Homes::open(volumes)?.discard_guest()?;
    }
    Ok(())
}

struct Homes(Folder);

impl Homes {
    fn open(volumes: &Volumes) -> Result<Self, Problem> {
        let channel = volumes.open(Access::ALL, HOMES)?;
        Ok(Self(Folder::new(channel, TRANSFER)?))
    }

    fn create(&mut self, name: &[u8]) -> Result<(), Problem> {
        match self.0.create_directory(name) {
            Err(Error::Refused(Refusal::File(FileError::Exists))) => Ok(()),
            result => Ok(result?),
        }
    }

    /// La cartella sparisce in un solo passo, poi se ne elimina il contenuto. Un'interruzione lascia
    /// al massimo qualcosa in [`REMOVED`], che si elimina la volta successiva.
    fn discard_guest(&mut self) -> Result<(), Problem> {
        self.create(REMOVED)?;
        let mut next = 0;
        self.discard(GUEST, &mut next)?;
        // Le cartelle interne passano allo stesso livello: così la profondità non conta, e nessun
        // percorso può diventare troppo lungo.
        loop {
            let folders = self.list(REMOVED)?;
            if folders.is_empty() {
                return Ok(());
            }
            for (name, _) in folders {
                let folder = join(REMOVED, &name);
                loop {
                    let content = self.list(&folder)?;
                    if content.is_empty() {
                        break;
                    }
                    for (name, kind) in content {
                        let path = join(&folder, &name);
                        match kind {
                            Kind::Directory => self.discard(&path, &mut next)?,
                            kind => self.0.remove(kind, &path)?,
                        }
                    }
                }
                self.0.remove(Kind::Directory, &folder)?;
            }
        }
    }

    /// Sposta una cartella in [`REMOVED`], con il primo numero libero a partire da `next`. Se la
    /// cartella non c'è, non fa nulla.
    fn discard(&mut self, path: &[u8], next: &mut u32) -> Result<(), Problem> {
        loop {
            let target = join(REMOVED, next.to_string().as_bytes());
            *next += 1;
            match self.0.rename(path, &target) {
                Err(Error::Refused(Refusal::File(FileError::NotFound))) => return Ok(()),
                Err(Error::Refused(Refusal::File(FileError::Exists | FileError::NotEmpty))) => {}
                result => return Ok(result?),
            }
        }
    }

    /// Una parte degli elementi di una cartella, nessuno solo se è vuota.
    fn list(&mut self, path: &[u8]) -> Result<Vec<(Vec<u8>, Kind)>, Problem> {
        let (directory, _) = self.0.open(Options::READ, path)?;
        let mut found = Vec::new();
        let mut position = Position::Start;
        let mut data = [0; 4 * entries::MAX_ENTRY];
        while found.is_empty() && position != Position::End {
            let length = self.0.list(directory, &mut position, &mut data)?;
            let mut rest = &data[..length];
            while let Some((name, _, kind, next)) = entries::decode(rest) {
                rest = next;
                if name != b"." && name != b".." {
                    found.push((name.to_vec(), kind));
                }
            }
        }
        self.0.close(directory)?;
        Ok(found)
    }
}

fn join(folder: &[u8], name: &[u8]) -> Vec<u8> {
    [folder, name].join(&b'/')
}
