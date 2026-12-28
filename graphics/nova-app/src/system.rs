//! Accesso ai servizi, su NOVA OS.

use std::os::nova::take_service;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use nova_display_client::{Door, Error as DisplayError, Size};
use nova_file_choice::{Pending, Wanted};
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::{Error as SecretsError, Refusal, Request, Secrets};
use nova_ui::Options;

use crate::{Application, Error, Window};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

// Ogni servizio si consegna una volta sola.
static DOOR: OnceLock<Option<Mutex<Door>>> = OnceLock::new();
static SECRETS: OnceLock<Option<Mutex<Secrets>>> = OnceLock::new();

/// Usa un servizio. Le richieste di più thread aspettano il proprio turno: ogni risposta va a chi ha chiesto.
fn with<S, T>(
    service: &'static OnceLock<Option<Mutex<S>>>,
    name: &str,
    new: fn(Channel) -> S,
    perform: impl FnOnce(&S) -> Result<T, Error>,
) -> Result<T, Error> {
    let service = service.get_or_init(|| {
        let handle = take_service(name).and_then(Handle::from_raw)?;
        Some(Mutex::new(new(Channel(handle))))
    });
    let service = service.as_ref().ok_or(Error::Unavailable)?;
    perform(&service.lock().unwrap_or_else(PoisonError::into_inner))
}

fn with_door<T>(perform: impl FnOnce(&Door) -> Result<T, DisplayError>) -> Result<T, Error> {
    with(&DOOR, nova_display_client::SERVICE, Door, |door| {
        perform(door).map_err(|error| match error {
            DisplayError::Full => Error::Busy,
            _ => Error::Unavailable,
        })
    })
}

pub(crate) fn run(window: &Window<'_>, application: &mut dyn Application) -> Result<(), Error> {
    let size = |(width, height)| Size::new(width, height).ok_or(Error::Invalid);
    let options = Options {
        title: window.title,
        size: size(window.size)?,
        minimum: size(window.minimum)?,
        portable: false,
    };
    // Prima della finestra, per dire se manca il servizio.
    with_door(|_| Ok(()))?;
    let mut connect = || with_door(Door::open).map_err(|_| DisplayError::Unavailable);
    nova_ui::run(&mut connect, &options, application, &mut |_| {})
        .map_err(|error| Error::Window(error.to_string()))
}

pub(crate) fn open_file(endings: &[&str], max_length: u32) -> Result<Pending, Error> {
    let wanted = Wanted::new(endings, max_length).ok_or(Error::Invalid)?;
    let channel = with_door(Door::choose_file)?;
    Pending::new(channel, &wanted).map_err(|_| Error::Unavailable)
}

pub(crate) fn save_file(name: &str, content: &[u8]) -> Result<Pending, Error> {
    if content.len() > nova_file_choice::MAX_FILE as usize {
        return Err(Error::Invalid);
    }
    let channel = with_door(Door::save_file)?;
    Pending::save(channel, name, content).map_err(|_| Error::Unavailable)
}

fn with_secrets<T>(perform: impl FnOnce(&Secrets) -> Result<T, SecretsError>) -> Result<T, Error> {
    with(&SECRETS, nova_secrets_client::SERVICE, Secrets, |secrets| {
        perform(secrets).map_err(|error| match error {
            SecretsError::Refused(Refusal::Request | Refusal::Name | Refusal::Limit)
            | SecretsError::Protocol => Error::Invalid,
            _ => Error::Unavailable,
        })
    })
}

pub(crate) fn get_secret(name: &str) -> Result<Option<Vec<u8>>, Error> {
    with_secrets(|secrets| match secrets.get(name, TIMEOUT) {
        Ok(value) => Ok(Some(value.to_vec())),
        Err(SecretsError::Refused(Refusal::NotFound)) => Ok(None),
        Err(error) => Err(error),
    })
}

pub(crate) fn put_secret(name: &str, value: &[u8]) -> Result<(), Error> {
    with_secrets(|secrets| secrets.perform(&Request::Put { name, value }, TIMEOUT))
}

pub(crate) fn remove_secret(name: &str) -> Result<(), Error> {
    with_secrets(
        |secrets| match secrets.perform(&Request::Remove(name), TIMEOUT) {
            Err(SecretsError::Refused(Refusal::NotFound)) => Ok(()),
            result => result,
        },
    )
}
