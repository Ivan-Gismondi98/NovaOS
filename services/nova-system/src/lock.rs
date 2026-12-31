//! Blocco dello schermo: chi può vedere le finestre lo decide il programma iniziale, non il servizio grafico.
//!
//! Il servizio grafico parte bloccato. Così, se si interrompe, mostra di nuovo le finestre solo se l'utente non aveva
//! bloccato lo schermo. Anche la schermata che chiede la password può interrompersi: ne parte un'altra.

use alloc::string::String;
use core::time::Duration;

use nova_audit_log::Result as Outcome;
use nova_identity_client::{Error, Request, User};
use nova_rt::ipc::{Channel, Event, Handle, wait};
use nova_rt::{CallError, Rights, process};
use nova_supervision::Failures;

use crate::login::{Answer, Guard};
use crate::services::Services;
use crate::{Base, Problem, System, is_display_problem, signals};

/// Attesa prima di riprovare, quando la schermata si interrompe di continuo.
const LONGEST_DELAY: Duration = Duration::from_secs(10);

/// Schermo di una sessione.
pub(crate) struct Lock {
    /// Unico utente che può sbloccarlo.
    user: u32,
    name: String,
    /// Lo segnala il servizio grafico quando l'utente blocca lo schermo. Assente se poi non potrebbe sbloccarlo.
    news: Option<Event>,
    is_locked: bool,
    /// Collegamento con cui il servizio grafico ha saputo se è bloccato.
    link: Option<u32>,
    guard: Option<Guard>,
    failures: Failures,
    started: Duration,
    /// Quando avviare di nuovo la schermata.
    next: Duration,
}

impl Lock {
    pub(crate) fn new(user: &User, can_lock: bool) -> Result<Self, Problem> {
        Ok(Self {
            user: user.id,
            name: user.name.clone(),
            news: if can_lock { Some(Event::new()?) } else { None },
            is_locked: false,
            link: None,
            guard: None,
            failures: Failures::default(),
            started: Duration::ZERO,
            next: Duration::ZERO,
        })
    }

