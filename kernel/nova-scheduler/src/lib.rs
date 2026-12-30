//! Regole dello scheduler: quale thread eseguire, su quale processore e per quanto.
//!
//! Il crate non cambia contesto e non legge l'orologio: riceve gli eventi e risponde con una
//! scelta. A parità di eventi la scelta è sempre la stessa, quindi si prova su Linux.
//!
//! - **Critical** e **Realtime** passano davanti a tutti, in ordine di classe e poi a turno. In
//!   ogni finestra di tempo possono però usare solo una parte di ciascun processore, se altri
//!   attendono.
//! - **Interactive**, **Background** e **Idle** si dividono il tempo restante in proporzione al
//!   peso della classe. Nessuna resta esclusa.
//! - Un thread va dove rende di più: prima un core libero, poi il tipo di core adatto alla classe, poi
//!   vicino a dove ha lavorato.
//! - Un **gruppo** conta come un solo thread, quanti che siano i suoi, e può avere un limite di thread
//!   e di tempo. I gruppi stanno uno dentro l'altro: un limite vale anche per quelli interni.
//! - Un **profilo**, [`Policy`], cambia lo spazio del lavoro in secondo piano, o come le applicazioni si dividono il
//!   tempo, senza mai lasciarne una senza.

#![no_std]
#![forbid(unsafe_code)]

mod groups;
mod policy;

pub use groups::{GroupId, Limits, MAX_DEPTH};
use groups::{Groups, Member};
pub use policy::Policy;
use policy::Throttle;

/// Durata massima di un turno, in nanosecondi.
pub const SLICE: u64 = 4_000_000;
/// Finestra in cui si misura il tempo usato dalle classi prioritarie e dai gruppi.
pub const WINDOW: u64 = 100_000_000;
/// Parte della finestra che le classi prioritarie possono usare se altri thread attendono.
pub const PRIORITY_LIMIT: u64 = 80_000_000;
/// Vantaggio minimo che un thread appena risvegliato deve avere per interrompere un altro.
const PREEMPTION_MARGIN: u64 = 1_000_000;
/// Vantaggio concesso a chi si risveglia: risponde presto, senza accumulare credito mentre dorme.
const WAKE_CREDIT: u64 = SLICE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Critical,
    Realtime,
    Interactive,
    Background,
    Idle,
}

impl Class {
    fn has_priority(self) -> bool {
        self <= Self::Realtime
    }

    /// Lavoro non urgente.
    fn is_in_background(self) -> bool {
        self >= Self::Background
    }

    /// Il lavoro non urgente sta meglio sui core che consumano meno.
    fn prefers_efficient(self) -> bool {
        self.is_in_background()
    }

    /// Quante volte più in fretta scorre il tempo virtuale, rispetto a un thread interattivo.
    fn divisor(self, policy: &Policy) -> u64 {
        match self {
            Self::Critical | Self::Realtime | Self::Interactive => 1,
            Self::Background => policy.background_divisor(),
            Self::Idle => policy.idle_divisor(),
        }
    }
}

/// Processori su cui un thread può girare, un bit ciascuno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Affinity(pub u64);

impl Affinity {
    pub const ANY: Self = Self(u64::MAX);

    /// # Panics
    ///
    /// Se il numero del processore è 64 o più.
    #[must_use]
    pub const fn only(processor: usize) -> Self {
        assert!(processor < 64, "processore non previsto");
        Self(1 << processor)
    }

    const fn allows(self, processor: usize) -> bool {
        self.0 >> processor & 1 != 0
    }
}

/// Posizione di un processore. I numeri servono solo a confrontare due processori.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// Uguale per i processori che si dividono un core.
    pub core: u32,
    /// Uguale per i processori che condividono la cache più grande.
    pub cache: u32,
    /// Uguale per i processori vicini alla stessa memoria.
    pub node: u32,
    /// Core più lento che consuma meno.
    pub is_efficient: bool,
}

