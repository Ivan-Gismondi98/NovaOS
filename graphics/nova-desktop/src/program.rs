//! Collega la scrivania ai servizi della sessione.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nova_app_client::{Applications, Error as LaunchError, Outcome, Refusal};
use nova_display_client::{
    Display, Door, EVENTS_LENGTH, Error, EventKind, Incoming, Margins, Panel, Size, Window,
    WindowId,
};
use nova_display_protocol::{Event, Request};
use nova_rt::CallError;
use nova_rt::ipc::wait;
use nova_ui::{Problem, Surface, View};

use crate::{Command, Installed, Part, State, read_installed};

const INSTALLED: &str = "/programmi/applicazioni";
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));
const NOW: Option<Duration> = Some(Duration::ZERO);
const MINUTE: u64 = 60;

/// Parte sullo schermo.
struct Shown {
    surface: Surface,
    panel: Panel,
    size: Size,
}

pub struct Options<'a> {
    pub user: &'a str,
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
    /// Riceve lo stato dopo ogni cambiamento: serve alle prove.
    pub changed: &'a mut dyn FnMut(&State),
}

struct Desktop<'a> {
    door: Door,
    display: Display,
    applications: Applications,
    state: State,
    /// Nell'ordine di [`Part::ALL`].
    parts: [Option<Shown>; 3],
    last_id: u32,
    /// Ultimo aspetto ricevuto, per le parti che compaiono dopo.
    style: Option<EventKind>,
    margins: Margins,
    minute: u64,
    portable: bool,
    changed: &'a mut dyn FnMut(&State),
}

/// Mostra la scrivania finché l'utente non esce.
pub fn run(
    door: Door,
    applications: Applications,
    options: Options<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let display = Display(door.open().map_err(Problem::from)?);
    let mut desktop = Desktop {
        door,
        display,
        applications,
        state: State::new(options.user),
        parts: [const { None }; 3],
        last_id: 0,
        style: None,
        margins: Margins::default(),
        minute: 0,
        portable: options.portable,
        changed: options.changed,
    };
    // Dopo un'interruzione le applicazioni di prima sono ancora aperte.
    for index in 0.. {
        match desktop.applications.running(index, TIMEOUT) {
            Ok(Some((id, name))) => desktop.state.started(id, name),
            Ok(None) => break,
            Err(error) => return Err(format!("gestore delle applicazioni: {error:?}").into()),
        }
    }
    desktop.tick();
    loop {
        match desktop.show() {
            Ok(()) => return Ok(()),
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
    fn show(&mut self) -> Result<(), Problem> {
        loop {
            self.arrange()?;
            self.draw()?;
            (self.changed)(&self.state);
            self.wait()?;
            self.receive()?;
            self.collect()?;
            self.tick();
            for command in self.state.take_commands() {
                if command == Command::LogOut {
                    return Ok(());
                }
                self.perform(command)?;
            }
        }
    }

    fn wait(&self) -> Result<(), Problem> {
        let next = Duration::from_secs(MINUTE - seconds() % MINUTE);
        let handles = [&self.display.0.0, self.applications.handle()];
        match wait(&handles, Some(next)) {
            Ok(_) | Err(CallError::TimedOut) => Ok(()),
            Err(error) => Err(Problem::Drawing(format!("attesa fallita: {error:?}"))),
        }
    }

    fn tick(&mut self) {
        let minute = seconds() / MINUTE;
        if minute != self.minute {
            self.minute = minute;
            self.state.set_time(minute % (24 * 60));
            self.refresh();
        }
    }

    /// Le applicazioni installate possono cambiare in ogni momento.
    fn refresh(&mut self) {
        let installed: Vec<Installed> = read_installed(Path::new(INSTALLED));
        self.state.set_installed(installed);
    }

    fn receive(&mut self) -> Result<(), Problem> {
        loop {
            let mut buffer = [0; EVENTS_LENGTH];
            let events: Vec<Event> = match self.display.receive_all(&mut buffer, NOW) {
                Err(Error::TimedOut) => return Ok(()),
                Err(error) => return Err(error.into()),
                Ok(Incoming::News(news)) => {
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
                for part in Part::ALL {
                    self.pass(part, event.kind)?;
                }
            }
            EventKind::Called(shortcut) => {
                let part = self.state.called(shortcut);
                if let Some(shown) = &self.parts[part as usize] {
                    let request = Request::TakeKeyboard(shown.surface.id());
                    self.display.send(&request, None)?;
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
        Ok(())
    }

    /// Toglie le applicazioni finite.
    fn collect(&mut self) -> Result<(), Problem> {
        let failed = |error| Problem::Drawing(format!("gestore delle applicazioni: {error:?}"));
        while let Some(ended) = self.applications.ended().map_err(failed)? {
            if ended.outcome == Outcome::Interrupted {
                println!("Applicazione {} interrotta", ended.id);
            }
            self.state.ended(ended.id);
        }
        Ok(())
    }

    fn perform(&mut self, command: Command) -> Result<(), Problem> {
        match command {
            Command::Activate(number) => self.display.send(&Request::Activate(number), None)?,
            Command::ReturnKeyboard => self.display.send(&Request::ReturnKeyboard, None)?,
            Command::Launch(name) => match self.applications.launch(&name, TIMEOUT) {
                Ok(id) => self.state.started(id, name),
                Err(LaunchError::Refused(refusal)) => {
                    self.refresh();
                    self.state.notice(reason(refusal));
                }
                Err(error) => {
                    let text = format!("gestore delle applicazioni: {error:?}");
                    return Err(Problem::Drawing(text));
                }
            },
            Command::LogOut => {}
        }
        Ok(())
    }

    /// Apre, chiude e ridimensiona le parti, e riserva il loro spazio.
    fn arrange(&mut self) -> Result<(), Problem> {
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
            if let Some(style) = self.style {
                view.handle(&mut self.state.face(part), style);
            }
            let surface = Surface::new(window, view);
            *slot = Some(Shown {
                surface,
                panel,
                size,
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
            }
        }
        Ok(())
    }

    /// Il servizio grafico si è interrotto e un altro lo sostituisce, senza le nostre superfici.
    fn reconnect(&mut self) -> Result<(), Problem> {
        self.display = Display(self.door.open()?);
        self.parts = [const { None }; 3];
        self.margins = Margins::default();
        self.state.forget_windows();
        self.state.set_width(0.0);
        Ok(())
    }
}

fn theme(error: nova_ui::theme::ThemeError) -> Problem {
    Problem::Drawing(format!("aspetto iniziale: {error:?}"))
}

/// Perché un'applicazione non si è avviata.
fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NotFound => "Questa applicazione non è più installata.",
        Refusal::Signature => {
            "Questa applicazione non è stata avviata: i suoi file sono diversi da quelli firmati."
        }
        Refusal::Limit => "Ci sono troppe applicazioni aperte: chiudine una e riprova.",
        Refusal::Compatibility => "Questa applicazione non funziona su questo computer.",
        _ => "Questa applicazione non si è avviata.",
    }
}