    /// Avviso del servizio grafico. Chi lo attende lo consuma, e deve dirlo a [`Self::update`].
    pub(crate) fn news(&self) -> Option<&Handle> {
        self.news.as_ref().map(|news| &news.0)
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = &Handle> {
        self.guard.iter().flat_map(Guard::handles)
    }

    pub(crate) fn is_locked(&self) -> bool {
        self.is_locked
    }

    /// Quando chiamare di nuovo [`Self::update`], anche senza avvisi.
    pub(crate) fn deadline(&self) -> Option<Duration> {
        (self.is_locked && self.guard.is_none()).then_some(self.next)
    }

    pub(crate) fn update(
        &mut self,
        system: &mut System<'_>,
        has_news: bool,
    ) -> Result<(), Problem> {
        // Anche se il servizio grafico si è interrotto subito dopo averlo segnalato.
        let has_news = has_news
            || match self.news() {
                Some(news) => wait(&[news], Some(Duration::ZERO)).is_ok(),
                None => false,
            };
        if has_news && self.lock(system) {
            system.services.signals.send(signals::LOCKED);
        }
        let [link, _] = system.services.look_links();
        if link.is_none() || link != self.link {
            self.show(&mut system.services, &system.base)?;
        }
        if let Some(guard) = &mut self.guard {
            guard.update(system)?;
            if let Some((outcome, answer)) = guard.outcome()? {
                self.guard = None;
                self.answered(system, outcome, answer)?;
            }
        }
        if self.is_locked && self.guard.is_none() && nova_rt::now() >= self.next {
            self.started = nova_rt::now();
            self.guard = Guard::start(system, &self.name, system.guard_pages())?;
            if self.guard.is_none() {
                return Err(Problem::Missing(crate::session::LOGIN));
            }
        }
        Ok(())
    }

    /// Vero se l'utente può sbloccare lo schermo dopo averlo bloccato.
    pub(crate) fn can_lock(&self) -> bool {
        self.news.is_some()
    }

    /// Falso se lo schermo era già bloccato.
    fn lock(&mut self, system: &mut System<'_>) -> bool {
        if self.is_locked {
            return false;
        }
        self.is_locked = true;
        self.next = Duration::ZERO;
        let audit = &mut system.services.audit;
        audit.record("schermo-bloccato", &self.name, Outcome::Success);
        true
    }

    /// Nasconde subito le finestre, prima che il computer si sospenda. Falso se non è possibile. La schermata che chiede
    /// la password parte con [`Self::update`].
    pub(crate) fn hide(&mut self, system: &mut System<'_>) -> Result<bool, Problem> {
        if !self.can_lock() {
            return Ok(false);
        }
        self.lock(system);
        // Un servizio grafico che si è interrotto riparte bloccato.
        self.show(&mut system.services, &system.base)?;
        Ok(true)
    }

    fn answered(
        &mut self,
        system: &mut System<'_>,
        outcome: process::Outcome,
        answer: Answer,
    ) -> Result<(), Problem> {
        let is_owner = match answer {
            Answer::Ticket(ticket) => match system.open(&Request::Redeem(ticket)) {
                Ok((user, _)) => user.id == self.user,
                Err(Problem::Identity(Error::Refused(_))) => false,
                Err(problem) => return Err(problem),
            },
            // Non si può né uscire né riavviare: il lavoro aperto è di chi ha bloccato lo schermo.
            Answer::Restart | Answer::Nothing => false,
        };
        if is_owner {
            self.is_locked = false;
            self.failures = Failures::default();
            let audit = &mut system.services.audit;
            audit.record("schermo-sbloccato", &self.name, Outcome::Success);
            system.services.signals.send(signals::UNLOCKED);
            return self.show(&mut system.services, &system.base);
        }
        log!("Lo schermo resta bloccato: {outcome:?}");
        let active = nova_rt::now().saturating_sub(self.started);
        let delay = self.failures.record(active).unwrap_or(LONGEST_DELAY);
        self.next = nova_rt::now() + delay;
        Ok(())
    }

    /// Dice al servizio grafico se mostrare le finestre.
    fn show(&mut self, services: &mut Services, base: &Base) -> Result<(), Problem> {
        if services.has_display {
            let news = self.news().filter(|_| !self.is_locked);
            show(services, base, self.is_locked, news)?;
        }
        [self.link, _] = services.look_links();
        Ok(())
    }

    /// L'utente è uscito: le finestre non si devono più vedere.
    pub(crate) fn close(self, services: &mut Services, base: &Base) -> Result<(), Problem> {
        if services.has_display {
            show(services, base, true, None)?;
        }
        Ok(())
    }
}

fn show(
    services: &mut Services,
    base: &Base,
    is_locked: bool,
    news: Option<&Handle>,
) -> Result<(), Problem> {
    match services.lock(base, is_locked, news) {
        Ok(()) => Ok(()),
        Err(problem) if is_display_problem(&problem) => {
            log!("Servizio grafico non disponibile: {problem:?}");
            Ok(())
        }
        Err(problem) => Err(problem),
    }
}

/// Copia dell'avviso per il servizio grafico, che può soltanto segnalarlo.
pub(crate) fn for_service(news: &Handle) -> Result<Handle, CallError> {
    news.duplicate(Rights::SIGNAL | Rights::TRANSFER)
}

/// Canale per la sola schermata di accesso.
pub(crate) fn answer_door(
    services: &mut Services,
    base: &Base,
    door: &Channel,
) -> Result<bool, Problem> {
    let mut problem = None;
    let is_open = nova_display_client::answer_door(door, |wish| {
        // A schermo bloccato i documenti non si vedono.
        if wish != nova_display_client::Wish::Display {
            return Err(nova_display_client::Error::Unavailable);
        }
        match services.open_guard(base) {
            Ok(Some(channel)) => Ok(channel),
            Ok(None) => Err(nova_display_client::Error::Unavailable),
            Err(error) => {
                problem = Some(error);
                Err(nova_display_client::Error::Unavailable)
            }
        }
    });
    problem.map_or(Ok(is_open), Err)
}
