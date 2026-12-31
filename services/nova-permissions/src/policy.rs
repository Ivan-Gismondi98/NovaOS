//! Risorse protette, profili e regole.

/// Quanto è isolata un'applicazione. Lo decide chi la avvia in base alla provenienza, mai
/// l'applicazione stessa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Profile {
    /// Parte del sistema.
    System,
    /// Installata e verificata.
    Standard,
    /// Esterna o non verificata.
    Restricted,
}

impl Profile {
    pub const ALL: [Self; 3] = [Self::System, Self::Standard, Self::Restricted];

    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|profile| *profile as u8 == byte)
    }

    /// Nome nei file.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "sistema",
            Self::Standard => "standard",
            Self::Restricted => "ristretto",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|profile| profile.name() == name)
    }
}

/// Risorsa che un'applicazione può usare solo con un permesso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Resource {
    /// Documenti dell'utente, in sola lettura.
    Documents,
    /// Documenti dell'utente, anche per modificarli ed eliminarli.
    DocumentChanges,
    /// Dischi e chiavette collegati al computer.
    RemovableStorage,
    /// Collegarsi ad altri computer.
    Network,
    Microphone,
    Camera,
    /// Immagini e registrazioni dello schermo.
    Screen,
    /// Appunti copiati da altre applicazioni.
    Clipboard,
    Location,
    /// Accesso diretto a un dispositivo USB.
    Devices,
    Gpu,
    /// Credenziali conservate dal sistema.
    Credentials,
    Notifications,
    /// Restare in esecuzione senza finestre, o avviarsi da sola.
    Background,
    /// Farsi raggiungere da altri computer. Serve anche [`Self::Network`].
    Listening,
    /// Raggiungere i dispositivi della rete locale, come router e stampanti. Serve anche [`Self::Network`].
    LocalNetwork,
    /// Fare domande al modello linguistico scelto dall'utente. Non dà accesso ai dati che il modello può leggere.
    Intelligence,
}

impl Resource {
    pub const ALL: [Self; 17] = [
        Self::Documents,
        Self::DocumentChanges,
        Self::RemovableStorage,
        Self::Network,
        Self::Microphone,
        Self::Camera,
        Self::Screen,
        Self::Clipboard,
        Self::Location,
        Self::Devices,
        Self::Gpu,
        Self::Credentials,
        Self::Notifications,
        Self::Background,
        Self::Listening,
        Self::LocalNetwork,
        Self::Intelligence,
    ];

    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.get(usize::from(byte)).copied()
    }

    /// Che cosa permette, per l'utente.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Documents => "Leggere i documenti",
            Self::DocumentChanges => "Modificare i documenti",
            Self::RemovableStorage => "Usare dischi e chiavette",
            Self::Network => "Usare la rete",
            Self::Microphone => "Ascoltare dal microfono",
            Self::Camera => "Usare la fotocamera",
            Self::Screen => "Leggere lo schermo",
            Self::Clipboard => "Leggere gli appunti copiati altrove",
            Self::Location => "Conoscere la posizione",
            Self::Devices => "Usare dispositivi USB",
            Self::Gpu => "Usare la scheda grafica",
            Self::Credentials => "Usare le credenziali salvate",
            Self::Notifications => "Inviare notifiche",
            Self::Background => "Restare attiva senza finestre",
            Self::Listening => "Ricevere collegamenti da altri computer",
            Self::LocalNetwork => "Raggiungere i dispositivi vicini",
            Self::Intelligence => "Fare domande all'intelligenza artificiale",
        }
    }

    /// Nome nei file e nel registro delle operazioni.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Documents => "documenti",
            Self::DocumentChanges => "modifica-documenti",
            Self::RemovableStorage => "dischi-esterni",
            Self::Network => "rete",
            Self::Microphone => "microfono",
            Self::Camera => "fotocamera",
            Self::Screen => "schermo",
            Self::Clipboard => "appunti",
            Self::Location => "posizione",
            Self::Devices => "dispositivi-usb",
            Self::Gpu => "gpu",
            Self::Credentials => "credenziali",
            Self::Notifications => "notifiche",
            Self::Background => "secondo-piano",
            Self::Listening => "connessioni-in-ingresso",
            Self::LocalNetwork => "rete-locale",
            Self::Intelligence => "intelligenza",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|resource| resource.name() == name)
    }
}

/// Insieme di risorse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resources(u32);

impl Resources {
    /// `None` se contiene risorse sconosciute.
    #[must_use]
    pub fn from_bits(bits: u32) -> Option<Self> {
        (bits >> Resource::ALL.len() == 0).then_some(Self(bits))
    }

    #[must_use]
    pub fn bits(self) -> u32 {
        self.0
    }

    #[must_use]
    pub fn contains(self, resource: Resource) -> bool {
        self.0 & (1 << resource as u8) != 0
    }

    pub fn insert(&mut self, resource: Resource) {
        self.0 |= 1 << resource as u8;
    }

    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Resource> {
        Resource::ALL
            .into_iter()
            .filter(move |resource| self.contains(*resource))
    }
}

