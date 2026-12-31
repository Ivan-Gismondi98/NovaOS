//! Collega la scrivania ai servizi della sessione.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nova_app_client::{
    Applications, Incoming as Answer, Opening, Outcome, Refusal, Reply, Request as Question,
};
use nova_device_access_client::Cards;
use nova_display_client::{
    Display, Door, EVENTS_LENGTH, Error, EventKind, Incoming, Margins, Panel, Size, Window,
    WindowId,
};
use nova_display_protocol::{Event, News as DisplayNews, Previews, Request};
use nova_preferences::Gestures;
use nova_preferences_client::{
    Door as PreferencesDoor, Error as SaveError, Request as Preference, Settings,
};
use nova_rt::CallError;
use nova_rt::ipc::wait;
use nova_system_sounds_client::{Notifier, SystemSounds};
use nova_ui::theme::base;
use nova_ui::{Problem, Surface, View};
use nova_update_search_control::Search;
use nova_vpn_client::Door as VpnDoor;
use nova_wifi_client::Door as WifiDoor;

use crate::cards_link::CardsLink;
use crate::documents::Documents;
use crate::documents_link::DocumentsLink;
use crate::updates_link::{News, UpdatesLink};
use crate::vpn_link::VpnLink;
use crate::wifi_link::WifiLink;
use crate::{Command, DockLook, End, Part, Shelves, State, Titles, VpnChange, has_trash};

const SYSTEM: &str = "/programmi/sistema";
const INSTALLED: &str = "/programmi/applicazioni";
/// Documenti dell'utente.
const DOCUMENTS: &str = "/dati/documenti";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const NOW: Option<Duration> = Some(Duration::ZERO);
const MINUTE: u64 = 60;
/// Tempo tra due sguardi al Cestino mentre RustyFiles è aperto. Altrimenti basta uno al minuto.
const TRASH_INTERVAL: Duration = Duration::from_secs(2);
/// Attesa prima di rileggere le applicazioni installate, se il disco non risponde.
const SHELVES_INTERVAL: Duration = Duration::from_secs(5);
/// Tempo che le applicazioni hanno per chiudersi, prima di chiedere all'utente.
const PATIENCE: Duration = Duration::from_secs(5);

/// Parte sullo schermo.
struct Shown {
    surface: Surface,
    panel: Panel,
    size: Size,
    /// Anteprime chieste per ultime.
    previews: Previews,
}

pub struct Options<'a> {
    pub user: &'a str,
    /// Offre di bloccare lo schermo: serve una password per sbloccarlo.
    pub can_lock: bool,
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
    /// Assente se i suoni di sistema non funzionano.
    pub sounds: Option<SystemSounds>,
    /// Assente se la sessione non può usare le VPN.
    pub vpn: Option<VpnDoor>,
    /// Assente se la sessione non può scegliere la rete Wi-Fi.
    pub wifi: Option<WifiDoor>,
    /// Assente se la sessione non può autorizzare le schede.
    pub cards: Option<Cards>,
    /// Assente se la sessione non può cercare nuove versioni, o non deve chiederlo.
    pub search: Option<Search>,
    /// Riceve lo stato dopo ogni cambiamento: serve alle prove.
    pub changed: &'a mut dyn FnMut(&State),
}

/// Applicazioni preferite e recenti sul disco.
struct Memory {
    door: PreferencesDoor,
    /// Assente dopo un'interruzione del servizio.
    settings: Option<Settings>,
}

impl Memory {
    /// Esegue un'operazione, una seconda volta se nel frattempo il servizio è ripartito.
    fn perform<T>(
        &mut self,
        operation: impl Fn(&Settings) -> Result<T, SaveError>,
    ) -> Result<T, SaveError> {
        if let Some(settings) = &self.settings {
            match operation(settings) {
                Err(SaveError::Call(_)) => self.settings = None,
                result => return result,
            }
        }
        let settings = self.door.open()?;
        let result = operation(&settings);
        self.settings = Some(settings);
        result
    }
}

