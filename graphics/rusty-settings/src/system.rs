//! I servizi veri.

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use nova_app_client::{Applications, Error as ManagerError, Refusal, Reply, Request};
use nova_app_manifest::{FILE, Kind, MAX_LENGTH, Manifest};
use nova_audio_protocol::Device;
use nova_backup_control::{
    Backups, CopyId, Error as BackupError, Item, Request as BackupRequest, State as BackupState,
};
use nova_clock_client::network::State as NetworkTime;
use nova_clock_client::{
    Clock, Error as ClockError, Refusal as ClockRefusal, Request as ClockRequest,
};
use nova_device_access_client::{Cards, Error as CardFailure};
use nova_display_client::{Door as DisplayDoor, Error as DisplayError};
use nova_file_choice::{Chosen, MAX_FILE, Parts, Pending, Wanted};
use nova_identity_client::{
    Error as IdentityError, Identity, Refusal as IdentityRefusal, Reply as IdentityReply,
    Request as IdentityRequest, Role as IdentityRole, User as Account,
};
use nova_intelligence::Intelligence;
use nova_intelligence_protocol::{Reply as IntelligenceReply, Request as IntelligenceRequest};
use nova_package_client::{
    Application, Packages, Refusal as PackageRefusal, Request as PackageRequest,
};
use nova_permissions::firewall::{Firewall, Place};
use nova_permissions::{Evaluation, Resource};
use nova_permissions_client::{
    Error as PermissionError, Permissions, Refusal as PermissionRefusal, Reply as PermissionReply,
    Request as PermissionRequest,
};
use nova_preferences::{Gestures, Preferences};
use nova_preferences_client::{
    Door, Error, Refusal as PreferencesRefusal, Request as Preference, Settings as Channel,
};
use nova_rt::ipc::Event as CardNews;
use nova_rt::{CallError, ipc};
use nova_sound::Direction;
use nova_system_sounds_client::{
    Error as SoundError, MAX_LENGTH as MAX_SOUND, Refusal as SoundRefusal, Reply as SoundReply,
    Request as SoundRequest, SystemSounds, Volume,
};
use nova_ui::Options;
use nova_update_client::{Refusal as UpdateRefusal, Updates, Versions};
use nova_update_search_control::{
    Error as SearchFailure, Request as SearchRequest, Search, State as SearchState,
};
use nova_vpn_client::{Door as VpnDoor, Error as VpnFailure, Summary, Vpn};
use nova_wifi_client::{
    Door as WifiDoor, Error as WifiError, Failure as WifiFailure, Link as WifiLink,
    Phase as WifiPhase,
};

use crate::installation::{PackageSource, Worker, describe, open_package};
use crate::{
    BackupContents, CardChange, CardError, CardList, Connection, Entry, FirewallChange, Grant,
    InstallError, Installation, MINIMUM, NearNetwork, PackageError, PackageFile, Page, Permission,
    Question, Refusal as UserRefusal, Role, SIZE, SavedNetwork, SavedVpn, SearchChange,
    SearchError, Services, Sounds, TITLE, UpdateError, UpdateFile, User, VpnChange, VpnError, Vpns,
    WRONG_SOUND, Wifi, WifiChange, facts, heard, list_profiles, read_profile, save_profile,
};

const INSTALLED: &str = "/programmi/applicazioni";
/// Applicazioni del sistema. Quelle installate non possono prendere il loro identificativo.
const SYSTEM: &str = "/programmi/sistema";
/// `Documenti/Profili` dell'utente.
const PROFILES: &str = "/profili";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const NOW: Option<Duration> = Some(Duration::ZERO);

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

fn read_manifest(folder: &Path) -> Option<Manifest> {
    let file = folder.join(FILE);
    if fs::metadata(&file).ok()?.len() > MAX_LENGTH as u64 {
        return None;
    }
    Manifest::parse(&fs::read_to_string(file).ok()?).ok()
}