impl FromIterator<Resource> for Resources {
    fn from_iter<T: IntoIterator<Item = Resource>>(resources: T) -> Self {
        let mut set = Self::default();
        for resource in resources {
            set.insert(resource);
        }
        set
    }
}

/// Che cosa serve per usare una risorsa dichiarata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Basta la dichiarazione.
    Automatic,
    /// Decide l'utente, che può farlo una volta per tutte.
    Ask,
    /// Decide l'utente, a ogni sessione.
    AskEachSession,
    /// Nessuno la può concedere.
    Forbidden,
}

/// Regola per una risorsa. Un profilo più isolato non è mai più permissivo di uno meno isolato.
#[must_use]
pub fn rule(profile: Profile, resource: Resource) -> Rule {
    match (resource, profile) {
        (Resource::Notifications | Resource::Gpu, Profile::System | Profile::Standard)
        | (
            Resource::Network
            | Resource::LocalNetwork
            | Resource::Devices
            | Resource::RemovableStorage
            | Resource::Background,
            Profile::System,
        ) => Rule::Automatic,

        (Resource::Notifications | Resource::Gpu | Resource::Network, Profile::Restricted)
        | (
            Resource::Network
            | Resource::LocalNetwork
            | Resource::RemovableStorage
            | Resource::Background,
            Profile::Standard,
        )
        | (
            Resource::Documents
            | Resource::DocumentChanges
            | Resource::Microphone
            | Resource::Camera
            | Resource::Clipboard
            | Resource::Location
            | Resource::Listening
            | Resource::Intelligence,
            Profile::System | Profile::Standard,
        ) => Rule::Ask,

        // Vedere lo schermo o le credenziali significa vedere anche le altre applicazioni.
        (Resource::Screen, _)
        | (Resource::Credentials, Profile::System | Profile::Standard)
        | (Resource::Devices, Profile::Standard)
        | (
            Resource::Documents
            | Resource::DocumentChanges
            | Resource::RemovableStorage
            | Resource::Microphone
            | Resource::Camera
            | Resource::Clipboard
            | Resource::Location
            | Resource::Listening
            | Resource::LocalNetwork
            | Resource::Intelligence,
            Profile::Restricted,
        ) => Rule::AskEachSession,

        (Resource::Devices | Resource::Credentials | Resource::Background, Profile::Restricted) => {
            Rule::Forbidden
        }
    }
}

/// Risposta per tutte le risorse che un'applicazione ha dichiarato. Ognuna compare in un solo insieme
/// tra i primi tre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evaluation {
    pub allowed: Resources,
    /// Manca una scelta dell'utente.
    pub ask: Resources,
    pub denied: Resources,
    /// Tra quelle da chiedere, le risorse per cui la scelta vale al massimo fino alla fine della
    /// sessione.
    pub session_only: Resources,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stricter_profiles_never_allow_more() {
        let strictness = |rule| match rule {
            Rule::Automatic => 0,
            Rule::Ask => 1,
            Rule::AskEachSession => 2,
            Rule::Forbidden => 3,
        };
        for resource in Resource::ALL {
            let [system, standard, restricted] =
                Profile::ALL.map(|profile| strictness(rule(profile, resource)));
            assert!(
                system <= standard && standard <= restricted,
                "{resource:?}: {system} {standard} {restricted}"
            );
            assert!(restricted > 0, "{resource:?} senza chiedere");
        }
    }

    #[test]
    fn sensitive_resources_always_need_the_user() {
        for resource in [
            Resource::Documents,
            Resource::DocumentChanges,
            Resource::Microphone,
            Resource::Camera,
            Resource::Screen,
            Resource::Clipboard,
            Resource::Location,
            Resource::Credentials,
            Resource::Listening,
        ] {
            for profile in Profile::ALL {
                assert_ne!(rule(profile, resource), Rule::Automatic, "{resource:?}");
            }
        }
    }

    #[test]
    fn numbers_and_names_are_distinct() {
        for (index, resource) in Resource::ALL.into_iter().enumerate() {
            assert_eq!(resource as usize, index);
            assert_eq!(Resource::from_byte(index as u8), Some(resource));
            assert_eq!(Resource::from_name(resource.name()), Some(resource));
        }
        assert_eq!(Resource::from_byte(17), None);
        assert_eq!(Resource::from_name("Rete"), None);
        for profile in Profile::ALL {
            assert_eq!(Profile::from_byte(profile as u8), Some(profile));
            assert_eq!(Profile::from_name(profile.name()), Some(profile));
        }
        assert_eq!(Profile::from_byte(3), None);
    }

    #[test]
    fn sets_refuse_unknown_resources() {
        let all: Resources = Resource::ALL.into_iter().collect();
        assert_eq!(Resources::from_bits(all.bits()), Some(all));
        assert_eq!(all.iter().count(), 17);
        assert_eq!(Resources::from_bits(1 << 17), None);
        assert_eq!(Resources::from_bits(u32::MAX), None);
        assert!(Resources::default().is_empty());
    }
}
