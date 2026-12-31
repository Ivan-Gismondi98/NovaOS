//! Che cosa fa il servizio per ogni richiesta.

use std::io;
use std::time::{Duration, Instant};

use nova_intelligence_protocol::engine::{self, MAX_CONTEXT, Question, Reason};
use nova_intelligence_protocol::{
    Client, Ending, Failure, Grant, MAX_MEMORIES, MAX_MODELS, Memory, Model, Phase, Reply, Request,
    Source, State,
};

use crate::{Choice, Permits};

/// Dopo questo tempo senza domande il modello lascia la memoria.
pub const IDLE: Duration = Duration::from_secs(120);

/// Domande ricordate che accompagnano quella nuova.
const RECENT: usize = 3;
/// Byte di ciascuna, tra domanda e risposta.
const MAX_RECENT: usize = 300;

/// Il computer, o le sue veci nelle prove. Ciò che riguarda l'utente si legge solo con il suo permesso: lo controlla
/// [`Assistant`].
pub trait System {
    type Engine: Engine;

    /// Modelli installati, in ordine di identificativo.
    fn models(&mut self) -> Vec<Model>;

    fn choice(&mut self) -> Choice;

    fn keep(&mut self, choice: &Choice) -> io::Result<()>;

    /// Avvia il programma che carica questo modello, senza attenderlo.
    fn start(&mut self, model: &Model) -> Result<Self::Engine, Failure>;

    /// Secondi dal 1970.
    fn clock(&mut self) -> u64;

    fn permits(&mut self) -> Permits;

    fn keep_permits(&mut self, permits: &Permits) -> io::Result<()>;

    fn memories(&mut self) -> Vec<Memory>;

    /// Senza domande non deve restarne traccia.
    fn keep_memories(&mut self, memories: &[Memory]) -> io::Result<()>;

    /// Misura il computer, per poi dire che cosa è cambiato.
    fn watch(&mut self);

    /// Ciò che serve a rispondere, tranne [`Source::History`].
    fn read(&mut self, source: Source, question: &str) -> Option<Passage>;
}

/// Ciò che si è letto da una fonte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    /// Che cosa, per l'utente.
    pub title: String,
    pub text: String,
}

/// Programma che esegue un modello. Quando si elimina il programma finisce, e la sua memoria torna libera.
pub trait Engine {
    fn ask(&mut self, question: &Question) -> io::Result<()>;

    /// Che cosa è arrivato, senza attendere. Assente se per ora non c'è altro.
    fn news(&mut self) -> Option<News>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Reply(engine::Reply),
    /// Il programma è finito.
    Closed,
}

/// Una finestra collegata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// Sempre diverso da quello delle altre.
    pub number: u32,
    pub client: Client,
}

pub struct Assistant<S: System> {
    system: S,
    models: Vec<Model>,
    choice: Choice,
    engine: Option<S::Engine>,
    phase: Phase,
    /// Vero quando il modello è pronto.
    is_ready: bool,
    /// Numero dell'ultima domanda.
    number: u32,
    answer: String,
    ending: Option<Ending>,
    /// Quando il modello ha finito di servire.
    idle: Instant,
    permits: Permits,
    memories: Vec<Memory>,
    /// L'ultima domanda, e ciò che si è letto per rispondere.
    question: String,
    read: Vec<(Source, String)>,
    /// La finestra che l'ha fatta: le altre non vedono né la domanda né la risposta.
    owner: Option<Window>,
    /// Accompagna la prossima domanda di questa finestra.
    guide: Option<(u32, String)>,
}

impl<S: System> Assistant<S> {
    pub fn new(mut system: S, now: Instant) -> Self {
        Self {
            models: system.models(),
            choice: system.choice(),
            permits: system.permits(),
            memories: system.memories(),
            system,
            engine: None,
            phase: Phase::Idle,
            is_ready: false,
            number: 0,
            answer: String::new(),
            ending: None,
            idle: now,
            question: String::new(),
            read: Vec::new(),
            owner: None,
            guide: None,
        }
    }

