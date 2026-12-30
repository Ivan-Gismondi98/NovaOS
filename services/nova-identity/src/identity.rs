//! Risposte alle richieste, secondo il ruolo di chi le invia.

use alloc::vec::Vec;
use core::time::Duration;

use nova_accounts::{Accounts, Error, Password, PasswordError, SALT, Throttle, UserKey};
use nova_audit_log::Result as Outcome;
use nova_identity_protocol::{
    ADMINISTRATION, GUEST, GUEST_NAME, Refusal, Reply, Request, Role, Ticket, User,
};
use nova_program::files;
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::Request as Secret;
use nova_service::{Audit, Manager};

use crate::files::Files;
use crate::preferences;
use crate::secrets::Link;

/// Tempo per usare un [`Ticket`].
const TICKET_LIFE: Duration = Duration::from_secs(60);
/// Biglietti in attesa di essere usati, per ogni [`Purpose`].
const MAX_TICKETS: usize = 8;
/// Oggetto delle operazioni su un nome che non esiste: potrebbe essere una password scritta nel posto
/// sbagliato.
const UNKNOWN: &str = "sconosciuto";

/// Errore dopo il quale il servizio deve ripartire.
#[derive(Debug)]
pub(crate) enum Problem {
    /// La cartella non è arrivata.
    Folder,
    File(#[expect(dead_code, reason = "compare nel registro")] files::Error),
}

impl From<files::Error> for Problem {
    fn from(error: files::Error) -> Self {
        Self::File(error)
    }
}

/// Che cosa può fare chi possiede un canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Client {
    /// Avvia il sistema.
    System,
    /// Installa le applicazioni o una versione del sistema per conto degli amministratori.
    Packages,
    /// Servizio dei permessi.
    Permissions,
    /// Servizio dell'orologio.
    Clock,
    /// Servizio della VPN.
    Vpn,
    /// Chiede nome e password.
    Login,
    /// Sessione aperta dell'utente con questo numero.
    Session(u32),
    /// Amministratore con questo numero, fino all'istante indicato.
    Administrator(u32, Duration),
}

/// A che cosa serve un biglietto: non vale per altro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Session,
    Installation,
    /// Installare senza rimuovere, da chi non ha riscritto la password.
    Download,
    Firewall,
    Clock,
    Vpn,
    Device,
}

struct Pending {
    ticket: Ticket,
    purpose: Purpose,
    user: u32,
    until: Duration,
}

pub(crate) struct Identity {
    files: Files,
    accounts: Accounts,
    /// Amministratori che installano senza riscrivere la password.
    trusted: Vec<u32>,
    throttle: Throttle,
    pending: Vec<Pending>,
    audit: Audit,
    secrets: Link,
}

type Answer = (Reply, Option<Client>);

impl Identity {
    pub(crate) fn open(folder: Handle) -> Result<Self, Problem> {
        let mut files = Files::open(folder)?;
        Ok(Self {
            accounts: files.load()?,
            trusted: files.load_trusted()?,
            files,
            throttle: Throttle::default(),
            pending: Vec::new(),
            audit: Audit::default(),
            secrets: Link::default(),
        })
    }

