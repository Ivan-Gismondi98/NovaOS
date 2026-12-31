//! Collega un'applicazione al servizio grafico.

use std::time::{Duration, Instant};

use nova_display_client::{
    Area, Clipboard, Cursor, Display, EVENTS_LENGTH, Error, EventKind, Image, MAX_CLIPBOARD, Panel,
    Place, Size, Window, WindowId,
};
use nova_display_protocol::{Cargo, Operation, Request, Speech};
use nova_renderer::Retained;
use nova_rt::ipc::{Channel, wait};
use nova_theme::base;

use crate::view::ClipboardRequest;
use crate::{Application, View};

const WINDOW: WindowId = WindowId(1);
/// Byte letti dagli appunti.
const MAX_READ: usize = 4096;
/// Tempo dedicato al lavoro in corso prima di tornare agli eventi.
const WORK: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    pub title: &'a str,
    /// Dimensioni del contenuto, in punti.
    pub size: Size,
    pub minimum: Size,
    /// Lo stesso disegno su ogni processore, ma più lento: serve alle prove.
    pub portable: bool,
}

const SMALLEST: Size = match Size::new(1, 1) {
    Some(size) => size,
    None => unreachable!(),
};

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
    /// Appunti chiesti al servizio.
    clipboard: Option<Clipboard>,
    /// Ciò che il servizio sa di poter lasciare uscire.
    cargo: Option<Cargo>,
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
            clipboard: None,
            cargo: None,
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
        self.clipboard = None;
        self.cargo = None;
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
        match self.view.take_clipboard_request() {
            // L'utente sta usando questa finestra: il servizio accetta. Un testo oltre il limite non si copia.
            Some(ClipboardRequest::Copy(text)) => {
                Clipboard::copy(display, &text)?;
            }
            Some(ClipboardRequest::CopyBriefly(text)) => {
                Clipboard::copy_briefly(display, &text)?;
            }
            Some(ClipboardRequest::Paste) => self.clipboard = Some(Clipboard::request(display)?),
            Some(ClipboardRequest::Give(content)) => {
                Clipboard::give(display, &content)?;
            }
            Some(ClipboardRequest::Receive) => self.clipboard = Some(Clipboard::receive(display)?),
            None => {}
        }
        if let Some(is_accepted) = self.view.take_answer() {
            let request = Request::AcceptCargo(self.window.id(), is_accepted);
            display.send(&request, None)?;
        }
        Ok(())
    }

    /// Risposta a una richiesta degli appunti, che non riguarda una finestra. Falso se non è di questa.
    pub fn take_clipboard(&mut self, app: &mut dyn Application, event: EventKind) -> bool {
        let length = match event {
            EventKind::Pasted(length) => length as usize,
            EventKind::Denied(Operation::Paste, _) => 0,
            _ => return false,
        };
        let Some(clipboard) = self.clipboard.take() else {
            return false;
        };
        let limit = if self.view.uses_whole_clipboard(app) {
            MAX_CLIPBOARD
        } else {
            MAX_READ
        };
        // Un campo usa solo l'inizio. Un carattere può essere tagliato dal limite.
        let mut text = vec![
            0;
            if length > MAX_CLIPBOARD {
                0
            } else {
                length.min(limit)
            }
        ];
        clipboard.read(&mut text);
        let text = text.utf8_chunks().next();
        self.view.paste(app, text.map_or("", |chunk| chunk.valid()));
        true
    }

    /// Mostra ciò che è cambiato. Se il servizio sta ancora usando le due immagini lo farà la prossima chiamata.
    pub fn draw(&mut self, display: &Display, app: &dyn Application) -> Result<(), Problem> {
        if let Some(text) = self.view.take_description(app) {
            let text = Speech::new(&text);
            display.send(&Request::Describe(self.window.id(), text), None)?;
        }
        let cargo = self.view.cargo(app);
        if cargo != self.cargo {
            self.cargo = cargo;
            display.send(&Request::Carry(self.window.id(), cargo), None)?;
        }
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
    let mut view = View::new(options.portable)?;
    if let Some(font) = app.grid_font() {
        view.set_grid_font(font);
    }
    for font in nova_app_fonts::take() {
        view.add_font(font);
    }
    let failed = |error: Error| format!("servizio grafico: {error:?}");
    let display = Display(connect().map_err(failed)?);
    let window = Window::open(
        &display,
        WINDOW,
        options.size,
        options.minimum,
        options.title,
    )
    .map_err(failed)?;
    let surface = Surface::new(window, view);
    serve(connect, display, surface, None, app, shown)
}

