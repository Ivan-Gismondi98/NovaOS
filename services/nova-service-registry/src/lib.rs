//! Servizi definiti e passaggi tra i loro stati. Non avvia e non attende nulla: dice al gestore che
//! cosa fare.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use nova_supervision::{Activation, Definition, Dependency, Failures, Refusal, Restart};

/// Il gestore attende un oggetto per servizio e uno per chi lo ha avviato: insieme devono stare in una sola attesa, che ne
/// accetta 64.
pub const MAX_SERVICES: usize = 24;
/// Tempo concesso a chi ha definito un servizio per consegnarne le risorse.
const RESOURCES_LIMIT: Duration = Duration::from_secs(30);

/// Servizio in esecuzione.
#[derive(Debug)]
struct Active<R> {
    running: R,
    since: Duration,
    ready: bool,
    /// Limite per la risposta attesa.
    answer_by: Option<Duration>,
    next_check: Option<Duration>,
}

#[derive(Debug)]
enum Phase<R> {
    /// Nessuno lo ha ancora cercato.
    Idle,
    /// Da avviare quando le dipendenze sono pronte, non prima dell'istante indicato.
    Wanted(Duration),
    /// Attende le risorse fino all'istante indicato.
    Preparing(Duration),
    Active(Active<R>),
    /// Ha finito il proprio lavoro.
    Completed,
    Abandoned,
}

impl<R> Phase<R> {
    fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    fn is_abandoned(&self) -> bool {
        matches!(self, Self::Abandoned)
    }

    /// Chi ne dipende può partire.
    fn is_available(&self) -> bool {
        match self {
            Self::Active(active) => active.ready,
            Self::Completed => true,
            _ => false,
        }
    }
}

/// Dipendenza da un servizio definito prima.
#[derive(Clone, Copy, Debug)]
struct Link {
    index: usize,
    is_optional: bool,
}

#[derive(Debug)]
struct Service<P, R> {
    name: String,
    program: P,
    activation: Activation,
    restart: Restart,
    has_resources: bool,
    response_limit: Duration,
    dependencies: Vec<Link>,
    phase: Phase<R>,
    failures: Failures,
}

/// Prossima azione del gestore, sul servizio nella posizione indicata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Chiedere le sue risorse.
    Prepare(usize),
    /// Avviarlo e chiamare [`Registry::started`] o [`Registry::ended`].
    Start(usize),
    /// Non può più partire: una dipendenza è stata abbandonata.
    Orphan(usize),
    /// Le risorse non sono arrivate: chiamare [`Registry::ended`].
    Unprepared(usize),
}

/// Che cosa succede a un servizio finito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Ripartirà quando qualcuno lo cercherà.
    Idle,
    Completed,
    Retry(Duration),
    Abandoned,
}

/// Esito di un controllo periodico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Fine,
    /// Va chiesta una risposta.
    Ask,
    /// La risposta non è arrivata: il servizio va fermato.
    Silent,
}

/// `P` è il programma di un servizio, `R` il servizio in esecuzione.
#[derive(Debug)]
pub struct Registry<P, R> {
    services: Vec<Service<P, R>>,
}

impl<P, R> Default for Registry<P, R> {
    fn default() -> Self {
        Self {
            services: Vec::new(),
        }
    }
}

impl<P, R> Registry<P, R> {
    pub fn define(&mut self, definition: &Definition<'_>, program: P) -> Result<(), Refusal> {
        if !definition.is_valid() {
            return Err(Refusal::Invalid);
        }
        if self.find(definition.name).is_some() {
            return Err(Refusal::Duplicate);
        }
        if self.services.len() == MAX_SERVICES {
            return Err(Refusal::Limit);
        }
        let mut dependencies = Vec::new();
        for Dependency { name, is_optional } in definition.dependencies() {
            match self.find(name) {
                Some(index) => dependencies.push(Link { index, is_optional }),
                None if is_optional => {}
                None => return Err(Refusal::Dependency),
            }
        }
        self.services.push(Service {
            name: definition.name.into(),
            program,
            activation: definition.activation,
            restart: definition.restart,
            has_resources: definition.has_resources,
            response_limit: Duration::from_millis(definition.response_limit.into()),
            dependencies,
            phase: Phase::Idle,
            failures: Failures::default(),
        });
        if definition.activation == Activation::AtStart {
            self.request(self.services.len() - 1);
        }
        Ok(())
    }

