//! I servizi veri.

use std::fs;
use std::path::Path;
use std::time::Duration;

use nova_app_client::{Applications, Error as ManagerError, Refusal, Reply, Request};
use nova_app_manifest::{FILE, MAX_LENGTH, Manifest};
use nova_permissions::{Evaluation, Resource};
use nova_preferences::{Gestures, Preferences};
use nova_preferences_client::{
    Door, Error, Refusal as PreferencesRefusal, Request as Preference, Settings as Channel,
};
use nova_rt::ipc;
use nova_system_sounds_client::{
    Error as SoundError, MAX_LENGTH as MAX_SOUND, Refusal as SoundRefusal, Reply as SoundReply,
    Request as SoundRequest, SystemSounds,
};
use nova_ui::Options;

use crate::{Entry, Grant, MINIMUM, Permission, SIZE, Services, Sounds, TITLE, facts, heard};

const INSTALLED: &str = "/programmi/applicazioni";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

/// Finestra delle impostazioni.
pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| nova_display_client::Size::new(width, height);
    Ok(Options {
        title: TITLE,
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// Servizi ricevuti da chi ha avviato il programma.
pub struct System {
    door: Option<Door>,
    /// Assente dopo un'interruzione del servizio.
    preferences: Option<Channel>,
    applications: Option<Applications>,
    sounds: Option<SystemSounds>,
}

impl System {
    #[must_use]
    pub fn new(
        preferences: Option<ipc::Channel>,
        applications: Option<ipc::Channel>,
        sounds: Option<ipc::Channel>,
    ) -> Self {
        Self {
            door: preferences.map(Door),
            preferences: None,
            applications: applications.map(Applications::new),
            sounds: sounds.map(SystemSounds),
        }
    }

    /// Esegue un'operazione, una seconda volta se nel frattempo il servizio è ripartito.
    fn perform<T>(
        &mut self,
        operation: impl Fn(&Channel) -> Result<T, Error>,
    ) -> Result<T, String> {
        if let Some(channel) = &self.preferences {
            match operation(channel) {
                Err(Error::Call(_)) => self.preferences = None,
                result => return result.map_err(preferences_reason),
            }
        }
        let door = self.door.as_ref().ok_or(NO_PREFERENCES)?;
        let channel = door.open().map_err(preferences_reason)?;
        let result = operation(&channel).map_err(preferences_reason);
        self.preferences = Some(channel);
        result
    }

    fn evaluate(&mut self, name: &str) -> Option<Evaluation> {
        let applications = self.applications.as_mut()?;
        match applications.ask(&Request::Evaluate(name), TIMEOUT) {
            Ok(Reply::Evaluation(evaluation)) => Some(evaluation),
            _ => None,
        }
    }

    /// Le applicazioni che il gestore rifiuta, per esempio perché modificate, si tralasciano come nel launcher.
    fn read(&mut self, folder: &Path) -> Option<Entry> {
        let file = folder.join(FILE);
        if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
            return None;
        }
        let manifest = Manifest::parse(&fs::read_to_string(file).ok()?).ok()?;
        let evaluation = self.evaluate(&manifest.name)?;
        let permissions = manifest.permissions.into_iter().map(|permission| {
            let resource = permission.resource;
            Permission {
                resource,
                reason: permission.reason,
                grant: grant(&evaluation, resource),
            }
        });
        Some(Entry {
            permissions: permissions.collect(),
            name: manifest.name,
            title: manifest.title,
        })
    }
}

fn grant(evaluation: &Evaluation, resource: Resource) -> Grant {
    if evaluation.allowed.contains(resource) {
        Grant::Allowed
    } else if evaluation.session_only.contains(resource) {
        Grant::SessionOnly
    } else if evaluation.ask.contains(resource) {
        Grant::Undecided
    } else {
        Grant::Denied
    }
}

const NO_PREFERENCES: &str = "Il servizio delle preferenze non risponde. Riprova tra poco.";

const NO_SOUNDS: &str =
    "Il servizio dei suoni non risponde. Esci e accedi di nuovo per ricollegarlo.";

fn sounds_reason(error: SoundError) -> String {
    match error {
        SoundError::Refused(SoundRefusal::Storage) => {
            "La scelta sui suoni non è stata salvata: il disco può essere pieno.".into()
        }
        _ => NO_SOUNDS.into(),
    }
}

fn read_sounds(service: &SystemSounds) -> Result<Sounds, SoundError> {
    let mut buffer = [0; MAX_SOUND];
    let (reply, _) = service.ask(&SoundRequest::Status, &mut buffer, TIMEOUT)?;
    let SoundReply::Status { profile, volume } = reply else {
        return Err(SoundError::Protocol);
    };
    let mut events = Vec::new();
    for index in 0.. {
        match service.ask(&SoundRequest::GetSound(index), &mut buffer, TIMEOUT) {
            Ok((SoundReply::Sound { id, is_enabled, .. }, _)) => {
                events.push((id.to_owned(), is_enabled));
            }
            Err(SoundError::Refused(SoundRefusal::NotFound)) => break,
            Err(error) => return Err(error),
            Ok(_) => return Err(SoundError::Protocol),
        }
    }
    Ok(Sounds {
        profile,
        volume,
        events,
    })
}

fn preferences_reason(error: Error) -> String {
    match error {
        Error::Refused(PreferencesRefusal::Full) => {
            "Il disco è pieno: la modifica non è stata salvata.".into()
        }
        Error::Refused(PreferencesRefusal::Invalid) => "Questa scelta non è valida.".into(),
        _ => NO_PREFERENCES.into(),
    }
}

impl Services for System {
    fn preferences(&mut self) -> Result<Preferences, String> {
        self.perform(|channel| channel.read(TIMEOUT))
    }

    fn change(&mut self, text: &str) -> Result<(), String> {
        self.perform(|channel| channel.perform(&Preference::Change(text), TIMEOUT))
    }

    fn gestures(&mut self) -> Result<Gestures, String> {
        self.perform(|channel| channel.read_gestures(TIMEOUT))
    }

    fn change_gestures(&mut self, text: &str) -> Result<(), String> {
        self.perform(|channel| channel.perform(&Preference::ChangeGestures(text), TIMEOUT))
    }

    fn applications(&mut self) -> Vec<Entry> {
        let folders = fs::read_dir(INSTALLED).into_iter().flatten().flatten();
        let mut entries: Vec<Entry> = folders
            .filter_map(|folder| self.read(&folder.path()))
            .collect();
        entries.sort_by_cached_key(|entry| (entry.title.to_lowercase(), entry.name.clone()));
        entries
    }

    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String> {
        const NOT_SAVED: &str = "La scelta non è stata salvata. Riprova tra poco.";
        let applications = self.applications.as_mut().ok_or(NOT_SAVED)?;
        let request = Request::Choose {
            name,
            resource,
            is_allowed,
            is_permanent: true,
        };
        let result = applications.perform(&request, TIMEOUT);
        result.map_err(|error| match error {
            ManagerError::Refused(Refusal::Forbidden) => {
                "Questo permesso non si può concedere da qui.".into()
            }
            ManagerError::Refused(Refusal::NotFound) => {
                "Questa applicazione non è più installata.".into()
            }
            _ => NOT_SAVED.into(),
        })
    }

    fn sounds(&mut self) -> Result<Sounds, String> {
        read_sounds(self.sounds.as_ref().ok_or(NO_SOUNDS)?).map_err(sounds_reason)
    }

    fn change_sounds(&mut self, request: &SoundRequest<'_>) -> Result<(), String> {
        let sounds = self.sounds.as_ref().ok_or(NO_SOUNDS)?;
        sounds.perform(request, TIMEOUT).map_err(sounds_reason)
    }

    fn listen(&mut self, id: &str) -> Result<(), String> {
        let sounds = self.sounds.as_ref().ok_or(NO_SOUNDS)?;
        heard(sounds.preview(id, TIMEOUT).map_err(sounds_reason)?)
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        facts(std::env::consts::ARCH)
    }
}
