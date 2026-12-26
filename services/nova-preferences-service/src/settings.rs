//! Preferenze di chi usa il computer e chi le può cambiare.

use alloc::format;
use alloc::string::{String, ToString};

use nova_audit_log::Result as Outcome;
use nova_permissions::Owner;
use nova_preferences::Preferences;
use nova_preferences::protocol::{Refusal, Request};
use nova_program::files::{Error as FileError, FileError as Kind, Refusal as FileRefusal};
use nova_rt::ipc::{Event, Handle};
use nova_rt::{CallError, Rights};
use nova_service::{Audit, Manager};

use crate::files::{Files, Found};

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
pub enum Problem {
    /// La cartella non è arrivata.
    Folder,
    File(FileError),
    Call(CallError),
}

impl From<FileError> for Problem {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

impl From<CallError> for Problem {
    fn from(error: CallError) -> Self {
        Self::Call(error)
    }
}

/// Che cosa può fare chi possiede un canale.
#[derive(Clone, Copy, Debug)]
pub enum Client {
    /// Avvia il sistema.
    System,
    /// Servizio di identità.
    Identity,
    /// Sessione di un utente.
    Session(Owner),
}

/// Ciò che accompagna una risposta.
pub(crate) enum Attachment {
    Nothing,
    /// Un canale nuovo.
    Client(Client),
    /// L'avviso dei cambiamenti.
    Event,
}

type Answer = Result<(Option<String>, Attachment), Refusal>;

const DONE: Answer = Ok((None, Attachment::Nothing));

pub struct Settings {
    files: Files,
    /// Ultimo utente letto dal disco.
    current: Option<(u32, Preferences)>,
    /// L'ospite non lascia nulla sul disco.
    guest: Preferences,
    changes: Event,
    audit: Audit,
}

impl Settings {
    pub(crate) fn open(folder: Handle) -> Result<Self, Problem> {
        Ok(Self {
            files: Files::open(folder)?,
            current: None,
            guest: Preferences::default(),
            changes: Event::new()?,
            audit: Audit::default(),
        })
    }

    /// L'avviso, per chi può soltanto attenderlo.
    pub(crate) fn watch(&self) -> Result<Handle, Problem> {
        Ok(self.changes.0.duplicate(Rights::WAIT | Rights::TRANSFER)?)
    }

    pub(crate) fn answer(
        &mut self,
        manager: &mut Manager,
        client: Client,
        request: Request<'_>,
    ) -> Result<Answer, Problem> {
        Ok(match (client, request) {
            (Client::System, Request::Begin(owner)) => {
                if owner == Owner::Guest {
                    self.guest = Preferences::default();
                }
                DONE
            }
            (Client::System, Request::Share(owner)) => {
                Ok((None, Attachment::Client(Client::Session(owner))))
            }
            (Client::System, Request::Watch) => Ok((None, Attachment::Event)),
            (Client::System, Request::ReadOf(owner)) | (Client::Session(owner), Request::Read) => {
                let text = self.get(manager, owner)?.to_string();
                Ok((Some(text), Attachment::Nothing))
            }
            (Client::Session(owner), Request::Change(text)) => {
                let before = self.get(manager, owner)?;
                match before.changed(text) {
                    Ok(after) if after == before => DONE,
                    Ok(after) => match self.set(owner, after) {
                        Ok(()) => DONE,
                        Err(Problem::File(FileError::Refused(FileRefusal::File(Kind::Full)))) => {
                            Err(Refusal::Full)
                        }
                        Err(problem) => return Err(problem),
                    },
                    Err(_) => Err(Refusal::Invalid),
                }
            }
            (Client::Identity, Request::Delete(user)) => {
                self.current.take_if(|(current, _)| *current == user);
                self.files.remove(user)?;
                DONE
            }
            _ => Err(Refusal::Denied),
        })
    }

    fn get(&mut self, manager: &mut Manager, owner: Owner) -> Result<Preferences, Problem> {
        let user = match (owner, self.current) {
            (Owner::Guest, _) => return Ok(self.guest),
            (Owner::User(user), Some((current, preferences))) if user == current => {
                return Ok(preferences);
            }
            (Owner::User(user), _) => user,
        };
        let preferences = match self.files.load(user)? {
            Found::Preferences(preferences) => preferences,
            Found::Nothing => Preferences::default(),
            Found::Damaged => {
                self.files.set_aside(user)?;
                let subject = format!("utente-{user}");
                self.audit
                    .record(manager, "preferenze-alterate", &subject, Outcome::Failure);
                Preferences::default()
            }
        };
        self.current = Some((user, preferences));
        Ok(preferences)
    }

    /// Il cambiamento vale solo dopo che il disco lo ha ricevuto.
    fn set(&mut self, owner: Owner, preferences: Preferences) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest = preferences,
            Owner::User(user) => {
                self.files.save(user, &preferences.to_string())?;
                self.current = Some((user, preferences));
            }
        }
        Ok(self.changes.signal()?)
    }
}
