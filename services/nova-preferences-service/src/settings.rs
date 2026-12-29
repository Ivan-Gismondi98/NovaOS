//! Preferenze di chi usa il computer e chi le può cambiare.

use alloc::format;
use alloc::string::{String, ToString};

use nova_audit_log::Result as Outcome;
use nova_permissions::Owner;
use nova_preferences::protocol::{Refusal, Request};
use nova_preferences::{Applications, Folders, Gestures, Notifications, Preferences};
use nova_program::files::{Error as FileError, FileError as Kind, Refusal as FileRefusal};
use nova_rt::ipc::{Event, Handle};
use nova_rt::{CallError, Rights};
use nova_service::{Audit, Manager};

use crate::files::{Document, Files, Found};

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

/// Risposta dopo un salvataggio: solo il disco pieno non ferma il servizio.
fn saved(result: Result<(), Problem>) -> Result<Answer, Problem> {
    match result {
        Ok(()) => Ok(DONE),
        Err(Problem::File(FileError::Refused(FileRefusal::File(Kind::Full)))) => {
            Ok(Err(Refusal::Full))
        }
        Err(problem) => Err(problem),
    }
}

pub struct Settings {
    files: Files,
    /// Ultimo utente letto dal disco.
    current: Option<(u32, Preferences)>,
    /// L'ospite non lascia nulla sul disco.
    guest: Preferences,
    guest_applications: Applications,
    guest_notifications: Notifications,
    guest_gestures: Gestures,
    guest_folders: Folders,
    changes: Event,
    audit: Audit,
}

impl Settings {
    pub(crate) fn open(folder: Handle) -> Result<Self, Problem> {
        Ok(Self {
            files: Files::open(folder)?,
            current: None,
            guest: Preferences::default(),
            guest_applications: Applications::initial(),
            guest_notifications: Notifications::default(),
            guest_gestures: Gestures::default(),
            guest_folders: Folders::default(),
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
                    self.guest_applications = Applications::initial();
                    self.guest_notifications = Notifications::default();
                    self.guest_gestures = Gestures::default();
                    self.guest_folders = Folders::default();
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
                    Ok(after) => saved(self.set(owner, after))?,
                    Err(_) => Err(Refusal::Invalid),
                }
            }
            (Client::Session(owner), Request::ReadApplications) => {
                let text = self.applications(manager, owner)?.to_string();
                Ok((Some(text), Attachment::Nothing))
            }
            (Client::Session(owner), Request::SaveApplications(text)) => {
                match Applications::parse(text) {
                    Ok(applications) => saved(self.save_applications(owner, applications))?,
                    Err(_) => Err(Refusal::Invalid),
                }
            }
            (Client::Session(owner), Request::ReadNotifications) => {
                let text = self.notifications(manager, owner)?.to_string();
                Ok((Some(text), Attachment::Nothing))
            }
            (Client::Session(owner), Request::SaveNotifications(text)) => {
                match Notifications::parse(text) {
                    Ok(notifications) => saved(self.save_notifications(owner, notifications))?,
                    Err(_) => Err(Refusal::Invalid),
                }
            }
            (Client::System, Request::ReadGesturesOf(owner))
            | (Client::Session(owner), Request::ReadGestures) => {
                let text = self.gestures(manager, owner)?.to_string();
                Ok((Some(text), Attachment::Nothing))
            }
            (Client::Session(owner), Request::ChangeGestures(text)) => {
                let before = self.gestures(manager, owner)?;
                match before.changed(text) {
                    Ok(after) if after == before => DONE,
                    Ok(after) => saved(self.save_gestures(owner, after))?,
                    Err(_) => Err(Refusal::Invalid),
                }
            }
            (Client::Session(owner), Request::ReadFolders) => {
                let text = self.folders(manager, owner)?.to_string();
                Ok((Some(text), Attachment::Nothing))
            }
            (Client::Session(owner), Request::SaveFolders(text)) => match Folders::parse(text) {
                Ok(folders) => saved(self.save_folders(owner, folders))?,
                Err(_) => Err(Refusal::Invalid),
            },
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
        let parse = |text: &str| Preferences::parse(text).ok();
        let preferences: Preferences = self
            .load(manager, user, Document::Preferences, parse)?
            .unwrap_or_default();
        self.current = Some((user, preferences));
        Ok(preferences)
    }