    /// Numero dei servizi. Le loro posizioni non cambiano.
    #[must_use]
    pub fn count(&self) -> usize {
        self.services.len()
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        self.services
            .iter()
            .position(|service| service.name == name)
    }

    /// # Panics
    ///
    /// Come tutti i metodi con una posizione, se il servizio non esiste.
    #[must_use]
    pub fn name(&self, index: usize) -> &str {
        &self.services[index].name
    }

    #[must_use]
    pub fn program(&self, index: usize) -> &P {
        &self.services[index].program
    }

    /// Un servizio può usare solo le dipendenze che ha dichiarato.
    #[must_use]
    pub fn may_use(&self, client: usize, target: usize) -> bool {
        let mut dependencies = self.services[client].dependencies.iter();
        dependencies.any(|link| link.index == target)
    }

    /// Chiede che il servizio parta, con ciò da cui dipende. Falso se è finito e non ripartirà.
    pub fn request(&mut self, index: usize) -> bool {
        match self.services[index].phase {
            Phase::Completed | Phase::Abandoned => false,
            Phase::Idle => {
                self.services[index].phase = Phase::Wanted(Duration::ZERO);
                // Definite prima, quindi la ricorsione finisce.
                for position in 0..self.services[index].dependencies.len() {
                    self.request(self.services[index].dependencies[position].index);
                }
                true
            }
            _ => true,
        }
    }

    /// Prossima cosa da fare. Va chiamata finché restituisce `None`.
    pub fn step(&mut self, now: Duration) -> Option<Step> {
        for index in 0..self.services.len() {
            match self.services[index].phase {
                Phase::Wanted(from) => {
                    if self
                        .dependencies(index)
                        .any(|(phase, is_optional)| phase.is_abandoned() && !is_optional)
                    {
                        self.services[index].phase = Phase::Abandoned;
                        return Some(Step::Orphan(index));
                    }
                    // Una dipendenza su richiesta può essersi fermata nel frattempo.
                    let idle = self
                        .dependencies(index)
                        .position(|(phase, _)| phase.is_idle());
                    if let Some(position) = idle {
                        self.request(self.services[index].dependencies[position].index);
                        return self.step(now);
                    }
                    if now < from || !self.can_start(index) {
                        continue;
                    }
                    if !self.services[index].has_resources {
                        return Some(Step::Start(index));
                    }
                    self.services[index].phase = Phase::Preparing(now + RESOURCES_LIMIT);
                    return Some(Step::Prepare(index));
                }
                Phase::Preparing(limit) if now >= limit => return Some(Step::Unprepared(index)),
                _ => {}
            }
        }
        None
    }

    /// Le dipendenze sono pronte, oppure sono facoltative e non lo saranno più.
    fn can_start(&self, index: usize) -> bool {
        self.dependencies(index)
            .all(|(phase, is_optional)| phase.is_available() || is_optional && phase.is_abandoned())
    }

    /// Stato delle dipendenze, con vero per quelle facoltative.
    fn dependencies(&self, index: usize) -> impl Iterator<Item = (&Phase<R>, bool)> {
        let links = self.services[index].dependencies.iter();
        links.map(|link| (&self.services[link.index].phase, link.is_optional))
    }

    /// Indica se il servizio attende le proprie risorse.
    #[must_use]
    pub fn is_preparing(&self, index: usize) -> bool {
        matches!(self.services[index].phase, Phase::Preparing(_))
    }

    pub fn started(&mut self, index: usize, running: R, now: Duration) {
        let service = &mut self.services[index];
        let answers = !service.response_limit.is_zero();
        service.phase = Phase::Active(Active {
            running,
            since: now,
            ready: !answers,
            answer_by: answers.then(|| now + service.response_limit),
            next_check: None,
        });
    }

    fn active(&mut self, index: usize) -> Option<(&mut Active<R>, Duration)> {
        let service = &mut self.services[index];
        match &mut service.phase {
            Phase::Active(active) => Some((active, service.response_limit)),
            _ => None,
        }
    }