    pub(crate) fn answer(
        &mut self,
        manager: &mut Manager,
        client: &Client,
        request: Request<'_>,
    ) -> Result<Answer, Problem> {
        let result = match *client {
            Client::System => self.answer_system(manager, request),
            Client::Packages => match request {
                Request::RedeemInstallation(ticket) => {
                    self.redeem_administrator(ticket, Purpose::Installation)
                }
                Request::RedeemDownload(ticket) => {
                    self.redeem_administrator(ticket, Purpose::Download)
                }
                _ => Err(Refusal::Denied),
            },
            Client::Permissions => match request {
                Request::RedeemFirewall(ticket) => {
                    self.redeem_administrator(ticket, Purpose::Firewall)
                }
                _ => Err(Refusal::Denied),
            },
            Client::Clock => match request {
                Request::RedeemClock(ticket) => self.redeem_administrator(ticket, Purpose::Clock),
                _ => Err(Refusal::Denied),
            },
            Client::Vpn => match request {
                Request::RedeemVpn(ticket) => self.redeem_administrator(ticket, Purpose::Vpn),
                _ => Err(Refusal::Denied),
            },
            Client::Login => self.answer_login(manager, request)?,
            Client::Session(user) => self.answer_session(manager, user, request)?,
            Client::Administrator(user, until) => {
                if self.is_administrator(user, until) {
                    let reply = self.administer(manager, user, request)?;
                    reply.map(|reply| (reply, None))
                } else {
                    Err(Refusal::Denied)
                }
            }
        };
        Ok(result.unwrap_or_else(|refusal| (Reply::Refused(refusal), None)))
    }

    /// I diritti si controllano a ogni richiesta: può non essere più amministratore.
    fn is_administrator(&self, user: u32, until: Duration) -> bool {
        let account = self.accounts.get(user);
        account.is_some_and(|account| account.user.role == Role::Administrator)
            && nova_rt::now() < until
    }

    /// Canale da cui leggere il registro delle operazioni. Resta anche ciò che un amministratore ha letto.
    pub(crate) fn open_log(
        &mut self,
        manager: &mut Manager,
        client: &Client,
    ) -> Result<Channel, Refusal> {
        let Client::Administrator(user, until) = *client else {
            return Err(Refusal::Denied);
        };
        if !self.is_administrator(user, until) {
            return Err(Refusal::Denied);
        }
        let account = self.accounts.get(user).ok_or(Refusal::Denied)?;
        let name = account.user.name.clone();
        let log = self.audit.open(manager);
        let result = if log.is_some() {
            Outcome::Success
        } else {
            Outcome::Failure
        };
        self.audit.record(manager, "registro-letto", &name, result);
        log.ok_or(Refusal::Unavailable)
    }

    fn answer_system(
        &mut self,
        manager: &mut Manager,
        request: Request<'_>,
    ) -> Result<Answer, Refusal> {
        match request {
            Request::ShareLogin => Ok((Reply::Shared, Some(Client::Login))),
            Request::OpenGuest => {
                self.audit
                    .record(manager, "accesso", GUEST_NAME, Outcome::Success);
                Ok((Reply::Session(guest()), Some(Client::Session(GUEST))))
            }
            Request::Redeem(ticket) => {
                let user = self.redeem(ticket, Purpose::Session)?;
                let user = if user == GUEST {
                    guest()
                } else {
                    let account = self.accounts.get(user);
                    account.ok_or(Refusal::NotFound)?.user.clone()
                };
                let session = Client::Session(user.id);
                Ok((Reply::Session(user), Some(session)))
            }
            Request::RedeemDevice(ticket) => self.redeem_administrator(ticket, Purpose::Device),
            _ => Err(Refusal::Denied),
        }
    }

    /// Amministratore che ha chiesto il biglietto.
    fn redeem_administrator(
        &mut self,
        ticket: Ticket,
        purpose: Purpose,
    ) -> Result<Answer, Refusal> {
        let user = self.redeem(ticket, purpose)?;
        let user = &self.accounts.get(user).ok_or(Refusal::NotFound)?.user;
        // Può non essere più amministratore.
        if user.role != Role::Administrator {
            return Err(Refusal::Denied);
        }
        Ok((Reply::User(user.clone()), None))
    }