    /// Legge un file. Uno alterato si mette da parte, e valgono i valori iniziali.
    fn load<T>(
        &mut self,
        manager: &mut Manager,
        user: u32,
        document: Document,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, Problem> {
        Ok(match self.files.load(user, document, parse)? {
            Found::Content(content) => Some(content),
            Found::Nothing => None,
            Found::Damaged => {
                self.files.set_aside(user, document)?;
                let subject = format!("utente-{user}");
                self.audit
                    .record(manager, "preferenze-alterate", &subject, Outcome::Failure);
                None
            }
        })
    }

    fn applications(
        &mut self,
        manager: &mut Manager,
        owner: Owner,
    ) -> Result<Applications, Problem> {
        let Owner::User(user) = owner else {
            return Ok(self.guest_applications.clone());
        };
        // La scrivania le legge una volta sola: non serve conservarle.
        let parse = |text: &str| Applications::parse(text).ok();
        let found = self.load(manager, user, Document::Applications, parse)?;
        Ok(found.unwrap_or_else(Applications::initial))
    }

    fn save_applications(
        &mut self,
        owner: Owner,
        applications: Applications,
    ) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest_applications = applications,
            Owner::User(user) => {
                let text = applications.to_string();
                self.files.save(user, Document::Applications, &text)?;
            }
        }
        Ok(())
    }

    fn notifications(
        &mut self,
        manager: &mut Manager,
        owner: Owner,
    ) -> Result<Notifications, Problem> {
        let Owner::User(user) = owner else {
            return Ok(self.guest_notifications.clone());
        };
        let parse = |text: &str| Notifications::parse(text).ok();
        let found = self.load(manager, user, Document::Notifications, parse)?;
        Ok(found.unwrap_or_default())
    }

    fn save_notifications(
        &mut self,
        owner: Owner,
        notifications: Notifications,
    ) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest_notifications = notifications,
            Owner::User(user) => {
                let text = notifications.to_string();
                self.files.save(user, Document::Notifications, &text)?;
            }
        }
        Ok(())
    }

    fn folders(&mut self, manager: &mut Manager, owner: Owner) -> Result<Folders, Problem> {
        let Owner::User(user) = owner else {
            return Ok(self.guest_folders.clone());
        };
        let parse = |text: &str| Folders::parse(text).ok();
        let found = self.load(manager, user, Document::Folders, parse)?;
        Ok(found.unwrap_or_default())
    }

    fn save_folders(&mut self, owner: Owner, folders: Folders) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest_folders = folders,
            Owner::User(user) => {
                let text = folders.to_string();
                self.files.save(user, Document::Folders, &text)?;
            }
        }
        Ok(())
    }

    fn gestures(&mut self, manager: &mut Manager, owner: Owner) -> Result<Gestures, Problem> {
        let Owner::User(user) = owner else {
            return Ok(self.guest_gestures.clone());
        };
        let parse = |text: &str| Gestures::parse(text).ok();
        let found = self.load(manager, user, Document::Gestures, parse)?;
        Ok(found.unwrap_or_default())
    }

    /// Come [`Self::set`].
    fn save_gestures(&mut self, owner: Owner, gestures: Gestures) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest_gestures = gestures,
            Owner::User(user) => {
                let text = gestures.to_string();
                self.files.save(user, Document::Gestures, &text)?;
            }
        }
        Ok(self.changes.signal()?)
    }

    /// Il cambiamento vale solo dopo che il disco lo ha ricevuto.
    fn set(&mut self, owner: Owner, preferences: Preferences) -> Result<(), Problem> {
        match owner {
            Owner::Guest => self.guest = preferences,
            Owner::User(user) => {
                self.files
                    .save(user, Document::Preferences, &preferences.to_string())?;
                self.current = Some((user, preferences));
            }
        }
        Ok(self.changes.signal()?)
    }
}
