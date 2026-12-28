//! Contenuto cifrato di un utente.
//!
//! Il file è un testo:
//!
//! ```text
//! nova-segreti 1
//! chiave <chiave del contenuto, cifrata con quella dell'utente>
//! contenuto <segreti cifrati con la chiave del contenuto>
//! ```
//!
//! Il contenuto ha una chiave casuale propria: per cambiare la password basta cifrare di nuovo quella.
//! Durante il cambio le righe `chiave` sono due, così un'interruzione non fa perdere nulla.
//!
//! La cifratura è XChaCha20-Poly1305, che riconosce anche ogni modifica. Ogni valore cifrato inizia con
//! il proprio numero casuale di 24 byte ed è legato al numero dell'utente.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use nova_permissions::{Application, Profile, is_valid_name};
use nova_secrets_protocol::{KEY, Key, MAX_NAME, MAX_VALUE, Refusal};
use zeroize::Zeroizing;

/// Segreti di una sola applicazione.
pub const MAX_PER_SPACE: usize = 32;
/// Byte di tutti i segreti di un utente, con i loro nomi.
const MAX_CONTENT: usize = 128 << 10;
/// Byte del file, che scrive ogni byte con due caratteri.
pub const MAX_FILE: usize = 2 * MAX_CONTENT + 1024;
const HEADER: &str = "nova-segreti 1";
const NONCE: usize = 24;
/// Byte aggiunti dalla cifratura per riconoscere le modifiche.
const TAG: usize = 16;

/// Riempie i byte con numeri casuali.
pub type Random<'a> = &'a mut dyn FnMut(&mut [u8]) -> Result<(), Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Nome vuoto, troppo lungo o con caratteri di controllo.
    Name,
    /// Troppi segreti, o troppo grandi.
    Limit,
    NotFound,
    /// Mancano i numeri casuali.
    Random,
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        match error {
            Error::Name => Self::Name,
            Error::Limit => Self::Limit,
            Error::NotFound => Self::NotFound,
            Error::Random => Self::Unavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// La chiave non è quella giusta, per esempio perché un amministratore ha sostituito la password.
    Key,
    /// Il file è alterato.
    Damaged,
}

/// Chi possiede un segreto. Nessuno vede quelli degli altri.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Space {
    /// La sessione dell'utente.
    Session,
    Application(Profile, String),
    /// Un servizio del sistema, per conto dell'utente. La sessione non lo raggiunge.
    Service(String),
}

impl Space {
    #[must_use]
    pub fn application(application: Application<'_>) -> Option<Self> {
        is_valid_name(application.name)
            .then(|| Self::Application(application.profile, application.name.into()))
    }

    #[must_use]
    pub fn service(name: &str) -> Option<Self> {
        is_valid_name(name).then(|| Self::Service(name.into()))
    }

    /// Profilo e nome; la sessione e i servizi usano un numero che nessun profilo ha.
    fn parts(&self) -> (u8, &str) {
        match self {
            Self::Session => (u8::MAX, ""),
            Self::Application(profile, name) => (*profile as u8, name),
            Self::Service(name) => (u8::MAX, name),
        }
    }

    fn from_parts(profile: u8, name: &str) -> Option<Self> {
        match (profile, name) {
            (u8::MAX, "") => return Some(Self::Session),
            (u8::MAX, name) => return Self::service(name),
            _ => {}
        }
        let profile = Profile::from_byte(profile)?;
        Self::application(Application { name, profile })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Secret {
    space: Space,
    name: String,
    value: Zeroizing<Vec<u8>>,
}

/// Segreti di un utente, in chiaro solo in memoria.
#[derive(Clone, PartialEq, Eq)]
pub struct Vault {
    user: u32,
    key: Key,
    /// La chiave del contenuto, cifrata con quella dell'utente. Due solo durante un cambio.
    wrapped: Vec<Vec<u8>>,
    secrets: Vec<Secret>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Vault({})", self.user)
    }
}

impl Vault {
    /// Segreti di un nuovo utente, ancora nessuno.
    pub fn create(user: u32, user_key: &Key, random: Random<'_>) -> Result<Self, Error> {
        let mut vault = Self::temporary(random)?;
        vault.user = user;
        vault.add_key(user_key, random)?;
        Ok(vault)
    }