    fn answer_login(
        &mut self,
        manager: &mut Manager,
        request: Request<'_>,
    ) -> Result<Result<Answer, Refusal>, Problem> {
        let user = match request {
            Request::Status => {
                let answer = Reply::Answer(!self.accounts.users().is_empty());
                return Ok(Ok((answer, None)));
            }
            Request::SetUp { name, password } => {
                if !self.accounts.users().is_empty() {
                    self.audit
                        .record(manager, "account-creato", UNKNOWN, Outcome::Denied);
                    return Ok(Err(Refusal::Denied));
                }
                let role = Role::Administrator;
                match self.create_user(manager, name, password, role)? {
                    Ok((user, key)) => {
                        self.unlock(manager, user.id, key);
                        user
                    }
                    Err(refusal) => return Ok(Err(refusal)),
                }
            }
            Request::LogInAsGuest => {
                self.audit
                    .record(manager, "accesso", GUEST_NAME, Outcome::Success);
                guest()
            }
            Request::LogIn { name, password } => {
                match self.check(manager, "accesso", name, password) {
                    Ok(user) => user,
                    Err(refusal) => return Ok(Err(refusal)),
                }
            }
            _ => return Ok(Err(Refusal::Denied)),
        };
        Ok(self
            .issue(user.id, Purpose::Session)
            .map(|ticket| (Reply::Ticket(ticket), None)))
    }

    fn issue(&mut self, user: u32, purpose: Purpose) -> Result<Ticket, Refusal> {
        let now = nova_rt::now();
        self.pending.retain(|pending| now < pending.until);
        let same = self.pending.iter().filter(|known| known.purpose == purpose);
        if same.count() == MAX_TICKETS {
            return Err(Refusal::Limit);
        }
        let ticket = Ticket(random()?);
        self.pending.push(Pending {
            ticket,
            purpose,
            user,
            until: now + TICKET_LIFE,
        });
        Ok(ticket)
    }

    /// Utente a cui è stato rilasciato il biglietto, che da ora non vale più.
    fn redeem(&mut self, ticket: Ticket, purpose: Purpose) -> Result<u32, Refusal> {
        let now = nova_rt::now();
        self.pending.retain(|pending| now < pending.until);
        let mut pending = self.pending.iter();
        let position = pending.position(|known| (known.ticket, known.purpose) == (ticket, purpose));
        Ok(self
            .pending
            .swap_remove(position.ok_or(Refusal::Wrong)?)
            .user)
    }

    fn answer_session(
        &mut self,
        manager: &mut Manager,
        user: u32,
        request: Request<'_>,
    ) -> Result<Result<Answer, Refusal>, Problem> {
        if user == GUEST {
            return Ok(match request {
                Request::WhoAmI => Ok((Reply::User(guest()), None)),
                _ => Err(Refusal::Denied),
            });
        }
        let Some(account) = self.accounts.get(user) else {
            return Ok(Err(Refusal::NotFound));
        };
        let User { role, ref name, .. } = account.user;
        let name = name.clone();
        let result = match request {
            Request::WhoAmI => Ok((Reply::User(account.user.clone()), None)),
            Request::Verify { password } => self
                .check(manager, "sblocco", &name, password)
                .map(|_| (Reply::Done, None)),
            Request::ChangePassword { old, new } => {
                let action = "password-modificata";
                match self.verify(manager, action, &name, old) {
                    Ok((user, old)) => {
                        let result = self.change_password(manager, &user, &old, new)?;
                        self.audit.record(manager, action, &name, outcome(&result));
                        result.map(|()| (Reply::Done, None))
                    }
                    Err(refusal) => Err(refusal),
                }
            }
            Request::AsksPassword => Ok((Reply::Answer(!self.is_trusted(user)), None)),
            Request::AuthorizeDownload if self.is_trusted(user) => self
                .issue(user, Purpose::Download)
                .map(|ticket| (Reply::Ticket(ticket), None)),
            Request::Administer { .. } if role != Role::Administrator => {
                self.audit
                    .record(manager, "amministrazione", &name, Outcome::Denied);
                Err(Refusal::Denied)
            }
            Request::Administer { password } => self
                .check(manager, "amministrazione", &name, password)
                .map(|_| {
                    let until = nova_rt::now() + ADMINISTRATION;
                    (Reply::Shared, Some(Client::Administrator(user, until)))
                }),
            _ => Err(Refusal::Denied),
        };
        Ok(result)
    }

