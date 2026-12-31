//! Applicazioni e servizi veri.

use std::fs;
use std::path::Path;
use std::time::Duration;

use nova_app_client::{Applications, Error, Refusal, Request as ManagerRequest};
use nova_app_manifest::{FILE, MAX_LENGTH, Manifest};
use nova_intelligence::Intelligence;
use nova_intelligence_protocol::{Reply, Request};
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::{Command, Computer, Known, MINIMUM, SIZE, TITLE};

const FOLDERS: [&str; 2] = ["/programmi/sistema", "/programmi/applicazioni"];
/// Aprire le Impostazioni o RustyFiles può richiedere qualche secondo.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

pub struct System {
    /// Assenti se non rispondono più.
    manager: Option<Applications>,
    intelligence: Option<Intelligence>,
}

impl System {
    pub fn new(mut service: impl FnMut(&str) -> Option<Channel>) -> Self {
        Self {
            manager: service(nova_app_client::SERVICE).map(Applications::new),
            intelligence: service(nova_intelligence_protocol::SERVICE).map(Intelligence),
        }
    }
}

/// Le applicazioni che hanno una finestra: servizi, programmi della shell e modelli non si aprono.
fn read(folder: &Path) -> Option<Known> {
    let file = folder.join(FILE);
    if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
        return None;
    }
    let manifest = Manifest::parse(&fs::read_to_string(file).ok()?).ok()?;
    manifest.has_window().then_some(Known {
        name: manifest.name,
        title: manifest.title,
        description: manifest.description,
    })
}

impl Computer for System {
    fn applications(&mut self) -> Vec<Known> {
        let folders = FOLDERS
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok());
        let entries = folders.flat_map(|entries| entries.flatten());
        let mut known: Vec<_> = entries.filter_map(|entry| read(&entry.path())).collect();
        known.sort_by(|one, other| one.name.cmp(&other.name));
        known
    }

    fn perform(&mut self, command: &Command) -> Result<(), String> {
        let request = match command {
            Command::Open(known) => ManagerRequest::Open(&known.name),
            Command::Settings(page) => ManagerRequest::OpenSettings(page.name()),
            Command::Find(text) => ManagerRequest::SearchDocuments(text),
            Command::Tidy(order, folder) => ManagerRequest::TidyDocuments(*order, folder),
        };
        let manager = self.manager.as_mut();
        let result = manager.map_or(Err(Error::Protocol), |manager| {
            manager.ask(&request, TIMEOUT)
        });
        let problem = match result {
            Ok(_) => return Ok(()),
            Err(Error::Refused(Refusal::Forbidden)) => {
                "Questa applicazione vede lo schermo: la può aprire solo chi usa il computer, dal menu Applicazioni."
            }
            Err(Error::Refused(Refusal::NotFound)) => "Non c'è più.",
            Err(Error::Refused(Refusal::Memory | Refusal::Limit)) => {
                "Ci sono troppe applicazioni aperte. Chiudine qualcuna e riprova."
            }
            Err(Error::Refused(_)) => "Non si è potuto aprire. Riprova tra poco.",
            Err(Error::Call(_) | Error::Protocol) => {
                // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
                self.manager = None;
                "Il sistema non risponde. Chiudi e riapri questa finestra."
            }
        };
        Err(problem.into())
    }

    fn intelligence(&mut self, request: &Request) -> Option<Reply> {
        let reply = self.intelligence.as_ref()?.ask(request);
        if reply.is_none() {
            self.intelligence = None;
        }
        reply
    }
}