/// Che cosa si è chiesto al gestore: le risposte arrivano nello stesso ordine.
#[derive(Clone, Debug)]
enum Asked {
    Launch,
    /// Un documento, che nel frattempo può non esserci più.
    Document,
    /// Applicazione con questo numero, cercata a questa posizione tra quelle aperte.
    Identity(u32, u32),
    /// Permessi dell'applicazione con questo nome.
    Evaluation(String),
    Choice,
    Controls,
    Volume,
    Suspension,
}

struct Desktop<'a> {
    door: Door,
    display: Display,
    applications: Applications,
    /// Richieste al gestore ancora senza risposta, dalla prima.
    asked: VecDeque<Asked>,
    /// Assente se il servizio non funziona: le scelte valgono fino all'uscita.
    memory: Option<Memory>,
    state: State,
    shelves: Shelves,
    /// Quando rileggere le applicazioni installate, se l'ultima lettura non è riuscita.
    shelves_check: Option<Instant>,
    /// Nell'ordine di [`Part::ALL`].
    parts: [Option<Shown>; Part::COUNT],
    last_id: u32,
    /// Ultimo aspetto ricevuto, per le parti che compaiono dopo.
    style: Option<EventKind>,
    /// Lo stesso per come riconoscere i clic.
    pointing: Option<EventKind>,
    /// Dock diverso da quello delle preferenze, mentre l'utente lo modifica.
    preview: Option<DockLook>,
    margins: Margins,
    minute: u64,
    /// Quando guardare di nuovo nel Cestino.
    trash_check: Instant,
    /// RustyFiles era aperto all'ultimo sguardo. Quando si apre o si chiude si guarda subito.
    could_change_trash: bool,
    started: Instant,
    /// Fine dell'attesa delle applicazioni, mentre l'utente esce.
    deadline: Option<Instant>,
    portable: bool,
    /// Installati a parte, per i nomi in altre scritture.
    fonts: Vec<&'static [u8]>,
    titles: Titles,
    sounds: Option<Notifier>,
    vpn: Option<VpnLink>,
    wifi: Option<WifiLink>,
    cards: Option<CardsLink>,
    updates: Option<UpdatesLink>,
    documents: Option<DocumentsLink>,
    changed: &'a mut dyn FnMut(&State),
}

/// Mostra la scrivania finché l'utente non esce, e restituisce come.
pub fn run(
    door: Door,
    applications: Applications,
    preferences: Option<PreferencesDoor>,
    options: Options<'_>,
) -> Result<End, Box<dyn std::error::Error>> {
    let display = Display(door.open().map_err(Problem::from)?);
    let fonts = nova_app_fonts::take();
    let mut desktop = Desktop {
        door,
        display,
        applications,
        asked: VecDeque::new(),
        memory: preferences.map(|door| Memory {
            door,
            settings: None,
        }),
        state: State::new(options.user),
        shelves: Shelves::default(),
        shelves_check: None,
        parts: [const { None }; Part::COUNT],
        last_id: 0,
        style: None,
        pointing: None,
        preview: None,
        margins: Margins::default(),
        minute: 0,
        trash_check: Instant::now(),
        could_change_trash: false,
        started: Instant::now(),
        deadline: None,
        portable: options.portable,
        titles: Titles::new(fonts.clone(), options.portable),
        fonts,
        sounds: options.sounds.map(Notifier::new),
        vpn: options.vpn.and_then(|door| VpnLink::start(door).ok()),
        wifi: options.wifi.and_then(|door| WifiLink::start(door).ok()),
        cards: options.cards.and_then(|cards| CardsLink::start(cards).ok()),
        updates: options
            .search
            .and_then(|search| UpdatesLink::start(search).ok()),
        documents: DocumentsLink::start(DOCUMENTS.into()).ok(),
        changed: options.changed,
    };
    desktop.state.set_can_lock(options.can_lock);
    let can_suspend = match desktop.applications.perform(&Question::CanSuspend, TIMEOUT) {
        Ok(()) => true,
        Err(nova_app_client::Error::Refused(_)) => false,
        Err(error) => return Err(format!("gestore delle applicazioni: {error:?}").into()),
    };
    desktop.state.set_can_suspend(can_suspend);
    if desktop.vpn.is_some() {
        desktop.state.offer_vpns();
    }
    if desktop.wifi.is_some() {
        desktop.state.offer_wifi();
    }
    // Dopo un'interruzione le applicazioni di prima sono ancora aperte.
    for index in 0.. {
        match desktop.applications.running(index, TIMEOUT) {
            Ok(Some((id, name))) => desktop.state.resumed(id, name),
            Ok(None) => break,
            Err(error) => return Err(format!("gestore delle applicazioni: {error:?}").into()),
        }
    }
    if let Some(memory) = &mut desktop.memory {
        match memory.perform(|settings| settings.read_applications(TIMEOUT)) {
            Ok(applications) => desktop.state.set_applications(applications),
            Err(error) => println!("Applicazioni preferite non lette: {error:?}"),
        }
        match memory.perform(|settings| settings.read_folders(TIMEOUT)) {
            Ok(folders) => desktop.state.set_folders(folders),
            Err(error) => println!("Cartelle del dock non lette: {error:?}"),
        }
        match memory.perform(|settings| settings.read_notifications(TIMEOUT)) {
            Ok(notifications) => desktop.state.set_notifications(notifications),
            Err(error) => println!("Scelte sulle notifiche non lette: {error:?}"),
        }
    }
    desktop.tick()?;
    loop {
        match desktop.show() {
            Ok(end) => return Ok(end),
            Err(problem) if problem.is_disconnection() => desktop.reconnect()?,
            Err(problem) => return Err(problem.into()),
        }
    }
}