/// Servizi ricevuti da chi ha avviato il programma.
pub struct System {
    door: Option<Door>,
    /// Assente dopo un'interruzione del servizio.
    preferences: Option<Channel>,
    applications: Option<Applications>,
    sounds: Option<SystemSounds>,
    /// Assente dopo un'interruzione del servizio: la sessione finisce con lui.
    identity: Option<Identity>,
    /// Presente dopo la password di un amministratore. Il servizio lo fa scadere.
    administration: Option<Identity>,
    /// Dove attendere la risposta: nel canale di amministrazione.
    is_administering: bool,
    /// Legge le protezioni della rete.
    firewall: Option<Permissions>,
    /// Le cambia, finché il servizio non lo fa scadere.
    protection: Option<Permissions>,
    /// Dice se la data è stata regolata.
    clock: Option<Clock>,
    /// La regola, finché il servizio non lo fa scadere.
    adjustment: Option<Clock>,
    /// Assente dopo un'interruzione del servizio.
    backups: Option<Backups>,
    vpn_door: Option<VpnDoor>,
    /// Assente prima dell'uso, e dopo un'interruzione del servizio.
    vpn: Option<Vpn>,
    wifi: Option<WifiLink>,
    /// Apre la finestra per scegliere un file.
    display: Rc<DisplayDoor>,
    /// File che l'utente sta scegliendo.
    file: Option<Pending>,
    /// Assente dopo un'interruzione del servizio, e sui dischi che non contengono due versioni.
    updates: Option<Updates>,
    /// Assente dopo un'interruzione del servizio.
    intelligence: Option<Intelligence>,
    /// Assente dopo un'interruzione del programma che cerca.
    search: Option<Search>,
    /// Versione che l'utente ha scelto, da installare.
    update: Option<Parts>,
    installation: Option<Worker<UpdateRefusal>>,
    /// Assente dopo un'interruzione del servizio.
    packages: Option<Packages>,
    /// Applicazione che l'utente ha scelto, da installare.
    package: Option<PackageSource>,
    package_installation: Option<Worker<PackageRefusal>>,
    /// Con l'evento che ne segnala i cambiamenti. Assenti per un ospite.
    cards: Option<(Cards, CardNews)>,
}

