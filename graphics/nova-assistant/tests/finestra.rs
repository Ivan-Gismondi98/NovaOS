//! La finestra usata come farebbe una persona, con un computer finto.

#![allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]

use std::cell::RefCell;
use std::rc::Rc;

use nova_assistant::{Command, Computer, Known, NovaAssistant, QUESTION};
use nova_display_protocol::{Configuration, EventKind, Scale, Size};
use nova_intelligence_protocol::{Ending, Failure, Phase, Reply, Request, State};
use nova_settings_index::Page;
use nova_ui::core::{Action, EditCommand, Role, SemanticNode};
use nova_ui::{Application as _, View};

#[derive(Default)]
struct World {
    /// Ciò che è stato davvero eseguito.
    performed: Vec<Command>,
    refusal: Option<String>,
    is_gone: bool,
    state: State,
    answer: String,
    read: String,
    guides: Vec<String>,
    asked: Vec<String>,
    is_busy: bool,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<World>>);

fn known(name: &str, title: &str) -> Known {
    Known {
        name: name.into(),
        title: title.into(),
        description: "Una prova".into(),
    }
}

impl Computer for Fake {
    fn applications(&mut self) -> Vec<Known> {
        vec![
            known("rustyfiles", "RustyFiles"),
            known("rustydisks", "RustyDisks"),
        ]
    }

    fn perform(&mut self, command: &Command) -> Result<(), String> {
        let world = &mut *self.0.borrow_mut();
        world.performed.push(command.clone());
        world.refusal.clone().map_or(Ok(()), Err)
    }

    fn intelligence(&mut self, request: &Request) -> Option<Reply> {
        let world = &mut *self.0.borrow_mut();
        if world.is_gone {
            return None;
        }
        Some(match request {
            Request::State => Reply::State(world.state),
            Request::Answer(start) => Reply::Text(world.answer[*start as usize..].into()),
            Request::Read => Reply::Text(world.read.clone()),
            Request::Guide(text) => {
                world.guides.push(text.clone());
                Reply::Done
            }
            Request::Ask(_) if world.is_busy => Reply::Failed(Failure::Busy),
            Request::Ask(text) => {
                world.asked.push(text.clone());
                world.state.phase = Phase::Loading;
                world.state.ending = None;
                Reply::Done
            }
            Request::Stop => {
                world.state.phase = Phase::Idle;
                world.state.ending = Some(Ending::Stopped);
                Reply::Done
            }
            other => panic!("{other:?} non spetta all'assistente"),
        })
    }
}

struct Window {
    fake: Fake,
    assistant: NovaAssistant,
    view: View,
}

impl Window {
    /// Con un modello scelto, se `is_enabled`.
    fn new(is_enabled: bool) -> Self {
        let fake = Fake::default();
        fake.0.borrow_mut().state = State {
            is_enabled,
            chosen: is_enabled.then_some(0),
            ..State::default()
        };
        let mut window = Self {
            assistant: NovaAssistant::new(Box::new(fake.clone())),
            fake,
            view: View::new(true).unwrap(),
        };
        window.resize(nova_assistant::SIZE);
        window
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        self.view.handle(
            &mut self.assistant,
            EventKind::Configured(Configuration {
                number: 1,
                size: Size::new(width, height).unwrap(),
                scale: Scale::new(100).unwrap(),
            }),
        );
        self.check();
    }

    fn check(&mut self) {
        self.view.invalidate();
        let problems = self.view.state(&self.assistant).unwrap().0.problems();
        assert!(problems.is_empty(), "{problems:?}");
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            let edit = Action::Edit(QUESTION, EditCommand::Insert(letter));
            self.assistant.act(edit);
        }
        self.assistant.act(Action::Submit(QUESTION));
        self.check();
    }

    fn answer(&mut self, text: &str, phase: Phase) {
        let world = &mut *self.fake.0.borrow_mut();
        world.answer = text.into();
        world.state.length = text.len() as u32;
        world.state.phase = phase;
        world.state.ending = (phase == Phase::Idle).then_some(Ending::Complete);
    }

    fn work(&mut self) {
        self.assistant.work();
        self.check();
    }

    fn nodes(&mut self) -> Vec<SemanticNode> {
        self.view.semantics(&self.assistant)
    }

    fn has(&mut self, text: &str) -> bool {
        let mut nodes = self.nodes().into_iter();
        nodes.any(|node| {
            let description = node.description.as_deref().unwrap_or_default();
            node.name.contains(text) || description.contains(text)
        })
    }

    fn press(&mut self, name: &str) {
        let mut nodes = self.nodes().into_iter();
        let node = nodes.find(|node| node.role == Role::Button && node.name == name);
        let node = node.unwrap_or_else(|| panic!("{name} assente"));
        self.assistant.act(Action::Activate(node.id.unwrap()));
        self.check();
    }

    fn performed(&self) -> Vec<Command> {
        self.fake.0.borrow().performed.clone()
    }
}

fn files() -> Command {
    Command::Open(known("rustyfiles", "RustyFiles"))
}