    /// Segreti che non finiranno mai sul disco.
    pub fn temporary(random: Random<'_>) -> Result<Self, Error> {
        let mut key = Key::default();
        random(&mut *key)?;
        Ok(Self {
            user: 0,
            key,
            wrapped: Vec::new(),
            secrets: Vec::new(),
        })
    }

    /// Apre un file con la chiave dell'utente.
    pub fn open(user: u32, user_key: &Key, text: &str) -> Result<Self, OpenError> {
        let damaged = OpenError::Damaged;
        // Senza l'ultimo fine riga il file è incompleto.
        let mut lines = text.strip_suffix('\n').ok_or(damaged)?.split('\n');
        if lines.next() != Some(HEADER) {
            return Err(damaged);
        }
        let mut wrapped = Vec::new();
        let mut content = None;
        for line in lines {
            let (kind, data) = line.split_once(' ').ok_or(damaged)?;
            let data = from_hex(data).ok_or(damaged)?;
            match (kind, &content) {
                ("chiave", None) if wrapped.len() < 2 && data.len() == NONCE + KEY + TAG => {
                    wrapped.push(data);
                }
                ("contenuto", None) => content = Some(data),
                _ => return Err(damaged),
            }
        }
        let content = content.ok_or(damaged)?;
        if wrapped.is_empty() {
            return Err(damaged);
        }
        let key = wrapped
            .iter()
            .find_map(|data| unwrap(user, user_key, data))
            .ok_or(OpenError::Key)?;
        let content = decrypt(&key, Purpose::Content, user, &content).ok_or(damaged)?;
        Ok(Self {
            user,
            key,
            wrapped,
            secrets: decode(&content).ok_or(damaged)?,
        })
    }

    /// Contenuto del file.
    pub fn write(&self, random: Random<'_>) -> Result<String, Error> {
        let mut text = String::from(HEADER);
        for wrapped in &self.wrapped {
            text.push_str("\nchiave ");
            write_hex(&mut text, wrapped);
        }
        let content = encode(&self.secrets);
        let content = encrypt(&self.key, Purpose::Content, self.user, &content, random)?;
        text.push_str("\ncontenuto ");
        write_hex(&mut text, &content);
        text.push('\n');
        Ok(text)
    }

    /// Permette di aprire i segreti anche con un'altra chiave dell'utente, oltre all'ultima.
    pub fn add_key(&mut self, user_key: &Key, random: Random<'_>) -> Result<(), Error> {
        let data = encrypt(user_key, Purpose::Key, self.user, &*self.key, random)?;
        let old = self.wrapped.len().saturating_sub(1);
        self.wrapped.drain(..old);
        self.wrapped.push(data);
        Ok(())
    }

    /// Toglie valore alle altre chiavi. Restituisce vero se qualcosa è cambiato.
    pub fn keep_only(&mut self, user_key: &Key) -> Result<bool, OpenError> {
        let mut wrapped = self.wrapped.iter();
        let position = wrapped.position(|data| unwrap(self.user, user_key, data).is_some());
        let kept = self.wrapped.swap_remove(position.ok_or(OpenError::Key)?);
        let has_changed = !self.wrapped.is_empty();
        self.wrapped.clear();
        self.wrapped.push(kept);
        Ok(has_changed)
    }

    #[must_use]
    pub fn get(&self, space: &Space, name: &str) -> Option<&[u8]> {
        let mut secrets = self.secrets.iter();
        let secret = secrets.find(|secret| secret.space == *space && secret.name == name);
        secret.map(|secret| secret.value.as_slice())
    }

    /// Nome alla posizione indicata, in ordine di inserimento.
    #[must_use]
    pub fn name(&self, space: &Space, index: usize) -> Option<&str> {
        let secrets = self.secrets.iter();
        let mut own = secrets.filter(|secret| secret.space == *space);
        own.nth(index).map(|secret| secret.name.as_str())
    }

