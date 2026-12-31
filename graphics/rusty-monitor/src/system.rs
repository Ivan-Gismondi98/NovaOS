//! Misure vere, chieste al gestore delle applicazioni.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use nova_abi::Usage;
use nova_app_client::{Applications, DESKTOP, Error, Refusal, Reply, Request};
use nova_app_manifest::{FILE, MAX_LENGTH, Manifest};
use nova_rt::ipc::Channel;
use nova_ui::Options;

use crate::{Computer, MINIMUM, Program, Reading, SIZE, TITLE};

/// Applicazioni del sistema e installate: di loro serve solo il nome.
const FOLDERS: [&str; 2] = ["/programmi/sistema", "/programmi/applicazioni"];
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Finestra di RustyMonitor.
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
    /// Assente se il gestore non risponde più.
    manager: Option<Applications>,
    start: Instant,
    /// Nomi per l'utente già letti.
    titles: HashMap<String, String>,
}

impl System {
    #[must_use]
    pub fn new(manager: Option<Channel>) -> Self {
        Self {
            manager: manager.map(Applications::new),
            start: Instant::now(),
            titles: HashMap::new(),
        }
    }

    fn ask(&mut self, request: &Request<'_>) -> Result<Reply, Error> {
        let manager = self.manager.as_mut().ok_or(Error::Protocol)?;
        let result = manager.ask(request, TIMEOUT);
        if matches!(result, Err(Error::Call(_) | Error::Protocol)) {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.manager = None;
        }
        result
    }

    fn usage(&mut self, request: &Request<'_>) -> Option<Usage> {
        match self.ask(request) {
            Ok(Reply::Usage(usage)) => Some(usage),
            _ => None,
        }
    }

    fn title(&mut self, name: &str) -> String {
        if let Some(title) = self.titles.get(name) {
            return title.clone();
        }
        let title = FOLDERS
            .iter()
            .find_map(|folder| read_title(&Path::new(folder).join(name)))
            .unwrap_or_else(|| name.to_owned());
        self.titles.insert(name.to_owned(), title.clone());
        title
    }
}

fn read_title(folder: &Path) -> Option<String> {
    let file = folder.join(FILE);
    if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
        return None;
    }
    let manifest = Manifest::parse(&fs::read_to_string(file).ok()?).ok()?;
    Some(manifest.title)
}

impl Computer for System {
    fn time(&self) -> Duration {
        self.start.elapsed()
    }

    fn read(&mut self) -> Reading {
        let mut reading = Reading {
            time: self.start.elapsed(),
            machine: self.usage(&Request::GetMachineUsage),
            desktop: self.usage(&Request::GetUsage(DESKTOP)),
            level: match self.ask(&Request::GetMemoryLevel) {
                Ok(Reply::MemoryLevel(level)) => Some(level),
                _ => None,
            },
            programs: Vec::new(),
        };
        for index in 0.. {
            let Ok(Reply::Running { id, name }) = self.ask(&Request::GetRunning(index)) else {
                break;
            };
            // Può essere appena finita.
            if let Some(usage) = self.usage(&Request::GetUsage(id)) {
                let title = self.title(&name);
                reading.programs.push(Program {
                    id,
                    name,
                    title,
                    usage,
                });
            }
        }
        reading
    }

    fn stop(&mut self, id: u32) -> Result<(), String> {
        match self.ask(&Request::Stop(id)) {
            // È finita da sola.
            Ok(_) | Err(Error::Refused(Refusal::NotFound)) => Ok(()),
            Err(_) => Err("L'applicazione non si è fermata. Riprova tra poco.".into()),
        }
    }
}
