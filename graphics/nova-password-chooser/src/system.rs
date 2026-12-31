//! Parte che usa i servizi di NOVA OS.

use std::fs;
use std::io::{self, ErrorKind};
use std::time::Duration;

use nova_display_client::Size;
use nova_password_choice::Asker;
use nova_rt::CallError;
use nova_rt::ipc::Handle;
use nova_ui::Options;

use crate::{MINIMUM, Owner, SIZE, Services, TITLE};

/// L'archivio di `RustyVault`, che la finestra può soltanto leggere. La cartella manca se `RustyVault` non è mai stato
/// aperto.
const FILE: &str = "/archivio/password.vault";

pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

pub struct Archives;

impl Services for Archives {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(FILE) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn now(&self) -> Duration {
        nova_rt::now()
    }
}

/// Il programma che ha chiesto la password.
pub struct Client(pub Asker);

impl Owner for Client {
    fn give(&mut self, user: &str, password: &str) -> Result<(), String> {
        self.0.give(user, password).map_err(|error| match error {
            CallError::Argument => {
                "Il nome utente e la password sono troppo lunghi per consegnarli.".into()
            }
            error => {
                eprintln!("Password non consegnata: {error:?}");
                "La password non si può consegnare. Riprova.".into()
            }
        })
    }

    fn is_gone(&self) -> bool {
        self.0.is_gone()
    }

    fn handle(&self) -> &Handle {
        self.0.handle()
    }
}