    /// Il ruolo si controlla ogni volta: il numero può restare nell'elenco se il computer si spegne nel momento sbagliato.
    fn is_trusted(&self, user: u32) -> bool {
        let account = self.accounts.get(user);
        account.is_some_and(|account| account.user.role == Role::Administrator)
            && self.trusted.contains(&user)
    }

    fn set_trusted(&mut self, user: u32, is_trusted: bool) -> Result<(), Problem> {
        if self.trusted.contains(&user) == is_trusted {
            return Ok(());
        }
        let mut trusted = self.trusted.clone();
        trusted.retain(|known| *known != user);
        if is_trusted {
            trusted.push(user);
        }
        self.files.save_trusted(&trusted)?;
        self.trusted = trusted;
        Ok(())
    }

    fn administer(
        &mut self,
        manager: &mut Manager,
        administrator: u32,
        request: Request<'_>,
    ) -> Result<Result<Reply, Refusal>, Problem> {
        let (action, subject) = match request {
            Request::AuthorizeInstallation => {
                let ticket = self.issue(administrator, Purpose::Installation);
                return Ok(ticket.map(Reply::Ticket));
            }
            Request::AuthorizeFirewall => {
                let ticket = self.issue(administrator, Purpose::Firewall);
                return Ok(ticket.map(Reply::Ticket));
            }
            Request::AuthorizeClock => {
                let ticket = self.issue(administrator, Purpose::Clock);
                return Ok(ticket.map(Reply::Ticket));
            }
            Request::AuthorizeVpn => {
                let ticket = self.issue(administrator, Purpose::Vpn);
                return Ok(ticket.map(Reply::Ticket));
            }
            Request::AuthorizeDevice => {
                let ticket = self.issue(administrator, Purpose::Device);
                return Ok(ticket.map(Reply::Ticket));
            }
            Request::SetAsksPassword(asks) => {
                let account = self.accounts.get(administrator);
                let name = account.map_or(UNKNOWN.into(), |account| account.user.name.clone());
                self.set_trusted(administrator, !asks)?;
                let action = if asks {
                    "password-per-installare"
                } else {
                    "installa-senza-password"
                };
                self.audit.record(manager, action, &name, Outcome::Success);
                return Ok(Ok(Reply::Done));
            }
            Request::GetUser(index) => {
                let account = self.accounts.users().get(index as usize);
                let user = account.map(|account| Reply::User(account.user.clone()));
                return Ok(user.ok_or(Refusal::NotFound));
            }
            Request::GetGroup(index) => {
                let group = self.accounts.groups().get(index as usize);
                let group = group.map(|group| Reply::Group {
                    id: group.id,
                    name: group.name.clone(),
                });
                return Ok(group.ok_or(Refusal::NotFound));
            }
            Request::IsMember { group, user } => {
                let mut groups = self.accounts.groups().iter();
                let group = groups.find(|known| known.name == group);
                let answer = group.zip(self.accounts.find(user)).map(|(group, account)| {
                    Reply::Answer(group.members.contains(&account.user.id))
                });
                return Ok(answer.ok_or(Refusal::NotFound));
            }
            Request::CreateUser {
                name,
                password,
                role,
            } => {
                let user = self.create_user(manager, name, password, role)?;
                return Ok(user.map(|(user, _)| Reply::User(user)));
            }
            Request::DeleteUser { name } => ("account-eliminato", name),
            Request::SetRole { name, .. } => ("ruolo-modificato", name),
            Request::SetPassword { name, .. } => ("password-sostituita", name),
            Request::CreateGroup { name } => ("gruppo-creato", name),
            Request::DeleteGroup { name } => ("gruppo-eliminato", name),
            Request::AddMember { user, .. } => ("membro-aggiunto", user),
            Request::RemoveMember { user, .. } => ("membro-tolto", user),
            _ => return Ok(Err(Refusal::Denied)),
        };
        let result = match request {
            Request::DeleteUser { name } => {
                let id = self.accounts.find(name).map(|account| account.user.id);
                let result = self.change(|accounts| accounts.delete_user(name))?;
                if let (Ok(()), Some(id)) = (result, id) {
                    self.set_trusted(id, false)?;
                }
                if let (Ok(()), Some(id)) = (result, id)
                    && self.secrets.send(manager, &Secret::Delete(id)) != Some(Ok(()))
                {
                    let _ = nova_rt::log_format(format_args!("Segreti di {id} non eliminati"));
                }
                if let (Ok(()), Some(id)) = (result, id)
                    && !preferences::delete(manager, id)
                {
                    let _ = nova_rt::log_format(format_args!("Preferenze di {id} non eliminate"));
                }
                result
            }
            Request::SetRole { name, role } => {
                let id = self.accounts.find(name).map(|account| account.user.id);
                let result = self.change(|accounts| accounts.set_role(name, role))?;
                // Chi torna amministratore ricomincia con la password.
                if let (Ok(()), Some(id), false) = (result, id, role == Role::Administrator) {
                    self.set_trusted(id, false)?;
                }
                result
            }
            Request::SetPassword { name, password } => match new_password(name, password) {
                // Senza la password precedente i segreti di questo utente restano chiusi.
                Ok((password, _)) => self.set_password(name, password)?,
                Err(refusal) => Err(refusal),
            },
            Request::CreateGroup { name } => {
                self.change(|accounts| accounts.create_group(name).map(drop))?
            }
            Request::DeleteGroup { name } => self.change(|accounts| accounts.delete_group(name))?,
            Request::AddMember { group, user } => {
                self.change(|accounts| accounts.add_member(group, user))?
            }
            Request::RemoveMember { group, user } => {
                self.change(|accounts| accounts.remove_member(group, user))?
            }
            _ => Err(Refusal::Denied),
        };
        // Un nome rifiutato può essere qualsiasi testo.
        let subject = match result {
            Err(Refusal::Name | Refusal::NotFound) => UNKNOWN,
            _ => subject,
        };
        self.audit
            .record(manager, action, subject, outcome(&result));
        Ok(result.map(|()| Reply::Done))
    }