    /// Conserva un segreto, al posto di quello con lo stesso nome.
    pub fn put(&mut self, space: &Space, name: &str, value: &[u8]) -> Result<(), Error> {
        let is_valid = (1..=MAX_NAME).contains(&name.len()) && !name.contains(char::is_control);
        if !is_valid {
            return Err(Error::Name);
        }
        if value.len() > MAX_VALUE {
            return Err(Error::Limit);
        }
        let is_other = |secret: &&Secret| secret.space != *space || secret.name != name;
        let others = self.secrets.iter().filter(is_other);
        let used: usize = others.clone().map(size).sum();
        let own = others.filter(|secret| secret.space == *space).count();
        let secret = Secret {
            space: space.clone(),
            name: name.into(),
            value: Zeroizing::new(value.into()),
        };
        if own >= MAX_PER_SPACE || used + size(&secret) + TAG + NONCE > MAX_CONTENT {
            return Err(Error::Limit);
        }
        self.secrets.retain(|secret| is_other(&secret));
        self.secrets.push(secret);
        Ok(())
    }

    pub fn remove(&mut self, space: &Space, name: &str) -> Result<(), Error> {
        let before = self.secrets.len();
        self.secrets
            .retain(|secret| secret.space != *space || secret.name != name);
        if self.secrets.len() == before {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}

/// Un valore cifrato per uno scopo non vale per un altro.
#[derive(Clone, Copy)]
enum Purpose {
    Key,
    Content,
}

/// Dati autenticati insieme al contenuto: versione, scopo e utente.
fn context(purpose: Purpose, user: u32) -> [u8; HEADER.len() + 5] {
    let mut context = [0; HEADER.len() + 5];
    let (header, rest) = context.split_at_mut(HEADER.len());
    header.copy_from_slice(HEADER.as_bytes());
    rest[0] = purpose as u8;
    rest[1..].copy_from_slice(&user.to_le_bytes());
    context
}

fn encrypt(
    key: &Key,
    purpose: Purpose,
    user: u32,
    message: &[u8],
    random: Random<'_>,
) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; NONCE];
    random(&mut nonce)?;
    let payload = Payload {
        msg: message,
        aad: &context(purpose, user),
    };
    let cipher = XChaCha20Poly1305::new((&**key).into());
    let encrypted = cipher.encrypt(&XNonce::from(nonce), payload);
    let mut data = nonce.to_vec();
    // Fallisce solo oltre 256 GiB.
    data.extend(encrypted.map_err(|_| Error::Limit)?);
    Ok(data)
}

fn decrypt(key: &Key, purpose: Purpose, user: u32, data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, message) = data.split_first_chunk::<NONCE>()?;
    let payload = Payload {
        msg: message,
        aad: &context(purpose, user),
    };
    let cipher = XChaCha20Poly1305::new((&**key).into());
    let content = cipher.decrypt(&XNonce::from(*nonce), payload);
    content.ok().map(Zeroizing::new)
}

fn unwrap(user: u32, user_key: &Key, data: &[u8]) -> Option<Key> {
    let key = decrypt(user_key, Purpose::Key, user, data)?;
    key.as_slice().try_into().ok().map(Zeroizing::new)
}

/// Byte di un segreto nel contenuto.
fn size(secret: &Secret) -> usize {
    let (_, space) = secret.space.parts();
    1 + 1 + space.len() + 1 + secret.name.len() + 2 + secret.value.len()
}

fn encode(secrets: &[Secret]) -> Zeroizing<Vec<u8>> {
    // Lo spazio si riserva subito: spostando i dati ne resterebbe una copia in memoria.
    let mut data = Zeroizing::new(Vec::with_capacity(secrets.iter().map(size).sum()));
    for secret in secrets {
        let (profile, space) = secret.space.parts();
        data.extend([profile, space.len() as u8]);
        data.extend(space.as_bytes());
        data.push(secret.name.len() as u8);
        data.extend(secret.name.as_bytes());
        data.extend((secret.value.len() as u16).to_le_bytes());
        data.extend(secret.value.iter());
    }
    data
}

fn decode(mut data: &[u8]) -> Option<Vec<Secret>> {
    fn take<'a>(data: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
        let (part, rest) = data.split_at_checked(length)?;
        *data = rest;
        Some(part)
    }
    fn text<'a>(data: &mut &'a [u8]) -> Option<&'a str> {
        let length = take(data, 1)?[0];
        str::from_utf8(take(data, length.into())?).ok()
    }
    let mut secrets = Vec::new();
    while !data.is_empty() {
        let profile = take(&mut data, 1)?[0];
        let space = Space::from_parts(profile, text(&mut data)?)?;
        let name = text(&mut data)?.into();
        let length = u16::from_le_bytes(take(&mut data, 2)?.try_into().ok()?);
        let value = Zeroizing::new(take(&mut data, length.into())?.to_vec());
        secrets.push(Secret { space, name, value });
    }
    Some(secrets)
}