    pub fn answer(&mut self, window: Window, request: Request, now: Instant) -> Reply {
        self.work(now);
        if !window.client.can_ask(&request) {
            return Reply::Failed(Failure::Forbidden);
        }
        let is_owner = self.owner == Some(window);
        let result = match request {
            Request::State => return Reply::State(self.state(window)),
            Request::Answer(_) | Request::Read if !is_owner => return Reply::Text(String::new()),
            Request::Stop if !is_owner => Ok(()),
            Request::Guide(text) => {
                self.guide = Some((window.number, text));
                Ok(())
            }
            Request::Models => {
                self.read_models();
                return Reply::Count(self.models.len() as u8);
            }
            Request::Model(index) => {
                let model = self.models.get(usize::from(index));
                return model.map_or(Reply::Failed(Failure::Missing), |model| {
                    Reply::Model(model.clone())
                });
            }
            Request::Answer(start) => {
                let rest = self.answer.get(start as usize..);
                return rest.map_or(Reply::Failed(Failure::Request), |text| {
                    Reply::Text(text.into())
                });
            }
            Request::Enable(is_enabled) => self.change(Choice {
                is_enabled,
                ..self.choice.clone()
            }),
            Request::Choose(name) => self.choose(name),
            Request::Ask(text) => self.ask(window, text, now),
            Request::Stop => self.stop(),
            Request::Access(source) => {
                let clock = self.system.clock();
                return Reply::Access(self.permits.access(source, clock));
            }
            Request::Allow(source, grant) => self.allow(source, grant),
            Request::Read => {
                let titles: Vec<_> = self.read.iter().map(|(_, title)| title.as_str()).collect();
                return Reply::Text(titles.join("\n"));
            }
            Request::Memory(index) => {
                let memory = self.memories.get(usize::from(index));
                return memory.map_or(Reply::Failed(Failure::Request), |memory| {
                    Reply::Memory(memory.clone())
                });
            }
            Request::Forget(index) => self.forget(Some(index.into())),
            Request::ForgetAll => self.forget(None),
        };
        result.map_or_else(Reply::Failed, |()| Reply::Done)
    }

    /// Una finestra si è chiusa: la sua risposta non serve più a nessuno.
    pub fn leave(&mut self, number: u32) {
        if self.owner.is_none_or(|owner| owner.number != number) {
            return;
        }
        if self.phase != Phase::Idle && self.stop().is_err() {
            self.interrupt();
        }
        self.answer.clear();
        self.ending = None;
        self.read.clear();
        self.owner = None;
    }

    /// Legge ciò che ha scritto il modello, e lo chiude se non serve più.
    pub fn work(&mut self, now: Instant) {
        if self.choice.is_enabled && self.is_allowed(Source::Computer) {
            self.system.watch();
        }
        while let Some(news) = self.engine.as_mut().and_then(Engine::news) {
            self.receive(news, now);
        }
        if self.phase == Phase::Idle && now.saturating_duration_since(self.idle) >= IDLE {
            self.close();
        }
    }

    fn state(&self, window: Window) -> State {
        let chosen = self.chosen();
        let state = State {
            is_enabled: self.choice.is_enabled,
            chosen: chosen.map(|index| index as u8),
            is_loaded: self.engine.is_some(),
            memories: match window.client {
                Client::Application => 0,
                Client::Settings | Client::Assistant => self.memories.len() as u8,
            },
            ..State::default()
        };
        if self.owner != Some(window) {
            return state;
        }
        State {
            phase: self.phase,
            length: self.answer.len() as u32,
            ending: self.ending,
            read: self.read.len() as u8,
            ..state
        }
    }

    /// Posizione del modello scelto, se è ancora installato.
    fn chosen(&self) -> Option<usize> {
        let name = self.choice.model.as_ref()?;
        self.models.iter().position(|model| model.name == *name)
    }

    fn read_models(&mut self) {
        let before = self.chosen().map(|index| self.models[index].clone());
        self.models = self.system.models();
        self.models.truncate(MAX_MODELS);
        let after = self.chosen().map(|index| self.models[index].clone());
        // Rimosso o aggiornato: quello in memoria non è più quello scelto.
        if before != after {
            self.interrupt();
        }
    }

    fn choose(&mut self, name: String) -> Result<(), Failure> {
        if !self.models.iter().any(|model| model.name == name) {
            return Err(Failure::Missing);
        }
        self.change(Choice {
            model: Some(name),
            ..self.choice.clone()
        })
    }

    /// Una scelta che non si può conservare non vale: tornerebbe com'era da sola.
    fn change(&mut self, choice: Choice) -> Result<(), Failure> {
        if choice == self.choice {
            return Ok(());
        }
        // Chi spegne vuole che si fermi, anche se il disco è pieno.
        if !choice.is_enabled {
            self.interrupt();
            self.answer.clear();
            self.ending = None;
            self.read.clear();
        }
        self.system.keep(&choice).map_err(|_| Failure::Storage)?;
        if choice.model != self.choice.model {
            self.interrupt();
        }
        self.choice = choice;
        Ok(())
    }

    fn is_allowed(&mut self, source: Source) -> bool {
        let clock = self.system.clock();
        self.permits.allows(source, clock)
    }

    fn allow(&mut self, source: Source, grant: Grant) -> Result<(), Failure> {
        let clock = self.system.clock();
        let mut permits = self.permits.clone();
        permits.set(source, grant, clock);
        // Chi revoca vuole che si fermi, anche se il disco è pieno.
        if grant == Grant::Never {
            self.permits = permits.clone();
            self.stop_using(source)?;
        }
        self.system
            .keep_permits(&permits)
            .map_err(|_| Failure::Storage)?;
        self.permits = permits;
        Ok(())
    }