    fn create_user(
        &mut self,
        manager: &mut Manager,
        name: &str,
        password: &str,
        role: Role,
    ) -> Result<Result<(User, UserKey), Refusal>, Problem> {
        if let Err(error) = self.accounts.check_name(name) {
            return Ok(Err(error.into()));
        }
        let (password, key) = match new_password(name, password) {
            Ok(password) => password,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let result = self.change(|accounts| accounts.create_user(name, role, password))?;
        self.audit
            .record(manager, "account-creato", name, outcome(&result));
        Ok(result.and_then(|id| {
            let account = self.accounts.get(id).ok_or(Refusal::NotFound)?;
            Ok((account.user.clone(), key))
        }))
    }

    fn set_password(
        &mut self,
        name: &str,
        password: Password,
    ) -> Result<Result<(), Refusal>, Problem> {
        self.throttle.succeeded(name);
        self.change(|accounts| accounts.set_password(name, password))
    }

    /// Cambia la password di chi conosce la precedente, senza perdere i suoi segreti.
    fn change_password(
        &mut self,
        manager: &mut Manager,
        user: &User,
        old: &UserKey,
        text: &str,
    ) -> Result<Result<(), Refusal>, Problem> {
        let (password, key) = match new_password(&user.name, text) {
            Ok(password) => password,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // Un'interruzione prima o dopo il salvataggio lascia una chiave valida: fino al prossimo
        // controllo della password i segreti si aprono con entrambe.
        let request = Secret::AddKey {
            user: user.id,
            old: old.clone(),
            new: key.clone(),
        };
        match self.secrets.send(manager, &request) {
            // Se erano già illeggibili non c'è nulla da conservare.
            Some(Ok(()) | Err(nova_secrets_client::Refusal::Locked)) => {}
            _ => return Ok(Err(Refusal::Unavailable)),
        }
        let result = self.set_password(&user.name, password)?;
        if result.is_ok() {
            self.unlock(manager, user.id, key);
        }
        Ok(result)
    }

    /// Permette al servizio dei segreti di aprire quelli dell'utente. Se non è disponibile l'accesso
    /// riesce lo stesso.
    fn unlock(&mut self, manager: &mut Manager, user: u32, key: UserKey) {
        let result = self.secrets.send(manager, &Secret::Unlock { user, key });
        if result != Some(Ok(())) {
            let _ = nova_rt::log_format(format_args!("Segreti di {user} non aperti: {result:?}"));
        }
    }

    /// Una modifica vale solo dopo essere stata salvata.
    fn change<T>(
        &mut self,
        change: impl FnOnce(&mut Accounts) -> Result<T, Error>,
    ) -> Result<Result<T, Refusal>, Problem> {
        let mut accounts = self.accounts.clone();
        match change(&mut accounts) {
            Ok(value) => {
                self.files.save(&accounts)?;
                self.accounts = accounts;
                Ok(Ok(value))
            }
            Err(error) => Ok(Err(error.into())),
        }
    }

    /// Controlla una password e registra l'esito.
    fn check(
        &mut self,
        manager: &mut Manager,
        action: &str,
        name: &str,
        text: &str,
    ) -> Result<User, Refusal> {
        let (user, key) = self.verify(manager, action, name, text)?;
        self.unlock(manager, user.id, key);
        self.audit
            .record(manager, action, &user.name, Outcome::Success);
        Ok(user)
    }

    /// Controlla una password e registra gli errori. Tempi e risposte non rivelano se il nome esiste.
    fn verify(
        &mut self,
        manager: &mut Manager,
        action: &str,
        name: &str,
        text: &str,
    ) -> Result<(User, UserKey), Refusal> {
        let account = self.accounts.find(name).cloned();
        let subject = account
            .as_ref()
            .map_or(UNKNOWN, |account| &account.user.name);
        let delay = self.throttle.delay(name, nova_rt::now());
        if !delay.is_zero() {
            self.audit.record(manager, action, subject, Outcome::Denied);
            let seconds = delay.as_secs() + u64::from(delay.subsec_nanos() > 0);
            return Err(Refusal::Blocked(seconds as u32));
        }
        let unknown = Password::unknown();
        let password = account
            .as_ref()
            .map_or(&unknown, |account| &account.password);
        let key = password.verify(text).map_err(Refusal::from)?;
        match (&account, key) {
            (Some(account), Some(key)) => {
                self.throttle.succeeded(name);
                Ok((account.user.clone(), key))
            }
            _ => {
                self.throttle.failed(name, nova_rt::now());
                self.audit
                    .record(manager, action, subject, Outcome::Failure);
                Err(Refusal::Wrong)
            }
        }
    }
}

fn guest() -> User {
    User {
        id: GUEST,
        role: Role::Guest,
        name: GUEST_NAME.into(),
    }
}

fn new_password(name: &str, text: &str) -> Result<(Password, UserKey), Refusal> {
    let salt: [u8; SALT] = random()?;
    Password::new(name, text, salt).map_err(|error: PasswordError| error.into())
}

fn random<const N: usize>() -> Result<[u8; N], Refusal> {
    let mut data = [0; N];
    nova_rt::random(&mut data).map_err(|_| Refusal::Unavailable)?;
    Ok(data)
}

fn outcome<T>(result: &Result<T, Refusal>) -> Outcome {
    match result {
        Ok(_) => Outcome::Success,
        Err(Refusal::Denied) => Outcome::Denied,
        Err(_) => Outcome::Failure,
    }
}