/// Identifica un thread. Dopo la fine del thread non indica più nulla, neanche se il suo posto
/// viene riutilizzato.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadId {
    slot: usize,
    generation: u64,
}

impl ThreadId {
    /// Posizione nella tabella dei thread, minore della capienza.
    #[must_use]
    pub fn slot(self) -> usize {
        self.slot
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Running,
    Waiting,
    /// Terminato: il posto resta occupato fino a [`Scheduler::remove`].
    Ended,
}

/// Non c'è posto per un altro thread, nella tabella o in uno dei gruppi a cui apparterrebbe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

#[derive(Clone, Copy)]
struct Thread {
    generation: u64,
    class: Class,
    affinity: Affinity,
    group: Option<GroupId>,
    /// Appartiene a un processo avviato da quello che ha aperto il gruppo, non a quest'ultimo.
    is_descendant: bool,
    state: State,
    /// Un risveglio arrivato prima dell'attesa: la prossima attesa finisce subito.
    wake_pending: bool,
    /// Tempo usato, moltiplicato per il divisore della classe.
    virtual_time: u64,
    /// Ordine di arrivo tra i thread pronti.
    turn: u64,
    last_processor: usize,
    used: u64,
}

impl Thread {
    fn member(&self) -> Member {
        Member {
            is_descendant: self.is_descendant,
            is_ordinary: self.class == Class::Interactive,
        }
    }
}

#[derive(Clone, Copy)]
struct Processor {
    online: bool,
    place: Place,
    /// Processori attivi dello stesso core, compreso questo, un bit ciascuno.
    core: u64,
    running: Option<usize>,
    window_start: u64,
    priority_used: u64,
    /// Tempo passato a eseguire thread.
    busy: u64,
}

pub struct Scheduler<const THREADS: usize, const PROCESSORS: usize> {
    threads: [Option<Thread>; THREADS],
    /// Posti da esaminare: dopo l'ultimo occupato non c'è nulla. Così il massimo può essere alto senza rallentare le
    /// scelte.
    count: usize,
    processors: [Processor; PROCESSORS],
    /// Ogni gruppo ha almeno un thread, al suo interno o in un gruppo interno.
    groups: Groups<THREADS>,
    policy: Policy,
    background: Throttle,
    next_generation: u64,
    next_turn: u64,
    /// Tempo virtuale di riferimento: non torna mai indietro.
    floor: u64,
}

/// Motivo per cui un processore lascia il thread in esecuzione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Interrotto a metà del turno: conserva il proprio posto.
    Preempted,
    /// Turno finito o ceduto: passa in fondo.
    TurnEnded,
    /// In attesa di un risveglio.
    Waiting,
    Ended,
}

impl<const THREADS: usize, const PROCESSORS: usize> Scheduler<THREADS, PROCESSORS> {
    #[must_use]
    pub const fn new() -> Self {
        assert!(PROCESSORS <= 64, "troppi processori");
        Self {
            threads: [None; THREADS],
            count: 0,
            processors: [Processor {
                online: false,
                place: Place {
                    core: 0,
                    cache: 0,
                    node: 0,
                    is_efficient: false,
                },
                core: 0,
                running: None,
                window_start: 0,
                priority_used: 0,
                busy: 0,
            }; PROCESSORS],
            groups: Groups::new(),
            policy: Policy::BALANCED,
            background: Throttle::new(),
            next_generation: 0,
            next_turn: 0,
            floor: 0,
        }
    }

    /// Da qui in poi il processore riceve thread.
    pub fn set_online(&mut self, processor: usize, place: Place) {
        self.processors[processor].online = true;
        self.processors[processor].place = place;
        let same_core =
            |processor: &Processor| processor.online && processor.place.core == place.core;
        let core = self
            .processors
            .iter()
            .enumerate()
            .filter(|(_, processor)| same_core(processor))
            .fold(0, |core, (index, _)| core | 1 << index);
        for processor in self
            .processors
            .iter_mut()
            .filter(|processor| same_core(processor))
        {
            processor.core = core;
        }
        self.background.set(&self.policy, self.online());
    }