fn write_hex(text: &mut String, data: &[u8]) {
    text.reserve(2 * data.len());
    for byte in data {
        // Scrivere in una stringa non può fallire.
        let _ = write!(text, "{byte:02x}");
    }
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let bytes = pairs
        .iter()
        .map(|[high, low]| Some(digit(*high)? << 4 | digit(*low)?));
    rest.is_empty().then(|| bytes.collect())?
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    const USER: u32 = 1000;

    /// Prevedibile, ma diverso a ogni chiamata.
    fn random() -> impl FnMut(&mut [u8]) -> Result<(), Error> {
        let mut state = 1u32;
        move |data| {
            for byte in data {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *byte = (state >> 24) as u8;
            }
            Ok(())
        }
    }

    fn key(byte: u8) -> Key {
        Zeroizing::new([byte; KEY])
    }

    fn editor() -> Space {
        Space::Application(Profile::Standard, "editor".into())
    }

    fn sample() -> Vault {
        let mut vault = Vault::create(USER, &key(1), &mut random()).unwrap();
        vault.put(&editor(), "gettone", b"molto riservato").unwrap();
        vault.put(&Space::Session, "gettone", b"altro").unwrap();
        vault.put(&Space::Session, "vuoto", b"").unwrap();
        vault
    }

    #[test]
    fn the_cipher_matches_the_reference() {
        // draft-irtf-cfrg-xchacha-03, appendice A.3.1.
        let bytes = |text: &str| from_hex(text).unwrap();
        let key = bytes("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f");
        let nonce = bytes("404142434445464748494a4b4c4d4e4f5051525354555657");
        let nonce: [u8; NONCE] = nonce.try_into().unwrap();
        let key: [u8; KEY] = key.try_into().unwrap();
        let payload = Payload {
            msg: b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip \
                   for the future, sunscreen would be it.",
            aad: &bytes("50515253c0c1c2c3c4c5c6c7"),
        };
        let result = XChaCha20Poly1305::new((&key).into())
            .encrypt(&XNonce::from(nonce), payload)
            .unwrap();
        assert_eq!(result[..8], bytes("bd6d179d3e83d43b"));
        assert_eq!(
            result[result.len() - TAG..],
            bytes("c0875924c1c7987947deafd8780acf49")
        );
    }

    #[test]
    fn secrets_survive_the_trip() {
        let vault = sample();
        let text = vault.write(&mut random()).unwrap();
        assert!(!text.contains("gettone"));
        let opened = Vault::open(USER, &key(1), &text).unwrap();
        assert!(opened == vault);
        assert_eq!(
            opened.get(&editor(), "gettone"),
            Some(&b"molto riservato"[..])
        );
        assert_eq!(opened.get(&Space::Session, "vuoto"), Some(&b""[..]));
        assert_eq!(opened.name(&Space::Session, 1), Some("vuoto"));
        assert_eq!(opened.name(&editor(), 1), None);
        assert_eq!(format!("{opened:?}"), "Vault(1000)");
    }

    #[test]
    fn spaces_are_separate() {
        let vault = sample();
        for space in [
            Space::Application(Profile::Restricted, "editor".into()),
            Space::Application(Profile::Standard, "editor-2".into()),
        ] {
            assert_eq!(vault.get(&space, "gettone"), None);
            assert_eq!(vault.name(&space, 0), None);
            assert_eq!(
                vault.clone().remove(&space, "gettone"),
                Err(Error::NotFound)
            );
        }
        for name in ["", "../editor", "Editor"] {
            let application = Application {
                name,
                profile: Profile::Standard,
            };
            assert_eq!(Space::application(application), None);
        }
    }

    #[test]
    fn a_wrong_key_opens_nothing() {
        let text = sample().write(&mut random()).unwrap();
        let open = |user, user_key: &Key| Vault::open(user, user_key, &text).unwrap_err();
        assert_eq!(open(USER, &key(2)), OpenError::Key);
        // Il file di un utente non vale per un altro.
        assert_eq!(open(USER + 1, &key(1)), OpenError::Key);
    }

    #[test]
    fn every_change_is_noticed() {
        let text = sample().write(&mut random()).unwrap();
        for index in 0..text.len() {
            let mut altered = text.clone().into_bytes();
            altered[index] = match altered[index] {
                b'0' => b'1',
                _ => b'0',
            };
            let altered = String::from_utf8(altered).unwrap();
            assert!(Vault::open(USER, &key(1), &altered).is_err(), "{index}");
            assert!(Vault::open(USER, &key(1), &text[..index]).is_err());
        }
        let line = text.lines().nth(1).unwrap();
        for altered in [
            text.replace(line, &format!("{line}\n{line}\n{line}")),
            text.replace(&format!("{line}\n"), ""),
            format!("{text}{line}\n"),
        ] {
            let result = Vault::open(USER, &key(1), &altered);
            assert_eq!(result.unwrap_err(), OpenError::Damaged);
        }
    }

    #[test]
    fn a_password_change_loses_nothing() {
        let mut random = random();
        let mut vault = sample();
        vault.add_key(&key(2), &mut random).unwrap();
        // Prima che il cambio sia confermato valgono entrambe.
        let text = vault.write(&mut random).unwrap();
        for user_key in [key(1), key(2)] {
            let mut opened = Vault::open(USER, &user_key, &text).unwrap();
            assert_eq!(opened.keep_only(&user_key), Ok(true));
            assert_eq!(opened.keep_only(&user_key), Ok(false));
            assert_eq!(opened.keep_only(&key(3)), Err(OpenError::Key));
            let text = opened.write(&mut random).unwrap();
            for other in [key(1), key(2)] {
                let result = Vault::open(USER, &other, &text);
                assert_eq!(result.is_ok(), other == user_key);
            }
        }
        // Un secondo cambio interrotto conserva l'ultima chiave certa.
        vault.keep_only(&key(2)).unwrap();
        vault.add_key(&key(3), &mut random).unwrap();
        vault.add_key(&key(4), &mut random).unwrap();
        assert_eq!(vault.wrapped.len(), 2);
    }

    #[test]
    fn nonces_are_never_reused() {
        let mut random = random();
        let vault = sample();
        let first = vault.write(&mut random).unwrap();
        assert_ne!(first, vault.write(&mut random).unwrap());
        let mut absent = |_: &mut [u8]| Err(Error::Random);
        assert_eq!(vault.write(&mut absent), Err(Error::Random));
        assert!(Vault::create(USER, &key(1), &mut absent).is_err());
    }

    #[test]
    fn services_have_their_own_space() {
        let mut vault = sample();
        let service = Space::service("vpn").unwrap();
        vault.put(&service, "chiave", b"segreta").unwrap();
        let homonym = Space::Application(Profile::System, "vpn".into());
        for other in [Space::Session, Space::service("altro").unwrap(), homonym] {
            assert!(vault.get(&other, "chiave").is_none());
        }
        let text = vault.write(&mut random()).unwrap();
        let vault = Vault::open(USER, &key(1), &text).unwrap();
        assert_eq!(vault.get(&service, "chiave"), Some(&b"segreta"[..]));
        assert_eq!(Space::service(""), None);
    }

    #[test]
    fn space_is_limited() {
        let mut vault = sample();
        let long = "x".repeat(MAX_NAME + 1);
        for name in ["", "a\nb", &long] {
            assert_eq!(vault.put(&Space::Session, name, b""), Err(Error::Name));
        }
        let value = [7; MAX_VALUE + 1];
        assert_eq!(vault.put(&Space::Session, "a", &value), Err(Error::Limit));
        let value = &value[1..];
        let mut stored = 0;
        for application in 0..200 {
            let space = Space::Application(Profile::Restricted, format!("app-{application}"));
            for index in 0..MAX_PER_SPACE {
                stored += usize::from(vault.put(&space, &format!("{index}"), value).is_ok());
            }
            assert!(vault.put(&space, "di troppo", value).is_err());
        }
        assert!((150..200).contains(&stored), "{stored}");
        let text = vault.write(&mut random()).unwrap();
        assert!(text.len() <= MAX_FILE);
        assert!(Vault::open(USER, &key(1), &text).unwrap() == vault);
        // Sostituire un segreto non richiede altro spazio.
        let first = Space::Application(Profile::Restricted, "app-0".into());
        vault.put(&first, "0", value).unwrap();
    }
}
