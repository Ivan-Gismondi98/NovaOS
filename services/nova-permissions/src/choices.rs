//! Scelte degli utenti e risposta alle applicazioni.
//!
//! Quelle permanenti stanno in un file di testo, con una riga per scelta:
//!
//! ```text
//! nova-permessi 1
//! 1000 standard editor documenti consenti
//! 1000 ristretto giochi rete nega
//! ```

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use nova_supervision::is_valid_name;

use crate::policy::{Evaluation, Profile, Resource, Resources, Rule, rule};

/// Scelte permanenti di un utente: nessuno può occupare lo spazio degli altri.
pub const MAX_CHOICES: usize = 512;
/// Scelte permanenti di tutti gli utenti.
const MAX_SAVED: usize = 8192;
/// Scelte di una sessione.
const MAX_TEMPORARY: usize = 512;
const HEADER: &str = "nova-permessi 1";

/// Per chi vale una scelta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    User(u32),
    /// Non può salvare nulla.
    Guest,
}

/// Scelta per una risorsa di un'applicazione. Il profilo ne fa parte: un'applicazione esterna non
/// eredita ciò che è stato concesso a una verificata con lo stesso nome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub profile: Profile,
    pub application: String,
    pub resource: Resource,
    pub is_allowed: bool,
}

impl Choice {
    fn is_about(&self, profile: Profile, application: &str, resource: Resource) -> bool {
        self.profile == profile && self.application == application && self.resource == resource
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Nome dell'applicazione non valido.
    Name,
    /// La regola non permette di concedere la risorsa.
    Forbidden,
    /// La scelta può valere solo per la sessione.
    SessionOnly,
    Limit,
    /// La sessione non esiste, o la scelta non c'è.
    NotFound,
}

#[derive(Clone, Debug)]
struct Session {
    id: u32,
    owner: Owner,
    choices: Vec<Choice>,
}

/// Tutte le scelte. Le sessioni aperte restano solo in memoria.
#[derive(Clone, Debug, Default)]
pub struct Choices {
    saved: Vec<(u32, Choice)>,
    sessions: Vec<Session>,
    last_session: u32,
}

impl Choices {
    /// Apre una sessione e ne restituisce il numero, mai riusato.
    pub fn open_session(&mut self, owner: Owner) -> Result<u32, Error> {
        let id = self.last_session.checked_add(1).ok_or(Error::Limit)?;
        self.last_session = id;
        self.sessions.push(Session {
            id,
            owner,
            choices: Vec::new(),
        });
        Ok(id)
    }

    /// Chiude una sessione e dimentica le sue scelte.
    pub fn close_session(&mut self, id: u32) -> Result<(), Error> {
        self.session(id)?;
        self.sessions.retain(|session| session.id != id);
        Ok(())
    }

    fn session(&mut self, id: u32) -> Result<&mut Session, Error> {
        let mut sessions = self.sessions.iter_mut();
        sessions
            .find(|session| session.id == id)
            .ok_or(Error::NotFound)
    }

    /// Risposta per le risorse dichiarate da un'applicazione.
    pub fn evaluate(
        &mut self,
        session: u32,
        profile: Profile,
        application: &str,
        declared: Resources,
    ) -> Result<Evaluation, Error> {
        if !is_valid_name(application) {
            return Err(Error::Name);
        }
        let Session { owner, choices, .. } = self.session(session)?.clone();
        let mut evaluation = Evaluation::default();
        for resource in declared.iter() {
            let rule = rule(profile, resource);
            let find = |choice: &&Choice| choice.is_about(profile, application, resource);
            let temporary = choices.iter().find(find);
            let saved = self.saved.iter().filter(|(user, choice)| {
                // Un rifiuto permanente vale sempre, un consenso solo dove la regola lo ammette.
                owner == Owner::User(*user) && (rule == Rule::Ask || !choice.is_allowed)
            });
            let choice = temporary.or(saved.map(|(_, choice)| choice).find(find));
            match (rule, choice.map(|choice| choice.is_allowed)) {
                (Rule::Forbidden, _) | (_, Some(false)) => evaluation.denied.insert(resource),
                (Rule::Automatic, _) | (_, Some(true)) => evaluation.allowed.insert(resource),
                (Rule::Ask | Rule::AskEachSession, None) => {
                    evaluation.ask.insert(resource);
                    if rule == Rule::AskEachSession || owner == Owner::Guest {
                        evaluation.session_only.insert(resource);
                    }
                }
            }
        }
        Ok(evaluation)
    }

