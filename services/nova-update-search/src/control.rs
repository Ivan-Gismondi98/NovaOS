//! Stato del programma: risponde alle richieste e decide che cosa fare e quando.

use std::io;
use std::time::Duration;

use nova_update_search_control::{
    Activity, Choice, Found, Outcome, Reply, Request, State, Version,
};

use crate::saved::Saved;

/// Tempo tra una ricerca riuscita e la successiva.
pub const INTERVAL: Duration = Duration::from_hours(24);
/// Attesa dopo la prima ricerca non riuscita, per esempio perché la rete non è ancora pronta. Raddoppia a ogni altra.
const FIRST_RETRY: Duration = Duration::from_secs(60);
const LAST_RETRY: Duration = Duration::from_hours(1);
/// Attesa più lunga: nel frattempo si può cambiare l'ora del computer.
const LONGEST: Duration = Duration::from_hours(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Search,
    /// Con il biglietto di un amministratore.
    Install([u8; 16]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Do(Job),
    Wait(Duration),
}

/// Che cosa si è trovato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Published {
    /// Nulla di più recente.
    Nothing,
    New(Found),
    /// Una versione che qui non ha superato la prova.
    Unusable(Version),
}

#[derive(Debug)]
pub struct Control {
    saved: Saved,
    is_configured: bool,
    activity: Activity,
    outcome: Option<Outcome>,
    revision: u32,
    /// Richiesta dell'utente non ancora cominciata.
    job: Option<Job>,
    is_cancelled: bool,
    failures: u32,
    /// Prima di questo istante non si riprova da soli.
    retry: Duration,
}

impl Control {
    #[must_use]
    pub fn new(saved: Saved, is_configured: bool) -> Self {
        Self {
            saved,
            is_configured,
            activity: Activity::Idle,
            outcome: None,
            revision: 0,
            job: None,
            is_cancelled: false,
            failures: 0,
            retry: Duration::ZERO,
        }
    }

    #[must_use]
    pub fn state(&self) -> State {
        State {
            choice: self.saved.choice,
            is_configured: self.is_configured,
            activity: self.activity,
            outcome: self.outcome,
            last_search: self.saved.last,
            found: self.saved.found,
            revision: self.revision,
        }
    }

    /// Risponde a una richiesta, tranne [`Request::Share`]. `store` conserva ciò che cambia.
    pub fn answer(
        &mut self,
        request: &Request,
        store: impl FnOnce(&Saved) -> io::Result<()>,
    ) -> Reply {
        match request {
            Request::GetState => return Reply::State(self.state()),
            Request::Share => return Reply::Refused,
            Request::SetDaily(is_daily) => {
                let choice = if *is_daily {
                    Choice::Daily
                } else {
                    Choice::Off
                };
                let saved = Saved {
                    choice,
                    ..self.saved
                };
                // Una scelta che al prossimo accesso non varrebbe più non è accettata.
                if store(&saved).is_err() {
                    return Reply::Refused;
                }
                self.saved = saved;
                // Dopo la scelta non si attende il tentativo successivo.
                (self.failures, self.retry) = (0, Duration::ZERO);
            }
            Request::Search => return self.accept(Job::Search),
            Request::Install(ticket) => {
                if self.saved.found.is_none() {
                    return Reply::Refused;
                }
                return self.accept(Job::Install(*ticket));
            }
            Request::Cancel => self.is_cancelled = true,
        }
        self.revision += 1;
        Reply::Accepted
    }

    fn accept(&mut self, job: Job) -> Reply {
        if !self.is_configured {
            return Reply::Refused;
        }
        if self.activity != Activity::Idle || self.job.is_some() {
            return Reply::Busy;
        }
        self.job = Some(job);
        // Chi guarda lo stato subito dopo vede che è cominciata.
        self.begin(job);
        Reply::Accepted
    }

    fn begin(&mut self, job: Job) {
        self.activity = match job {
            Job::Search => Activity::Searching,
            Job::Install(_) => Activity::Installing { done: 0, total: 0 },
        };
        self.is_cancelled = false;
        self.revision += 1;
    }

    /// Che cosa fare adesso. `date` sono i secondi dal 1970, `now` il tempo dall'accensione.
    pub fn next(&mut self, date: u64, now: Duration) -> Next {
        if let Some(job) = self.job.take() {
            return Next::Do(job);
        }
        if !self.is_configured || self.saved.choice != Choice::Daily {
            return Next::Wait(LONGEST);
        }
        // Se l'ultima ricerca è nel futuro, l'ora è cambiata: si cerca di nuovo.
        let past = self.saved.last.and_then(|last| date.checked_sub(last));
        let left = past.map_or(Duration::ZERO, |past| {
            INTERVAL.saturating_sub(Duration::from_secs(past))
        });
        let left = left.max(self.retry.saturating_sub(now));
        if !left.is_zero() {
            return Next::Wait(left.min(LONGEST));
        }
        self.begin(Job::Search);
        Next::Do(Job::Search)
    }

    /// Una ricerca, anche quella prima di un'installazione, ha avuto risposta. Restituisce ciò che si deve conservare.
    pub fn searched(&mut self, published: Published, date: u64) -> Saved {
        self.saved.last = Some(date);
        self.saved.found = match published {
            Published::New(found) => Some(found),
            Published::Nothing | Published::Unusable(_) => None,
        };
        (self.failures, self.retry) = (0, Duration::ZERO);
        self.revision += 1;
        self.saved
    }

    /// Restituisce `false` se l'utente ha interrotto l'operazione.
    pub fn advance(&mut self, done: u64, total: u64) -> bool {
        self.activity = Activity::Installing { done, total };
        self.revision += 1;
        !self.is_cancelled
    }

    /// L'operazione è finita. `now` è il tempo dall'accensione.
    pub fn finish(&mut self, outcome: Outcome, now: Duration) {
        let is_search = self.activity == Activity::Searching;
        if is_search && matches!(outcome, Outcome::Failed(_)) {
            let wait = FIRST_RETRY.saturating_mul(1 << self.failures.min(16));
            self.failures += 1;
            self.retry = now + wait.min(LAST_RETRY);
        }
        self.activity = Activity::Idle;
        self.outcome = Some(outcome);
        self.revision += 1;
    }

    /// La versione trovata è installata. Restituisce ciò che si deve conservare.
    pub fn installed(&mut self) -> Saved {
        self.saved.found = None;
        self.saved
    }

    /// Dimentica la versione trovata se il computer l'ha già.
    pub fn forget_until(&mut self, version: Version) {
        self.saved.found = self.saved.found.filter(|found| found.version > version);
    }
}

impl Published {
    #[must_use]
    pub fn outcome(self) -> Outcome {
        match self {
            Self::Nothing => Outcome::Latest,
            Self::New(_) => Outcome::Found,
            Self::Unusable(version) => Outcome::Unusable(version),
        }
    }
}

#[cfg(test)]
mod tests;
