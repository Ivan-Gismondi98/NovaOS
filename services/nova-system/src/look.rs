//! Porta al servizio grafico le preferenze di chi usa il computer, anche dopo un'interruzione di uno dei due.

use alloc::string::{String, ToString};

use nova_permissions_client::Owner;
use nova_preferences_client::{Energy, Gestures, Preferences, Request, Settings, answer_door};
use nova_rt::ipc::{Channel, Handle};
use nova_rt::process::Profile;

use crate::services::{Choices, Services};
use crate::{Base, Problem};

pub(crate) struct Look {
    owner: Owner,
    /// Segnalato a ogni cambiamento. Assente se il servizio è stato abbandonato.
    changes: Option<Handle>,
    /// Segnalato quando un amministratore regola la data. Se il suo servizio si interrompe non arriva più: l'orologio
    /// e l'aspetto automatico se ne accorgono comunque al minuto successivo.
    date: Option<Handle>,
    /// Ultime preferenze lette. Restano valide anche se il servizio si interrompe.
    text: String,
    /// Lo stesso per mouse, tasti e gesti.
    gestures: String,
    /// Collegamenti con cui sono state lette e mostrate.
    links: [Option<u32>; 2],
    /// Profilo già chiesto al kernel per questo utente.
    energy: Option<Energy>,
}

/// Vero se manca solo un servizio di cui si può fare a meno.
fn is_optional(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::Missing(_) | Problem::Preferences(_) | Problem::Display(_)
    )
}

impl Look {
    /// Un utente inizia a usare il computer. `None` se il sistema non ha il servizio delle preferenze.
    pub(crate) fn open(
        services: &mut Services,
        base: &Base,
        owner: Owner,
    ) -> Result<Option<Self>, Problem> {
        if !services.has_preferences {
            return Ok(None);
        }
        let mut look = Self {
            owner,
            changes: None,
            date: services.watch_date(base)?,
            text: String::new(),
            gestures: String::new(),
            links: [None; 2],
            energy: None,
        };
        look.update(services, base, false, false)?;
        Ok(Some(look))
    }

    pub(crate) fn changes(&self) -> Option<&Handle> {
        self.changes.as_ref()
    }

    pub(crate) fn date(&self) -> Option<&Handle> {
        self.date.as_ref()
    }

    /// Legge e mostra ciò che è cambiato. `has_changed` e `has_new_date` indicano gli avvisi segnalati.
    pub(crate) fn update(
        &mut self,
        services: &mut Services,
        base: &Base,
        has_changed: bool,
        has_new_date: bool,
    ) -> Result<(), Problem> {
        let [shown, read] = services.look_links();
        let is_new = read.is_none() || read != self.links[1];
        let is_unknown = shown.is_none() || shown != self.links[0];
        let mut are_gestures_stale = is_unknown;
        // Dalla data dipendono fuso orario, aspetto automatico e orologio.
        let mut is_stale = is_unknown || has_new_date;
        if is_new || has_changed {
            match self.read(services, base, is_new) {
                Ok((text, gestures)) => {
                    is_stale |= text != self.text;
                    are_gestures_stale |= gestures != self.gestures;
                    self.text = text;
                    self.gestures = gestures;
                }
                Err(problem) if is_optional(&problem) => {
                    log!("Preferenze non lette: {problem:?}");
                }
                Err(problem) => return Err(problem),
            }
        }
        if let Ok(preferences) = Preferences::parse(&self.text) {
            self.set_energy(base, preferences.energy);
        }
        if is_stale && services.has_display && !self.text.is_empty() {
            show(services, base, Choices::Style(&self.text))?;
        }
        if are_gestures_stale && services.has_display && !self.gestures.is_empty() {
            show(services, base, Choices::Gestures(&self.gestures))?;
        }
        self.links = services.look_links();
        Ok(())
    }

    fn set_energy(&mut self, base: &Base, energy: Energy) {
        if self.energy == Some(energy) {
            return;
        }
        self.energy = Some(energy);
        let profile = match energy {
            Energy::Balanced => Profile::Balanced,
            Energy::Performance => Profile::Performance,
            Energy::Efficiency => Profile::Efficiency,
            Energy::Gaming => Profile::Gaming,
            Energy::Creative => Profile::Creative,
            Energy::Development => Profile::Development,
        };
        if let Err(error) = base.set_profile(profile) {
            log!("Profilo di sistema non cambiato: {error:?}");
        }
    }

    fn read(
        &mut self,
        services: &mut Services,
        base: &Base,
        is_new: bool,
    ) -> Result<(String, String), Problem> {
        if is_new {
            self.changes = None;
            services.ask_preferences(base, &Request::Begin(self.owner))?;
            // Prima di leggere: un cambiamento nel frattempo non va perso.
            (_, self.changes) = services.ask_preferences(base, &Request::Watch)?;
        }
        let (text, _) = services.ask_preferences(base, &Request::ReadOf(self.owner))?;
        let request = Request::ReadGesturesOf(self.owner);
        let (gestures, _) = services.ask_preferences(base, &request)?;
        Ok((text, gestures))
    }

    /// Risponde alla sessione, se ha chiesto un canale. Falso se non può più farlo.
    pub(crate) fn answer_door(
        &self,
        services: &mut Services,
        base: &Base,
        door: &Channel,
    ) -> Result<bool, Problem> {
        let mut failure = None;
        let is_open = answer_door(door, || {
            match services.ask_preferences(base, &Request::Share(self.owner)) {
                Ok((_, channel)) => channel.map(|channel| Settings(Channel(channel))),
                Err(problem) if is_optional(&problem) => None,
                Err(problem) => {
                    failure = Some(problem);
                    None
                }
            }
        });
        failure.map_or(Ok(is_open), Err)
    }

    /// Chi userà il computer dopo non deve trovare l'aspetto, i gesti e il profilo scelti da un altro.
    pub(crate) fn close(&mut self, services: &mut Services, base: &Base) -> Result<(), Problem> {
        self.set_energy(base, Energy::default());
        let initial = Preferences::default().to_string();
        if services.has_display && !self.text.is_empty() && self.text != initial {
            show(services, base, Choices::Style(&initial))?;
        }
        let initial = Gestures::default().to_string();
        if services.has_display && !self.gestures.is_empty() && self.gestures != initial {
            show(services, base, Choices::Gestures(&initial))?;
        }
        Ok(())
    }
}

fn show(services: &mut Services, base: &Base, choices: Choices<'_>) -> Result<(), Problem> {
    match services.apply(base, choices) {
        Ok(true) => Ok(()),
        Ok(false) => {
            log!("Scelte dell'utente non applicate");
            Ok(())
        }
        Err(problem) if is_optional(&problem) => {
            log!("Servizio grafico non disponibile: {problem:?}");
            Ok(())
        }
        Err(problem) => Err(problem),
    }
}