    #[must_use]
    pub fn running(&self, index: usize) -> Option<&R> {
        match &self.services[index].phase {
            Phase::Active(active) => Some(&active.running),
            _ => None,
        }
    }

    pub fn running_mut(&mut self, index: usize) -> Option<&mut R> {
        self.active(index).map(|(active, _)| &mut active.running)
    }

    /// Vero se il servizio riceve delle risorse.
    #[must_use]
    pub fn has_resources(&self, index: usize) -> bool {
        self.services[index].has_resources
    }

    #[must_use]
    pub fn is_ready(&self, index: usize) -> bool {
        matches!(&self.services[index].phase, Phase::Active(active) if active.ready)
    }

    /// Il servizio ha annunciato di essere pronto. Falso se lo era già o non doveva farlo.
    pub fn set_ready(&mut self, index: usize, now: Duration) -> bool {
        match self.active(index) {
            Some((active, limit)) if !active.ready => {
                active.ready = true;
                active.answer_by = None;
                active.next_check = Some(now + limit);
                true
            }
            _ => false,
        }
    }

    /// Il servizio ha risposto a un controllo.
    pub fn set_alive(&mut self, index: usize) {
        if let Some((active, _)) = self.active(index)
            && active.ready
        {
            active.answer_by = None;
        }
    }

    /// Indica se il servizio può fermarsi quando non serve.
    #[must_use]
    pub fn is_on_demand(&self, index: usize) -> bool {
        self.services[index].activation == Activation::OnDemand
    }

    /// Il canale tra il servizio e il gestore è chiuso, dall'uno o dall'altro. Se doveva rispondere ha
    /// poco tempo per terminare, altrimenti il prossimo controllo lo ferma.
    pub fn set_closed(&mut self, index: usize, now: Duration) {
        if let Some((active, limit)) = self.active(index)
            && !limit.is_zero()
        {
            active.ready = false;
            active.answer_by = Some(now + limit);
            active.next_check = None;
        }
    }

    pub fn check(&mut self, index: usize, now: Duration) -> Check {
        let Some((active, limit)) = self.active(index) else {
            return Check::Fine;
        };
        if active.answer_by.is_some_and(|limit| now >= limit) {
            // Una volta sola: la fine arriverà a parte.
            active.answer_by = None;
            active.next_check = None;
            active.ready = false;
            return Check::Silent;
        }
        if active.answer_by.is_none() && active.next_check.is_some_and(|next| now >= next) {
            active.answer_by = Some(now + limit);
            active.next_check = Some(now + 2 * limit);
            return Check::Ask;
        }
        Check::Fine
    }

    /// Registra la fine del servizio, o un avvio non riuscito.
    pub fn ended(&mut self, index: usize, is_success: bool, now: Duration) -> Verdict {
        let service = &mut self.services[index];
        let active = match &service.phase {
            Phase::Active(active) => now.saturating_sub(active.since),
            _ => Duration::ZERO,
        };
        let (phase, verdict) = match (is_success, service.activation, service.restart) {
            (true, Activation::OnDemand, _) => (Phase::Idle, Verdict::Idle),
            (true, Activation::AtStart, _) => (Phase::Completed, Verdict::Completed),
            (false, _, Restart::Never) => (Phase::Abandoned, Verdict::Abandoned),
            (false, _, Restart::OnFailure) => match service.failures.record(active) {
                Some(delay) => (Phase::Wanted(now + delay), Verdict::Retry(delay)),
                None => (Phase::Abandoned, Verdict::Abandoned),
            },
        };
        service.phase = phase;
        verdict
    }

    /// Istante, anche già passato, in cui c'è qualcosa da fare senza nuovi messaggi.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        let deadlines = (0..self.services.len()).flat_map(|index| {
            let found = match &self.services[index].phase {
                // Altrimenti attende le dipendenze, non il tempo.
                Phase::Wanted(from) if self.can_start(index) => [Some(*from), None],
                Phase::Preparing(limit) => [Some(*limit), None],
                Phase::Active(active) => [active.answer_by, active.next_check],
                _ => [None, None],
            };
            found.into_iter().flatten()
        });
        deadlines.min()
    }
}

#[cfg(test)]
mod tests;
