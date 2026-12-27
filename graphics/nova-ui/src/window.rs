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
}

/// Finestra, o superficie della scrivania, con ciò che mostra. Serve a chi ne ha più di una; per le altre
/// applicazioni basta [`run`].
pub struct Surface {
    window: Window,
    view: View,
    pending: Pending,
    cursor: Cursor,
    title: Option<String>,
}

impl Surface {
    #[must_use]
    pub fn new(window: Window, view: View) -> Self {
        Self {
            window,
            view,
            pending: Pending::default(),
            cursor: Cursor::default(),
            title: None,
        }
    }

    #[must_use]
    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn view(&mut self) -> &mut View {
        &mut self.view
    }

    pub fn window(&mut self) -> &mut Window {
        &mut self.window
    }

    /// Il servizio grafico si è interrotto e un altro lo sostituisce.
    pub fn reopen(&mut self, display: &Display) -> Result<(), Error> {
        self.pending = Pending::default();
        self.cursor = Cursor::default();
        self.window.reopen(display)
    }

    pub fn close(self, display: &Display) -> Result<(), Error> {
        self.window.close(display)
    }

    /// Passa un evento di questa finestra all'applicazione.
    pub fn handle(
        &mut self,
        display: &Display,
        app: &mut dyn Application,
        event: EventKind,
    ) -> Result<(), Error> {
        self.window.handle(display, event)?;
        if matches!(event, EventKind::Configured(_)) {
            self.pending = Pending::default();
        }
        self.view.handle(app, event);
        Ok(())
    }

    /// Mostra ciò che è cambiato. Se il servizio sta ancora usando le due immagini lo farà la prossima chiamata.
    pub fn draw(&mut self, display: &Display, app: &dyn Application) -> Result<(), Problem> {
        let Some(image) = self.window.drawable() else {
            return Ok(());
        };
        for area in self.view.draw(app).map_err(Problem::Drawing)? {
            if let Some(size) = Size::new(area.width, area.height) {
                self.pending.add(Area {
                    x: area.x,
                    y: area.y,
                    size,
                });
            }
        }
        let Pending { stale, fresh } = &mut self.pending;
        if let Some(picture) = self.view.image()
            && !fresh.is_empty()
        {
            write(&self.window, image, picture, &mut stale[image as usize]);
            self.window.present(display, image, fresh)?;
            fresh.clear();
        }
        let cursor = self.view.cursor(app);
        if cursor != self.cursor {
            self.cursor = cursor;
            display.send(&Request::SetCursor(self.window.id(), cursor), None)?;
        }
        if let Some(title) = app.title()
            && self.title.as_deref() != Some(title)
        {
            self.title = Some(title.into());
            self.window.set_title(display, title)?;
        }
        Ok(())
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
    let view = View::new(options.portable)?;
    let failed = |error: Error| format!("servizio grafico: {error:?}");
    let mut display = Display(connect().map_err(failed)?);
    let window = Window::open(
        &display,
        WINDOW,
        options.size,
        options.minimum,
        options.title,
    )
    .map_err(failed)?;
    let mut surface = Surface::new(window, view);
    loop {
        match show(&display, &mut surface, app, shown) {
            Ok(()) => {
                surface.close(&display).map_err(failed)?;
                return Ok(());
            }
            Err(problem) if problem.is_disconnection() => {
                display = Display(connect().map_err(failed)?);
                surface.reopen(&display).map_err(failed)?;
            }
            Err(problem) => return Err(problem.to_string().into()),
        }
    }
}

/// Motivo per cui una finestra non si può mostrare.
#[derive(Debug)]
pub enum Problem {
    Display(Error),
    Drawing(String),
}

impl Problem {
    /// Il servizio grafico si è interrotto: un altro lo sostituisce.
    #[must_use]
    pub fn is_disconnection(&self) -> bool {
        matches!(self, Self::Display(Error::Closed | Error::TimedOut))
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Display(error) => write!(formatter, "servizio grafico: {error:?}"),
            Self::Drawing(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for Problem {}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self::Display(error)
    }
}

fn show(
    display: &Display,
    surface: &mut Surface,
    app: &mut dyn Application,
    shown: &mut dyn FnMut(&dyn Application),
) -> Result<(), Problem> {
    let mut buffer = [0; EVENTS_LENGTH];
    loop {
        let events: Vec<_> = display.receive(&mut buffer, None)?.collect();
        for event in events {
            surface.handle(display, app, event.kind)?;
            match event.kind {
                EventKind::Refused(_) => {
                    return Err(Problem::Drawing("troppe finestre aperte".into()));
                }
                EventKind::CloseRequested => {
                    if app.close() {
                        return Ok(());
                    }
                    surface.view().invalidate();
                }
                EventKind::Shown(_) => shown(app),
                // La misura può essere cambiata insieme agli schermi, e con lei l'aspetto.
                EventKind::Styled(_) if app.shows_transparency_cost() => {
                    display.send(&Request::MeasureTransparency, None)?;
                }
                EventKind::TransparencyMeasured(cost) => {
                    app.measured(cost);
                    surface.view().invalidate();
                }
                _ => {}
            }
        }
        surface.draw(display, app)?;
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