    /// Registra una scelta al posto delle precedenti sulla stessa risorsa. Con `is_permanent` vale
    /// anche nelle sessioni successive.
    pub fn choose(
        &mut self,
        session: u32,
        choice: Choice,
        is_permanent: bool,
    ) -> Result<(), Error> {
        if !is_valid_name(&choice.application) {
            return Err(Error::Name);
        }
        let owner = self.session(session)?.owner;
        let rule = rule(choice.profile, choice.resource);
        if choice.is_allowed && rule == Rule::Forbidden {
            return Err(Error::Forbidden);
        }
        let mut changed = self.clone();
        // Se non c'era nulla da togliere va bene lo stesso.
        let _ = changed.forget(
            session,
            choice.profile,
            &choice.application,
            choice.resource,
        );
        match owner {
            Owner::User(user) if is_permanent => {
                if choice.is_allowed && rule == Rule::AskEachSession {
                    return Err(Error::SessionOnly);
                }
                let own = changed.saved.iter().filter(|(other, _)| *other == user);
                if own.count() >= MAX_CHOICES || changed.saved.len() >= MAX_SAVED {
                    return Err(Error::Limit);
                }
                changed.saved.push((user, choice));
            }
            Owner::Guest if is_permanent => return Err(Error::SessionOnly),
            Owner::User(_) | Owner::Guest => {
                let choices = &mut changed.session(session)?.choices;
                if choices.len() >= MAX_TEMPORARY {
                    return Err(Error::Limit);
                }
                choices.push(choice);
            }
        }
        *self = changed;
        Ok(())
    }

    /// Dimentica le scelte su una risorsa: l'utente dovrà rispondere di nuovo.
    pub fn forget(
        &mut self,
        session: u32,
        profile: Profile,
        application: &str,
        resource: Resource,
    ) -> Result<(), Error> {
        let session = self.session(session)?;
        let owner = session.owner;
        let before = session.choices.len();
        let is_other = |choice: &Choice| !choice.is_about(profile, application, resource);
        session.choices.retain(is_other);
        let mut has_changed = session.choices.len() < before;
        if let Owner::User(user) = owner {
            let before = self.saved.len();
            self.saved
                .retain(|(other, choice)| *other != user || is_other(choice));
            has_changed |= self.saved.len() < before;
        }
        if has_changed {
            Ok(())
        } else {
            Err(Error::NotFound)
        }
    }

    /// Scelta alla posizione indicata tra quelle che riguardano la sessione, e se è permanente.
    pub fn get(&mut self, session: u32, index: usize) -> Result<(Choice, bool), Error> {
        let Session { owner, choices, .. } = self.session(session)?.clone();
        let saved = self.saved.iter();
        let saved = saved.filter(|(user, _)| owner == Owner::User(*user));
        let saved = saved.map(|(_, choice)| (choice.clone(), true));
        let mut all = saved.chain(choices.into_iter().map(|choice| (choice, false)));
        all.nth(index).ok_or(Error::NotFound)
    }

    /// Contenuto del file.
    #[must_use]
    pub fn write(&self) -> String {
        let mut text = String::from(HEADER);
        text.push('\n');
        for (user, choice) in &self.saved {
            let answer = if choice.is_allowed {
                "consenti"
            } else {
                "nega"
            };
            // Scrivere in una stringa non può fallire.
            let _ = writeln!(
                text,
                "{user} {} {} {} {answer}",
                choice.profile.name(),
                choice.application,
                choice.resource.name()
            );
        }
        text
    }

    /// Legge il file. `None` indica che è alterato.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        // Senza l'ultimo fine riga il file è incompleto.
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != HEADER {
            return None;
        }
        let mut choices = Self::default();
        for line in lines {
            let mut fields = line.split(' ');
            let user = fields.next()?.parse().ok()?;
            let choice = Choice {
                profile: Profile::from_name(fields.next()?)?,
                application: fields.next().filter(|name| is_valid_name(name))?.into(),
                resource: Resource::from_name(fields.next()?)?,
                is_allowed: match fields.next()? {
                    "consenti" => true,
                    "nega" => false,
                    _ => return None,
                },
            };
            let is_repeated = choices.saved.iter().any(|(other, known)| {
                *other == user
                    && known.is_about(choice.profile, &choice.application, choice.resource)
            });
            if fields.next().is_some() || is_repeated || choices.saved.len() >= MAX_SAVED {
                return None;
            }
            choices.saved.push((user, choice));
        }
        Some(choices)
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    const APP: &str = "editor";