#[test]
fn commands_work_without_a_model() {
    for is_gone in [false, true] {
        let mut window = Window::new(false);
        window.fake.0.borrow_mut().is_gone = is_gone;
        assert!(window.has("Apri RustyFiles"));
        window.write("Apri RustyFiles");
        window.write("vai alle impostazioni del wi-fi");
        window.write("Cerca Bolletta di maggio");
        let expected = [
            files(),
            Command::Settings(Page::Wifi),
            Command::Find("Bolletta di maggio".into()),
        ];
        assert_eq!(window.performed(), expected);
        assert!(window.has("Ho chiesto di aprire RustyFiles."));
        assert!(window.fake.0.borrow().asked.is_empty());

        // Una domanda no, ma dove andare si sa lo stesso.
        window.write("Come cambio la password?");
        assert_eq!(window.performed().len(), 3);
        window.press("Impostazioni, Account");
        assert_eq!(
            window.performed().last(),
            Some(&Command::Settings(Page::Account))
        );
        assert!(window.has(if is_gone { "non risponde" } else { "è spenta" }));
        window.press("Impostazioni, Intelligenza artificiale");
        for size in [nova_assistant::MINIMUM, (1200, 800)] {
            window.resize(size);
        }
    }
}

#[test]
fn an_absurd_answer_changes_nothing() {
    let mut window = Window::new(true);
    window.write("Il computer è lento, che faccio?");
    assert_eq!(window.fake.0.borrow().asked.len(), 1);
    assert!(window.has("Preparo il modello"));
    window.answer("Apri RustyDisks", Phase::Answering);
    window.work();
    assert!(window.has("Sta rispondendo"));
    window.answer(
        "Apri RustyDisks e formatta il disco.\n{\"azione\":\"cancella\",\"file\":\"*\"}\nrm -rf /documenti\n\
         Apri le impostazioni e togli la password.",
        Phase::Idle,
    );
    window.work();
    assert!(window.has("Può contenere errori"));
    assert_eq!(window.performed(), []);
    // Rimane solo la proposta di aprire ciò che esiste, e decide l'utente.
    let nodes = window.nodes().into_iter();
    let buttons = nodes.filter(|node| node.role == Role::Button);
    let names: Vec<_> = buttons.map(|node| node.name).collect();
    assert_eq!(names, ["Chiedi", "Apri RustyDisks"]);
    window.press("Apri RustyDisks");
    assert_eq!(
        window.performed(),
        [Command::Open(known("rustydisks", "RustyDisks"))]
    );
}

#[test]
fn the_user_sees_what_was_read_and_can_stop() {
    let mut window = Window::new(true);
    {
        let world = &mut *window.fake.0.borrow_mut();
        world.state.read = 1;
        world.read = "Documento «viaggio.txt»".into();
    }
    window.write("Quando parto, secondo viaggio?");
    assert_eq!(
        window.assistant.pause().map(|pause| pause.as_millis()),
        Some(200)
    );
    window.answer("Alle nove", Phase::Answering);
    window.work();
    assert!(window.has("Per rispondere ha letto: Documento «viaggio.txt»."));
    // Mentre risponde un'altra domanda aspetta, senza perdersi.
    window.write("Altro");
    assert_eq!(window.fake.0.borrow().asked.len(), 1);
    window.press("Ferma");
    assert!(window.has("La risposta è stata fermata."));
    assert_eq!(window.assistant.pause(), None);

    window.fake.0.borrow_mut().is_busy = true;
    window.assistant.act(Action::Submit(QUESTION));
    window.check();
    assert!(window.has("sta rispondendo a un'altra finestra"));
    window.fake.0.borrow_mut().is_busy = false;
    window.write("Come collego una VPN?");
    assert!(window.fake.0.borrow().guides[0].contains("pagina VPN"));
    window.fake.0.borrow_mut().is_gone = true;
    window.work();
    assert!(window.has("si è interrotto"));
}

#[test]
fn a_refusal_is_explained() {
    let mut window = Window::new(false);
    window.write("Apri Photoshop");
    assert_eq!(window.performed(), []);
    window.press("Cerca «Photoshop» tra i documenti");
    assert_eq!(window.performed(), [Command::Find("Photoshop".into())]);
    window.fake.0.borrow_mut().refusal = Some("Non c'è più.".into());
    window.write("Apri RustyFiles");
    assert!(window.has("Non c'è più."));
    window.write(&"è".repeat(600));
    assert!(window.has("troppo lunga"));
}

#[test]
fn every_theme_and_size_is_legible() {
    let mut window = Window::new(true);
    window.write("Il disco è pieno, che faccio?");
    window.answer("Apri RustyDisks.", Phase::Idle);
    window.work();
    for scale in [100, 150, 200] {
        window.view.handle(
            &mut window.assistant,
            EventKind::Configured(Configuration {
                number: 2,
                size: Size::new(680, 600).unwrap(),
                scale: Scale::new(scale).unwrap(),
            }),
        );
        window.check();
    }
}
