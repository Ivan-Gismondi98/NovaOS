//! Preferenze e permessi di una sessione finta, come li danno i servizi veri nello scenario `impostazioni`.

use std::cell::RefCell;
use std::rc::Rc;

use nova_permissions::Resource;
use nova_preferences::Preferences;
use rusty_settings::{Entry, Grant, Permission, facts};

struct World {
    preferences: Preferences,
    is_changed: bool,
    applications: Vec<Entry>,
}

#[derive(Clone)]
pub(crate) struct Services(Rc<RefCell<World>>);

impl Services {
    /// Le applicazioni chiedono ciò che `tools/nova-dev`, `create_desktop`, scrive nei loro manifesti.
    pub(crate) fn new(preferences: Preferences) -> Self {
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
            applications: vec![
                entry("appunti", "Appunti", Vec::new()),
                entry("ricette", "Ricette", recipes),
            ],
        })))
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

    fn facts(&mut self) -> Vec<(String, String)> {
        facts("x86_64")
    }
}