    fn choice(profile: Profile, resource: Resource, is_allowed: bool) -> Choice {
        Choice {
            profile,
            application: APP.into(),
            resource,
            is_allowed,
        }
    }

    fn set(resources: &[Resource]) -> Resources {
        resources.iter().copied().collect()
    }

    #[test]
    fn undeclared_resources_are_never_allowed() {
        let mut choices = Choices::default();
        let session = choices.open_session(Owner::User(1000)).unwrap();
        let network = choice(Profile::Standard, Resource::Network, true);
        choices.choose(session, network, true).unwrap();
        let evaluation = choices
            .evaluate(session, Profile::Standard, APP, Resources::default())
            .unwrap();
        assert_eq!(evaluation, Evaluation::default());
    }

    #[test]
    fn every_declared_resource_has_one_answer() {
        let all: Resources = Resource::ALL.into_iter().collect();
        for owner in [Owner::User(1000), Owner::Guest] {
            for profile in Profile::ALL {
                let mut choices = Choices::default();
                let session = choices.open_session(owner).unwrap();
                let result = choices.evaluate(session, profile, APP, all).unwrap();
                for resource in Resource::ALL {
                    let answers = [result.allowed, result.ask, result.denied];
                    let count = answers.iter().filter(|set| set.contains(resource)).count();
                    assert_eq!(count, 1);
                    let expected = match rule(profile, resource) {
                        Rule::Automatic => result.allowed,
                        Rule::Forbidden => result.denied,
                        Rule::Ask | Rule::AskEachSession => result.ask,
                    };
                    assert!(expected.contains(resource));
                }
            }
        }
    }

    #[test]
    fn choices_last_as_long_as_requested() {
        let mut choices = Choices::default();
        let declared = set(&[Resource::Documents, Resource::Camera, Resource::Network]);
        let first = choices.open_session(Owner::User(1000)).unwrap();
        let standard = Profile::Standard;
        let documents = choice(standard, Resource::Documents, true);
        let camera = choice(standard, Resource::Camera, true);
        let network = choice(standard, Resource::Network, false);
        choices.choose(first, documents, true).unwrap();
        choices.choose(first, camera, false).unwrap();
        choices.choose(first, network, true).unwrap();
        let result = choices.evaluate(first, standard, APP, declared).unwrap();
        assert_eq!(
            result.allowed,
            set(&[Resource::Documents, Resource::Camera])
        );
        assert_eq!(result.denied, set(&[Resource::Network]));

        choices.close_session(first).unwrap();
        assert_eq!(
            choices.evaluate(first, standard, APP, declared),
            Err(Error::NotFound)
        );
        let mut choices = Choices::parse(&choices.write()).unwrap();
        let second = choices.open_session(Owner::User(1000)).unwrap();
        let result = choices.evaluate(second, standard, APP, declared).unwrap();
        assert_eq!(result.allowed, set(&[Resource::Documents]));
        assert_eq!(result.ask, set(&[Resource::Camera]));
        assert_eq!(result.denied, set(&[Resource::Network]));
    }

    #[test]
    fn users_profiles_and_applications_are_separate() {
        let mut choices = Choices::default();
        let owner = choices.open_session(Owner::User(1000)).unwrap();
        let other = choices.open_session(Owner::User(1001)).unwrap();
        let network = choice(Profile::Standard, Resource::Network, true);
        choices.choose(owner, network, true).unwrap();
        let declared = set(&[Resource::Network]);
        for (session, profile, application) in [
            (other, Profile::Standard, APP),
            (owner, Profile::Restricted, APP),
            (owner, Profile::Standard, "editor-2"),
        ] {
            let result = choices.evaluate(session, profile, application, declared);
            assert_eq!(result.unwrap().ask, declared);
        }
        assert_eq!(
            choices.forget(other, Profile::Standard, APP, Resource::Network),
            Err(Error::NotFound)
        );
    }

