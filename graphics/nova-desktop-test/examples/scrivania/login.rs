//! La vera schermata di accesso, con un servizio delle identità finto.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{EventKind, Panel, Place, Request, Size};
use nova_login::{Accounts, BORDER, End, Login, Purpose, Refusal};
use nova_ui::core::Role;
use nova_ui::theme::base;
use nova_ui::{Application, View};
use nova_window_manager::{ClientId, WindowKey};

use crate::comune::{self, Desk, Outcome};
use crate::session::Picture;

const OUTSIDE: &str = "la schermata di accesso";

/// Ciò che chi avvia il sistema sa dopo aver letto la risposta della schermata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
    /// Entra, o sblocca lo schermo, l'utente che ha dato la password.
    Entered,
    ShutDown,
}

#[derive(Default)]
struct World {
    /// Nome e password. Cambia, come nel vero sistema, quando il primo utente viene creato.
    user: Option<(String, String)>,
    answer: Option<Result<(), Refusal>>,
    exit: Option<Exit>,
}

struct Fake(Rc<RefCell<World>>);

impl Accounts for Fake {
    fn ask(&mut self, request: nova_login::Request<'_>) {
        use nova_login::Request;

        let mut world = self.0.borrow_mut();
        let refusal = match request {
            Request::OpenData { .. } | Request::ChangePhrase { .. } => Refusal::Phrase,
            _ => Refusal::Wrong,
        };
        let is_right = match request {
            Request::SetUp { name, password } => {
                world.user = Some((name.into(), password.into()));
                true
            }
            Request::LogIn { name, password } => {
                let user = world.user.as_ref();
                user.is_some_and(|user| (&*user.0, &*user.1) == (name, password))
            }
            Request::Guest => true,
            Request::OpenData { phrase } => {
                let user = world.user.as_ref();
                user.is_some_and(|user| user.1 == phrase)
            }
            Request::ChangePhrase { current, new } => {
                let user = world.user.as_mut().filter(|user| user.1 == current);
                user.map(|user| user.1 = new.into()).is_some()
            }
        };
        world.answer = Some(if is_right { Ok(()) } else { Err(refusal) });
    }

    fn answer(&mut self) -> Option<Result<(), Refusal>> {
        let mut world = self.0.borrow_mut();
        let answer = world.answer.take();
        if answer == Some(Ok(())) {
            world.exit = Some(Exit::Entered);
        }
        answer
    }

    fn end(&mut self, end: End) {
        assert_eq!(end, End::ShutDown, "la prova non riavvia da qui");
        self.0.borrow_mut().exit = Some(Exit::ShutDown);
    }
}

pub(crate) struct Guard {
    client: ClientId,
    picture: Picture,
    login: Login,
    world: Rc<RefCell<World>>,
    /// Ultima misura chiesta.
    size: Size,
}

fn natural_size(view: &View, login: &Login) -> Outcome<Size> {
    let (width, height) = view.natural_size(login);
    let side = |length: f32| length.ceil() as u32 + 2 * u32::from(BORDER);
    Ok(Size::new(side(width), side(height)).ok_or("dimensioni")?)
}

impl Guard {
    /// `user` è chi può entrare: manca se il computer non ha ancora utenti.
    pub(crate) fn start(
        desk: &mut Desk,
        purpose: Purpose,
        user: Option<(&str, &str)>,
    ) -> Outcome<Self> {
        let program = Program {
            rights: Rights {
                is_guard: true,
                ..Rights::default()
            },
            ..Program::new("Accesso")
        };
        let client = desk.windows.connect(program).ok_or("troppi programmi")?;
        let world = Rc::new(RefCell::new(World {
            user: user.map(|(name, password)| (name.into(), password.into())),
            ..World::default()
        }));
        let login = Login::new(Box::new(Fake(Rc::clone(&world))), purpose);
        let view = View::clear(true)?;
        let size = natural_size(&view, &login)?;
        let panel = Panel {
            place: Place::Center,
            border: BORDER,
            gap: 0,
            radius: base::RADIUS_XL as u16,
        };
        let request = Request::OpenPanel {
            window: comune::WINDOW,
            panel,
            size,
        };
        desk.request(client, &request)?;
        Ok(Self {
            client,
            picture: Picture::new(comune::WINDOW, view),
            login,
            world,
            size,
        })
    }

    /// Avanza come `nova_ui::run_centered`. Quando finisce dice come.
    pub(crate) fn run(&mut self, desk: &mut Desk) -> Outcome<Option<Exit>> {
        let mut configuration = None;
        for event in desk.events(self.client) {
            if let EventKind::Configured(new) = event {
                configuration = Some(new);
            }
            if let EventKind::KeyboardSet { layout, .. } = event {
                self.login.keyboard_changed(layout);
                self.picture.view.invalidate();
            }
            self.picture.view.handle(&mut self.login, event);
        }
        if self.login.take_keyboard_request() {
            desk.request(self.client, &Request::NextKeyboard)?;
        }
        if self
            .login
            .pause()
            .is_some_and(|pause| pause < Duration::from_secs(1))
        {
            self.login.work();
        }
        if let Some(exit) = self.world.borrow().exit {
            return Ok(Some(exit));
        }
        let size = natural_size(&self.picture.view, &self.login)?;
        if size != self.size {
            self.size = size;
            desk.request(self.client, &Request::Resize(self.picture.window, size))?;
        }
        if configuration.is_some() || self.picture.is_shown() {
            self.picture
                .draw(desk, self.client, configuration, &self.login)?;
        }
        Ok(None)
    }

    pub(crate) fn close(self, desk: &mut Desk) {
        desk.close(self.client);
    }

    /// Centro di un componente, sullo schermo.
    pub(crate) fn find(&mut self, desk: &Desk, label: &str) -> Outcome<(i32, i32)> {
        let nodes = self.picture.view.semantics(&self.login);
        let is_wanted =
            |node: &&nova_ui::core::SemanticNode| node.role == Role::Button && node.name == label;
        let node = nodes.iter().find(is_wanted);
        let center = node
            .ok_or_else(|| format!("{label} assente"))?
            .bounds
            .center();
        let key = WindowKey {
            client: self.client,
            window: self.picture.window,
        };
        let place = desk.windows.window(key).ok_or(OUTSIDE)?.content_bounds();
        Ok((center.x as i32 + place.x, center.y as i32 + place.y))
    }
}