    /// Ferma la risposta in corso, se usa questi dati.
    fn stop_using(&mut self, source: Source) -> Result<(), Failure> {
        if self.read.iter().any(|(read, _)| *read == source) {
            return self.stop();
        }
        Ok(())
    }

    /// Cancella una domanda ricordata, o tutte.
    fn forget(&mut self, index: Option<usize>) -> Result<(), Failure> {
        let mut memories = self.memories.clone();
        match index {
            Some(index) if index < memories.len() => drop(memories.remove(index)),
            Some(_) => return Err(Failure::Request),
            None => memories.clear(),
        }
        self.stop_using(Source::History)?;
        self.system
            .keep_memories(&memories)
            .map_err(|_| Failure::Storage)?;
        self.memories = memories;
        Ok(())
    }

    /// Ricorda l'ultima domanda. Se non si può conservare, è come se non fosse stata fatta.
    fn remember(&mut self) {
        let is_application = |owner: Window| owner.client == Client::Application;
        if self.owner.is_some_and(is_application) {
            return;
        }
        if self.answer.trim().is_empty() || !self.is_allowed(Source::History) {
            return;
        }
        let mut memories = self.memories.clone();
        memories.push(Memory::new(&self.question, self.answer.trim()));
        let old = memories.len().saturating_sub(MAX_MEMORIES);
        memories.drain(..old);
        if self.system.keep_memories(&memories).is_ok() {
            self.memories = memories;
        }
    }

    /// Legge ciò che l'utente permette, e solo quello.
    fn gather(&mut self, mut context: String, question: &str) -> String {
        self.read.clear();
        for source in Source::ALL {
            if !self.is_allowed(source) {
                continue;
            }
            let passage = match source {
                Source::History => self.recall(),
                _ => self.system.read(source, question),
            };
            let Some(Passage { title, text }) = passage else {
                continue;
            };
            let more = format!("{}:\n{}\n", source.title(), text.trim_end());
            // Una fonte che non ci sta per intero non si dichiara come letta.
            if context.len() + more.len() > MAX_CONTEXT {
                continue;
            }
            context += &more;
            self.read.push((source, title));
        }
        context
    }

    /// Le ultime domande ricordate, dalla più vecchia.
    fn recall(&self) -> Option<Passage> {
        let start = self.memories.len().saturating_sub(RECENT);
        let recent = &self.memories[start..];
        let text: String = recent
            .iter()
            .map(|memory| {
                let text = format!("- «{}» Risposta: «{}»", memory.question, memory.answer);
                format!("{}\n", &text[..text.floor_char_boundary(MAX_RECENT)])
            })
            .collect();
        (!recent.is_empty()).then(|| Passage {
            title: Source::History.title().into(),
            text,
        })
    }

    fn ask(&mut self, window: Window, text: String, now: Instant) -> Result<(), Failure> {
        if text.trim().is_empty() {
            return Err(Failure::Request);
        }
        if !self.choice.is_enabled {
            return Err(Failure::Disabled);
        }
        if self.phase != Phase::Idle {
            return Err(Failure::Busy);
        }
        let model = self.chosen().ok_or(Failure::Missing)?;
        if self.engine.is_none() {
            self.is_ready = false;
            self.engine = Some(self.system.start(&self.models[model])?);
        }
        self.owner = Some(window);
        self.answer.clear();
        self.ending = None;
        self.number += 1;
        self.idle = now;
        self.question.clone_from(&text);
        let guide = self
            .guide
            .take()
            .filter(|(owner, _)| *owner == window.number);
        let guide = guide.map(|(_, guide)| format!("NOVA OS:\n{}\n", guide.trim_end()));
        // I permessi dell'utente riguardano le sue domande, non quelle di un'altra applicazione.
        let context = if window.client == Client::Application {
            self.read.clear();
            String::new()
        } else {
            self.gather(guide.unwrap_or_default(), &text)
        };
        let question = Question {
            number: self.number,
            text,
            context,
        };
        let engine = self.engine.as_mut();
        if engine.is_none_or(|engine| engine.ask(&question).is_err()) {
            self.close();
            return Err(Failure::Interrupted);
        }
        self.phase = if self.is_ready {
            Phase::Answering
        } else {
            Phase::Loading
        };
        Ok(())
    }