impl System {
    /// `service` restituisce il canale di un servizio, se il programma lo ha ricevuto.
    #[must_use]
    pub fn new(service: impl Fn(&str) -> Option<ipc::Channel>, display: Rc<DisplayDoor>) -> Self {
        Self {
            door: service(nova_preferences_client::SERVICE).map(Door),
            preferences: None,
            applications: service(nova_app_client::SERVICE).map(Applications::new),
            sounds: service(nova_system_sounds_client::SERVICE).map(SystemSounds),
            identity: service(nova_identity_client::SERVICE).map(Identity),
            administration: None,
            is_administering: false,
            firewall: service(nova_permissions_client::SERVICE).map(Permissions),
            protection: None,
            clock: service(nova_clock_client::SERVICE).map(Clock),
            adjustment: None,
            backups: service(nova_backup_control::SERVICE).map(Backups),
            vpn_door: service(nova_vpn_client::SERVICE).map(VpnDoor),
            vpn: None,
            wifi: service(nova_wifi_client::SERVICE)
                .map(|channel| WifiLink::new(WifiDoor(channel))),
            display,
            file: None,
            updates: service(nova_update_client::SERVICE).map(Updates),
            search: service(nova_update_search_control::SERVICE).map(Search),
            intelligence: service(nova_intelligence_protocol::SERVICE).map(Intelligence),
            update: None,
            installation: None,
            packages: service(nova_package_client::SERVICE).map(Packages),
            package: None,
            package_installation: None,
            cards: service(nova_device_access_client::SERVICE)
                .map(Cards)
                .and_then(|cards| cards.watch().ok().map(|news| (cards, news))),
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

    /// Una richiesta al servizio della VPN, ripetuta su un canale nuovo se nel frattempo è ripartito.
    fn ask_vpn<T>(
        &mut self,
        operation: impl Fn(&Vpn) -> Result<T, VpnFailure>,
    ) -> Result<T, VpnError> {
        if let Some(vpn) = &self.vpn {
            match operation(vpn) {
                Err(VpnFailure::Unavailable) => self.vpn = None,
                result => return result.map_err(vpn_error),
            }
        }
        let door = self.vpn_door.as_ref().ok_or(VpnError::Unavailable)?;
        let vpn = door.open().map_err(vpn_error)?;
        let result = operation(&vpn);
        if !matches!(result, Err(VpnFailure::Unavailable)) {
            self.vpn = Some(vpn);
        }
        result.map_err(vpn_error)
    }

    fn open_chooser(&self) -> Result<ipc::Channel, &'static str> {
        self.display.choose_file().map_err(|error| match error {
            DisplayError::Full => "La finestra per scegliere un file è già aperta.",
            _ => NO_WINDOW,
        })
    }

    fn evaluate(&mut self, name: &str) -> Option<Evaluation> {
        let applications = self.applications.as_mut()?;
        match applications.ask(&Request::Evaluate(name), TIMEOUT) {
            Ok(Reply::Evaluation(evaluation)) => Some(evaluation),
            _ => None,
        }
    }

    /// Una richiesta a cui il gestore risponde con lo stato del computer. Ne serve solo il volume.
    fn ask_controls(&mut self, request: &Request<'_>) -> Option<Volume> {
        match self.applications.as_mut()?.ask(request, TIMEOUT) {
            Ok(Reply::Controls(controls)) => {
                let volume = controls.volume?;
                Volume::new(volume.level(), volume.is_muted)
            }
            _ => None,
        }
    }

    fn read_firewall(&self) -> Option<Firewall> {
        let channel = self.firewall.as_ref()?;
        let mut firewall = Firewall::default();
        for index in 0.. {
            match channel.ask(&PermissionRequest::GetRule(index), TIMEOUT) {
                Ok((PermissionReply::Rule(rule, is_permanent), _)) => {
                    firewall.add(rule, is_permanent).ok()?;
                }
                Err(PermissionError::Refused(PermissionRefusal::NotFound)) => break,
                _ => return None,
            }
        }
        for index in 0.. {
            match channel.ask(&PermissionRequest::GetNetwork(index), TIMEOUT) {
                Ok((PermissionReply::Network(router), _)) => {
                    firewall.set_place(router, Place::Private).ok()?;
                }
                Err(PermissionError::Refused(PermissionRefusal::NotFound)) => break,
                _ => return None,
            }
        }
        match channel.ask(&PermissionRequest::GetNames, TIMEOUT) {
            Ok((PermissionReply::Names(server), _)) => firewall.set_names(Some(server)),
            Err(PermissionError::Refused(PermissionRefusal::NotFound)) => {}
            _ => return None,
        }
        Some(firewall)
    }

    /// Con il permesso di gestire gli utenti ottiene quello di cambiare il firewall.
    fn open_protection(&self) -> Option<Permissions> {
        let administration = self.administration.as_ref()?;
        let answer = administration.ask(&IdentityRequest::AuthorizeFirewall, TIMEOUT);
        let Ok((IdentityReply::Ticket(ticket), _)) = answer else {
            return None;
        };
        let request = PermissionRequest::Administer(ticket.0);
        match self.firewall.as_ref()?.ask(&request, TIMEOUT) {
            Ok((PermissionReply::Administration, protection)) => protection,
            _ => None,
        }
    }

    /// Apre la finestra per scegliere un file `.nova`, che può essere grande.
    fn choose_large(&mut self) -> Result<(), String> {
        let wanted = Wanted::new(&["nova"], MAX_FILE).ok_or(NO_WINDOW)?;
        let channel = self.open_chooser()?;
        self.file = Some(Pending::in_parts(channel, &wanted).map_err(|_| NO_WINDOW)?);
        Ok(())
    }

    /// Dopo [`Self::choose_large`]: il file, o niente se l'utente ha rinunciato. Assente finché non ha deciso.
    fn chosen_large(&mut self) -> Option<Option<Parts>> {
        match self.file.take()?.take_parts() {
            Err(pending) => {
                self.file = Some(pending);
                None
            }
            Ok(file) => Some(file),
        }
    }

    /// Un biglietto per installare o rimuovere, che vale una volta sola.
    fn authorize_installation<R>(&self) -> Result<[u8; 16], InstallError<R>> {
        let administration = self.administration.as_ref().ok_or(InstallError::Expired)?;
        match administration.ask(&IdentityRequest::AuthorizeInstallation, TIMEOUT) {
            Ok((IdentityReply::Ticket(ticket), _)) => Ok(ticket.0),
            _ => Err(InstallError::Expired),
        }
    }

    fn open_packages(&self) -> Result<Packages, PackageError> {
        let ticket = self.authorize_installation()?;
        let packages = self.packages.as_ref().ok_or(PackageError::Unavailable)?;
        Ok(packages.administer(ticket, TIMEOUT)?)
    }

    /// Come [`Self::open_protection`], per regolare la data.
    fn open_adjustment(&self) -> Option<Clock> {
        let administration = self.administration.as_ref()?;
        let answer = administration.ask(&IdentityRequest::AuthorizeClock, TIMEOUT);
        let Ok((IdentityReply::Ticket(ticket), _)) = answer else {
            return None;
        };
        self.clock.as_ref()?.administer(ticket.0, TIMEOUT).ok()
    }

    fn adjust(&mut self, request: &ClockRequest<'_>) -> Result<(), UserRefusal> {
        if self.adjustment.is_none() {
            self.adjustment = self.open_adjustment();
        }
        let adjustment = self.adjustment.as_ref().ok_or(UserRefusal::Expired)?;
        let refusal = match adjustment.perform(request, TIMEOUT) {
            Ok(()) => return Ok(()),
            Err(ClockError::Refused(ClockRefusal::Request)) => return Err(UserRefusal::Date),
            Err(ClockError::Refused(ClockRefusal::Denied)) => UserRefusal::Expired,
            Err(_) => UserRefusal::Unavailable,
        };
        self.adjustment = None;
        Err(refusal)
    }

    /// Le applicazioni che il gestore rifiuta, per esempio perché modificate, si tralasciano come nel launcher.
    fn read(&mut self, folder: &Path) -> Option<Entry> {
        let manifest = read_manifest(folder)?;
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

fn card_error(error: CardFailure) -> CardError {
    match error {
        CardFailure::Refused(failure) => CardError::Refused(failure),
        CardFailure::Unavailable => CardError::Unavailable,
    }
}

fn vpn_error(error: VpnFailure) -> VpnError {
    match error {
        VpnFailure::Refused(failure) => VpnError::Refused(failure),
        VpnFailure::Invalid(line) => VpnError::Invalid(line),
        VpnFailure::Unavailable => VpnError::Unavailable,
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

fn shown(user: Account) -> User {
    User {
        name: user.name,
        role: match user.role {
            IdentityRole::Guest => Role::Guest,
            IdentityRole::Standard => Role::Standard,
            IdentityRole::Administrator => Role::Administrator,
        },
    }
}

fn identity_role(role: Role) -> IdentityRole {
    match role {
        Role::Guest => IdentityRole::Guest,
        Role::Standard => IdentityRole::Standard,
        Role::Administrator => IdentityRole::Administrator,
    }
}

const NO_PREFERENCES: &str = "Il servizio delle preferenze non risponde. Riprova tra poco.";

const NO_WINDOW: &str = "La finestra per scegliere un file non si apre. Riprova tra poco.";

const NO_SOUNDS: &str =
    "Il servizio dei suoni non risponde. Esci e accedi di nuovo per ricollegarlo.";

fn sounds_reason(error: SoundError) -> String {
    match error {
        SoundError::Refused(SoundRefusal::Storage) => {
            "La scelta sui suoni non è stata salvata: il disco può essere pieno.".into()
        }
        SoundError::Refused(SoundRefusal::Wave) => WRONG_SOUND.into(),
        SoundError::Refused(SoundRefusal::Denied) => {
            "Un ospite non può usare i propri suoni.".into()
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
    let (mut events, mut replaced) = (Vec::new(), Vec::new());
    for index in 0.. {
        match service.ask(&SoundRequest::GetSound(index), &mut buffer, TIMEOUT) {
            Ok((
                SoundReply::Sound {
                    id,
                    is_enabled,
                    is_replaced,
                },
                _,
            )) => {
                events.push((id.to_owned(), is_enabled));
                if is_replaced {
                    replaced.push(id.to_owned());
                }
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
        replaced,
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

    fn profiles(&mut self) -> Result<Vec<String>, String> {
        list_profiles(Path::new(PROFILES))
    }

    fn read_profile(&mut self, name: &str) -> Result<String, String> {
        read_profile(Path::new(PROFILES), name)
    }

    fn save_profile(&mut self, name: &str, text: &str) -> Result<(), String> {
        save_profile(Path::new(PROFILES), name, text)
    }

    fn applications(&mut self) -> Vec<Entry> {
        let folders = fs::read_dir(INSTALLED).into_iter().flatten().flatten();
        let mut entries: Vec<Entry> = folders
            .filter_map(|folder| self.read(&folder.path()))
            .collect();
        entries.sort_by_cached_key(|entry| (entry.title.to_lowercase(), entry.name.clone()));
        entries
    }

    fn windowed(&mut self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        for folder in [SYSTEM, INSTALLED] {
            for folder in fs::read_dir(folder).into_iter().flatten().flatten() {
                if let Some(manifest) = read_manifest(&folder.path())
                    && manifest.kind == Kind::Application
                    && found.iter().all(|(name, _)| *name != manifest.name)
                {
                    found.push((manifest.name, manifest.title));
                }
            }
        }
        found.sort_by_cached_key(|(name, title)| (title.to_lowercase(), name.clone()));
        found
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

    fn replace_sound(&mut self, id: &str, content: &[u8]) -> Result<(), String> {
        let sounds = self.sounds.as_ref().ok_or(NO_SOUNDS)?;
        sounds.replace(id, content, TIMEOUT).map_err(sounds_reason)
    }

    fn choose_file(&mut self, wanted: &Wanted) -> Result<(), String> {
        let channel = self.open_chooser()?;
        self.file = Some(Pending::new(channel, wanted).map_err(|_| NO_WINDOW)?);
        Ok(())
    }

    fn chosen_file(&mut self) -> Option<Option<Chosen>> {
        let chosen = self.file.as_ref()?.take()?;
        self.file = None;
        Some(chosen)
    }

    fn wanted_page(&mut self) -> Option<Page> {
        match self.applications.as_mut()?.page() {
            Ok(page) => Page::from_name(&page?),
            Err(_) => {
                self.applications = None;
                None
            }
        }
    }

    fn handles(&self) -> Vec<&ipc::Handle> {
        let file = self.file.as_ref().map(Pending::handle);
        let applications = self.applications.as_ref().map(Applications::handle);
        file.into_iter().chain(applications).collect()
    }

    fn user(&mut self) -> Result<User, String> {
        const NO_IDENTITY: &str =
            "Il servizio degli utenti non risponde. Esci e accedi di nuovo per ricollegarlo.";
        let identity = self.identity.as_ref().ok_or(NO_IDENTITY)?;
        match identity.ask(&IdentityRequest::WhoAmI, TIMEOUT) {
            Ok((IdentityReply::User(user), _)) => Ok(shown(user)),
            _ => {
                // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
                self.identity = None;
                Err(NO_IDENTITY.into())
            }
        }
    }

    fn asks_password(&mut self) -> bool {
        let Some(identity) = &self.identity else {
            return true;
        };
        match identity.ask(&IdentityRequest::AsksPassword, TIMEOUT) {
            Ok((IdentityReply::Answer(answer), _)) => answer,
            Err(IdentityError::Refused(_)) => true,
            _ => {
                // Come per `user`.
                self.identity = None;
                true
            }
        }
    }

    fn ask(&mut self, question: &Question<'_>) {
        let request = match *question {
            Question::ChangePassword { old, new } => IdentityRequest::ChangePassword { old, new },
            Question::Administer { password } => IdentityRequest::Administer { password },
            Question::Create {
                name,
                password,
                role,
            } => IdentityRequest::CreateUser {
                name,
                password,
                role: identity_role(role),
            },
            Question::SetRole { name, role } => IdentityRequest::SetRole {
                name,
                role: identity_role(role),
            },
            Question::Replace { name, password } => IdentityRequest::SetPassword { name, password },
            Question::Delete { name } => IdentityRequest::DeleteUser { name },
            Question::SetAsksPassword(asks) => IdentityRequest::SetAsksPassword(asks),
        };
        self.is_administering = !matches!(
            question,
            Question::ChangePassword { .. } | Question::Administer { .. }
        );
        let channel = if self.is_administering {
            &mut self.administration
        } else {
            &mut self.identity
        };
        // Se non parte, `answer` risponde che il servizio non c'è.
        *channel = channel
            .take()
            .filter(|channel| channel.send(&request, TIMEOUT).is_ok());
    }

    fn users(&mut self) -> Result<Vec<User>, UserRefusal> {
        let channel = self.administration.as_ref();
        let channel = channel.ok_or(UserRefusal::Expired)?;
        let mut users = Vec::new();
        for index in 0.. {
            match channel.ask(&IdentityRequest::GetUser(index), TIMEOUT) {
                Ok((IdentityReply::User(user), _)) => users.push(shown(user)),
                Err(IdentityError::Refused(IdentityRefusal::NotFound)) => break,
                _ => {
                    self.administration = None;
                    return Err(UserRefusal::Expired);
                }
            }
        }
        Ok(users)
    }

    fn answer(&mut self) -> Option<Result<(), UserRefusal>> {
        let channel = if self.is_administering {
            &mut self.administration
        } else {
            &mut self.identity
        };
        let Some(identity) = channel else {
            return Some(Err(UserRefusal::Unavailable));
        };
        Some(match identity.receive(NOW) {
            Err(IdentityError::Call(CallError::TimedOut)) => return None,
            Ok((IdentityReply::Shared, Some(administration))) => {
                self.administration = Some(administration);
                self.protection = None;
                self.adjustment = None;
                Ok(())
            }
            Ok((IdentityReply::Done | IdentityReply::User(_), _)) => Ok(()),
            Err(IdentityError::Refused(refusal)) => Err(match refusal {
                IdentityRefusal::Wrong => UserRefusal::Wrong,
                IdentityRefusal::Blocked(seconds) => UserRefusal::Blocked(seconds),
                IdentityRefusal::Password => UserRefusal::Weak,
                IdentityRefusal::Denied => UserRefusal::Expired,
                IdentityRefusal::Name => UserRefusal::Name,
                IdentityRefusal::Exists => UserRefusal::Exists,
                IdentityRefusal::LastAdministrator => UserRefusal::LastAdministrator,
                IdentityRefusal::Limit => UserRefusal::Limit,
                IdentityRefusal::NotFound
                | IdentityRefusal::Request
                | IdentityRefusal::Unavailable => UserRefusal::Unavailable,
            }),
            Ok(_) | Err(_) => {
                *channel = None;
                Err(UserRefusal::Unavailable)
            }
        })
    }

    fn volume(&mut self) -> Option<Volume> {
        self.ask_controls(&Request::GetControls)
    }

    fn set_volume(&mut self, volume: Volume) -> Option<Volume> {
        let volume = nova_app_client::Volume::new(volume.level(), volume.is_muted)?;
        self.ask_controls(&Request::SetVolume(volume))
    }

    fn sound_devices(&mut self) -> Vec<Device> {
        let mut devices = Vec::new();
        let Some(applications) = &mut self.applications else {
            return devices;
        };
        for index in 0.. {
            match applications.ask(&Request::GetSoundDevice(index), TIMEOUT) {
                Ok(Reply::SoundDevice(Some(device))) => devices.push(device),
                _ => break,
            }
        }
        devices
    }

    fn choose_sound_device(&mut self, direction: Direction, number: u32) -> bool {
        let request = Request::ChooseSoundDevice(direction, number);
        let applications = self.applications.as_mut();
        let answer = applications.map(|service| service.ask(&request, TIMEOUT));
        matches!(answer, Some(Ok(Reply::Done)))
    }

    fn vpns(&mut self) -> Option<Vpns> {
        self.vpn_door.as_ref()?;
        let vpns = self.ask_vpn(|vpn| {
            let mut entries = Vec::new();
            while let Some(entry) = vpn.entry(entries.len() as u32)? {
                entries.push(SavedVpn {
                    id: entry.id,
                    name: entry.name,
                });
            }
            Ok(Vpns {
                entries,
                state: vpn.state()?,
            })
        });
        vpns.ok()
    }

    fn wifi(&mut self) -> Option<Wifi> {
        let link = self.wifi.as_mut()?;
        let saved = link.perform(nova_wifi_client::Wifi::saved);
        let saved = match saved {
            Err(WifiError::Unavailable) => return None,
            saved => saved.unwrap_or_default(),
        };
        let saved = saved.into_iter().map(|network| SavedNetwork {
            ssid: network.ssid,
            address: network.address,
            is_card: network.is_card,
        });
        let saved = saved.collect();
        let found = link.perform(|wifi| Ok((wifi.state()?, wifi.networks()?)));
        match found {
            Ok((state, networks)) => Some(Wifi {
                phase: state.phase,
                failure: state.failure,
                is_searching: state.is_searching,
                ssid: state.ssid,
                networks: networks
                    .into_iter()
                    .map(|network| NearNetwork {
                        ssid: network.ssid,
                        signal: network.signal,
                        security: network.security,
                    })
                    .collect(),
                saved,
            }),
            Err(WifiError::Refused(failure)) => Some(Wifi {
                phase: WifiPhase::Idle,
                failure: Some(failure),
                is_searching: false,
                ssid: Vec::new(),
                networks: Vec::new(),
                saved,
            }),
            Err(WifiError::Unavailable) => None,
        }
    }

    fn change_wifi(&mut self, change: WifiChange<'_>) -> Result<(), WifiFailure> {
        let link = self.wifi.as_mut().ok_or(WifiFailure::NoRadio)?;
        let result = link.perform(|wifi| match change {
            WifiChange::Search => wifi.search(),
            WifiChange::Connect {
                ssid,
                password,
                is_hidden,
            } => wifi.connect(ssid, password, is_hidden),
            WifiChange::ConnectSaved(ssid) => wifi.connect_saved(ssid),
            WifiChange::Disconnect => wifi.disconnect(),
            WifiChange::Forget(ssid) => wifi.forget(ssid),
            WifiChange::ChooseAddress { ssid, is_card } => wifi.choose_address(ssid, is_card),
        });
        result.map_err(|error| match error {
            WifiError::Refused(failure) => failure,
            WifiError::Unavailable => WifiFailure::NoRadio,
        })
    }

    fn describe_vpn(&mut self, id: u32) -> Option<Summary> {
        self.ask_vpn(|vpn| vpn.describe(id)).ok()
    }

    fn change_vpn(&mut self, change: VpnChange) -> Result<(), VpnError> {
        self.ask_vpn(|vpn| match change {
            VpnChange::Connect(id) => vpn.connect(id),
            VpnChange::Disconnect => vpn.disconnect(),
            VpnChange::Remove(id) => vpn.remove(id),
        })
    }

    fn prepare_vpn(&mut self, content: &[u8]) -> Result<Summary, VpnError> {
        self.ask_vpn(|vpn| vpn.prepare(content))
    }

    fn add_vpn(&mut self, name: &str) -> Result<(), VpnError> {
        let administration = self.administration.as_ref().ok_or(VpnError::Expired)?;
        let answer = administration.ask(&IdentityRequest::AuthorizeVpn, TIMEOUT);
        let Ok((IdentityReply::Ticket(ticket), _)) = answer else {
            return Err(VpnError::Expired);
        };
        // Il servizio conserva ciò che ha letto su questo canale: un altro non lo ha.
        let vpn = self.vpn.as_ref().ok_or(VpnError::Unavailable)?;
        vpn.add(ticket.0, name).map(|_| ()).map_err(vpn_error)
    }

    fn network(&mut self) -> Connection {
        let applications = self.applications.as_mut();
        let answer = applications.map(|service| service.ask(&Request::GetNetwork, TIMEOUT));
        let status = match answer {
            Some(Ok(Reply::Network(status))) => status,
            _ => None,
        };
        let firewall = self.read_firewall();
        if firewall.is_none() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.firewall = None;
        }
        Connection { status, firewall }
    }

    fn change_firewall(&mut self, change: &FirewallChange) -> Result<(), UserRefusal> {
        let request = match change.clone() {
            FirewallChange::SetPlace(router, place) => PermissionRequest::SetPlace(router, place),
            FirewallChange::Add(rule) => PermissionRequest::AddRule {
                rule,
                is_permanent: true,
            },
            FirewallChange::Remove(rule) => PermissionRequest::RemoveRule(rule),
            FirewallChange::SetNames(server) => PermissionRequest::SetNames(server),
        };
        if self.protection.is_none() {
            self.protection = self.open_protection();
        }
        let protection = self.protection.as_ref().ok_or(UserRefusal::Expired)?;
        let refusal = match protection.perform(&request, TIMEOUT) {
            // Un'altra regola lo blocca già, oppure non c'è più.
            Ok(())
            | Err(PermissionError::Refused(
                PermissionRefusal::Covered | PermissionRefusal::NotFound,
            )) => return Ok(()),
            Err(PermissionError::Refused(PermissionRefusal::Limit)) => {
                return Err(UserRefusal::Limit);
            }
            Err(PermissionError::Refused(PermissionRefusal::Denied)) => UserRefusal::Expired,
            Err(_) => UserRefusal::Unavailable,
        };
        self.protection = None;
        Err(refusal)
    }

    fn versions(&mut self) -> Option<Versions> {
        let versions = self.updates.as_ref()?.versions(TIMEOUT);
        if versions.is_err() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.updates = None;
        }
        versions.ok()
    }

    fn choose_update(&mut self) -> Result<(), String> {
        self.update = None;
        self.choose_large()
    }

    fn chosen_update(&mut self) -> Option<Result<Option<UpdateFile>, UpdateError>> {
        let Some(file) = self.chosen_large()? else {
            return Some(Ok(None));
        };
        let described = describe(&file);
        self.update = described.is_ok().then_some(file);
        Some(described.map(Some))
    }

    fn forget_update(&mut self) {
        self.update = None;
    }

    fn install_update(&mut self) -> Result<(), UpdateError> {
        let ticket = self.authorize_installation()?;
        let updates = self.updates.as_ref().ok_or(UpdateError::Unavailable)?;
        let administrator = updates.administer(ticket, TIMEOUT)?;
        let file = self.update.take().ok_or(UpdateError::Unreadable)?;
        self.installation = Some(Worker::update(file, administrator)?);
        Ok(())
    }

    fn installation(&mut self) -> Installation {
        let state = self.installation.as_mut().map(Worker::state);
        let state = state.unwrap_or(Installation::Ended(Err(UpdateError::Unavailable)));
        if matches!(state, Installation::Ended(_)) {
            self.installation = None;
        }
        state
    }

    fn stop_update(&mut self) {
        if let Some(worker) = &self.installation {
            worker.stop();
        }
    }

    fn search(&mut self) -> Option<SearchState> {
        let state = self.search.as_ref()?.state();
        if state.is_err() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.search = None;
        }
        state.ok()
    }

    fn change_search(&mut self, change: SearchChange) -> Result<(), SearchError> {
        let request = match change {
            SearchChange::SetDaily(is_daily) => SearchRequest::SetDaily(is_daily),
            SearchChange::Search => SearchRequest::Search,
            SearchChange::Install => {
                let ticket = self.authorize_installation::<()>();
                SearchRequest::Install(ticket.map_err(|_| SearchError::Expired)?)
            }
            SearchChange::Stop => SearchRequest::Cancel,
        };
        let search = self.search.as_ref().ok_or(SearchError::Unavailable)?;
        search.perform(&request).map_err(|error| match error {
            SearchFailure::Busy => SearchError::Busy,
            SearchFailure::Refused => SearchError::Refused,
            SearchFailure::Unavailable => {
                self.search = None;
                SearchError::Unavailable
            }
        })
    }

    fn packages(&mut self) -> Option<Vec<Application>> {
        let mut found = Vec::new();
        loop {
            match self.packages.as_ref()?.get(found.len() as u32, TIMEOUT) {
                Ok(Some(application)) => found.push(application),
                Ok(None) => return Some(found),
                Err(_) => {
                    // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
                    self.packages = None;
                    return None;
                }
            }
        }
    }

    fn choose_package(&mut self) -> Result<(), String> {
        self.package = None;
        self.choose_large()
    }

    fn chosen_package(&mut self) -> Option<Result<Option<PackageFile>, PackageError>> {
        let Some(file) = self.chosen_large()? else {
            return Some(Ok(None));
        };
        Some(open_package(file).map(|(source, described)| {
            self.package = Some(source);
            Some(described)
        }))
    }

    fn forget_package(&mut self) {
        self.package = None;
    }

    fn install_package(&mut self) -> Result<(), PackageError> {
        let administrator = self.open_packages()?;
        let source = self.package.take().ok_or(PackageError::Unreadable)?;
        self.package_installation = Some(Worker::package(source, administrator)?);
        Ok(())
    }

    fn package_installation(&mut self) -> Installation<PackageError> {
        let state = self.package_installation.as_mut().map(Worker::state);
        let state = state.unwrap_or(Installation::Ended(Err(PackageError::Unavailable)));
        if matches!(state, Installation::Ended(_)) {
            self.package_installation = None;
        }
        state
    }

    fn stop_package(&mut self) {
        if let Some(worker) = &self.package_installation {
            worker.stop();
        }
    }

    fn remove_package(&mut self, name: &str) -> Result<(), PackageError> {
        let administrator = self.open_packages()?;
        Ok(administrator.perform(&PackageRequest::Uninstall(name), TIMEOUT)?)
    }

    fn intelligence(&mut self, request: &IntelligenceRequest) -> Option<IntelligenceReply> {
        let reply = self.intelligence.as_ref()?.ask(request);
        if reply.is_none() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.intelligence = None;
        }
        reply
    }

    fn cards(&mut self) -> Option<CardList> {
        let (cards, _) = self.cards.as_ref()?;
        let read = || {
            let mut list = CardList::default();
            while let Some(card) = cards.card(list.connected.len() as u32)? {
                list.connected.push(card);
            }
            while let Some(card) = cards.known(list.known.len() as u32)? {
                list.known.push(card);
            }
            Ok::<_, CardFailure>(list)
        };
        read().ok()
    }

    fn cards_handle(&self) -> Option<&nova_rt::ipc::Handle> {
        self.cards.as_ref().map(|(_, news)| &news.0)
    }

    fn change_cards(&mut self, change: CardChange) -> Result<(), CardError> {
        let (cards, _) = self.cards.as_ref().ok_or(CardError::Unavailable)?;
        let ticket = || {
            let administration = self.administration.as_ref().ok_or(CardError::Expired)?;
            match administration.ask(&IdentityRequest::AuthorizeDevice, TIMEOUT) {
                Ok((IdentityReply::Ticket(ticket), _)) => Ok(ticket.0),
                _ => Err(CardError::Expired),
            }
        };
        let result = match change {
            CardChange::Allow { card, is_permanent } => cards.allow(ticket()?, card, is_permanent),
            CardChange::Refuse(card) => cards.refuse(card),
            CardChange::Revoke(card) => cards.revoke(ticket()?, card),
            CardChange::Stop(card) => cards.stop(card),
            CardChange::Forget(serial) => cards.forget(ticket()?, serial),
        };
        result.map_err(card_error)
    }

    fn date(&mut self) -> u64 {
        nova_rt::date().map_or(0, |date| date.as_secs())
    }

    fn is_date_corrected(&mut self) -> Option<bool> {
        let correction = self.clock.as_ref()?.correction(TIMEOUT);
        if correction.is_err() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.clock = None;
        }
        Some(correction.ok()? != 0)
    }

    fn set_date(&mut self, date: Option<u64>) -> Result<(), UserRefusal> {
        self.adjust(&date.map_or(ClockRequest::Restore, ClockRequest::SetDate))
    }

    fn network_time(&mut self) -> Option<NetworkTime> {
        let state = self.clock.as_ref()?.network(TIMEOUT);
        if state.is_err() {
            // Come per `is_date_corrected`.
            self.clock = None;
        }
        state.ok()
    }

    fn set_time_servers(&mut self, servers: &str) -> Result<(), UserRefusal> {
        self.adjust(&ClockRequest::SetServers(servers))
    }

    fn backups(&mut self) -> Option<BackupState> {
        let state = self.backups.as_ref()?.state();
        if state.is_err() {
            // Una risposta in ritardo si confonderebbe con quella a un'altra richiesta.
            self.backups = None;
        }
        state.ok()
    }

    fn backup_contents(&mut self) -> BackupContents {
        let read = |backups: &Backups| {
            Ok::<_, BackupError>(BackupContents {
                disks: backups.disks()?,
                copies: backups.copies()?,
                recovery_key: backups.recovery_key()?,
            })
        };
        let contents = self.backups.as_ref().map(read);
        let Some(Ok(contents)) = contents else {
            self.backups = None;
            return BackupContents::default();
        };
        contents
    }

    fn backup_items(&mut self, copy: CopyId, folder: &str) -> Option<Vec<Item>> {
        let result = self.backups.as_ref()?.items(copy, folder);
        if matches!(result, Err(BackupError::Unavailable)) {
            self.backups = None;
        }
        result.ok()
    }

    fn change_backups(&mut self, request: &BackupRequest<'_>) -> bool {
        let result = self
            .backups
            .as_ref()
            .map(|backups| backups.perform(request));
        if matches!(result, Some(Err(BackupError::Unavailable))) {
            self.backups = None;
        }
        matches!(result, Some(Ok(())))
    }

    fn keep_restored(&mut self) -> bool {
        let applications = self.applications.as_mut();
        let answer = applications.map(|service| service.ask(&Request::KeepRestored, TIMEOUT));
        matches!(answer, Some(Ok(Reply::Done)))
    }

    fn facts(&mut self) -> Vec<(String, String)> {
        facts(std::env::consts::ARCH)
    }
}
