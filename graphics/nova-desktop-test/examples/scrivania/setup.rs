//! Il vero assistente di installazione, con i dischi della prova: uno troppo piccolo e uno che contiene altro.
//!
//! Dimensioni e partizioni sono quelle di `tools/nova-dev`, `installation.rs`: vanno cambiate insieme.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use nova_display_protocol::control::{Program, Rights};
use nova_display_protocol::{Button, EventKind, Modifiers, Panel, Place, Request, Size};
use nova_install_plan::{Mode, Plan, Sizes, inspect};
use nova_partition::{Guid, LINUX_DATA, Partition, SECTOR};
use nova_setup::{BORDER, Computer, Drive, End, News, Setup};
use nova_ui::theme::base;
use nova_ui::{Application as _, View};
use nova_window_manager::{ClientId, WindowKey};

use crate::comune::{self, Desk, Outcome, SCREEN};
use crate::session::{self, Picture};

const NOW: Duration = Duration::ZERO;
const MIB: u64 = (1 << 20) / SECTOR as u64;
const SMALL: u64 = 512 * MIB;
const LARGE: u64 = 20 * 1024 * MIB;
/// Il sistema che si trova già sul disco grande.
const OTHER: Partition = Partition {
    kind: LINUX_DATA,
    id: Guid::new(0xe1),
    first: MIB,
    sectors: 8 * MIB,
};
/// Byte del volume di avvio e di quello dei programmi.
const SYSTEM: [u64; 2] = [64 << 20, 64 << 20];

#[derive(Default)]
struct World {
    news: VecDeque<News>,
    end: Option<End>,
}

struct Fake(Rc<RefCell<World>>);

impl Computer for Fake {
    fn look(&mut self) {}

    fn take_news(&mut self) -> Option<News> {
        self.0.borrow_mut().news.pop_front()
    }

    fn install(&mut self, number: usize, _plan: &Plan) {
        assert_eq!(number, 1, "disco sbagliato");
    }

    fn end(&mut self, end: End) {
        self.0.borrow_mut().end = Some(end);
    }
}

fn drive(number: usize, sectors: u64, partitions: &[Partition]) -> Outcome<Drive> {
    let mut disk = std::collections::BTreeMap::new();
    if !partitions.is_empty() {
        nova_partition::create(sectors, Guid::new(0xe0), partitions, |sector, data| {
            disk.insert(sector, *data);
            Ok::<_, ()>(())
        })
        .map_err(|error| format!("{error:?}"))?;
    }
    let found = inspect(sectors, |sector, target: &mut [u8; SECTOR]| {
        *target = disk.get(&sector).copied().unwrap_or([0; SECTOR]);
        Ok::<_, ()>(())
    });
    let found = found.map_err(|()| "disco finto")?;
    let [boot, system] = SYSTEM;
    let mut next = 0x100;
    let mut plan = |mode| {
        Plan::new(
            found.clone(),
            mode,
            &Sizes::for_system(boot, system),
            || {
                next += 1;
                Guid::new(next)
            },
        )
    };
    Ok(Drive {
        number,
        bytes: sectors * SECTOR as u64,
        has_nova: false,
        whole: plan(Mode::WholeDisk),
        beside: plan(Mode::FreeSpace),
    })
}

struct Room {
    desk: Desk,
    client: ClientId,
    picture: Picture,
    setup: Setup,
    world: Rc<RefCell<World>>,
    size: Size,
    output: PathBuf,
    actions: String,
}

fn natural_size(view: &View, setup: &Setup) -> Outcome<Size> {
    let (width, height) = view.natural_size(setup);
    let side = |length: f32| length.ceil() as u32 + 2 * u32::from(BORDER);
    Ok(Size::new(side(width), side(height)).ok_or("dimensioni")?)
}