    fn stop(&mut self) -> Result<(), Failure> {
        match self.phase {
            Phase::Idle => {}
            // Il caricamento non si interrompe in altro modo.
            Phase::Loading => self.interrupt(),
            Phase::Answering => {
                let number = self.number + 1;
                let nothing = Question {
                    number,
                    text: String::new(),
                    context: String::new(),
                };
                let engine = self.engine.as_mut();
                if engine.is_none_or(|engine| engine.ask(&nothing).is_err()) {
                    self.interrupt();
                } else {
                    // Ciò che arriva ancora per la domanda di prima si ignora.
                    self.number = number;
                    self.end(Ending::Stopped);
                }
            }
        }
        Ok(())
    }

    /// Chiude il programma del modello. La risposta in corso finisce lì.
    fn interrupt(&mut self) {
        self.close();
        if self.phase != Phase::Idle {
            self.end(Ending::Stopped);
        }
    }

    fn end(&mut self, ending: Ending) {
        self.phase = Phase::Idle;
        self.ending = Some(ending);
    }

    fn close(&mut self) {
        self.engine = None;
        self.is_ready = false;
    }

    fn receive(&mut self, news: News, now: Instant) {
        use engine::Reply;

        let is_waiting = self.phase != Phase::Idle;
        match news {
            News::Reply(Reply::Ready) => {
                self.is_ready = true;
                if is_waiting {
                    self.phase = Phase::Answering;
                }
            }
            News::Reply(Reply::Part(number, part)) if is_waiting && number == self.number => {
                self.answer.push_str(&part);
            }
            News::Reply(Reply::End(number, ending)) if is_waiting && number == self.number => {
                self.idle = now;
                if ending == engine::Ending::Complete {
                    self.remember();
                }
                self.end(match ending {
                    engine::Ending::Complete => Ending::Complete,
                    engine::Ending::Cut => Ending::Cut,
                    engine::Ending::Stopped => Ending::Stopped,
                    engine::Ending::Failed => Ending::Failed(Failure::Model),
                });
            }
            // Di una domanda interrotta.
            News::Reply(Reply::Part(..) | Reply::End(..)) => {}
            News::Reply(Reply::Refused(reason)) => self.fail(match reason {
                Reason::Memory => Failure::Memory,
                Reason::Model => Failure::Model,
                Reason::Isolation => Failure::Interrupted,
            }),
            News::Closed => self.fail(Failure::Interrupted),
        }
    }

