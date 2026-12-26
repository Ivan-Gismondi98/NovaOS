//! Elenco di utenti e gruppi, con le regole per modificarlo e il formato del file.
//!
//! Il file è un testo, con una riga per elemento:
//!
//! ```text
//! nova-account 1 1002
//! utente 1000 mario amministratore argon2id,19456,2,<sale>,<risultato>
//! gruppo 1001 famiglia 1000
//! ```
//!
//! La prima riga indica versione del formato e prossimo numero libero: i numeri non si riusano, così un
//! utente nuovo non eredita ciò che apparteneva a uno eliminato.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_identity_protocol::{FIRST_ID, GUEST_NAME, Refusal, Role, User};
use nova_supervision::is_valid_name;

use crate::{Password, PasswordError};

/// Utenti e gruppi, insieme.
pub const MAX_ACCOUNTS: usize = 64;
const HEADER: &str = "nova-account 1 ";
/// Nomi usati dal sistema, che confonderebbero chi legge il registro delle operazioni.
const RESERVED: [&str; 4] = [GUEST_NAME, "sistema", "sconosciuto", "amministratore"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Name,
    Exists,
    NotFound,
    LastAdministrator,
    Limit,
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        match error {
            Error::Name => Self::Name,
            Error::Exists => Self::Exists,
            Error::NotFound => Self::NotFound,
            Error::LastAdministrator => Self::LastAdministrator,
            Error::Limit => Self::Limit,
        }
    }
}