impl Room {
    fn new(output: &Path) -> Outcome<Self> {
        let mut desk = Desk::without_wallpaper()?;
        desk.windows.lock();
        let program = Program {
            rights: Rights {
                is_guard: true,
                ..Rights::default()
            },
            ..Program::new("Installazione")
        };
        let client = desk.windows.connect(program).ok_or("troppi programmi")?;
        let world = Rc::new(RefCell::new(World::default()));
        let setup = Setup::new(Box::new(Fake(Rc::clone(&world))));
        let view = View::clear(true)?;
        let size = natural_size(&view, &setup)?;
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
            desk,
            client,
            picture: Picture::new(comune::WINDOW, view),
            setup,
            world,
            size,
            output: output.into(),
            actions: String::new(),
        })
    }

    fn line(&mut self, line: &str) {
        self.actions.push_str(line);
        self.actions.push('\n');
    }

    /// Avanza come `nova_ui::run_centered`.
    fn settle(&mut self) -> Outcome {
        for _ in 0..8 {
            let mut configuration = None;
            for event in self.desk.events(self.client) {
                if let EventKind::Configured(new) = event {
                    configuration = Some(new);
                }
                if let EventKind::KeyboardSet(layout) = event {
                    self.setup.keyboard_changed(layout);
                }
                self.picture.view.handle(&mut self.setup, event);
            }
            if self.setup.take_keyboard_request() {
                self.desk.request(self.client, &Request::NextKeyboard)?;
            }
            self.setup.work();
            let size = natural_size(&self.picture.view, &self.setup)?;
            if size != self.size {
                self.size = size;
                let request = Request::Resize(self.picture.window, size);
                self.desk.request(self.client, &request)?;
            }
            if configuration.is_some() || self.picture.is_shown() {
                self.picture
                    .draw(&mut self.desk, self.client, configuration, &self.setup)?;
            }
            self.desk.advance();
        }
        Ok(())
    }

    /// Il computer comunica qualcosa, e lo scrive nel registro.
    fn tell(&mut self, news: News, message: &str) -> Outcome {
        self.world.borrow_mut().news.push_back(news);
        self.line(&format!("attendi {message}"));
        self.settle()
    }

    fn click(&mut self, label: &str) -> Outcome {
        let nodes = self.picture.view.semantics(&self.setup);
        let node = nodes
            .iter()
            .find(|node| node.name == label && node.id.is_some() && !node.disabled)
            .ok_or_else(|| format!("{label} assente"))?;
        let center = node.bounds.center();
        let key = WindowKey {
            client: self.client,
            window: self.picture.window,
        };
        let window = self.desk.windows.window(key).ok_or("assistente assente")?;
        let place = window.content_bounds();
        let (x, y) = (center.x as i32 + place.x, center.y as i32 + place.y);
        self.point_at(x, y)?;
        for is_pressed in [true, false] {
            self.line(if is_pressed { "premi" } else { "rilascia" });
            self.desk
                .windows
                .pointer_button(Button::Primary, is_pressed, NOW);
            self.settle()?;
        }
        Ok(())
    }

    fn point_at(&mut self, x: i32, y: i32) -> Outcome {
        self.line(&format!("punta {x} {y}"));
        self.desk.windows.pointer_moved(session::point(x, y), NOW);
        self.settle()
    }

    fn key(&mut self, code: u16, name: &str) -> Outcome {
        self.line(&format!("tasti {name}"));
        for is_pressed in [true, false] {
            self.desk
                .windows
                .key(code, is_pressed, false, Modifiers::default(), NOW);
        }
        self.settle()
    }

    /// Il servizio grafico si interrompe e riparte, senza che l'assistente perda il punto a cui era arrivato.
    fn interrupt_graphics(&mut self) -> Outcome {
        let (x, y) = (SCREEN.0 as i32 - 1, 0);
        self.point_at(x, y)?;
        let last = self.actions.trim_end().rfind('\n');
        self.actions.truncate(last.map_or(0, |end| end + 1));
        self.line(&format!("guasto {x} {y}"));
        Ok(())
    }

    fn look(&mut self, name: &str) -> Outcome {
        self.settle()?;
        self.desk.save(&self.output.join(format!("{name}.bgrx")))?;
        self.line(&format!("guarda-senza-barra {name}"));
        Ok(())
    }
}

/// Installa su un disco che contiene altro, dopo averci ripensato una volta.
pub(crate) fn install(output: &Path) -> Outcome<String> {
    let mut room = Room::new(output)?;
    let drives = vec![drive(0, SMALL, &[])?, drive(1, LARGE, &[OTHER])?];
    room.tell(News::Drives(drives), "Dischi esaminati: 2")?;
    room.look("benvenuto")?;
    // La tastiera basta: il primo pulsante ha già il focus.
    room.key(0x28, "ret")?;
    room.look("accanto")?;
    room.click("Continua")?;
    room.look("si-conserva")?;
    room.click("Indietro")?;
    room.look("di-nuovo")?;
    room.click("Su tutto il disco, cancellando ciò che contiene")?;
    room.look("tutto-il-disco")?;
    room.click("Continua")?;
    room.look("si-cancella")?;
    room.interrupt_graphics()?;
    room.look("dopo-il-guasto")?;
    room.click("Ho capito: ciò che è elencato andrà perso")?;
    room.look("conferma")?;
    room.click("Cancella e installa")?;
    room.line("con-calma");
    room.tell(News::Installed([1, 0, 0]), "NOVA OS installato: 1.0.0")?;
    room.look("installato")?;
    room.click("Riavvia")?;
    if room.world.borrow().end != Some(End::Restart) {
        return Err("il computer non si riavvia".into());
    }
    Ok(room.actions)
}
