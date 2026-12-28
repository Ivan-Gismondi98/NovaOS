//! Ciò che la finestra chiede al sistema.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_display_client::{Door, Error};
use nova_file_choice::{Pending, Wanted};
use nova_password_archive::MAX_FILE;
use nova_rt::ipc::Handle;
use nova_ui::Options;

use crate::{Answer, MINIMUM, SIZE, Services, TITLE};

/// Dati di quest'applicazione, diversi per ogni utente. Le altre applicazioni non li vedono.
const FOLDER: &str = "/dati";
const FILE: &str = "password.vault";
const NEW: &str = "password.nuovo";

/// Finestra di `RustyVault`.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Numeri casuali del sistema.
pub fn random(target: &mut [u8]) -> io::Result<()> {
    nova_rt::random(target).map_err(|_| ErrorKind::Other.into())
}

/// La finestra di sistema aperta, e che cosa ci si aspetta.
enum Asked {
    Place(Pending),
    Copy(Pending),
}

pub struct System {
    door: Rc<Door>,
    asked: Option<Asked>,
}

impl System {
    #[must_use]
    pub fn new(door: Rc<Door>) -> Self {
        Self { door, asked: None }
    }
}

const NO_WINDOW: &str = "La finestra per scegliere il file non si apre. Riprova tra poco.";

fn explain(error: &Error) -> &'static str {
    match error {
        Error::Full => "Un'altra applicazione sta già aspettando un file: rispondi prima a lei.",
        _ => NO_WINDOW,
    }
}

impl Services for System {
    fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(Path::new(FOLDER).join(FILE)) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn save(&mut self, file: &[u8]) -> io::Result<()> {
        // Prima un file nuovo, già sul disco: un'interruzione non rovina quello di prima.
        let new = Path::new(FOLDER).join(NEW);
        let mut target = fs::File::create(&new)?;
        target.write_all(file)?;
        target.sync_all()?;
        drop(target);
        fs::rename(&new, Path::new(FOLDER).join(FILE))
    }

    fn now(&self) -> Duration {
        nova_rt::now()
    }

    fn date(&self) -> u64 {
        let date = SystemTime::now().duration_since(UNIX_EPOCH);
        date.map_or(0, |date| date.as_secs())
    }

    fn ask_place(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        let channel = self.door.save_file().map_err(|error| explain(&error))?;
        let pending = Pending::save(channel, name, file).map_err(|_| NO_WINDOW)?;
        self.asked = Some(Asked::Place(pending));
        Ok(())
    }

    fn ask_copy(&mut self) -> Result<(), String> {
        let wanted = u32::try_from(MAX_FILE)
            .ok()
            .and_then(|length| Wanted::new(&["vault"], length))
            .ok_or(NO_WINDOW)?;
        let channel = self.door.choose_file().map_err(|error| explain(&error))?;
        let pending = Pending::new(channel, &wanted).map_err(|_| NO_WINDOW)?;
        self.asked = Some(Asked::Copy(pending));
        Ok(())
    }

    fn handle(&self) -> Option<&Handle> {
        match self.asked.as_ref()? {
            Asked::Place(pending) | Asked::Copy(pending) => Some(pending.handle()),
        }
    }

    fn answer(&mut self) -> Option<Answer> {
        let answer = match self.asked.as_ref()? {
            Asked::Place(pending) => pending.saved()?.map(Answer::Saved),
            Asked::Copy(pending) => pending.take()?.map(|file| Answer::Copy(file.content)),
        };
        self.asked = None;
        Some(answer.unwrap_or(Answer::Cancelled))
    }
}