impl From<PasswordError> for Refusal {
    fn from(error: PasswordError) -> Self {
        match error {
            PasswordError::Unsuitable => Self::Password,
            PasswordError::Memory => Self::Unavailable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub user: User,
    pub password: Password,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: u32,
    pub name: String,
    /// Numeri degli utenti.
    pub members: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accounts {
    /// In ordine di numero.
    users: Vec<Account>,
    groups: Vec<Group>,
    next: u32,
}

impl Default for Accounts {
    fn default() -> Self {
        Self {
            users: Vec::new(),
            groups: Vec::new(),
            next: FIRST_ID,
        }
    }
}

impl Accounts {
    #[must_use]
    pub fn users(&self) -> &[Account] {
        &self.users
    }

    #[must_use]
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Account> {
        self.users.iter().find(|account| account.user.name == name)
    }

    #[must_use]
    pub fn get(&self, id: u32) -> Option<&Account> {
        self.users.iter().find(|account| account.user.id == id)
    }

    fn user_mut(&mut self, name: &str) -> Result<&mut Account, Error> {
        let mut users = self.users.iter_mut();
        users
            .find(|account| account.user.name == name)
            .ok_or(Error::NotFound)
    }

    fn group_mut(&mut self, name: &str) -> Result<&mut Group, Error> {
        let mut groups = self.groups.iter_mut();
        groups
            .find(|group| group.name == name)
            .ok_or(Error::NotFound)
    }

    /// Controlla se un nome nuovo si può usare. Utenti e gruppi non possono avere lo stesso.
    pub fn check_name(&self, name: &str) -> Result<(), Error> {
        if !is_valid_name(name) || RESERVED.contains(&name) {
            return Err(Error::Name);
        }
        if self.find(name).is_some() || self.groups.iter().any(|group| group.name == name) {
            return Err(Error::Exists);
        }
        if self.users.len() + self.groups.len() >= MAX_ACCOUNTS {
            return Err(Error::Limit);
        }
        Ok(())
    }

    fn take_id(&mut self) -> Result<u32, Error> {
        let id = self.next;
        self.next = id.checked_add(1).ok_or(Error::Limit)?;
        Ok(id)
    }

    /// Crea un utente e ne restituisce il numero. `role` non può essere [`Role::Guest`].
    pub fn create_user(
        &mut self,
        name: &str,
        role: Role,
        password: Password,
    ) -> Result<u32, Error> {
        self.check_name(name)?;
        if role == Role::Guest {
            return Err(Error::Name);
        }
        let id = self.take_id()?;
        self.users.push(Account {
            user: User {
                id,
                role,
                name: name.into(),
            },
            password,
        });
        Ok(id)
    }

    /// Fallisce se `name` è l'unico amministratore.
    fn check_not_last(&self, name: &str) -> Result<(), Error> {
        let account = self.find(name).ok_or(Error::NotFound)?;
        let administrators = self.users.iter();
        let count = administrators
            .filter(|account| account.user.role == Role::Administrator)
            .count();
        if account.user.role == Role::Administrator && count == 1 {
            return Err(Error::LastAdministrator);
        }
        Ok(())
    }

    /// Elimina un utente, che esce anche dai gruppi.
    pub fn delete_user(&mut self, name: &str) -> Result<(), Error> {
        self.check_not_last(name)?;
        let id = self.user_mut(name)?.user.id;
        self.users.retain(|account| account.user.id != id);
        for group in &mut self.groups {
            group.members.retain(|member| *member != id);
        }
        Ok(())
    }

    pub fn set_role(&mut self, name: &str, role: Role) -> Result<(), Error> {
        if role == Role::Guest {
            return Err(Error::Name);
        }
        if role != Role::Administrator {
            self.check_not_last(name)?;
        }
        self.user_mut(name)?.user.role = role;
        Ok(())
    }

    pub fn set_password(&mut self, name: &str, password: Password) -> Result<(), Error> {
        self.user_mut(name)?.password = password;
        Ok(())
    }

    pub fn create_group(&mut self, name: &str) -> Result<u32, Error> {
        self.check_name(name)?;
        let id = self.take_id()?;
        self.groups.push(Group {
            id,
            name: name.into(),
            members: Vec::new(),
        });
        Ok(id)
    }

    pub fn delete_group(&mut self, name: &str) -> Result<(), Error> {
        self.group_mut(name)?;
        self.groups.retain(|group| group.name != name);
        Ok(())
    }

    pub fn add_member(&mut self, group: &str, user: &str) -> Result<(), Error> {
        let id = self.user_mut(user)?.user.id;
        let group = self.group_mut(group)?;
        if group.members.contains(&id) {
            return Err(Error::Exists);
        }
        group.members.push(id);
        Ok(())
    }

    pub fn remove_member(&mut self, group: &str, user: &str) -> Result<(), Error> {
        let id = self.user_mut(user)?.user.id;
        let group = self.group_mut(group)?;
        if !group.members.contains(&id) {
            return Err(Error::NotFound);
        }
        group.members.retain(|member| *member != id);
        Ok(())
    }

    /// Contenuto del file.
    #[must_use]
    pub fn write(&self) -> String {
        let mut text = String::new();
        // Scrivere in una stringa non può fallire.
        let _ = writeln!(text, "{HEADER}{}", self.next);
        for Account { user, password } in &self.users {
            let role = match user.role {
                Role::Administrator => "amministratore",
                Role::Standard | Role::Guest => "standard",
            };
            let _ = writeln!(text, "utente {} {} {role} {password}", user.id, user.name);
        }
        for group in &self.groups {
            let _ = write!(text, "gruppo {} {} ", group.id, group.name);
            for (index, member) in group.members.iter().enumerate() {
                let separator = if index == 0 { "" } else { "," };
                let _ = write!(text, "{separator}{member}");
            }
            text.push('\n');
        }
        text
    }

    /// Legge il file. `None` indica che è alterato: va conservato e segnalato, mai sostituito con un
    /// elenco vuoto, che permetterebbe a chiunque di creare il primo amministratore.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        // Senza l'ultimo fine riga il file è incompleto.
        let mut lines = text.strip_suffix('\n')?.split('\n');
        let next = lines.next()?.strip_prefix(HEADER)?.parse().ok()?;
        let mut accounts = Self {
            next,
            ..Self::default()
        };
        let mut last = FIRST_ID - 1;
        for line in lines {
            let mut fields = line.split(' ');
            let (kind, id, name) = (fields.next()?, fields.next()?.parse().ok()?, fields.next()?);
            accounts.check_name(name).ok()?;
            let (third, fourth) = (fields.next()?, fields.next());
            if id >= next || fields.next().is_some() {
                return None;
            }
            match (kind, fourth) {
                ("utente", Some(password)) => {
                    if id <= last {
                        return None;
                    }
                    last = id;
                    let role = match third {
                        "amministratore" => Role::Administrator,
                        "standard" => Role::Standard,
                        _ => return None,
                    };
                    accounts.users.push(Account {
                        user: User {
                            id,
                            role,
                            name: name.into(),
                        },
                        password: Password::parse(password)?,
                    });
                }
                ("gruppo", None) => {
                    let members = third.split(',').filter(|_| !third.is_empty());
                    let members: Option<Vec<u32>> = members
                        .map(|member| {
                            let member = member.parse().ok()?;
                            accounts.get(member).map(|_| member)
                        })
                        .collect();
                    let members = members?;
                    let is_unique = accounts.get(id).is_none()
                        && accounts.groups.iter().all(|group| group.id != id);
                    if !is_unique || id < FIRST_ID {
                        return None;
                    }
                    accounts.groups.push(Group {
                        id,
                        name: name.into(),
                        members,
                    });
                }
                _ => return None,
            }
        }
        let mut users = accounts.users.iter();
        let has_administrator = users.any(|account| account.user.role == Role::Administrator);
        (has_administrator || accounts.users.is_empty()).then_some(accounts)
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::ToString;

    use super::*;

    fn password() -> Password {
        Password::with_cost("segreta", [1; 16], 8, 1).unwrap().0
    }

    fn family() -> Accounts {
        let mut accounts = Accounts::default();
        let administrator = accounts.create_user("mario", Role::Administrator, password());
        assert_eq!(administrator, Ok(1000));
        assert_eq!(
            accounts.create_user("anna", Role::Standard, password()),
            Ok(1001)
        );
        assert_eq!(accounts.create_group("famiglia"), Ok(1002));
        assert_eq!(accounts.create_group("vuoto"), Ok(1003));
        accounts.add_member("famiglia", "mario").unwrap();
        accounts.add_member("famiglia", "anna").unwrap();
        accounts
    }

    #[test]
    fn the_file_keeps_everything() {
        for accounts in [Accounts::default(), family()] {
            assert_eq!(Accounts::parse(&accounts.write()), Some(accounts));
        }
        let text = family().write();
        assert!(text.starts_with("nova-account 1 1004\nutente 1000 mario amministratore argon2id"));
        assert!(text.ends_with("\ngruppo 1002 famiglia 1000,1001\ngruppo 1003 vuoto \n"));
    }

    #[test]
    fn altered_files_are_refused() {
        let text = family().write();
        // Nessun troncamento può sembrare un elenco valido, se non perdendo righe intere.
        for length in 0..text.len() {
            let is_whole = text[..length].ends_with('\n');
            let parsed = Accounts::parse(&text[..length]);
            assert!(parsed.is_none() || is_whole, "{length}");
        }
        for (from, to) in [
            ("nova-account 1", "nova-account 2"),
            ("1004\n", "1003\n"),
            ("1000 mario", "999 mario"),
            ("1001 anna", "1000 anna"),
            ("1002 famiglia", "1001 famiglia"),
            ("1003 vuoto", "1002 vuoto"),
            ("mario", "Mario"),
            ("mario", "ospite"),
            ("anna", "mario"),
            ("vuoto", "anna"),
            ("amministratore", "standard"),
            ("standard", "ospite"),
            ("1000,1001", "1000,1005"),
            ("1000,1001", "1000,,1001"),
            ("vuoto \n", "vuoto\n"),
            ("vuoto \n", "vuoto  \n"),
            ("argon2id", "testo"),
            ("gruppo 1003", "altro 1003"),
            ("\ngruppo 1003", "\n\ngruppo 1003"),
        ] {
            let altered = text.replacen(from, to, 1);
            assert_ne!(altered, text);
            assert_eq!(Accounts::parse(&altered), None, "{from:?} -> {to:?}");
        }
    }

    #[test]
    fn names_are_checked() {
        let mut accounts = family();
        for (name, error) in [
            ("", Error::Name),
            ("Con Maiuscole", Error::Name),
            ("ospite", Error::Name),
            ("sistema", Error::Name),
            ("mario", Error::Exists),
            ("famiglia", Error::Exists),
        ] {
            let user = accounts.create_user(name, Role::Standard, password());
            assert_eq!(user, Err(error), "{name}");
            assert_eq!(accounts.create_group(name), Err(error), "{name}");
        }
        let guest = accounts.create_user("luca", Role::Guest, password());
        assert_eq!(guest, Err(Error::Name));
        assert_eq!(accounts, family());
    }

    #[test]
    fn an_administrator_always_remains() {
        let mut accounts = family();
        assert_eq!(accounts.delete_user("mario"), Err(Error::LastAdministrator));
        assert_eq!(
            accounts.set_role("mario", Role::Standard),
            Err(Error::LastAdministrator)
        );
        accounts.set_role("mario", Role::Administrator).unwrap();
        accounts.set_role("anna", Role::Administrator).unwrap();
        accounts.delete_user("mario").unwrap();
        assert_eq!(accounts.delete_user("anna"), Err(Error::LastAdministrator));
        assert_eq!(accounts.groups()[0].members, [1001]);
        // Il numero di un utente eliminato non torna disponibile.
        let new = accounts.create_user("mario", Role::Standard, password());
        assert_eq!(new, Ok(1004));
    }

    #[test]
    fn groups_change_their_members() {
        let mut accounts = family();
        assert_eq!(accounts.add_member("famiglia", "anna"), Err(Error::Exists));
        assert_eq!(accounts.add_member("assente", "anna"), Err(Error::NotFound));
        assert_eq!(accounts.add_member("vuoto", "luca"), Err(Error::NotFound));
        accounts.remove_member("famiglia", "anna").unwrap();
        assert_eq!(
            accounts.remove_member("famiglia", "anna"),
            Err(Error::NotFound)
        );
        accounts.delete_group("famiglia").unwrap();
        assert_eq!(accounts.delete_group("famiglia"), Err(Error::NotFound));
        assert_eq!(
            accounts.set_role("luca", Role::Standard),
            Err(Error::NotFound)
        );
    }

    #[test]
    fn accounts_are_limited() {
        let mut accounts = family();
        for index in 0..MAX_ACCOUNTS - 4 {
            accounts.create_group(&format!("gruppo-{index}")).unwrap();
        }
        assert_eq!(accounts.create_group("altro"), Err(Error::Limit));
        assert_eq!(
            Accounts::parse(&accounts.write().to_string()),
            Some(accounts)
        );
    }
}
