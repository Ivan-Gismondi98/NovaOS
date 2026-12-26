//! Collega un'applicazione al servizio grafico.

use nova_display_client::{
    Area, Cursor, Display, EVENTS_LENGTH, Error, EventKind, Image, Size, Window, WindowId,
};
use nova_display_protocol::Request;
use nova_renderer::Retained;
use nova_rt::ipc::Channel;

use crate::{Application, View};

const WINDOW: WindowId = WindowId(1);

#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    pub title: &'a str,
    /// Dimensioni del contenuto, in punti.
    pub size: Size,
    pub minimum: Size,
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
}

/// Zone dell'immagine non ancora consegnate.
#[derive(Default)]
struct Pending {
    /// Per ognuna delle due immagini della finestra, ciò che è cambiato da quando è stata scritta.
    stale: [Vec<Area>; 2],
    /// Ciò che è cambiato dall'ultima immagine mostrata.
    fresh: Vec<Area>,
}

impl Pending {
    fn add(&mut self, area: Area) {
        for areas in [&mut self.fresh].into_iter().chain(&mut self.stale) {
            areas.push(area);
        }
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Mostra l'applicazione finché l'utente non chiude la finestra. Se il servizio grafico si interrompe la finestra
/// torna con il suo contenuto.
///
/// `connect` ottiene un canale verso il servizio grafico: di solito è [`nova_display_client::Door::open`].
/// `shown` viene chiamata ogni volta che un'immagine arriva sullo schermo.
pub fn run(
    connect: &mut dyn FnMut() -> Result<Channel, Error>,
    options: &Options<'_>,
    app: &mut dyn Application,
    shown: &mut dyn FnMut(&dyn Application),
) -> Result<(), Box<dyn std::error::Error>> {
    let mut view = View::new(app.preferences(), options.portable)?;
    let failed = |error: Error| format!("servizio grafico: {error:?}");
    let mut display = Display(connect().map_err(failed)?);
    let mut window = Window::open(
        &display,
        WINDOW,
        options.size,
        options.minimum,
        options.title,
    )
    .map_err(failed)?;
    loop {
        match show(&display, &mut window, &mut view, app, shown) {
            Ok(()) => {
                window.close(&display).map_err(failed)?;
                return Ok(());
            }
            Err(Stop::Failed(error)) => return Err(error.into()),
            Err(Stop::Disconnected) => {
                display = Display(connect().map_err(failed)?);
                window.reopen(&display).map_err(failed)?;
            }
        }
    }
}

enum Stop {
    /// Il servizio grafico si è interrotto: un altro lo sostituisce.
    Disconnected,
    Failed(String),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        match error {
            Error::Closed | Error::TimedOut => Self::Disconnected,
            _ => Self::Failed(format!("servizio grafico: {error:?}")),
        }
    }
}

fn show(
    display: &Display,
    window: &mut Window,
    view: &mut View,
    app: &mut dyn Application,
    shown: &mut dyn FnMut(&dyn Application),
) -> Result<(), Stop> {
    let mut pending = Pending::default();
    let mut cursor = Cursor::default();
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        let events: Vec<_> = display.receive(&mut buffer, None)?.collect();
        for event in events {
            window.handle(display, event.kind)?;
            match event.kind {
                EventKind::Configured(_) => {
                    pending.clear();
                    view.handle(app, event.kind);
                }
                EventKind::Refused(_) => {
                    return Err(Stop::Failed("troppe finestre aperte".into()));
                }
                EventKind::CloseRequested => {
                    if app.close() {
                        return Ok(());
                    }
                    view.invalidate();
                }
                EventKind::Shown(_) => shown(app),
                kind => view.handle(app, kind),
            }
        }
        // Se il servizio sta ancora usando le due immagini si disegna più tardi, una volta sola.
        let Some(image) = window.drawable() else {
            continue;
        };
        for area in view.draw(app).map_err(Stop::Failed)? {
            if let Some(size) = Size::new(area.width, area.height) {
                pending.add(Area {
                    x: area.x,
                    y: area.y,
                    size,
                });
            }
        }
        if let Some(picture) = view.image()
            && !pending.fresh.is_empty()
        {
            write(window, image, picture, &mut pending.stale[image as usize]);
            window.present(display, image, &pending.fresh)?;
            pending.fresh.clear();
        }
        let wanted = view.cursor(app);
        if wanted != cursor {
            cursor = wanted;
            display.send(&Request::SetCursor(window.id(), cursor), None)?;
        }
    }
}

fn write(window: &Window, image: Image, picture: &Retained, areas: &mut Vec<Area>) {
    for area in areas.drain(..) {
        for y in area.y..area.y + area.size.height() {
            let row = picture.row(area.x, y, area.size.width());
            window.write(image, area.x, y, row);
        }
    }
}
