//! Risposte alle richieste, secondo il ruolo di chi le invia.

use alloc::format;
use alloc::vec::Vec;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_permissions::Owner;
use nova_program::files as storage;
use nova_rt::ipc::Handle;
use nova_secrets::{Error, Space, Vault};
use nova_secrets_protocol::{Key, Refusal, Reply, Request, State};
use nova_service::{Audit, Manager};

use crate::files::Files;

/// Tempo tra il controllo della password e l'apertura della sessione.
const UNLOCK_LIFE: Duration = Duration::from_secs(120);

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
pub(crate) enum Problem {
    /// La cartella non è arrivata.
    Folder,
    File(#[expect(dead_code, reason = "compare nel registro")] storage::Error),
}

impl From<storage::Error> for Problem {
    fn from(error: storage::Error) -> Self {
        Self::File(error)
    }
}

/// Che cosa può fare chi possiede un canale.
#[derive(Clone)]
pub(crate) enum Client {
    /// Avvia il sistema.
    System,
    /// Servizio di identità.
    Identity,
    /// Sessione con questo numero.
    Session(u32),
    /// Applicazione avviata da una sessione, o servizio del sistema.
    Application(u32, Space),
}

/// Utente che ha dato la password giusta.
struct Unlocked {
    user: u32,
    /// Chiave che deriva dalla password.
    key: Key,
    /// Assente se la chiave non lo apre.
    vault: Option<Vault>,
    /// Istante in cui si chiude, se nessuna sessione è ancora aperta.
    until: Duration,
}

struct Session {
    id: u32,
    owner: Owner,
    /// Segreti dell'ospite, che non finiscono sul disco.
    temporary: Option<Vault>,
}

pub(crate) struct Secrets {
    files: Files,
    users: Vec<Unlocked>,
    sessions: Vec<Session>,
    last_session: u32,
    audit: Audit,
}

type Answer<'a> = Result<(Reply<'a>, Option<Client>), Refusal>;

const DONE: Answer<'static> = Ok((Reply::Done, None));

fn random(data: &mut [u8]) -> Result<(), Error> {
    nova_rt::random(data).map_err(|_| Error::Random)
}

impl Secrets {
    pub(crate) fn open(folder: Handle) -> Result<Self, Problem> {
        Ok(Self {
            files: Files::open(folder)?,
            users: Vec::new(),
            sessions: Vec::new(),
            last_session: 0,
            audit: Audit::default(),
        })
    }

