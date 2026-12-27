//! Preferenze e permessi di una sessione finta, come li danno i servizi veri negli scenari `impostazioni` e
//! `impostazioni-suoni`.

use std::cell::RefCell;
use std::rc::Rc;

use nova_permissions::Resource;
use nova_preferences::{Gestures, Preferences};
use nova_system_sounds::protocol::{Outcome, Request};
use nova_system_sounds::{Catalog, Preferences as SoundPreferences};
use rusty_settings::{
    Entry, Grant, Permission, Question, Refusal, Role, Sounds, User, facts, heard,
};

const CATALOG: &str = include_str!("../../../../assets/audio/catalogo.txt");

/// Password di mario, come in `src/program.rs`.
pub(crate) const MARIO: &str = "cavallo batteria graffetta";
/// Password di anna, scelta dalle prove del servizio delle identità.
pub(crate) const PASSWORD: &str = "sole in terrazza";

struct World {
    preferences: Preferences,
    is_changed: bool,
    gestures: Gestures,
    is_restored: bool,
    applications: Vec<Entry>,
    sounds: SoundPreferences,
    user: User,
    /// Come li crea `prepare`, in `src/program.rs`.
    users: Vec<User>,
    password: String,
    answer: Option<Result<(), Refusal>>,
}

#[derive(Clone)]
pub(crate) struct Services(Rc<RefCell<World>>);

impl Services {
    /// Le applicazioni chiedono ciò che `tools/nova-dev`, `create_desktop`, scrive nei loro manifesti.
    pub(crate) fn new(preferences: Preferences, name: &str) -> Self {
        let permission = |resource, reason: &str| Permission {
            resource,
            reason: reason.into(),
            grant: Grant::Undecided,
        };
        let entry = |name: &str, title: &str, permissions| Entry {
            name: name.into(),
            title: title.into(),
            permissions,
        };
        let recipes = vec![
            permission(Resource::Network, "Cerca ricette nuove."),
            permission(Resource::Microphone, "Scrive le ricette sotto dettatura."),
        ];
        Self(Rc::new(RefCell::new(World {
            preferences,
            is_changed: false,
            gestures: Gestures::default(),
            is_restored: false,
            applications: vec![
                entry("appunti", "Appunti", Vec::new()),
                entry("ricette", "Ricette", recipes),
            ],
            sounds: SoundPreferences::default(),
            user: User {
                name: name.into(),
                role: match name {
                    crate::session::GUEST => Role::Guest,
                    "mario" => Role::Administrator,
                    _ => Role::Standard,
                },
            },
            users: [
                ("mario", Role::Administrator),
                ("anna", Role::Standard),
                ("luca", Role::Standard),
            ]
            .map(|(name, role)| User {
                name: name.into(),
                role,
            })
            .into(),
            password: match name {
                "mario" => MARIO,
                _ => PASSWORD,
            }
            .into(),
            answer: None,
        })))
    }

    /// Come usa i gesti il servizio grafico.
    pub(crate) fn gestures(&self) -> Gestures {
        let world = self.0.borrow();
        if world.is_restored {
            Gestures::default()
        } else {
            world.gestures.clone()
        }
    }

    /// Ciò che è salvato non cambia.
    pub(crate) fn restore_gestures(&self) {
        self.0.borrow_mut().is_restored = true;
    }

    /// Preferenze, se sono cambiate dall'ultima volta.
    pub(crate) fn take_change(&self) -> Option<Preferences> {
        let mut world = self.0.borrow_mut();
        std::mem::take(&mut world.is_changed).then_some(world.preferences)
    }
}

impl rusty_settings::Services for Services {
    fn preferences(&mut self) -> Result<Preferences, String> {
        Ok(self.0.borrow().preferences)
    }

    fn change(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let changed = world.preferences.changed(text);
        world.preferences = changed.map_err(|error| format!("{error:?}"))?;
        world.is_changed = true;
        Ok(())
    }

    fn gestures(&mut self) -> Result<Gestures, String> {
        Ok(self.0.borrow().gestures.clone())
    }

    fn change_gestures(&mut self, text: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let changed = world.gestures.changed(text);
        world.gestures = changed.map_err(|error| format!("{error:?}"))?;
        Ok(())
    }

    fn applications(&mut self) -> Vec<Entry> {
        self.0.borrow().applications.clone()
    }

    fn choose(&mut self, name: &str, resource: Resource, is_allowed: bool) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let entries = world.applications.iter_mut();
        let permissions = entries
            .filter(|entry| entry.name == name)
            .flat_map(|entry| &mut entry.permissions);
        for permission in permissions.filter(|permission| permission.resource == resource) {
            permission.grant = if is_allowed {
                Grant::Allowed
            } else {
                Grant::Denied
            };
        }
        Ok(())
    }

    /// Come `audio/nova-sound-manager`.
    fn sounds(&mut self) -> Result<Sounds, String> {
        let world = self.0.borrow();
        let catalog = Catalog::parse(CATALOG).map_err(|error| format!("{error:?}"))?;
        let events = catalog.sounds().iter();
        Ok(Sounds {
            profile: world.sounds.profile(),
            volume: world.sounds.volume,
            events: events
                .map(|sound| (sound.id.into(), world.sounds.is_enabled(sound)))
                .collect(),
        })
    }

    fn change_sounds(&mut self, request: &Request<'_>) -> Result<(), String> {
        let sounds = &mut self.0.borrow_mut().sounds;
        match *request {
            Request::SetProfile(profile) => sounds.select(profile),
            Request::SetVolume(volume) => sounds.volume = volume,
            Request::SetEnabled { id, is_enabled } => {
                let catalog = Catalog::parse(CATALOG).map_err(|error| format!("{error:?}"))?;
                let sound = catalog.find(id).ok_or("evento sconosciuto")?;
                sounds
                    .set_enabled(sound, is_enabled)
                    .map_err(|error| format!("{error:?}"))?;
            }
            Request::Reset => *sounds = SoundPreferences::default(),
            _ => return Err("richiesta inattesa".into()),
        }
        Ok(())
    }

    fn listen(&mut self, _: &str) -> Result<(), String> {
        heard(if self.0.borrow().sounds.is_silent() {
            Outcome::Disabled
        } else {
            Outcome::Played
        })
    }

    fn user(&mut self) -> Result<User, String> {
        Ok(self.0.borrow().user.clone())
    }

    fn ask(&mut self, question: &Question<'_>) {
        let mut world = self.0.borrow_mut();
        let person = |name: &str, role| User {
            name: name.into(),
            role,
        };
        let is_right = match *question {
            Question::ChangePassword { old, .. } => world.password == old,
            Question::Administer { password } => world.password == password,
            _ => true,
        };
        let place = |users: &[User], name: &str| users.iter().position(|user| user.name == name);
        match *question {
            Question::ChangePassword { new, .. } if is_right => world.password = new.into(),
            Question::Create { name, role, .. } => world.users.push(person(name, role)),
            Question::SetRole { name, role } => {
                if let Some(index) = place(&world.users, name) {
                    world.users[index].role = role;
                }
            }
            Question::Delete { name } => {
                if let Some(index) = place(&world.users, name) {
                    world.users.remove(index);
                }
            }
            _ => {}
        }
        world.answer = Some(if is_right {
            Ok(())
        } else {
            Err(Refusal::Wrong)
        });
    }

    fn users(&mut self) -> Result<Vec<User>, Refusal> {
        Ok(self.0.borrow().users.clone())
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        self.0.borrow_mut().answer.take()
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        facts("x86_64")
    }
}