    #[test]
    fn rules_limit_choices() {
        let mut choices = Choices::default();
        let user = choices.open_session(Owner::User(1000)).unwrap();
        let guest = choices.open_session(Owner::Guest).unwrap();
        let restricted = Profile::Restricted;
        let credentials = choice(restricted, Resource::Credentials, true);
        for is_permanent in [false, true] {
            assert_eq!(
                choices.choose(user, credentials.clone(), is_permanent),
                Err(Error::Forbidden)
            );
        }
        let screen = choice(restricted, Resource::Screen, true);
        assert_eq!(
            choices.choose(user, screen.clone(), true),
            Err(Error::SessionOnly)
        );
        choices.choose(user, screen.clone(), false).unwrap();
        // Rifiutare si può sempre, anche per sempre.
        let refusal = choice(restricted, Resource::Screen, false);
        choices.choose(user, refusal.clone(), true).unwrap();
        let declared = set(&[Resource::Screen]);
        let result = choices.evaluate(user, restricted, APP, declared).unwrap();
        assert_eq!(result.denied, declared);
        assert_eq!(
            choices.choose(guest, refusal, true),
            Err(Error::SessionOnly)
        );
        assert_eq!(choices.write().lines().count(), 2);
    }

    #[test]
    fn a_saved_consent_cannot_exceed_the_rule() {
        // Un file scritto quando la regola era più permissiva.
        let text = "nova-permessi 1\n1000 ristretto editor schermo consenti\n\
                    1000 ristretto editor credenziali consenti\n";
        let mut choices = Choices::parse(text).unwrap();
        let session = choices.open_session(Owner::User(1000)).unwrap();
        let declared = set(&[Resource::Screen, Resource::Credentials]);
        let result = choices
            .evaluate(session, Profile::Restricted, APP, declared)
            .unwrap();
        assert_eq!(result.ask, set(&[Resource::Screen]));
        assert_eq!(result.denied, set(&[Resource::Credentials]));
        assert!(result.allowed.is_empty());
    }

    #[test]
    fn new_choices_replace_old_ones() {
        let mut choices = Choices::default();
        let session = choices.open_session(Owner::User(1000)).unwrap();
        let standard = Profile::Standard;
        let allow = choice(standard, Resource::Network, true);
        let refuse = choice(standard, Resource::Network, false);
        choices.choose(session, refuse, true).unwrap();
        choices.choose(session, allow.clone(), false).unwrap();
        assert_eq!(choices.get(session, 0), Ok((allow, false)));
        assert_eq!(choices.get(session, 1), Err(Error::NotFound));
        choices
            .forget(session, standard, APP, Resource::Network)
            .unwrap();
        assert_eq!(choices.get(session, 0), Err(Error::NotFound));
    }

    #[test]
    fn a_user_has_limited_space() {
        let mut choices = Choices::default();
        let session = choices.open_session(Owner::User(1000)).unwrap();
        let numbered = |index| Choice {
            application: format!("app-{index}"),
            ..choice(Profile::Standard, Resource::Network, true)
        };
        for index in 0..MAX_CHOICES {
            choices.choose(session, numbered(index), true).unwrap();
        }
        let one_more = numbered(MAX_CHOICES);
        assert_eq!(
            choices.choose(session, one_more.clone(), true),
            Err(Error::Limit)
        );
        // Cambiare idea non richiede altro spazio.
        choices.choose(session, numbered(3), true).unwrap();
        let other = choices.open_session(Owner::User(1001)).unwrap();
        choices.choose(other, one_more, true).unwrap();
    }

    #[test]
    fn altered_files_are_recognized() {
        let line = "1000 standard editor rete consenti\n";
        assert!(Choices::parse(&format!("nova-permessi 1\n{line}")).is_some());
        for text in [
            String::new(),
            "nova-permessi 1".into(),
            "nova-permessi 2\n".into(),
            format!("nova-permessi 1\n{line}{line}"),
            format!("nova-permessi 1\n{}", line.trim_end()),
            format!("nova-permessi 1\n\n{line}"),
            line.replace("1000", "nova-permessi 1\nmario"),
        ] {
            assert!(Choices::parse(&text).is_none(), "{text:?}");
        }
        for (from, to) in [
            ("standard", "amministratore"),
            ("editor", "Editor"),
            ("rete", "internet"),
            ("consenti", "forse"),
            ("consenti", "consenti sempre"),
        ] {
            let text = format!("nova-permessi 1\n{}", line.replace(from, to));
            assert!(Choices::parse(&text).is_none(), "{text:?}");
        }
    }
}