fn seconds() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_secs())
}

impl Desktop<'_> {
    /// Torna quando l'utente esce.
    fn show(&mut self) -> Result<End, Problem> {
        loop {
            self.arrange()?;
            self.draw()?;
            self.draw_titles()?;
            (self.changed)(&self.state);
            self.wait()?;
            self.state.set_now(self.started.elapsed());
            self.receive()?;
            self.collect()?;
            self.collect_vpn();
            self.collect_wifi();
            if let Some(cards) = self.cards.as_ref().and_then(CardsLink::list) {
                self.state.cards_read(&cards);
            }
            self.collect_updates();
            if let Some(found) = self.documents.as_ref().and_then(DocumentsLink::found) {
                self.state.documents_found(found);
            }
            self.tick()?;
            self.check_deadline();
            for event in self.state.take_sounds() {
                if let Some(sounds) = &mut self.sounds {
                    sounds.play(event);
                }
            }
            if self.state.needs_gestures() {
                let gestures = self.gestures();
                self.state.set_gestures(gestures);
                // Un amministratore può averne appena installata una.
                self.refresh();
            }
            for command in self.state.take_commands() {
                if let Command::End(end) = command {
                    return Ok(end);
                }
                self.perform(command)?;
            }
        }
    }

    fn wait(&self) -> Result<(), Problem> {
        let mut next = Duration::from_secs(MINUTE - seconds() % MINUTE);
        if let Some(deadline) = self.deadline {
            next = next.min(deadline.saturating_duration_since(Instant::now()));
        }
        if let Some(end) = self.state.next_change() {
            next = next.min(end.saturating_sub(self.started.elapsed()));
        }
        next = next.min(if self.must_check_trash() {
            Duration::ZERO
        } else {
            self.trash_check.saturating_duration_since(Instant::now())
        });
        if let Some(check) = self.shelves_check {
            next = next.min(check.saturating_duration_since(Instant::now()));
        }
        let mut handles = vec![&self.display.0.0, self.applications.handle()];
        handles.extend(self.vpn.as_ref().map(VpnLink::handle));
        handles.extend(self.wifi.as_ref().map(WifiLink::handle));
        handles.extend(self.cards.as_ref().map(CardsLink::handle));
        handles.extend(self.updates.as_ref().map(UpdatesLink::handle));
        handles.extend(self.documents.as_ref().map(DocumentsLink::handle));
        match wait(&handles, Some(next)) {
            Ok(_) | Err(CallError::TimedOut) => Ok(()),
            Err(error) => Err(Problem::Drawing(format!("attesa fallita: {error:?}"))),
        }
    }

    fn must_check_trash(&self) -> bool {
        self.could_change_trash != self.state.can_change_trash()
            || self.trash_check <= Instant::now()
    }

    /// Le applicazioni che non si chiudono in tempo non tengono ferma l'uscita: decide l'utente.
    fn check_deadline(&mut self) {
        if !self.state.is_waiting() {
            self.deadline = None;
        } else if *self
            .deadline
            .get_or_insert_with(|| Instant::now() + PATIENCE)
            <= Instant::now()
        {
            self.state.waited();
            self.deadline = None;
        }
    }

    fn take_keyboard(&mut self, part: Part) -> Result<(), Problem> {
        if let Some(shown) = &self.parts[part as usize] {
            let request = Request::TakeKeyboard(shown.surface.id());
            self.display.send(&request, None)?;
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Problem> {
        self.state.set_now(self.started.elapsed());
        if let Some((part, event)) = self.state.check_hold() {
            self.pass(part, event)?;
        }
        if self.must_check_trash() {
            self.state.set_has_trash(has_trash(Path::new(DOCUMENTS)));
            self.could_change_trash = self.state.can_change_trash();
            let interval = if self.could_change_trash {
                TRASH_INTERVAL
            } else {
                Duration::from_secs(MINUTE)
            };
            self.trash_check = Instant::now() + interval;
        }
        let minute = seconds() / MINUTE;
        if minute != self.minute {
            self.minute = minute;
            self.state.set_time(minute);
            self.refresh();
        } else if self
            .shelves_check
            .is_some_and(|check| check <= Instant::now())
        {
            self.refresh();
        }
        Ok(())
    }

    /// Le applicazioni installate possono cambiare in ogni momento.
    fn refresh(&mut self) {
        let read = self.shelves.read(Path::new(SYSTEM), Path::new(INSTALLED));
        if let Err(error) = &read
            && self.shelves_check.is_none()
        {
            println!("Applicazioni installate non lette: {error}");
        }
        self.shelves_check = read.is_err().then(|| Instant::now() + SHELVES_INTERVAL);
        self.state.set_installed(self.shelves.all());
    }

    fn receive(&mut self) -> Result<(), Problem> {
        loop {
            let mut buffer = [0; EVENTS_LENGTH];
            let events: Vec<Event> = match self.display.receive_all(&mut buffer, NOW) {
                Err(Error::TimedOut) => return Ok(()),
                Err(error) => return Err(error.into()),
                Ok(Incoming::News(news)) => {
                    if matches!(news, DisplayNews::Cargo(_)) {
                        // Può essere stata appena installata.
                        self.refresh();
                    }
                    self.state.apply(news);
                    continue;
                }
                Ok(Incoming::Events(events)) => events.collect(),
            };
            for event in events {
                self.handle(event)?;
            }
        }
    }

    fn handle(&mut self, event: Event) -> Result<(), Problem> {
        match event.kind {
            EventKind::Styled(_) => {
                self.style = Some(event.kind);
                self.preview = None;
                self.restyle()?;
            }
            kind @ EventKind::PointingSet(pointing) => {
                self.state.set_pointing(pointing);
                self.pointing = Some(kind);
                for part in Part::ALL {
                    self.pass(part, kind)?;
                }
            }
            EventKind::MemoryLow => {
                for part in Part::ALL {
                    self.pass(part, event.kind)?;
                }
            }
            EventKind::CargoOut(load) => self.state.cargo_out(load),
            EventKind::CargoDropped => self.state.cargo_dropped(),
            EventKind::KeyboardSet { layout, other } => self.state.set_layout(layout, other),
            EventKind::Called(shortcut) => {
                if let Some(part) = self.state.called(shortcut) {
                    self.take_keyboard(part)?;
                }
            }
            kind @ (EventKind::Pasted(_) | EventKind::Denied(..)) => {
                for part in Part::ALL {
                    if let Some(shown) = &mut self.parts[part as usize]
                        && shown
                            .surface
                            .take_clipboard(&mut self.state.face(part), kind)
                    {
                        break;
                    }
                }
            }
            kind => {
                let shown = |part: &Part| {
                    let shown = self.parts[*part as usize].as_ref();
                    shown.is_some_and(|shown| shown.surface.id() == event.window)
                };
                // Può riguardare una parte appena chiusa.
                if let Some(part) = Part::ALL.iter().copied().find(shown) {
                    if let EventKind::Refused(_) = kind {
                        return Err(Problem::Drawing("il servizio rifiuta la scrivania".into()));
                    }
                    self.state.pressed(part, kind);
                    self.pass(part, kind)?;
                }
            }
        }
        Ok(())
    }

    fn pass(&mut self, part: Part, event: EventKind) -> Result<(), Problem> {
        let Some(shown) = &mut self.parts[part as usize] else {
            return Ok(());
        };
        let surface = &mut shown.surface;
        surface.handle(&self.display, &mut self.state.face(part), event)?;
        match event {
            EventKind::Configured(configuration) if part == Part::Bar => {
                self.state.set_width(configuration.size.width() as f32);
            }
            EventKind::Focused(is_focused) if self.state.focused(part, is_focused) => {
                surface.view().show_focus(&mut self.state.face(part));
            }
            _ => {}
        }
        self.state.observe(part, surface.view());
        Ok(())
    }

    /// Risposte del gestore e applicazioni finite.
    fn collect(&mut self) -> Result<(), Problem> {
        while let Some(incoming) = self.applications.incoming().map_err(manager)? {
            match incoming {
                Answer::Ended(ended) => {
                    let is_interrupted = ended.outcome == Outcome::Interrupted;
                    if is_interrupted {
                        println!("Applicazione {} interrotta", ended.id);
                    }
                    self.state.ended(ended.id, is_interrupted);
                }
                Answer::MemoryAlert(alert) => self.state.memory_is_low(alert.heaviest),
                Answer::Open(opening) => {
                    // Può essere stata appena installata.
                    self.refresh();
                    self.state.open(Opening::parse(&opening));
                }
                // Va solo alle impostazioni.
                Answer::Page(_) => {}
                Answer::Reply(reply) => match (self.asked.pop_front(), reply) {
                    (Some(Asked::Launch | Asked::Document), Reply::Started(id)) => {
                        self.state.launched(id)
                    }
                    (Some(Asked::Document), Reply::Refused(Refusal::NotFound)) => {
                        self.state
                            .refused("Questo documento non c'è più, o è stato spostato.");
                    }
                    (Some(Asked::Launch | Asked::Document), Reply::Refused(refusal)) => {
                        self.refresh();
                        self.state.refused(reason(refusal));
                    }
                    (Some(Asked::Identity(wanted, index)), Reply::Running { id, name }) => {
                        if id == wanted {
                            self.state.started(id, name);
                        } else {
                            let next = index + 1;
                            self.ask(&Question::GetRunning(next), Asked::Identity(wanted, next))?;
                        }
                    }
                    // Intanto è finita.
                    (Some(Asked::Identity(..)), Reply::Refused(_)) => {}
                    (Some(Asked::Evaluation(name)), Reply::Evaluation(evaluation)) => {
                        self.state.evaluated(&name, &evaluation);
                    }
                    (Some(Asked::Evaluation(name)), Reply::Refused(refusal)) => {
                        self.refresh();
                        self.state.not_evaluated(&name, reason(refusal));
                    }
                    (Some(Asked::Choice), Reply::Done) => {}
                    // L'applicazione si avvia comunque, senza ciò che non risulta concesso.
                    (Some(Asked::Choice), Reply::Refused(refusal)) => {
                        println!("Scelta sui permessi non registrata: {refusal:?}");
                        self.state.notice(
                            "La tua risposta non è stata registrata: l'applicazione non riceve quel permesso.",
                        );
                    }
                    (Some(Asked::Suspension), Reply::Done) => {}
                    (Some(Asked::Suspension), Reply::Refused(refusal)) => {
                        println!("Computer non sospeso: {refusal:?}");
                        self.state.notice(match refusal {
                            Refusal::ExternalDisk => crate::EXTERNAL_DISK,
                            _ => "Non è stato possibile sospendere il computer.",
                        });
                    }
                    (Some(Asked::Controls), Reply::Controls(controls)) => {
                        self.state.controls_read(Some(controls));
                    }
                    (Some(Asked::Controls), Reply::Refused(_)) => self.state.controls_read(None),
                    (Some(Asked::Volume), Reply::Controls(controls)) => {
                        self.state.volume_set(Some(controls));
                    }
                    (Some(Asked::Volume), Reply::Refused(_)) => self.state.volume_set(None),
                    (_, reply) => {
                        return Err(Problem::Drawing(format!("risposta inattesa: {reply:?}")));
                    }
                },
            }
        }
        Ok(())
    }

    fn collect_vpn(&mut self) {
        while let Some(answer) = self.vpn.as_ref().and_then(VpnLink::answer) {
            if let Some(failure) = answer.failure {
                self.state.vpn_refused(failure);
            }
            self.state.vpns_read(answer.vpns);
        }
    }

    fn collect_wifi(&mut self) {
        while let Some(answer) = self.wifi.as_ref().and_then(WifiLink::answer) {
            self.state.wifi_read(answer.wifi, answer.is_done);
        }
    }

    fn collect_updates(&mut self) {
        let Some(updates) = &self.updates else {
            return;
        };
        let (news, is_over) = updates.news();
        for new in news {
            match new {
                News::State(state) => self.state.search_read(state),
                News::Refused => self.state.search_refused(),
            }
        }
        if is_over {
            self.updates = None;
        }
    }

    fn ask_vpn(&self, change: Option<VpnChange>) {
        if let Some(vpn) = &self.vpn {
            vpn.ask(change);
        }
    }

    fn save_applications(&mut self) {
        let text = self.state.applications().to_string();
        self.save(
            &Preference::SaveApplications(&text),
            "Applicazioni preferite e recenti non sono state salvate.",
        );
    }

    fn save_folders(&mut self) {
        let text = self.state.folders().to_string();
        self.save(
            &Preference::SaveFolders(&text),
            "Le cartelle del dock non sono state salvate: valgono fino all'uscita.",
        );
    }

    fn save_notifications(&mut self) {
        let text = self.state.notifications().to_string();
        self.save(
            &Preference::SaveNotifications(&text),
            "Le scelte sulle notifiche non sono state salvate: valgono fino all'uscita.",
        );
    }

    fn save_dock(&mut self, changes: &str) -> Result<(), Problem> {
        let failure = "Il dock non è stato salvato: resta com'era.";
        if self.save(&Preference::Change(changes), failure) {
            return Ok(());
        }
        self.preview = None;
        self.restyle()
    }

    /// Aspetto da mostrare, con il dock che l'utente sta provando.
    fn current_style(&self) -> Option<EventKind> {
        match (self.style, self.preview) {
            (Some(EventKind::Styled(appearance)), Some(look)) => {
                Some(EventKind::Styled(look.applied(appearance)))
            }
            (style, _) => style,
        }
    }

    fn restyle(&mut self) -> Result<(), Problem> {
        if let Some(style) = self.current_style() {
            for part in Part::ALL {
                self.pass(part, style)?;
            }
        }
        Ok(())
    }

    /// `failure` è ciò che legge l'utente se il servizio non le salva: in questo caso restituisce falso.
    fn save(&mut self, request: &Preference<'_>, failure: &str) -> bool {
        let result = match &mut self.memory {
            Some(memory) => memory.perform(|settings| settings.perform(request, TIMEOUT)),
            // Valgono fino all'uscita.
            None => return true,
        };
        if let Err(error) = &result {
            println!("Scelte non salvate: {error:?}");
            self.state.notice(failure);
        }
        result.is_ok()
    }

    /// Gesti e scorciatoie dell'utente. Senza preferenze valgono quelli iniziali.
    fn gestures(&mut self) -> Gestures {
        let Some(memory) = &mut self.memory else {
            return Gestures::default();
        };
        let gestures = memory.perform(|settings| settings.read_gestures(TIMEOUT));
        gestures.unwrap_or_default()
    }

    fn ask(&mut self, request: &Question<'_>, asked: Asked) -> Result<(), Problem> {
        self.applications.send(request, TIMEOUT).map_err(manager)?;
        self.asked.push_back(asked);
        Ok(())
    }

    fn perform(&mut self, command: Command) -> Result<(), Problem> {
        match command {
            Command::Activate(number) => self.display.send(&Request::Activate(number), None)?,
            Command::ShowDesktop(index) => self.display.send(&Request::ShowDesktop(index), None)?,
            Command::MoveToDesktop(number, index) => {
                self.display
                    .send(&Request::MoveToDesktop(number, index), None)?;
            }
            Command::TakeKeyboard(part) => self.take_keyboard(part)?,
            Command::SwitchKeyboard => {
                self.display.send(&Request::SwitchKeyboard, None)?;
            }
            Command::ListCopies => self.display.send(&Request::ListCopies, None)?,
            Command::PasteCopy(number) => {
                self.display.send(&Request::PasteCopy(number), None)?;
            }
            Command::ReturnKeyboard => self.display.send(&Request::ReturnKeyboard, None)?,
            // Controllare la firma richiede tempo: la risposta arriva dopo.
            Command::Launch(name) => {
                self.ask(&Question::Launch(&name), Asked::Launch)?;
            }
            Command::OpenSettings(page) => {
                self.ask(&Question::OpenSettings(page.name()), Asked::Launch)?;
            }
            Command::OpenTrash => self.ask(&Question::OpenTrash, Asked::Launch)?,
            Command::FindDocuments(text) => match &self.documents {
                Some(documents) => documents.find(text),
                None => self.state.documents_found(Documents {
                    text,
                    ..Documents::default()
                }),
            },
            Command::ShowDocument(path) => {
                self.ask(&Question::ShowDocument(&path), Asked::Document)?;
            }
            Command::ShowPicture(path) => {
                self.ask(&Question::ShowPicture(&path), Asked::Document)?;
            }
            Command::SearchDocuments(text) => {
                self.ask(&Question::SearchDocuments(&text), Asked::Launch)?;
            }
            Command::TidyDocuments(order, folder) => {
                self.ask(&Question::TidyDocuments(order, &folder), Asked::Launch)?;
            }
            Command::Identify(id) => {
                self.ask(&Question::GetRunning(0), Asked::Identity(id, 0))?;
            }
            Command::Evaluate(name) => {
                self.ask(&Question::Evaluate(&name), Asked::Evaluation(name.clone()))?;
            }
            Command::Choose {
                name,
                resource,
                is_allowed,
                is_permanent,
            } => {
                let question = Question::Choose {
                    name: &name,
                    resource,
                    is_allowed,
                    is_permanent,
                };
                self.ask(&question, Asked::Choice)?;
            }
            Command::ReadControls => self.ask(&Question::GetControls, Asked::Controls)?,
            Command::SetVolume(volume) => {
                self.ask(&Question::SetVolume(volume), Asked::Volume)?;
            }
            Command::ReadVpns => self.ask_vpn(None),
            Command::ChangeVpn(change) => self.ask_vpn(Some(change)),
            Command::Wifi(change) => {
                if let Some(wifi) = &self.wifi {
                    wifi.ask(change);
                }
            }
            Command::SearchDaily(is_daily) => {
                let updates = self.updates.as_ref();
                if !updates.is_some_and(|updates| updates.choose(is_daily)) {
                    self.state.search_refused();
                }
            }
            Command::AskToClose(number) => {
                self.display.send(&Request::AskToClose(number), None)?;
            }
            Command::SaveApplications => self.save_applications(),
            Command::SaveFolders => self.save_folders(),
            Command::TakeCargo(destination) => {
                self.display.send(&Request::TakeCargo(destination), None)?;
            }
            Command::SaveNotifications => self.save_notifications(),
            Command::ShowDock(look) => {
                self.preview = look;
                self.restyle()?;
            }
            Command::SaveDock(changes) => self.save_dock(&changes)?,
            Command::ReadHold => {
                let gestures = self.gestures();
                self.state.hold_read(gestures.presses());
            }
            Command::Lock => self.display.send(&Request::Lock, None)?,
            Command::Suspend => self.ask(&Question::Suspend, Asked::Suspension)?,
            Command::End(_) => {}
        }
        Ok(())
    }

    /// Apre, chiude e ridimensiona le parti, e riserva il loro spazio.
    fn arrange(&mut self) -> Result<(), Problem> {
        let style = self.current_style();
        for part in Part::ALL {
            let wanted = match &mut self.parts[0] {
                Some(bar) => self.state.place(part, bar.surface.view()),
                None => self
                    .state
                    .place(part, &mut View::clear(self.portable).map_err(theme)?),
            };
            let slot = &mut self.parts[part as usize];
            let is_same = slot
                .as_ref()
                .is_none_or(|shown| wanted.is_some_and(|(panel, _)| panel == shown.panel));
            if !is_same && let Some(shown) = slot.take() {
                shown.surface.close(&self.display)?;
                if part == Part::Dock {
                    self.state.forget_zoom();
                }
            }
            let Some((panel, size)) = wanted else {
                continue;
            };
            if let Some(shown) = slot {
                // La barra è larga quanto lo schermo: conta solo l'altezza.
                let is_same = match part {
                    Part::Bar => size.height() == shown.size.height(),
                    _ => size == shown.size,
                };
                if !is_same {
                    shown.size = size;
                    shown.surface.window().resize(&self.display, size)?;
                }
                continue;
            }
            self.last_id = self.last_id.wrapping_add(1).max(1);
            let window = Window::open_panel(&self.display, WindowId(self.last_id), panel, size)?;
            let mut view = View::clear(self.portable).map_err(theme)?;
            for font in &self.fonts {
                view.add_font(font);
            }
            for choice in [style, self.pointing].into_iter().flatten() {
                view.handle(&mut self.state.face(part), choice);
            }
            let surface = Surface::new(window, view);
            *slot = Some(Shown {
                surface,
                panel,
                size,
                previews: Previews::default(),
            });
        }
        let Some(bar) = &mut self.parts[0] else {
            return Ok(());
        };
        let margins = self.state.margins(bar.surface.view().theme());
        if margins != self.margins {
            self.margins = margins;
            self.display.send(&Request::Reserve(margins), None)?;
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<(), Problem> {
        for part in Part::ALL {
            if let Some(shown) = &mut self.parts[part as usize] {
                shown.surface.view().invalidate();
                let face = self.state.face(part);
                shown.surface.draw(&self.display, &face)?;
                if let Some(previews) = self.state.previews(part, shown.surface.view())
                    && previews != shown.previews
                {
                    shown.previews = previews;
                    let request = Request::ShowPreviews(shown.surface.id(), previews);
                    self.display.send(&request, None)?;
                }
                if self.state.takes_keyboard(part) {
                    self.take_keyboard(part)?;
                }
            }
        }
        Ok(())
    }

    /// Disegna i titoli delle finestre che il servizio grafico non sa scrivere.
    fn draw_titles(&mut self) -> Result<(), Problem> {
        let Some(bar) = &mut self.parts[Part::Bar as usize] else {
            return Ok(());
        };
        let style = bar.surface.view().theme().text(base::TYPE_LABEL);
        for (image, coverage) in self.titles.draw(self.state.windows(), style) {
            nova_display_client::draw_title(&self.display, image, &coverage)?;
        }
        Ok(())
    }

    /// Il servizio grafico si è interrotto e un altro lo sostituisce, senza le nostre superfici.
    fn reconnect(&mut self) -> Result<(), Problem> {
        self.display = Display(self.door.open()?);
        self.parts = [const { None }; Part::COUNT];
        self.margins = Margins::default();
        self.state.forget_windows();
        self.titles.forget();
        self.state.cargo_out(None);
        self.state.forget_zoom();
        self.state.set_width(0.0);
        Ok(())
    }
}

fn theme(error: nova_ui::theme::ThemeError) -> Problem {
    Problem::Drawing(format!("aspetto iniziale: {error:?}"))
}

fn manager(error: nova_app_client::Error) -> Problem {
    Problem::Drawing(format!("gestore delle applicazioni: {error:?}"))
}

/// Perché un'applicazione non si è avviata.
fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NotFound => "Questa applicazione non è più installata.",
        Refusal::Signature => {
            "Questa applicazione non è stata avviata: i suoi file sono diversi da quelli firmati."
        }
        Refusal::Limit => "Ci sono troppe applicazioni aperte: chiudine una e riprova.",
        Refusal::Memory => "Non c'è memoria per un'altra applicazione: chiudine una e riprova.",
        Refusal::EngineMemory => crate::NO_ENGINE_MEMORY,
        Refusal::Compatibility => "Questa applicazione non funziona su questo computer.",
        _ => "Questa applicazione non si è avviata.",
    }
}