    pub(crate) fn answer(
        &mut self,
        manager: &mut Manager,
        client: &Client,
        request: Request<'_>,
    ) -> Result<Answer<'_>, Problem> {
        match client {
            Client::Identity => self.answer_identity(manager, request),
            Client::System => Ok(self.answer_system(&request)),
            Client::Session(id) => match request {
                Request::ShareApplication(application) => {
                    Ok(match Space::application(application) {
                        Some(space) => {
                            let client = Client::Application(*id, space);
                            Ok((Reply::Shared, Some(client)))
                        }
                        None => Err(Refusal::Name),
                    })
                }
                Request::Erase => self.erase(manager, *id),
                request => self.use_vault(*id, &Space::Session, request),
            },
            Client::Application(id, space) => self.use_vault(*id, space, request),
        }
    }

    /// Dimentica le chiavi degli utenti senza sessioni.
    pub(crate) fn close_unused(&mut self) {
        let now = nova_rt::now();
        let sessions = &self.sessions;
        self.users.retain(|unlocked| {
            let is_used = |session: &Session| session.owner == Owner::User(unlocked.user);
            now < unlocked.until || sessions.iter().any(is_used)
        });
    }

    fn answer_identity(
        &mut self,
        manager: &mut Manager,
        request: Request<'_>,
    ) -> Result<Answer<'_>, Problem> {
        match request {
            Request::Unlock { user, key } => {
                let result = self.unlock(user, key)?;
                if result == Err(Refusal::Locked) {
                    self.record(manager, "segreti-illeggibili", user, Outcome::Failure);
                }
                Ok(result.map(|()| (Reply::Done, None)))
            }
            Request::AddKey { user, old, new } => {
                let Some(text) = self.files.load(user)? else {
                    // Nessun segreto da conservare.
                    return Ok(DONE);
                };
                let Ok(mut vault) = Vault::open(user, &old, &text) else {
                    return Ok(Err(Refusal::Locked));
                };
                // Resta solo la chiave appena controllata, oltre a quella nuova.
                let kept = vault.keep_only(&old).map_err(|_| Refusal::Locked);
                let added = kept.and_then(|_| Ok(vault.add_key(&new, &mut random)?));
                if let Err(refusal) = added {
                    return Ok(Err(refusal));
                }
                Ok(match vault.write(&mut random) {
                    Ok(text) => {
                        self.files.save(user, &text)?;
                        if let Some(unlocked) = self.unlocked(user) {
                            unlocked.vault = Some(vault);
                        }
                        DONE
                    }
                    Err(error) => Err(error.into()),
                })
            }
            Request::Delete(user) => {
                self.users.retain(|unlocked| unlocked.user != user);
                self.files.remove(user)?;
                self.record(manager, "segreti-eliminati", user, Outcome::Success);
                Ok(DONE)
            }
            _ => Ok(Err(Refusal::Denied)),
        }
    }

    fn record(&mut self, manager: &mut Manager, action: &str, user: u32, outcome: Outcome) {
        let subject = format!("utente-{user}");
        self.audit.record(manager, action, &subject, outcome);
    }

    fn unlocked(&mut self, user: u32) -> Option<&mut Unlocked> {
        self.users.iter_mut().find(|unlocked| unlocked.user == user)
    }

    /// La password è giusta: apre i segreti, o li crea al primo accesso.
    fn unlock(&mut self, user: u32, key: Key) -> Result<Result<(), Refusal>, Problem> {
        let open = self
            .unlocked(user)
            .and_then(|unlocked| unlocked.vault.take());
        let mut vault = match open {
            Some(vault) => Some(vault),
            None => match self.files.load(user)? {
                Some(text) => Vault::open(user, &key, &text).ok(),
                None => match Vault::create(user, &key, &mut random) {
                    Ok(vault) => match self.store(user, &vault)? {
                        Ok(()) => Some(vault),
                        Err(refusal) => return Ok(Err(refusal)),
                    },
                    Err(error) => return Ok(Err(error.into())),
                },
            },
        };
        let has_changed = match &mut vault {
            Some(open) => open.keep_only(&key),
            None => Ok(false),
        };
        match (has_changed, &vault) {
            (Ok(true), Some(open)) => {
                if let Err(refusal) = self.store(user, open)? {
                    return Ok(Err(refusal));
                }
            }
            (Ok(_), _) => {}
            // Erano aperti con una password precedente, che un amministratore ha sostituito.
            (Err(_), _) => vault = None,
        }
        let is_open = vault.is_some();
        self.users.retain(|unlocked| unlocked.user != user);
        self.users.push(Unlocked {
            user,
            key,
            vault,
            until: nova_rt::now() + UNLOCK_LIFE,
        });
        Ok(if is_open {
            Ok(())
        } else {
            Err(Refusal::Locked)
        })
    }

    fn store(&mut self, user: u32, vault: &Vault) -> Result<Result<(), Refusal>, Problem> {
        match vault.write(&mut random) {
            Ok(text) => {
                self.files.save(user, &text)?;
                Ok(Ok(()))
            }
            Err(error) => Ok(Err(error.into())),
        }
    }

    fn open_session(&mut self, owner: Owner) -> Result<u32, Refusal> {
        let id = self.last_session.checked_add(1).ok_or(Refusal::Limit)?;
        self.last_session = id;
        let temporary = match owner {
            // Senza numeri casuali l'ospite resta senza segreti.
            Owner::Guest => Vault::temporary(&mut random).ok(),
            Owner::User(_) => None,
        };
        self.sessions.push(Session {
            id,
            owner,
            temporary,
        });
        Ok(id)
    }

    fn answer_system(&mut self, request: &Request<'_>) -> Answer<'static> {
        match request {
            Request::OpenSession(owner) => {
                let id = self.open_session(*owner)?;
                Ok((Reply::Session(id), Some(Client::Session(id))))
            }
            Request::OpenService { user, name } => {
                let space = Space::service(name).ok_or(Refusal::Name)?;
                let id = self.open_session(Owner::User(*user))?;
                Ok((Reply::Session(id), Some(Client::Application(id, space))))
            }
            Request::CloseSession(id) => {
                let position = self.sessions.iter().position(|session| session.id == *id);
                let session = self
                    .sessions
                    .swap_remove(position.ok_or(Refusal::NotFound)?);
                if let Owner::User(user) = session.owner
                    && self
                        .sessions
                        .iter()
                        .all(|other| other.owner != session.owner)
                {
                    self.users.retain(|unlocked| unlocked.user != user);
                }
                DONE
            }
            _ => Err(Refusal::Denied),
        }
    }

    /// Segreti di una sessione, e numero dell'utente se vanno salvati.
    fn vault(&mut self, session: u32) -> Result<(&mut Vault, Option<u32>), State> {
        let mut sessions = self.sessions.iter_mut();
        let session = sessions.find(|other| other.id == session);
        match session.ok_or(State::Locked)? {
            Session {
                owner: Owner::Guest,
                temporary,
                ..
            } => temporary
                .as_mut()
                .map(|vault| (vault, None))
                .ok_or(State::Locked),
            Session {
                owner: Owner::User(user),
                ..
            } => {
                let mut users = self.users.iter_mut();
                let unlocked = users.find(|unlocked| unlocked.user == *user);
                let vault = unlocked.ok_or(State::Locked)?.vault.as_mut();
                let vault = vault.ok_or(State::Unreadable)?;
                Ok((vault, Some(*user)))
            }
        }
    }

    fn use_vault(
        &mut self,
        session: u32,
        space: &Space,
        request: Request<'_>,
    ) -> Result<Answer<'_>, Problem> {
        if request == Request::Status {
            let state = self
                .vault(session)
                .map_or_else(|state| state, |_| State::Open);
            return Ok(Ok((Reply::State(state), None)));
        }
        if matches!(request, Request::Get(_) | Request::GetName(_)) {
            return Ok(self.read(session, space, &request));
        }
        let Ok((vault, user)) = self.vault(session) else {
            return Ok(Err(Refusal::Locked));
        };
        // Una modifica vale solo dopo essere stata salvata.
        let mut changed = vault.clone();
        let result = match request {
            Request::Put { name, value } => changed.put(space, name, value),
            Request::Remove(name) => changed.remove(space, name),
            _ => return Ok(Err(Refusal::Denied)),
        };
        if let Err(error) = result {
            return Ok(Err(error.into()));
        }
        if let Some(user) = user
            && let Err(refusal) = self.store(user, &changed)?
        {
            return Ok(Err(refusal));
        }
        if let Ok((vault, _)) = self.vault(session) {
            *vault = changed;
        }
        Ok(DONE)
    }

    fn read(&mut self, session: u32, space: &Space, request: &Request<'_>) -> Answer<'_> {
        let (vault, _) = self.vault(session).map_err(|_| Refusal::Locked)?;
        let reply = match request {
            Request::Get(name) => vault.get(space, name).map(Reply::Value),
            Request::GetName(index) => vault.name(space, *index as usize).map(Reply::Name),
            _ => None,
        };
        reply.map(|reply| (reply, None)).ok_or(Refusal::NotFound)
    }

    /// Ricomincia senza segreti.
    fn erase(&mut self, manager: &mut Manager, session: u32) -> Result<Answer<'_>, Problem> {
        let mut sessions = self.sessions.iter_mut();
        let Some(session) = sessions.find(|other| other.id == session) else {
            return Ok(Err(Refusal::Denied));
        };
        let user = match session.owner {
            Owner::User(user) => user,
            Owner::Guest => {
                session.temporary = Vault::temporary(&mut random).ok();
                return Ok(DONE);
            }
        };
        let Some(unlocked) = self.unlocked(user) else {
            return Ok(Err(Refusal::Locked));
        };
        let vault = match Vault::create(user, &unlocked.key, &mut random) {
            Ok(vault) => vault,
            Err(error) => return Ok(Err(error.into())),
        };
        if let Err(refusal) = self.store(user, &vault)? {
            return Ok(Err(refusal));
        }
        if let Some(unlocked) = self.unlocked(user) {
            unlocked.vault = Some(vault);
        }
        self.record(manager, "segreti-eliminati", user, Outcome::Success);
        Ok(DONE)
    }
}