    /// Cambia profilo, da subito e per tutti.
    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
        self.groups.set_weights(policy.weights());
        self.background.set(&policy, self.online());
        self.forgive_background();
    }

    /// Indica un thread dell'applicazione che l'utente sta usando, al posto della precedente. Conta solo per alcuni
    /// profili, e solo se il suo processo ha aperto un gruppo: gli altri fanno parte di qualcosa di più grande.
    pub fn set_foreground(&mut self, id: Option<ThreadId>) {
        let thread = id.and_then(|id| self.get(id));
        let group = thread
            .filter(|thread| !thread.is_descendant)
            .and_then(|thread| thread.group);
        self.groups.set_foreground(group);
    }

    fn online(&self) -> u64 {
        self.processors().0 as u64
    }

    /// Chi lavora in secondo piano e ha atteso per il limite non recupera tutto insieme: lo pagherebbero gli altri.
    fn forgive_background(&mut self) {
        let lowest = self.floor.saturating_sub(WAKE_CREDIT);
        for thread in self.threads[..self.count].iter_mut().flatten() {
            if thread.class.is_in_background() {
                thread.virtual_time = thread.virtual_time.max(lowest);
            }
        }
    }

    #[must_use]
    pub fn place(&self, processor: usize) -> Option<Place> {
        let processor = self.processors.get(processor)?;
        processor.online.then_some(processor.place)
    }

    /// Aggiunge un thread pronto, nel gruppo indicato. Con `limits` il thread apre un nuovo gruppo,
    /// interno a quello.
    pub fn add(
        &mut self,
        class: Class,
        affinity: Affinity,
        group: Option<GroupId>,
        limits: Option<Limits>,
    ) -> Result<ThreadId, Full> {
        self.insert(class, affinity, group, limits, false)
    }

    /// Come [`Self::add`], per un processo avviato da quello che ha aperto il gruppo, o da un suo discendente.
    pub fn add_descendant(
        &mut self,
        class: Class,
        affinity: Affinity,
        group: Option<GroupId>,
    ) -> Result<ThreadId, Full> {
        self.insert(class, affinity, group, None, true)
    }

    fn insert(
        &mut self,
        class: Class,
        affinity: Affinity,
        group: Option<GroupId>,
        limits: Option<Limits>,
        is_descendant: bool,
    ) -> Result<ThreadId, Full> {
        let slot = self.threads.iter().position(Option::is_none).ok_or(Full)?;
        let group = self.groups.enter(group, limits)?;
        let generation = self.next_generation;
        self.next_generation += 1;
        let turn = self.take_turn();
        let thread = Thread {
            generation,
            class,
            affinity,
            group,
            is_descendant,
            state: State::Ready,
            wake_pending: false,
            virtual_time: self.floor,
            turn,
            last_processor: 0,
            used: 0,
        };
        self.groups.activate(group, thread.member());
        self.threads[slot] = Some(thread);
        self.count = self.count.max(slot + 1);
        Ok(ThreadId { slot, generation })
    }

    /// Libera il posto di un thread terminato. Restituisce falso se non lo è.
    pub fn remove(&mut self, id: ThreadId) -> bool {
        if self.state(id) != Some(State::Ended) {
            return false;
        }
        if let Some(thread) = self.threads[id.slot].take() {
            self.groups.release(thread.group);
        }
        let last = self.living().iter().rposition(Option::is_some);
        self.count = last.map_or(0, |last| last + 1);
        true
    }

    /// Un thread terminato da rimuovere.
    #[must_use]
    pub fn ended(&self) -> Option<ThreadId> {
        self.living().iter().enumerate().find_map(|(slot, thread)| {
            thread
                .filter(|thread| thread.state == State::Ended)
                .map(|thread| ThreadId {
                    slot,
                    generation: thread.generation,
                })
        })
    }

    #[must_use]
    pub fn state(&self, id: ThreadId) -> Option<State> {
        self.get(id).map(|thread| thread.state)
    }

    /// Il thread che occupa un posto della tabella.
    #[must_use]
    pub fn at(&self, slot: usize) -> Option<ThreadId> {
        self.threads.get(slot)?.map(|thread| ThreadId {
            slot,
            generation: thread.generation,
        })
    }

    /// Tempo di processore usato, in nanosecondi.
    #[must_use]
    pub fn used(&self, id: ThreadId) -> Option<u64> {
        self.get(id).map(|thread| thread.used)
    }

    /// Come [`Self::used`], per il gruppo di un thread, con quelli interni e i thread già finiti. `None` se il thread
    /// non ha un gruppo.
    #[must_use]
    pub fn used_by_group(&self, id: ThreadId) -> Option<u64> {
        self.groups.total(self.group(id)?)
    }

    /// Processori che ricevono thread, e tempo che hanno passato insieme a eseguirli, in nanosecondi.
    #[must_use]
    pub fn processors(&self) -> (usize, u64) {
        let online = self.processors.iter().filter(|processor| processor.online);
        online.fold((0, 0), |(count, busy), processor| {
            (count + 1, busy + processor.busy)
        })
    }

    /// Gruppo di un thread, o `None` se non ne ha.
    #[must_use]
    pub fn group(&self, id: ThreadId) -> Option<GroupId> {
        self.get(id)?.group
    }

    /// Vero per i thread aggiunti con [`Self::add_descendant`].
    #[must_use]
    pub fn is_descendant(&self, id: ThreadId) -> bool {
        self.get(id).is_some_and(|thread| thread.is_descendant)
    }

    #[must_use]
    pub fn running(&self, processor: usize) -> Option<ThreadId> {
        self.at(self.processors[processor].running?)
    }

    /// Risveglia un thread. Se non è in attesa, annulla la sua prossima attesa. Un identificativo
    /// scaduto non ha effetto.
    pub fn wake(&mut self, id: ThreadId) {
        let floor = self.floor;
        let turn = self.next_turn;
        let Some(thread) = self.get_mut(id) else {
            return;
        };
        if thread.state != State::Waiting {
            thread.wake_pending = true;
            return;
        }
        thread.state = State::Ready;
        thread.turn = turn;
        thread.virtual_time = thread.virtual_time.max(floor.saturating_sub(WAKE_CREDIT));
        let (group, member) = (thread.group, thread.member());
        self.next_turn += 1;
        self.groups.activate(group, member);
    }

    /// Istante, dopo `now`, in cui il processore deve tornare a scegliere.
    #[must_use]
    pub fn next_choice(&self, processor: usize, now: u64) -> Option<u64> {
        // Chi ha esaurito il tempo del gruppo aspetta la finestra successiva, e nessun altro evento
        // potrebbe risvegliarlo.
        let windows = [self.groups.next_window(), self.background.next_window()];
        let window = windows.into_iter().flatten().min();
        let Some(id) = self.running(processor) else {
            return window;
        };
        let mut available = self.groups.available(self.group(id)).min(SLICE);
        if self
            .get(id)
            .is_some_and(|thread| thread.class.is_in_background())
        {
            available = available.min(self.background.available());
        }
        let turn = now + available;
        Some(window.map_or(turn, |window| window.min(turn)))
    }

    /// Toglie dal processore il thread in esecuzione da `elapsed` nanosecondi, se c'è, e sceglie il
    /// successivo. `None` indica che non c'è nulla da eseguire.
    pub fn switch(
        &mut self,
        processor: usize,
        leave: Leave,
        now: u64,
        elapsed: u64,
    ) -> Option<ThreadId> {
        self.leave(processor, leave, elapsed);
        self.groups.update(now);
        if self.background.update(now) {
            self.forgive_background();
        }

        let state = &mut self.processors[processor];
        if now.saturating_sub(state.window_start) >= WINDOW {
            state.window_start = now;
            state.priority_used = 0;
        }
        let exhausted = state.priority_used >= PRIORITY_LIMIT;

        let busy = self.busy();
        let ready = || {
            self.living()
                .iter()
                .enumerate()
                .filter_map(|(slot, thread)| Some((slot, thread.as_ref()?)))
                .filter(|(_, thread)| {
                    self.can_run(thread)
                        && thread.affinity.allows(processor)
                        && !self.has_better_place(thread, processor, busy)
                })
        };
        let first = ready()
            .filter(|(_, thread)| thread.class.has_priority())
            .min_by_key(|(_, thread)| (thread.class, thread.turn));
        let fair = ready()
            .filter(|(_, thread)| !thread.class.has_priority())
            .min_by_key(|(_, thread)| (thread.virtual_time, thread.turn));
        let (slot, _) = if exhausted {
            fair.or(first)
        } else {
            first.or(fair)
        }?;

        self.processors[processor].running = Some(slot);
        let thread = self.threads[slot].as_mut()?;
        thread.state = State::Running;
        thread.last_processor = processor;
        let generation = thread.generation;
        self.raise_floor();
        Some(ThreadId { slot, generation })
    }

    /// Processore da avvisare perché un thread pronto dovrebbe prendere il suo posto. Prima quelli
    /// senza lavoro, poi quelli che eseguono un thread meno urgente.
    #[must_use]
    pub fn processor_to_notify(&self) -> Option<usize> {
        self.living()
            .iter()
            .flatten()
            .filter(|thread| self.can_run(thread))
            .filter_map(|thread| self.target(thread))
            .min()
            .map(|(_, processor)| processor)
    }

    fn can_run(&self, thread: &Thread) -> bool {
        thread.state == State::Ready
            && !self.groups.is_exhausted(thread.group)
            && !(thread.class.is_in_background() && self.background.is_exhausted())
    }

    /// Processori che eseguono un thread, un bit ciascuno.
    fn busy(&self) -> u64 {
        self.processors
            .iter()
            .enumerate()
            .filter(|(_, processor)| processor.running.is_some())
            .fold(0, |busy, (index, _)| busy | 1 << index)
    }

    /// Quanto un processore libero rende meno del migliore possibile: prima conta che il core non
    /// lavori per altri, poi che sia del tipo adatto.
    fn loss(&self, thread: &Thread, processor: usize, busy: u64) -> (bool, bool) {
        let Processor { place, core, .. } = self.processors[processor];
        (
            core & busy != 0,
            place.is_efficient != thread.class.prefers_efficient(),
        )
    }

    /// Indica se un altro processore libero renderebbe di più. In quel caso il thread aspetta che lo
    /// prenda quello, che sarà avvisato: così lascia anche un posto scelto quando gli altri erano occupati.
    fn has_better_place(&self, thread: &Thread, processor: usize, busy: u64) -> bool {
        let loss = self.loss(thread, processor, busy);
        loss != (false, false)
            && self.processors.iter().enumerate().any(|(index, other)| {
                other.online
                    && other.running.is_none()
                    && thread.affinity.allows(index)
                    && self.loss(thread, index, busy) < loss
            })
    }

    /// Destinazione migliore per un thread pronto. Il primo valore è minore se è più conveniente.
    fn target(&self, thread: &Thread) -> Option<(u64, usize)> {
        let allowed = || {
            self.processors
                .iter()
                .enumerate()
                .filter(|(index, processor)| processor.online && thread.affinity.allows(*index))
        };
        let busy = self.busy();
        let last = self.processors[thread.last_processor].place;
        let idle = allowed()
            .filter(|(_, processor)| processor.running.is_none())
            // L'ultimo usato, o uno vicino, può avere ancora i dati del thread nella cache.
            .min_by_key(|(index, processor)| {
                (
                    self.loss(thread, *index, busy),
                    *index != thread.last_processor,
                    processor.place.node != last.node,
                    processor.place.cache != last.cache,
                    *index,
                )
            });
        if let Some((index, _)) = idle {
            return Some((0, index));
        }
        allowed()
            .filter_map(|(index, processor)| {
                let running = self.threads[processor.running?].as_ref()?;
                let exhausted = processor.priority_used >= PRIORITY_LIMIT;
                (!exhausted && Self::preempts(thread, running)).then_some((index, running))
            })
            .max_by_key(|(index, running)| {
                (
                    // Tra le classi che si dividono il tempo conta solo quello già usato.
                    if running.class.has_priority() {
                        running.class
                    } else {
                        Class::Idle
                    },
                    running.virtual_time,
                    core::cmp::Reverse(*index),
                )
            })
            .map(|(index, _)| (1, index))
    }

    fn preempts(thread: &Thread, running: &Thread) -> bool {
        match (thread.class.has_priority(), running.class.has_priority()) {
            (true, true) => thread.class < running.class,
            (true, false) => true,
            (false, true) => false,
            (false, false) => {
                thread.virtual_time.saturating_add(PREEMPTION_MARGIN) < running.virtual_time
            }
        }
    }

    fn leave(&mut self, processor: usize, leave: Leave, elapsed: u64) {
        let Some(slot) = self.processors[processor].running.take() else {
            return;
        };
        let turn = self.take_turn();
        let Some(thread) = self.threads[slot].as_mut() else {
            return;
        };
        thread.used += elapsed;
        self.processors[processor].busy += elapsed;
        self.groups.charge(thread.group, elapsed);
        if thread.class.has_priority() {
            self.processors[processor].priority_used += elapsed;
        } else {
            if thread.class.is_in_background() {
                self.background.charge(elapsed);
            }
            let time = elapsed * thread.class.divisor(&self.policy);
            thread.virtual_time += self.groups.scale(time, thread.group, thread.member());
        }
        thread.state = match leave {
            Leave::Preempted => State::Ready,
            Leave::TurnEnded => {
                thread.turn = turn;
                State::Ready
            }
            Leave::Waiting if thread.wake_pending => {
                thread.wake_pending = false;
                State::Ready
            }
            Leave::Waiting => State::Waiting,
            Leave::Ended => State::Ended,
        };
        if matches!(thread.state, State::Waiting | State::Ended) {
            self.groups.deactivate(thread.group, thread.member());
        }
        if thread.state == State::Ended {
            self.groups.leave(thread.group);
        }
    }

    /// Il riferimento segue il thread più indietro tra quelli pronti o in esecuzione.
    fn raise_floor(&mut self) {
        let lowest = self
            .living()
            .iter()
            .flatten()
            .filter(|thread| {
                !thread.class.has_priority()
                    && (thread.state == State::Running || self.can_run(thread))
            })
            .map(|thread| thread.virtual_time)
            .min();
        if let Some(lowest) = lowest {
            self.floor = self.floor.max(lowest);
        }
    }

    fn living(&self) -> &[Option<Thread>] {
        &self.threads[..self.count]
    }

    fn take_turn(&mut self) -> u64 {
        let turn = self.next_turn;
        self.next_turn += 1;
        turn
    }

    fn get(&self, id: ThreadId) -> Option<&Thread> {
        self.threads
            .get(id.slot)?
            .as_ref()
            .filter(|thread| thread.generation == id.generation)
    }

    fn get_mut(&mut self, id: ThreadId) -> Option<&mut Thread> {
        self.threads
            .get_mut(id.slot)?
            .as_mut()
            .filter(|thread| thread.generation == id.generation)
    }
}

impl<const THREADS: usize, const PROCESSORS: usize> Default for Scheduler<THREADS, PROCESSORS> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