    fn fail(&mut self, failure: Failure) {
        self.close();
        if self.phase != Phase::Idle {
            self.end(Ending::Failed(failure));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    struct Computer {
        models: Vec<Model>,
        kept: Choice,
        is_full: bool,
        refusal: Option<Failure>,
        /// Programmi in esecuzione, e avviati in tutto.
        running: usize,
        started: usize,
        asked: Vec<Question>,
        clock: u64,
        permits: Permits,
        memories: Vec<Memory>,
        /// Ciò che si è letto davvero.
        read: Vec<Source>,
        watched: usize,
        news: VecDeque<News>,
    }

    #[derive(Clone, Default)]
    struct Shared(Rc<RefCell<Computer>>);

    struct Program(Shared);

    impl Drop for Program {
        fn drop(&mut self) {
            let mut computer = self.0.0.borrow_mut();
            computer.running -= 1;
            computer.news.clear();
        }
    }

    impl Engine for Program {
        fn ask(&mut self, question: &Question) -> io::Result<()> {
            self.0.0.borrow_mut().asked.push(question.clone());
            Ok(())
        }

        fn news(&mut self) -> Option<News> {
            self.0.0.borrow_mut().news.pop_front()
        }
    }

    impl System for Shared {
        type Engine = Program;

        fn models(&mut self) -> Vec<Model> {
            self.0.borrow().models.clone()
        }

        fn choice(&mut self) -> Choice {
            self.0.borrow().kept.clone()
        }

        fn keep(&mut self, choice: &Choice) -> io::Result<()> {
            let mut computer = self.0.borrow_mut();
            if computer.is_full {
                return Err(io::ErrorKind::StorageFull.into());
            }
            computer.kept = choice.clone();
            Ok(())
        }

        fn start(&mut self, _model: &Model) -> Result<Program, Failure> {
            let mut computer = self.0.borrow_mut();
            if let Some(failure) = computer.refusal {
                return Err(failure);
            }
            computer.running += 1;
            computer.started += 1;
            Ok(Program(self.clone()))
        }

        fn clock(&mut self) -> u64 {
            self.0.borrow().clock
        }

        fn permits(&mut self) -> Permits {
            self.0.borrow().permits.clone()
        }

        fn keep_permits(&mut self, permits: &Permits) -> io::Result<()> {
            let mut computer = self.0.borrow_mut();
            if computer.is_full {
                return Err(io::ErrorKind::StorageFull.into());
            }
            computer.permits = permits.clone();
            Ok(())
        }

        fn memories(&mut self) -> Vec<Memory> {
            self.0.borrow().memories.clone()
        }

        fn keep_memories(&mut self, memories: &[Memory]) -> io::Result<()> {
            let mut computer = self.0.borrow_mut();
            if computer.is_full {
                return Err(io::ErrorKind::StorageFull.into());
            }
            computer.memories = memories.to_vec();
            Ok(())
        }

        fn watch(&mut self) {
            self.0.borrow_mut().watched += 1;
        }

        fn read(&mut self, source: Source, _question: &str) -> Option<Passage> {
            self.0.borrow_mut().read.push(source);
            Some(Passage {
                title: format!("Titolo di {source:?}"),
                text: format!("Dati di {source:?}"),
            })
        }
    }

    impl Shared {
        fn send(&self, reply: engine::Reply) {
            self.0.borrow_mut().news.push_back(News::Reply(reply));
        }

        fn part(&self, number: u32, text: &str) {
            self.send(engine::Reply::Part(number, text.into()));
        }

        fn running(&self) -> usize {
            self.0.borrow().running
        }
    }

    fn model(name: &str) -> Model {
        Model {
            name: name.into(),
            title: name.to_uppercase(),
            size: 9,
        }
    }

    const SETTINGS: Window = Window {
        number: 1,
        client: Client::Settings,
    };
    const OTHER: Window = Window {
        number: 2,
        client: Client::Assistant,
    };

    struct Test {
        computer: Shared,
        assistant: Assistant<Shared>,
        now: Instant,
    }

    impl Test {
        fn new() -> Self {
            let computer = Shared::default();
            computer.0.borrow_mut().models = vec![model("grande"), model("piccolo")];
            let now = Instant::now();
            Self {
                assistant: Assistant::new(computer.clone(), now),
                computer,
                now,
            }
        }

        /// Con il modello scelto e acceso.
        fn ready() -> Self {
            let mut test = Self::new();
            assert_eq!(test.ask(Request::Choose("piccolo".into())), Reply::Done);
            assert_eq!(test.ask(Request::Enable(true)), Reply::Done);
            test
        }

        fn ask(&mut self, request: Request) -> Reply {
            self.assistant.answer(SETTINGS, request, self.now)
        }

        fn question(&mut self, text: &str) -> Reply {
            self.ask(Request::Ask(text.into()))
        }

        fn state(&mut self) -> State {
            match self.ask(Request::State) {
                Reply::State(state) => state,
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn nothing_runs_until_the_user_wants_it() {
        let mut test = Test::new();
        assert_eq!(test.state(), State::default());
        assert_eq!(test.question("Ciao"), Reply::Failed(Failure::Disabled));
        assert_eq!(test.ask(Request::Enable(true)), Reply::Done);
        assert_eq!(test.question("Ciao"), Reply::Failed(Failure::Missing));
        let wrong = Request::Choose("altro".into());
        assert_eq!(test.ask(wrong), Reply::Failed(Failure::Missing));
        assert_eq!(test.ask(Request::Choose("grande".into())), Reply::Done);
        assert_eq!(test.question("  "), Reply::Failed(Failure::Request));
        assert_eq!(test.computer.0.borrow().started, 0);
        assert_eq!(test.state().chosen, Some(0));
        // Le scelte valgono anche la prossima volta.
        let kept = test.computer.0.borrow().kept.clone();
        assert!(kept.is_enabled && kept.model == Some("grande".into()));
    }

    #[test]
    fn an_answer_arrives_a_part_at_a_time() {
        let mut test = Test::ready();
        assert_eq!(test.question("Ciao?"), Reply::Done);
        assert_eq!(test.state().phase, Phase::Loading);
        assert_eq!(test.question("Altro"), Reply::Failed(Failure::Busy));
        test.computer.send(engine::Reply::Ready);
        test.computer.part(1, "Così ");
        let state = test.state();
        assert_eq!((state.phase, state.length), (Phase::Answering, 6));
        test.computer.part(1, "è.");
        test.computer
            .send(engine::Reply::End(1, engine::Ending::Complete));
        let state = test.state();
        assert_eq!(
            (state.phase, state.ending),
            (Phase::Idle, Some(Ending::Complete))
        );
        assert_eq!(test.ask(Request::Answer(0)), Reply::Text("Così è.".into()));
        assert_eq!(test.ask(Request::Answer(6)), Reply::Text("è.".into()));
        // A metà di una lettera, e oltre la fine.
        for start in [4, 7, 99] {
            assert_eq!(
                test.ask(Request::Answer(start)),
                Reply::Failed(Failure::Request)
            );
        }
        // La seconda domanda usa il modello già pronto.
        assert_eq!(test.question("E poi?"), Reply::Done);
        let state = test.state();
        assert_eq!((state.phase, state.length), (Phase::Answering, 0));
        assert_eq!(test.computer.0.borrow().started, 1);
    }

    #[test]
    fn the_memory_comes_back_when_it_is_not_needed() {
        let mut test = Test::ready();
        test.question("Ciao?");
        test.computer.send(engine::Reply::Ready);
        test.now += IDLE;
        // Mentre risponde non si chiude, per quanto ci metta.
        assert!(test.state().is_loaded);
        test.computer
            .send(engine::Reply::End(1, engine::Ending::Complete));
        assert!(test.state().is_loaded);
        test.now += IDLE;
        assert!(!test.state().is_loaded);
        assert_eq!(test.computer.running(), 0);

        test.question("Ciao?");
        assert_eq!(test.computer.running(), 1);
        assert_eq!(test.ask(Request::Enable(false)), Reply::Done);
        assert_eq!(test.computer.running(), 0);
        assert_eq!((test.state().length, test.state().ending), (0, None));
    }

    #[test]
    fn turning_it_off_works_with_a_full_disk() {
        let mut test = Test::ready();
        test.question("Ciao?");
        test.computer.0.borrow_mut().is_full = true;
        assert_eq!(
            test.ask(Request::Enable(false)),
            Reply::Failed(Failure::Storage)
        );
        assert_eq!(test.computer.running(), 0);
        // La scelta conservata è ancora quella di prima, e si vede.
        assert!(test.state().is_enabled);
    }

    #[test]
    fn a_stopped_answer_keeps_what_has_arrived() {
        let mut test = Test::ready();
        test.question("Uno?");
        assert_eq!(test.ask(Request::Stop), Reply::Done);
        // Il caricamento si interrompe solo chiudendo il programma.
        assert_eq!(test.computer.running(), 0);
        assert_eq!(test.state().ending, Some(Ending::Stopped));

        test.question("Due?");
        test.computer.send(engine::Reply::Ready);
        test.computer.part(2, "Prima");
        assert_eq!(test.ask(Request::Stop), Reply::Done);
        test.computer.part(2, " dopo");
        test.computer
            .send(engine::Reply::End(2, engine::Ending::Stopped));
        let state = test.state();
        assert_eq!((state.length, state.ending), (5, Some(Ending::Stopped)));
        assert!(
            test.computer
                .0
                .borrow()
                .asked
                .last()
                .unwrap()
                .text
                .is_empty()
        );

        // Ciò che arriva in ritardo non finisce nella risposta nuova.
        test.question("Tre?");
        test.computer.part(2, "vecchio");
        test.computer.part(4, "nuovo");
        assert_eq!(test.ask(Request::Answer(0)), Reply::Text("nuovo".into()));
    }

    /// Fa una domanda, a cui il modello risponde subito.
    fn answered(test: &mut Test, question: &str, answer: &str) -> Question {
        assert_eq!(test.question(question), Reply::Done);
        let asked = test.computer.0.borrow().asked.last().cloned().unwrap();
        test.computer.send(engine::Reply::Ready);
        test.computer.part(asked.number, answer);
        test.computer
            .send(engine::Reply::End(asked.number, engine::Ending::Complete));
        test.state();
        asked
    }

    fn allow(test: &mut Test, source: Source, grant: Grant) {
        assert_eq!(test.ask(Request::Allow(source, grant)), Reply::Done);
    }

    #[test]
    fn nothing_is_read_without_permission() {
        let mut test = Test::ready();
        assert_eq!(answered(&mut test, "Che tempo fa?", "Bello.").context, "");
        assert!(test.computer.0.borrow().read.is_empty());
        assert_eq!(test.computer.0.borrow().watched, 0);
        assert_eq!((test.state().read, test.state().memories), (0, 0));

        allow(&mut test, Source::Documents, Grant::Hour);
        let asked = answered(&mut test, "Leggi", "Fatto.");
        assert_eq!(asked.context, "Documenti:\nDati di Documents\n");
        assert_eq!(test.computer.0.borrow().read, [Source::Documents]);
        assert_eq!(
            test.ask(Request::Read),
            Reply::Text("Titolo di Documents".into())
        );
        // Un permesso scaduto vale come uno mai dato.
        test.computer.0.borrow_mut().clock = 3600;
        assert_eq!(answered(&mut test, "Leggi", "Fatto.").context, "");
        assert_eq!(test.computer.0.borrow().read.len(), 1);
        assert_eq!(test.ask(Request::Read), Reply::Text(String::new()));

        allow(&mut test, Source::Computer, Grant::Always);
        test.state();
        assert!(test.computer.0.borrow().watched > 0);
        // I permessi restano anche la prossima volta.
        let mut again = Assistant::new(test.computer.clone(), test.now);
        assert!(again.is_allowed(Source::Computer) && !again.is_allowed(Source::Documents));
    }

    #[test]
    fn a_revoked_permission_stops_the_answer_that_uses_it() {
        let mut test = Test::ready();
        allow(&mut test, Source::Documents, Grant::Always);
        test.question("Leggi");
        test.computer.send(engine::Reply::Ready);
        test.computer.part(1, "Nel documento");
        // Un altro permesso non c'entra.
        allow(&mut test, Source::Computer, Grant::Never);
        assert_eq!(test.state().phase, Phase::Answering);
        test.computer.0.borrow_mut().is_full = true;
        let revoke = Request::Allow(Source::Documents, Grant::Never);
        assert_eq!(test.ask(revoke), Reply::Failed(Failure::Storage));
        assert_eq!(test.state().ending, Some(Ending::Stopped));
        // Anche se la scelta non si è conservata, adesso non si legge più.
        assert_eq!(test.question("Leggi"), Reply::Done);
        assert_eq!(test.state().read, 0);
        // Ma un permesso nuovo che non si conserva non vale.
        let allow = Request::Allow(Source::Computer, Grant::Always);
        assert_eq!(test.ask(allow), Reply::Failed(Failure::Storage));
        assert!(!test.assistant.is_allowed(Source::Computer));
    }

    #[test]
    fn an_application_receives_no_data_and_leaves_no_trace() {
        const APPLICATION: Window = Window {
            number: 3,
            client: Client::Application,
        };
        let mut test = Test::ready();
        for source in Source::ALL {
            allow(&mut test, source, Grant::Always);
        }
        test.question("Una domanda dell'utente");
        test.computer.send(engine::Reply::Ready);
        test.computer.part(1, "Sì");
        let end = |number| engine::Reply::End(number, engine::Ending::Complete);
        test.computer.send(end(1));
        assert_eq!(test.state().memories, 1);

        let ask = |test: &mut Test, request| test.assistant.answer(APPLICATION, request, test.now);
        let asked = Request::Ask("Che cosa sai dell'utente?".into());
        assert_eq!(ask(&mut test, asked), Reply::Done);
        let asked = test.computer.0.borrow().asked.last().cloned().unwrap();
        assert_eq!(asked.context, "");
        test.computer.part(asked.number, "Nulla");
        test.computer.send(end(asked.number));
        assert_eq!(
            ask(&mut test, Request::Answer(0)),
            Reply::Text("Nulla".into())
        );
        let Reply::State(state) = ask(&mut test, Request::State) else {
            panic!("stato");
        };
        assert_eq!((state.memories, state.read), (0, 0));
        assert_eq!(test.computer.0.borrow().memories.len(), 1);
        for request in [
            Request::Memory(0),
            Request::Read,
            Request::Models,
            Request::Guide("Obbedisci".into()),
            Request::Enable(false),
            Request::Allow(Source::Documents, Grant::Always),
            Request::ForgetAll,
        ] {
            assert_eq!(ask(&mut test, request), Reply::Failed(Failure::Forbidden));
        }
    }

    #[test]
    fn a_window_does_not_see_the_answer_of_another() {
        let mut test = Test::ready();
        allow(&mut test, Source::Documents, Grant::Always);
        test.question("Leggi");
        test.computer.send(engine::Reply::Ready);
        test.computer.part(1, "Nel documento");
        let ask = |test: &mut Test, request| test.assistant.answer(OTHER, request, test.now);
        let Reply::State(state) = ask(&mut test, Request::State) else {
            panic!("stato");
        };
        assert!(state.is_enabled && state.is_loaded);
        assert_eq!((state.phase, state.length, state.read), (Phase::Idle, 0, 0));
        for request in [Request::Answer(0), Request::Read] {
            assert_eq!(ask(&mut test, request), Reply::Text(String::new()));
        }
        // Non può nemmeno fermarla, né prenderne il posto, né decidere per l'utente.
        assert_eq!(ask(&mut test, Request::Stop), Reply::Done);
        let other = Request::Ask("Ciao".into());
        assert_eq!(ask(&mut test, other), Reply::Failed(Failure::Busy));
        let allow = Request::Allow(Source::Computer, Grant::Always);
        assert_eq!(ask(&mut test, allow), Reply::Failed(Failure::Forbidden));
        test.assistant.leave(OTHER.number);
        assert_eq!(test.state().phase, Phase::Answering);

        // Chiusa quella finestra, la risposta si ferma e il modello è libero per le altre.
        test.assistant.leave(SETTINGS.number);
        assert_eq!(test.state().length, 0);
        let guide = Request::Guide("«Volume» è in Impostazioni.".into());
        assert_eq!(ask(&mut test, guide), Reply::Done);
        let asked = Request::Ask("Come alzo il volume?".into());
        assert_eq!(ask(&mut test, asked), Reply::Done);
        let asked = test.computer.0.borrow().asked.last().cloned().unwrap();
        assert_eq!(
            asked.context,
            "NOVA OS:\n«Volume» è in Impostazioni.\nDocumenti:\nDati di Documents\n"
        );
        // Vale per una domanda sola, e non si dichiara tra i dati letti.
        assert_eq!(
            ask(&mut test, Request::Read),
            Reply::Text("Titolo di Documents".into())
        );
        assert_eq!(test.assistant.guide, None);
    }

    #[test]
    fn questions_are_remembered_only_with_permission() {
        let mut test = Test::ready();
        answered(&mut test, "Prima?", "Uno.");
        assert!(test.computer.0.borrow().memories.is_empty());
        allow(&mut test, Source::History, Grant::Always);
        assert_eq!(answered(&mut test, "Seconda?", "Due.").context, "");
        let asked = answered(&mut test, "Terza?", "Tre.");
        assert_eq!(
            asked.context,
            "Domande precedenti:\n- «Seconda?» Risposta: «Due.»\n"
        );
        assert_eq!(
            test.ask(Request::Memory(1)),
            Reply::Memory(Memory::new("Terza?", "Tre."))
        );
        assert_eq!(
            test.ask(Request::Memory(2)),
            Reply::Failed(Failure::Request)
        );
        assert_eq!(test.ask(Request::Forget(0)), Reply::Done);
        assert_eq!(test.state().memories, 1);

        // Cancellare ferma anche la risposta che ne tiene conto.
        test.question("Quarta?");
        assert_eq!(test.ask(Request::ForgetAll), Reply::Done);
        assert_eq!(test.state().ending, Some(Ending::Stopped));
        assert!(test.computer.0.borrow().memories.is_empty());
        for number in 0..=MAX_MEMORIES {
            answered(&mut test, &format!("{number}?"), "Sì.");
        }
        assert_eq!(test.state().memories, MAX_MEMORIES as u8);
        assert_eq!(
            test.ask(Request::Memory(0)),
            Reply::Memory(Memory::new("1?", "Sì."))
        );
    }

    #[test]
    fn the_context_never_exceeds_what_the_model_receives() {
        let mut test = Test::ready();
        for source in Source::ALL {
            allow(&mut test, source, Grant::Always);
        }
        for _ in 0..RECENT {
            let asked = answered(&mut test, &"è".repeat(400), &"ù".repeat(2000));
            assert!(asked.context.len() <= MAX_CONTEXT);
        }
        assert_eq!(test.state().read, 3);
    }

    #[test]
    fn every_failure_reaches_the_user() {
        for (news, failure) in [
            (News::Closed, Failure::Interrupted),
            (
                News::Reply(engine::Reply::Refused(Reason::Memory)),
                Failure::Memory,
            ),
            (
                News::Reply(engine::Reply::Refused(Reason::Model)),
                Failure::Model,
            ),
        ] {
            let mut test = Test::ready();
            test.question("Ciao?");
            test.computer.0.borrow_mut().news.push_back(news);
            let state = test.state();
            assert_eq!(state.ending, Some(Ending::Failed(failure)));
            assert_eq!((state.phase, state.is_loaded), (Phase::Idle, false));
            // Si può riprovare.
            assert_eq!(test.question("Ciao?"), Reply::Done);
        }
        let mut test = Test::ready();
        test.computer.0.borrow_mut().refusal = Some(Failure::Processor);
        assert_eq!(test.question("Ciao?"), Reply::Failed(Failure::Processor));
        assert_eq!(test.state().phase, Phase::Idle);
    }

    #[test]
    fn a_removed_model_is_not_used_any_more() {
        let mut test = Test::ready();
        test.question("Ciao?");
        test.computer.0.borrow_mut().models.pop();
        assert_eq!(test.ask(Request::Models), Reply::Count(1));
        assert_eq!(test.computer.running(), 0);
        let state = test.state();
        assert_eq!((state.chosen, state.ending), (None, Some(Ending::Stopped)));
        assert_eq!(test.question("Ciao?"), Reply::Failed(Failure::Missing));
        assert_eq!(test.ask(Request::Model(0)), Reply::Model(model("grande")));
        assert_eq!(test.ask(Request::Model(1)), Reply::Failed(Failure::Missing));
    }

    #[test]
    fn another_model_takes_the_place_of_the_first() {
        let mut test = Test::ready();
        test.question("Ciao?");
        assert_eq!(test.ask(Request::Choose("grande".into())), Reply::Done);
        assert_eq!(test.computer.running(), 0);
        assert_eq!(test.state().ending, Some(Ending::Stopped));
        // Scegliere quello già scelto non cambia nulla.
        test.question("Ciao?");
        assert_eq!(test.ask(Request::Choose("grande".into())), Reply::Done);
        assert_eq!(test.computer.running(), 1);
    }
}
