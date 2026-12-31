//! Ciò che il browser chiede al sistema: la finestra con cui l'utente sceglie dove salvare un file, perché le cartelle non le
//! vede, e la chiave dei cookie.

use std::io;
use std::rc::Rc;
use std::time::Duration;

use nova_browser::{KEY, Keeper, Safe, Secret, Vault};
use nova_display_client::{Door, Error};
use nova_file_choice::Pending;
use nova_password_choice::Pending as PendingPassword;
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::{Error as SecretError, Refusal, Request, Secrets};
use zeroize::Zeroizing;

const NO_WINDOW: &str = "La finestra per scegliere dove salvarlo non si è aperta. Riprova.";

pub(crate) struct Places {
    door: Rc<Door>,
    pending: Option<Pending>,
}

impl Places {
    pub(crate) fn new(door: Rc<Door>) -> Self {
        Self {
            door,
            pending: None,
        }
    }
}

impl Keeper for Places {
    fn ask(&mut self, name: &str, content: &[u8]) -> Result<(), &'static str> {
        let channel = self.door.save_file().map_err(|error| match error {
            Error::Full => {
                "Un'altra applicazione sta già aspettando un file: rispondi prima a lei."
            }
            _ => NO_WINDOW,
        })?;
        self.pending = Some(Pending::save(channel, name, content).map_err(|_| NO_WINDOW)?);
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<String>> {
        let answer = self.pending.as_ref()?.saved()?;
        self.pending = None;
        Some(answer)
    }

    fn handle(&self) -> Option<&Handle> {
        self.pending.as_ref().map(Pending::handle)
    }
}

const NO_PASSWORDS: &str = "La finestra per scegliere una password non si è aperta. Riprova.";

/// La finestra di sistema che apre l'archivio di `RustyVault`: qui arriva solo la voce scelta.
pub(crate) struct Passwords {
    door: Rc<Door>,
    pending: Option<PendingPassword>,
}

impl Passwords {
    pub(crate) fn new(door: Rc<Door>) -> Self {
        Self {
            door,
            pending: None,
        }
    }
}

impl Vault for Passwords {
    fn ask(&mut self, origin: &str) -> Result<(), &'static str> {
        let channel = self.door.choose_password().map_err(|error| match error {
            Error::Full => "C'è già una finestra che aspetta una tua scelta: rispondi prima a lei.",
            _ => NO_PASSWORDS,
        })?;
        self.pending = Some(PendingPassword::new(channel, origin).map_err(|_| NO_PASSWORDS)?);
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<(Secret, Secret)>> {
        let answer = self.pending.as_ref()?.take()?;
        self.pending = None;
        Some(answer.map(|chosen| (chosen.user, chosen.password)))
    }

    fn handle(&self) -> Option<&Handle> {
        self.pending.as_ref().map(PendingPassword::handle)
    }
}

/// Nome della chiave tra i segreti del browser. Cifra i cookie e i programmi del motore.
const COOKIE_KEY: &str = "cookie";
const SECRETS_TIMEOUT: Option<Duration> = Some(Duration::from_secs(2));

fn random(data: &mut [u8]) -> io::Result<()> {
    nova_rt::random(data).map_err(|_| io::ErrorKind::Unsupported.into())
}

/// Come si conserva ciò che va cifrato. La prima volta crea la chiave. `None` se i segreti non sono aperti.
pub(crate) fn safe(secrets: Channel) -> Option<Safe> {
    let secrets = Secrets(secrets);
    let mut key = Zeroizing::new([0; KEY]);
    match secrets.get(COOKIE_KEY, SECRETS_TIMEOUT) {
        Ok(value) if value.len() == KEY => key.copy_from_slice(&value),
        Ok(_) | Err(SecretError::Refused(Refusal::NotFound)) => {
            random(&mut *key).ok()?;
            let request = Request::Put {
                name: COOKIE_KEY,
                value: &*key,
            };
            secrets.perform(&request, SECRETS_TIMEOUT).ok()?;
        }
        Err(error) => {
            println!("Cookie non conservati: {error:?}");
            return None;
        }
    }
    Some(Safe {
        folder: "/dati".into(),
        key,
        random: Box::new(random),
    })
}