/// Superficie al centro dello schermo, larga e alta quanto il primo livello dell'applicazione.
#[derive(Clone, Copy, Debug)]
pub struct Center {
    /// Spazio attorno al livello, per l'ombra.
    pub border: u16,
}

impl Center {
    fn size(self, view: &View, app: &dyn Application) -> Size {
        let (width, height) = view.natural_size(app);
        let side = |length: f32| length.ceil() as u32 + 2 * u32::from(self.border);
        Size::new(side(width), side(height)).unwrap_or(SMALLEST)
    }
}

/// Come [`run`], per la schermata di accesso: la sola che il servizio grafico mostra a schermo bloccato.
pub fn run_centered(
    connect: &mut dyn FnMut() -> Result<Channel, Error>,
    place: Center,
    portable: bool,
    app: &mut dyn Application,
) -> Result<(), Box<dyn std::error::Error>> {
    let view = View::clear(portable)?;
    let failed = |error: Error| format!("servizio grafico: {error:?}");
    let display = Display(connect().map_err(failed)?);
    let panel = Panel {
        place: Place::Center,
        border: place.border,
        gap: 0,
        radius: base::RADIUS_XL as u16,
    };
    let size = place.size(&view, app);
    let window = Window::open_panel(&display, WINDOW, panel, size).map_err(failed)?;
    let surface = Surface::new(window, view);
    serve(
        connect,
        display,
        surface,
        Some((place, size)),
        app,
        &mut |_| {},
    )
}

/// Serve la finestra finché l'utente non la chiude.
fn serve(
    connect: &mut dyn FnMut() -> Result<Channel, Error>,
    mut display: Display,
    mut surface: Surface,
    mut center: Option<(Center, Size)>,
    app: &mut dyn Application,
    shown: &mut dyn FnMut(&dyn Application),
) -> Result<(), Box<dyn std::error::Error>> {
    let failed = |error: Error| format!("servizio grafico: {error:?}");
    loop {
        match show(&display, &mut surface, &mut center, app, shown) {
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
    center: &mut Option<(Center, Size)>,
    app: &mut dyn Application,
    shown: &mut dyn FnMut(&dyn Application),
) -> Result<(), Problem> {
    let mut buffer = [0; EVENTS_LENGTH];
    if app.shows_screens() {
        display.send(&Request::DescribeScreens, None)?;
    }
    // Schermi descritti finora: la risposta è completa con il costo della trasparenza.
    let mut screens = Vec::new();
    loop {
        let pause = app.pause();
        // Se è pronto solo un oggetto dell'applicazione non ci sono eventi da leggere.
        let is_ready = {
            let mut handles = app.handles();
            handles.insert(0, &display.0.0);
            handles.len() > 1 && !matches!(wait(&handles, pause), Ok(0))
        };
        let timeout = if is_ready {
            Some(Duration::ZERO)
        } else {
            pause
        };
        let events: Vec<_> = match display.receive(&mut buffer, timeout) {
            Ok(events) => events.collect(),
            // Senza un'attesa il servizio non ha smesso di rispondere: non aveva nulla da dire.
            Err(Error::TimedOut) if timeout.is_some() => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        for event in events {
            if surface.take_clipboard(app, event.kind) {
                continue;
            }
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
                EventKind::ScreenDescribed(screen) => screens.push(screen),
                EventKind::TransparencyMeasured(cost) => {
                    app.screens_changed(&screens, cost);
                    screens.clear();
                    surface.view().invalidate();
                }
                EventKind::KeyboardSet { layout, .. } => {
                    app.keyboard_changed(layout);
                    surface.view().invalidate();
                }
                _ => {}
            }
        }
        if timeout.is_some() && work(app) {
            surface.view().invalidate();
        }
        if app.is_finished() {
            return Ok(());
        }
        if app.take_keyboard_request() {
            display.send(&Request::NextKeyboard, None)?;
        }
        while let Some(message) = app.take_notification() {
            display.send(&Request::Notify(message), None)?;
        }
        if let Some(text) = app.take_copied_text() {
            Clipboard::copy(display, &text)?;
        }
        if let Some((place, size)) = center {
            let wanted = place.size(&surface.view, app);
            if wanted != *size {
                *size = wanted;
                surface.window.resize(display, wanted)?;
            }
        }
        surface.view().settle(app);
        surface.draw(display, app)?;
    }
}

/// Lavora per un po', se c'è un lavoro in corso, senza far attendere troppo la finestra. Vero se è da ridisegnare.
fn work(app: &mut dyn Application) -> bool {
    let start = Instant::now();
    let mut has_changed = false;
    loop {
        has_changed |= app.work();
        if app.pause() != Some(Duration::ZERO) || start.elapsed() >= WORK {
            return has_changed;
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
