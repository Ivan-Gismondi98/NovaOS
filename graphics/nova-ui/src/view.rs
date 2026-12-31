//! Schermata di una finestra: eventi, stato dei componenti e disegno.

use std::time::Duration;

use nova_display_protocol::{
    Button, Cargo, Cursor, EventKind, KeyboardLayout, Load, Message, Modifiers, Phase, Pointing,
    Scale, ScreenInfo, Size, TransparencyCost,
};
use nova_icons::IconStore;
use nova_preferences::appearance::resolve;
use nova_renderer::{Area, Background, Retained, VelloEngine};
use nova_theme::{MinuteOfDay, Preferences, ResolvedTheme, TextStyle, Theme, ThemeError, themes};
use nova_ui_core::{
    Action, Command, EditCommand, Frame, Interaction, Key, Layer, Motion, Narrator, Point, Rect,
    SemanticNode, TextEdit, TextMeasurer, UiEvent, WidgetId,
};

use crate::input::{self, Transfer};

mod page;

pub use page::PageEvent;

/// Un orario qualsiasi: l'aspetto iniziale non ne dipende.
const NOON: MinuteOfDay = match MinuteOfDay::new(12, 0) {
    Some(noon) => noon,
    None => panic!("mezzogiorno esiste"),
};
/// Oltre questa distanza un dito che si muove non tocca più: scorre.
const TOUCH_SLOP: f32 = 10.0;
/// Un dito fermo per questo tempo su ciò che si può trascinare lo trascina, vedere [`Application::hold_drags`].
const HOLD_TO_DRAG: Duration = Duration::from_millis(400);
/// Tra due clic dello stesso doppio clic.
const CLICK_SLOP: f32 = 4.0;
/// Oltre questa distanza il mouse premuto trascina.
const DRAG_SLOP: f32 = 6.0;
/// Caratteri incollati al massimo in un campo, che ha una riga sola.
const MAX_PASTED: usize = 1024;

/// Ciò che la schermata chiede agli appunti del sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardRequest {
    Copy(String),
    /// Una password: dopo un minuto sparisce dagli appunti.
    CopyBriefly(String),
    /// Il testo va consegnato a [`View::paste`].
    Paste,
    /// Ciò che l'utente ha trascinato su un altro programma.
    Give(String),
    /// Ciò che l'utente ha trascinato qui, da consegnare a [`View::paste`].
    Receive,
}

/// Clic vicini nel tempo e nello spazio.
struct Clicks {
    at: Point,
    time: Duration,
    count: u8,
}

/// Trascinamento di un componente, con il mouse o con un dito.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// Il puntatore è qui, in punti, sopra a questo componente.
    Moved {
        source: WidgetId,
        over: Option<WidgetId>,
        /// Dove è stato premuto.
        start: Point,
        at: Point,
        /// Posto del componente trascinato.
        bounds: Rect,
        /// È uscito dalla finestra, vedere [`Application::cargo`]. Allora `over` manca.
        is_out: bool,
    },
    Dropped {
        source: WidgetId,
        over: Option<WidgetId>,
        /// Lasciato fuori dalla finestra: decide chi lo riceve.
        is_out: bool,
    },
    Cancelled,
}

/// Due dita sullo stesso componente si sono avvicinate, allontanate o spostate insieme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinch {
    pub source: WidgetId,
    /// Distanza tra le dita rispetto a prima: più di 1 se si allontanano.
    pub factor: f32,
    /// Punto a metà tra le dita, prima e adesso.
    pub from: Point,
    pub to: Point,
    /// Posto del componente.
    pub bounds: Rect,
}

/// Testo scelto di un campo, premuto con il mouse: se si sposta lo trascina.
struct Lifted {
    field: WidgetId,
    start: Point,
    /// Dove va il cursore se era un clic.
    position: usize,
    has_moved: bool,
    is_out: bool,
}

/// Componente premuto, che si può trascinare.
struct Dragging {
    source: WidgetId,
    start: Point,
    /// Falso finché può ancora essere un clic.
    has_moved: bool,
    /// Ultimo posto conosciuto.
    bounds: Rect,
    /// Dove si trova il puntatore.
    at: Point,
    is_out: bool,
}

/// Ciò che arriva a una griglia di caratteri, vedere [`nova_ui_core::Node::grid`]. Righe e colonne si contano da zero.
#[derive(Clone, Debug, PartialEq)]
pub enum GridEvent {
    /// Tasto premuto. I caratteri arrivano a parte.
    Key(Shortcut),
    Text(char),
    Pasted(String),
    /// Il numero dei clic nello stesso posto va da 1 a 3.
    Pressed {
        at: (usize, usize),
        clicks: u8,
        modifiers: Modifiers,
    },
    /// Il puntatore premuto si è spostato in un'altra cella.
    Dragged((usize, usize)),
    Released((usize, usize)),
    /// Clic con il tasto destro.
    SecondaryPressed,
    /// Punti, verso il basso se positivi.
    Scrolled {
        at: (usize, usize),
        amount: f32,
    },
    /// La finestra riceve la tastiera, o smette.
    Focused(bool),
}

/// Scorciatoia da tastiera, con un tasto fisico della pagina 7 delle tabelle USB HID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub code: u16,
    pub modifiers: Modifiers,
}

/// Programma con una finestra. Conserva il proprio stato: i componenti mostrano solo ciò che riceve
/// [`Self::layers`].
pub trait Application {
    /// L'utente ha scelto un altro aspetto per il sistema. Serve solo a chi lo mostra: i componenti lo seguono da
    /// soli. Viene chiamata anche per il primo.
    fn restyled(&mut self, _theme: &ResolvedTheme) {}

    /// Quarti d'ora da aggiungere a UTC per avere l'ora dell'utente. Serve solo a chi mostra delle ore.
    fn zoned(&mut self, _utc_quarters: i8) {}

    /// Schermi in uso, e quanto costa la trasparenza con questi. [`run`](crate::run) lo chiede solo per chi restituisce
    /// vero da [`Self::shows_screens`].
    fn screens_changed(&mut self, _screens: &[ScreenInfo], _cost: TransparencyCost) {}

    fn shows_screens(&self) -> bool {
        false
    }

    /// Disposizione della tastiera in uso. La riceve solo la schermata di accesso.
    fn keyboard_changed(&mut self, _layout: KeyboardLayout) {}

    /// Vero, una sola volta, se l'utente vuole la disposizione seguente. Può chiederlo solo la schermata di accesso.
    fn take_keyboard_request(&mut self) -> bool {
        false
    }

    /// Livelli da mostrare in una finestra di queste dimensioni, in punti. Il primo la copre tutta.
    fn layers(&self, theme: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer>;

    /// La memoria del computer sta finendo: l'applicazione libera ciò che può preparare di nuovo e che adesso non si vede.
    /// All'immagine della finestra pensa già [`View`].
    fn free_memory(&mut self) {}

    /// L'utente ha usato un componente.
    fn act(&mut self, action: Action);

    /// Evento della griglia di caratteri in uso.
    fn grid(&mut self, _event: GridEvent) {}

    /// Evento della pagina della schermata, vedere [`nova_ui_core::Node::page`].
    fn page(&mut self, _event: PageEvent) {}

    /// Puntatore da mostrare sulla pagina.
    fn page_cursor(&self) -> Cursor {
        Cursor::default()
    }

    /// Carattere a larghezza fissa delle griglie.
    fn grid_font(&self) -> Option<&'static [u8]> {
        None
    }

    /// Ciò che un componente appena usato, una griglia o una pagina chiede agli appunti. Il testo arriva con
    /// [`GridEvent::Pasted`] o [`PageEvent::Pasted`].
    fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        None
    }

    /// L'utente può trascinare questo componente con il mouse. Con le dita si scorre, vedere [`Self::touch_drags`].
    fn can_drag(&self, _id: WidgetId) -> bool {
        false
    }

    /// Un dito su un componente che si può trascinare lo trascina, invece di scorrere la zona che lo contiene.
    fn touch_drags(&self, _id: WidgetId) -> bool {
        false
    }

    /// Un dito che resta fermo su questo componente e poi si sposta lo trascina. Se si sposta subito scorre.
    fn hold_drags(&self, _id: WidgetId) -> bool {
        false
    }

    /// Il trascinamento prosegue anche se il componente di partenza non si vede più.
    fn outlives(&self, _id: WidgetId) -> bool {
        false
    }

    /// Due dita su questo componente lo ingrandiscono, vedere [`Self::pinch`].
    fn can_pinch(&self, _id: WidgetId) -> bool {
        false
    }

    fn pinch(&mut self, _pinch: Pinch) {}

    /// Un trascinamento prosegue o finisce. Ciò che si vede accanto al puntatore è un livello di [`Self::layers`].
    fn drag(&mut self, _drag: Drag) {}

    /// Ciò che esce dalla finestra trascinando questo componente, verso il dock o il Cestino della scrivania.
    fn cargo(&self, _source: WidgetId) -> Option<Cargo> {
        None
    }

    /// Ciò che l'utente ha lasciato sulla finestra di un altro programma, se [`Self::cargo`] lo permette: per
    /// [`Cargo::files`] un percorso per riga, a partire dalla cartella dei documenti.
    fn cargo_content(&mut self) -> Option<String> {
        None
    }

    /// Ciò che è stato lasciato fuori dalla finestra è finito nel Cestino della scrivania: spetta all'applicazione
    /// eliminarlo.
    fn discarded(&mut self) {}

    /// La rotellina si è mossa sopra a questo componente: verso il basso se `amount` è positivo. Falso se deve
    /// scorrere la zona che lo contiene.
    fn wheel(&mut self, _id: WidgetId, _amount: f32) -> bool {
        false
    }

    /// Componente che deve ricevere la tastiera, con un numero che cambia a ogni richiesta. Vale una volta sola: poi il
    /// focus segue l'utente.
    fn wanted_focus(&self) -> Option<(u32, WidgetId)> {
        None
    }

    /// Titolo della finestra, se cambia con il contenuto.
    fn title(&self) -> Option<&str> {
        None
    }

    /// L'utente ha premuto una combinazione di tasti. Falso se non ha un effetto.
    fn shortcut(&mut self, _shortcut: Shortcut) -> bool {
        false
    }

    /// Freccia su o giù in un campo di testo. Chi mostra già un risultato scelto passa a un altro e lo restituisce, così
    /// si continua a scrivere. Senza, il focus lascia il campo.
    fn choose(&mut self, _field: WidgetId, _is_down: bool) -> Option<WidgetId> {
        None
    }

    /// Un tasto, prima che lo usi il componente che ha il focus. Vero se l'applicazione lo tiene per sé.
    fn key(&mut self, _focused: WidgetId, _key: Key) -> bool {
        false
    }

    /// Dopo quanto tempo senza eventi chiamare [`Self::work`]. Zero se c'è un lavoro in corso: tra un passo e l'altro la
    /// finestra continua a rispondere.
    fn pause(&self) -> Option<Duration> {
        None
    }

    /// Un passo breve di un lavoro, oppure un controllo periodico. Vero se la schermata può essere cambiata.
    fn work(&mut self) -> bool {
        false
    }

    /// Notifica da mostrare all'utente, una alla volta. Si vede solo se l'applicazione ha il permesso.
    fn take_notification(&mut self) -> Option<Message> {
        None
    }

    /// Testo da copiare negli appunti, una volta sola. Si copia solo mentre l'utente sta usando la finestra, e fino a
    /// 1 MiB. I campi di testo copiano e incollano da soli.
    fn take_copied_text(&mut self) -> Option<String> {
        None
    }

    /// La finestra non serve più e va chiusa.
    fn is_finished(&self) -> bool {
        false
    }

    /// Altri oggetti da attendere insieme agli eventi della finestra: quando uno è pronto viene chiamata
    /// [`Self::work`].
    #[cfg(target_os = "nova")]
    fn handles(&self) -> Vec<&nova_rt::ipc::Handle> {
        Vec::new()
    }

    /// L'utente vuole chiudere la finestra. Falso se prima l'applicazione deve chiedere qualcosa.
    fn close(&mut self) -> bool {
        true
    }
}

/// Dito che sta usando i componenti. Degli altri conta solo il secondo, vedere [`Fingers`].
struct Touch {
    finger: u16,
    start: Point,
    last: Point,
    is_scrolling: bool,
    /// Il componente segue il dito, come un cursore.
    is_dragging: bool,
    /// Quando si è appoggiato.
    time: Option<Duration>,
    /// Si è spostato, e il prossimo istante dice se trascina ciò che ha tenuto premuto o se scorre.
    is_undecided: bool,
}

/// Due dita che ingrandiscono un componente. La prima è quella di [`Touch`].
struct Fingers {
    second: u16,
    source: WidgetId,
    places: [Point; 2],
}

impl Fingers {
    fn center(&self) -> Point {
        let [a, b] = self.places;
        Point {
            x: a.x.midpoint(b.x),
            y: a.y.midpoint(b.y),
        }
    }

    /// Distanza, mai così piccola da rendere brusco il movimento.
    fn distance(&self) -> f32 {
        let [a, b] = self.places;
        (a.x - b.x).hypot(a.y - b.y).max(TOUCH_SLOP)
    }
}

pub struct View {
    engine: VelloEngine,
    icons: IconStore,
    theme: ResolvedTheme,
    interaction: Interaction,
    pointer: Point,
    touch: Option<Touch>,
    fingers: Option<Fingers>,
    dragging: Option<Dragging>,
    lifted: Option<Lifted>,
    /// Dove passa un testo di un altro programma, se qui si può lasciare.
    landing: Option<Point>,
    /// Risposta, ancora da inviare, a ciò che passa sopra alla finestra.
    answer: Option<bool>,
    size: Option<(Size, Scale)>,
    /// Immagine della finestra. Assente quando è tutta da ridisegnare.
    picture: Option<Retained>,
    /// Schermata disposta. Assente quando lo stato dell'applicazione può essere cambiato.
    frame: Option<Frame>,
    /// Focus dell'ultima schermata, per portare in vista quello nuovo.
    focus: Option<WidgetId>,
    /// Ultima richiesta di [`Application::wanted_focus`] già eseguita.
    focus_request: u32,
    /// Dove non c'è un componente si vede ciò che sta dietro.
    is_clear: bool,
    /// Un lettore dello schermo attende la descrizione del componente in uso.
    is_read_aloud: bool,
    /// Ciò che il lettore sa già. Assente se la finestra non riceve la tastiera.
    narrator: Option<Narrator>,
    clicks: Option<Clicks>,
    clipboard: Option<ClipboardRequest>,
    /// Campo che attende il testo degli appunti.
    pasting: Option<WidgetId>,
    /// Griglia in cui il puntatore è premuto, e ultima cella.
    grid_pressed: Option<(WidgetId, (usize, usize))>,
    page: page::PageState,
    /// Tasti tenuti premuti.
    modifiers: Modifiers,
    /// Due clic vicini scelgono una parola, tre tutto il testo.
    pointing: Pointing,
}

impl View {
    /// Finché non arriva [`EventKind::Styled`] vale l'aspetto iniziale. `portable` dà lo stesso disegno su ogni
    /// processore: serve alle prove.
    pub fn new(portable: bool) -> Result<Self, ThemeError> {
        let theme = Preferences::default().resolve(themes::ALL, NOON)?;
        Ok(Self {
            engine: VelloEngine::new(portable),
            icons: IconStore::new(theme.theme.folder),
            theme,
            interaction: Interaction::default(),
            pointer: Point::default(),
            touch: None,
            fingers: None,
            dragging: None,
            lifted: None,
            landing: None,
            answer: None,
            size: None,
            picture: None,
            frame: None,
            focus: None,
            focus_request: 0,
            is_clear: false,
            is_read_aloud: false,
            narrator: None,
            clicks: None,
            clipboard: None,
            pasting: None,
            grid_pressed: None,
            page: page::PageState::default(),
            modifiers: Modifiers::default(),
            pointing: Pointing::default(),
        })
    }

    /// Come [`Self::new`], per una superficie della scrivania: ciò che i livelli non coprono è trasparente.
    pub fn clear(portable: bool) -> Result<Self, ThemeError> {
        Ok(Self {
            is_clear: true,
            ..Self::new(portable)?
        })
    }

    /// Dimensioni in punti di un livello alto quanto il suo contenuto, con il tema attuale.
    pub fn measure(&self, layer: Layer) -> (f32, f32) {
        let id = layer.id;
        let frame = Frame::new(&self.theme, [layer].into(), &self.engine);
        let rect = frame.rect(id).unwrap_or_default();
        (rect.width, rect.height)
    }

    /// Come [`Self::measure`], per il primo livello di un'applicazione.
    pub fn natural_size(&self, app: &dyn Application) -> (f32, f32) {
        let layer = app.layers(&self.theme, 0.0, 0.0).into_iter().next();
        layer.map_or((0.0, 0.0), |layer| self.measure(layer))
    }

    /// Larghezza in punti di una riga di testo.
    pub fn text_width(&self, text: &str, style: TextStyle) -> f32 {
        self.engine.width(text, style)
    }

    pub fn theme(&self) -> &ResolvedTheme {
        &self.theme
    }

    /// Indica con il contorno un componente, il primo se nessuno ha il focus: l'utente è arrivato qui con la
    /// tastiera.
    pub fn show_focus(&mut self, app: &mut dyn Application) {
        // Un menu dà il focus al primo componente appena si dispone.
        self.frame(app);
        match self.interaction.focus() {
            None => drop(self.key(app, Key::Tab)),
            Some(id) => {
                if let Some(frame) = &self.frame {
                    self.interaction.set_focus(frame, id);
                }
            }
        }
    }

    /// Carattere a larghezza fissa di [`nova_ui_core::Node::grid`].
    pub fn set_grid_font(&mut self, font: &'static [u8]) {
        self.engine.set_grid_font(font);
    }

    /// Carattere di altre scritture, per ciò che manca in quelli dell'interfaccia. Falso se non si può leggere.
    pub fn add_font(&mut self, font: &'static [u8]) -> bool {
        self.invalidate();
        self.engine.add_font(font)
    }

    /// Il testo atteso dagli appunti va a una griglia o a una pagina, che lo usa tutto.
    #[cfg(target_os = "nova")]
    pub(crate) fn uses_whole_clipboard(&mut self, app: &dyn Application) -> bool {
        self.pasting.is_some()
            && (self.focused_grid(app) == self.pasting || self.focused_page(app) == self.pasting)
    }

    /// Griglia che ha la tastiera.
    fn focused_grid(&mut self, app: &dyn Application) -> Option<WidgetId> {
        self.frame(app);
        let id = self.interaction.focus()?;
        self.frame(app)?.grid(id).map(|_| id)
    }

    /// Cella più vicina a un punto.
    fn grid_cell(
        &mut self,
        app: &dyn Application,
        id: WidgetId,
        at: Point,
    ) -> Option<(usize, usize)> {
        let (rect, cell) = self.frame(app)?.grid(id)?;
        let (rows, columns) = cell.fit(rect.width, rect.height);
        let index =
            |place: f32, size: f32, count: usize| ((place / size).max(0.0) as usize).min(count - 1);
        Some((
            index(at.y - rect.y, cell.height, rows),
            index(at.x - rect.x, cell.width, columns),
        ))
    }

    fn grid_event(&mut self, app: &mut dyn Application, event: GridEvent) {
        app.grid(event);
        self.frame = None;
        self.take_request(app);
    }

    fn take_request(&mut self, app: &mut dyn Application) {
        if let Some(request) = app.take_clipboard_request() {
            if request == ClipboardRequest::Paste {
                self.pasting = self.interaction.focus();
            }
            self.clipboard = Some(request);
        }
    }

    /// Vero se l'evento riguarda una griglia, che non lascia nulla agli altri componenti.
    fn handle_grid(&mut self, app: &mut dyn Application, event: EventKind) -> bool {
        match event {
            EventKind::Key {
                code,
                is_pressed: true,
                modifiers,
                ..
            } if self.focused_grid(app).is_some() => {
                self.grid_event(app, GridEvent::Key(Shortcut { code, modifiers }));
            }
            EventKind::Text(character) if self.focused_grid(app).is_some() => {
                self.grid_event(app, GridEvent::Text(character));
            }
            EventKind::PointerMoved { position, .. } => {
                let Some((id, last)) = self.grid_pressed else {
                    return false;
                };
                self.pointer = point(position);
                match self.grid_cell(app, id, self.pointer) {
                    Some(at) if at != last => {
                        self.grid_pressed = Some((id, at));
                        self.grid_event(app, GridEvent::Dragged(at));
                    }
                    Some(_) => {}
                    None => self.grid_pressed = None,
                }
            }
            EventKind::PointerButton {
                button: Button::Primary,
                is_pressed: true,
                time,
            } => {
                let Some(id) = self.under(app, self.pointer) else {
                    return false;
                };
                let Some(at) = self.grid_cell(app, id, self.pointer) else {
                    return false;
                };
                let clicks = self.count_clicks(time);
                self.press(app, self.pointer, clicks);
                self.grid_pressed = Some((id, at));
                self.grid_event(
                    app,
                    GridEvent::Pressed {
                        at,
                        clicks,
                        modifiers: self.modifiers,
                    },
                );
            }
            EventKind::PointerButton {
                button: Button::Primary,
                is_pressed: false,
                ..
            } => {
                let Some((_, at)) = self.grid_pressed.take() else {
                    return false;
                };
                self.send(app, UiEvent::PointerReleased(self.pointer));
                self.grid_event(app, GridEvent::Released(at));
            }
            EventKind::PointerButton {
                button: Button::Secondary,
                is_pressed: true,
                ..
            } if self.grid_pressed.is_none() => {
                let Some(id) = self.under(app, self.pointer) else {
                    return false;
                };
                if self.grid_cell(app, id, self.pointer).is_none() {
                    return false;
                }
                // La griglia deve avere la tastiera, o non riceverebbe il testo da incollare.
                self.press(app, self.pointer, 1);
                self.send(app, UiEvent::PointerReleased(self.pointer));
                self.grid_event(app, GridEvent::SecondaryPressed);
            }
            _ => return false,
        }
        true
    }

    /// Porta alla schermata un evento della finestra. Gli eventi vanno passati nell'ordine in cui arrivano.
    pub fn handle(&mut self, app: &mut dyn Application, event: EventKind) {
        if matches!(event, EventKind::Key { .. } | EventKind::Text(_)) {
            self.clicks = None;
        }
        if let EventKind::Key { modifiers, .. } = event {
            self.modifiers = modifiers;
        }
        if self.handle_page(app, event) || self.handle_grid(app, event) {
            return;
        }
        match event {
            EventKind::Configured(configuration) => {
                self.size = Some((configuration.size, configuration.scale));
                self.picture = None;
                self.frame = None;
            }
            EventKind::Styled(appearance) => {
                self.is_read_aloud = appearance.is_read_aloud;
                app.zoned(appearance.utc_quarters);
                // Un aspetto che non si può applicare lascia quello di prima.
                if let Some(theme) = resolve(&appearance) {
                    self.theme = theme;
                    self.icons = IconStore::new(theme.theme.folder);
                    // Anche le cartelle cambiano colore, e la scena non lo indica.
                    self.picture = None;
                    self.frame = None;
                    app.restyled(&self.theme);
                }
            }
            EventKind::PointingSet(pointing) => self.pointing = pointing,
            EventKind::MemoryLow => {
                if let Some(picture) = &mut self.picture {
                    picture.release();
                }
                self.icons = IconStore::new(self.theme.theme.folder);
                self.engine.release();
                app.free_memory();
                #[cfg(target_os = "nova")]
                std::os::nova::release_memory();
            }
            EventKind::Focused(is_focused) => {
                if !is_focused {
                    self.cancel_drag(app);
                }
                self.narrator = is_focused.then(Narrator::default);
                self.send(app, UiEvent::WindowFocused(is_focused));
                if self.focused_grid(app).is_some() {
                    self.grid_event(app, GridEvent::Focused(is_focused));
                }
            }
            EventKind::PointerMoved { position, .. } => {
                self.pointer = point(position);
                // Il servizio grafico ripete il posto del mouse quando la finestra cambia: non deve muovere ciò che un
                // dito tiene premuto.
                if self.touch.is_none() {
                    self.send(app, UiEvent::PointerMoved(self.pointer));
                    self.extend_selection(app);
                    self.move_lifted(app);
                    self.move_drag(app, self.pointer, DRAG_SLOP);
                }
            }
            EventKind::PointerLeft => {
                if self.touch.is_none() {
                    self.send(app, UiEvent::PointerLeft);
                }
            }
            EventKind::PointerButton {
                button: Button::Primary,
                is_pressed,
                time,
            } => {
                if is_pressed {
                    // Il rilascio precedente può essere andato perso.
                    self.cancel_drag(app);
                    let clicks = self.count_clicks(time);
                    if clicks == 1 && self.lift(app) {
                        self.send(app, UiEvent::PointerPressed(self.pointer));
                        return;
                    }
                    self.press(app, self.pointer, clicks);
                    self.start_drag(app, self.pointer, |_| true);
                } else {
                    self.drop_dragged(app, self.pointer);
                    self.send(app, UiEvent::PointerReleased(self.pointer));
                    self.drop_lifted(app);
                }
            }
            EventKind::Scrolled { amount, .. } => {
                let amount = point(amount).y;
                let under = self.under(app, self.pointer);
                if under.is_some_and(|id| app.wheel(id, amount)) {
                    self.frame = None;
                } else {
                    self.scroll(app, self.pointer, amount);
                }
            }
            EventKind::Touch {
                finger,
                phase,
                position,
            } => self.touch(app, finger, phase, point(position)),
            EventKind::CargoOut(load) => self.set_out(app, load.is_some()),
            EventKind::CargoWanted => {
                let content = self.lifted_text(app).or_else(|| app.cargo_content());
                self.clipboard = content.map(ClipboardRequest::Give);
            }
            EventKind::CargoOver { load, position } => {
                let at = point(position);
                let can_land = load == Load::Text && self.can_write_at(app, at);
                self.land_at(can_land.then_some(at));
            }
            EventKind::CargoLeft => {
                self.landing = None;
                self.answer = None;
            }
            EventKind::CargoLanded => {
                if let Some(at) = self.landing.take() {
                    self.write_at(app, at);
                    self.clipboard = Some(ClipboardRequest::Receive);
                }
            }
            EventKind::CargoDiscarded => {
                app.discarded();
                self.frame = None;
            }
            EventKind::TouchFrame(time) => self.touch_frame(app, time),
            EventKind::Key {
                code: input::ESCAPE,
                is_pressed: true,
                ..
            } if self.cancel_drag(app) => {}
            EventKind::Key {
                code,
                is_pressed: true,
                modifiers,
                ..
            } if self.transfer(app, code, modifiers) => {}
            EventKind::Key {
                code,
                is_pressed: true,
                modifiers,
                ..
            } => match input::key(code, modifiers) {
                // Un tasto che ai componenti non serve può essere una scorciatoia, come Canc in un elenco.
                Some(key)
                    if self.choose(app, key) || self.offer(app, key) || self.key(app, key) => {}
                _ => {
                    if app.shortcut(Shortcut { code, modifiers }) {
                        self.frame = None;
                    }
                }
            },
            EventKind::Text(character) => {
                self.key(app, Key::Character(character));
            }
            _ => {}
        }
    }

    /// Lo stato dell'applicazione è cambiato senza un'azione dell'utente.
    pub fn invalidate(&mut self) {
        self.frame = None;
    }

    /// Vero se l'applicazione ha scelto un altro risultato, che ora è in vista.
    fn choose(&mut self, app: &mut dyn Application, key: Key) -> bool {
        if !matches!(key, Key::Up | Key::Down) {
            return false;
        }
        let Some(field) = self.interaction.focus() else {
            return false;
        };
        let is_field = self
            .frame(app)
            .is_some_and(|frame| frame.edit(field).is_some());
        if !is_field {
            return false;
        }
        let Some(chosen) = app.choose(field, key == Key::Down) else {
            return false;
        };
        self.frame = None;
        if let Some(action) = self.frame(app).and_then(|frame| frame.reveal(chosen)) {
            self.act(app, action);
        }
        true
    }

    /// Vero se il tasto è servito all'applicazione, e non al componente che ha il focus.
    fn offer(&mut self, app: &mut dyn Application, key: Key) -> bool {
        let focus = self.interaction.focus();
        let is_taken = focus.is_some_and(|focus| app.key(focus, key));
        if is_taken {
            self.frame = None;
        }
        is_taken
    }

    /// Falso se il tasto non ha avuto effetto.
    fn key(&mut self, app: &mut dyn Application, key: Key) -> bool {
        let focus = self.interaction.focus();
        let has_acted = self.send(app, UiEvent::KeyPressed(key));
        let has_moved = self.interaction.focus() != focus;
        self.reveal(app);
        has_acted || has_moved
    }

    /// Vero se il tasto riguarda gli appunti e un campo di testo ha il focus. Un campo segreto non si copia.
    fn transfer(&mut self, app: &mut dyn Application, code: u16, modifiers: Modifiers) -> bool {
        let Some(transfer) = input::transfer(code, modifiers) else {
            return false;
        };
        let Some(id) = self.interaction.focus() else {
            return false;
        };
        let Some(edit) = self.frame(app).and_then(|frame| frame.edit(id)) else {
            return false;
        };
        if transfer == Transfer::Paste {
            self.clipboard = Some(ClipboardRequest::Paste);
            self.pasting = Some(id);
            return true;
        }
        let text = edit.selected();
        if text.is_empty() || edit.is_secret() {
            return true;
        }
        self.clipboard = Some(ClipboardRequest::Copy(text.into()));
        if transfer == Transfer::Cut {
            self.act(app, Action::Edit(id, EditCommand::Delete));
        }
        true
    }

    /// Richiesta per gli appunti, dopo un evento.
    pub fn take_clipboard_request(&mut self) -> Option<ClipboardRequest> {
        self.clipboard.take()
    }

    /// Scrive il testo degli appunti nel campo che lo ha chiesto, se è ancora in uso.
    pub fn paste(&mut self, app: &mut dyn Application, text: &str) {
        let Some(id) = self.pasting.take() else {
            return;
        };
        if self.focused_grid(app) == Some(id) {
            self.grid_event(app, GridEvent::Pasted(text.into()));
            return;
        }
        if self.focused_page(app) == Some(id) {
            self.page_event(app, PageEvent::Pasted(text.into()));
            return;
        }
        let can_write = self
            .frame(app)
            .is_some_and(|frame| frame.edit(id).is_some());
        if self.interaction.focus() != Some(id) || !can_write {
            return;
        }
        self.act(app, Action::Edit(id, EditCommand::Pasting(true)));
        for character in text.trim_end_matches(['\r', '\n']).chars().take(MAX_PASTED) {
            // Il campo ha una riga sola.
            let character = if character.is_whitespace() {
                ' '
            } else {
                character
            };
            self.act(app, Action::Edit(id, EditCommand::Insert(character)));
        }
        self.act(app, Action::Edit(id, EditCommand::Pasting(false)));
        self.focus = self.interaction.focus();
    }

    fn count_clicks(&mut self, time: Duration) -> u8 {
        let at = self.pointer;
        let count = match &self.clicks {
            Some(clicks)
                if time.saturating_sub(clicks.time) <= self.pointing.double_click
                    && (at.x - clicks.at.x).hypot(at.y - clicks.at.y)
                        <= self.pointing.allowed(CLICK_SLOP) =>
            {
                clicks.count % 3 + 1
            }
            _ => 1,
        };
        self.clicks = Some(Clicks { at, time, count });
        count
    }

    /// Il mouse premuto in un campo si è spostato.
    fn extend_selection(&mut self, app: &mut dyn Application) {
        let at = self.pointer;
        let Some(id) = self.interaction.pressed().filter(|_| self.lifted.is_none()) else {
            return;
        };
        // Finché non si allontana, il clic scelto con due o tre pressioni vale ancora.
        let is_near = self.clicks.as_ref().is_some_and(|clicks| {
            (at.x - clicks.at.x).hypot(at.y - clicks.at.y) <= self.pointing.allowed(CLICK_SLOP)
        });
        self.frame(app);
        let position = self
            .frame
            .as_ref()
            .and_then(|frame| frame.position_in(id, at, &self.engine));
        if let Some(position) = position.filter(|_| !is_near) {
            let command = EditCommand::Select(Motion::To(position));
            self.act(app, Action::Edit(id, command));
        }
    }

    /// Ciò che è appena stato premuto si può trascinare, se `accepts` lo conferma.
    fn start_drag(
        &mut self,
        app: &dyn Application,
        start: Point,
        accepts: impl Fn(WidgetId) -> bool,
    ) {
        let source = self.interaction.pressed();
        let source = source.filter(|id| app.can_drag(*id) && accepts(*id));
        self.dragging = source.map(|source| Dragging {
            source,
            start,
            has_moved: false,
            bounds: Rect::default(),
            at: start,
            is_out: false,
        });
    }

    /// Il mouse o il dito premuto su ciò che si può trascinare si è spostato.
    fn move_drag(&mut self, app: &mut dyn Application, at: Point, slop: f32) {
        let Some(dragging) = &mut self.dragging else {
            return;
        };
        dragging.at = at;
        let Dragging {
            source,
            start,
            is_out,
            ..
        } = *dragging;
        if !dragging.has_moved {
            if (at.x - start.x).hypot(at.y - start.y) <= self.pointing.allowed(slop) {
                return;
            }
            dragging.has_moved = true;
            self.clicks = None;
            // Il componente di partenza non è più premuto, quindi rilasciarlo non lo usa.
            self.send(app, UiEvent::PointerLeft);
            self.send(app, UiEvent::PointerMoved(at));
        }
        let over = self.under(app, at).filter(|_| !is_out);
        let bounds = self.frame(app).and_then(|frame| frame.rect(source));
        let known = self.dragging.as_ref().map(|dragging| dragging.bounds);
        let Some(bounds) = bounds.or(known.filter(|_| app.outlives(source))) else {
            // Il componente non c'è più.
            self.cancel_drag(app);
            return;
        };
        if let Some(dragging) = &mut self.dragging {
            dragging.bounds = bounds;
        }
        app.drag(Drag::Moved {
            source,
            over,
            start,
            at,
            bounds,
            is_out,
        });
        self.frame = None;
    }

    fn drop_dragged(&mut self, app: &mut dyn Application, at: Point) {
        if let Some(Dragging {
            source,
            has_moved: true,
            is_out,
            ..
        }) = self.dragging.take()
        {
            // Sotto a un'altra finestra questa ha ancora i suoi componenti.
            let over = self.under(app, at).filter(|_| !is_out);
            app.drag(Drag::Dropped {
                source,
                over,
                is_out,
            });
            self.frame = None;
        }
    }

    /// Il mouse è premuto sul testo scelto di un campo: spostandosi lo trascina, invece di sceglierne un altro.
    fn lift(&mut self, app: &dyn Application) -> bool {
        let at = self.pointer;
        let focus = self.interaction.focus();
        self.frame(app);
        let Some(frame) = &self.frame else {
            return false;
        };
        let place = frame.text_at(at, &self.engine);
        self.lifted = place.and_then(|(field, position)| {
            let edit = frame.edit(field).filter(|edit| !edit.is_secret())?;
            let selection = edit.selection();
            // Al bordo del testo scelto l'utente può volerne scegliere altro.
            let is_inside = selection.start < position && position < selection.end;
            (focus == Some(field) && is_inside).then_some(Lifted {
                field,
                start: at,
                position,
                has_moved: false,
                is_out: false,
            })
        });
        self.lifted.is_some()
    }

    fn move_lifted(&mut self, app: &mut dyn Application) {
        let at = self.pointer;
        let slop = self.pointing.allowed(DRAG_SLOP);
        let Some(lifted) = &mut self.lifted else {
            return;
        };
        let distance = (at.x - lifted.start.x).hypot(at.y - lifted.start.y);
        if !lifted.has_moved && distance > slop {
            lifted.has_moved = true;
            self.clicks = None;
            self.send(app, UiEvent::PointerLeft);
            self.send(app, UiEvent::PointerMoved(at));
        }
    }

    /// Il testo che l'utente sta trascinando.
    fn lifted_text(&mut self, app: &dyn Application) -> Option<String> {
        let field = self
            .lifted
            .as_ref()
            .filter(|lifted| lifted.has_moved)?
            .field;
        let text = self.frame(app)?.edit(field)?.selected();
        (!text.is_empty()).then(|| text.into())
    }

    /// Dentro alla finestra il testo si sposta nello stesso campo, e si copia negli altri.
    fn drop_lifted(&mut self, app: &mut dyn Application) {
        let text = self.lifted_text(app);
        let Some(lifted) = self.lifted.take() else {
            return;
        };
        let field = lifted.field;
        if !lifted.has_moved {
            let command = EditCommand::Move(Motion::To(lifted.position));
            self.act(app, Action::Edit(field, command));
            return;
        }
        let Some(text) = text.filter(|_| !lifted.is_out) else {
            return;
        };
        let at = self.pointer;
        self.frame(app);
        let Some(frame) = &self.frame else {
            return;
        };
        let place = frame.text_at(at, &self.engine);
        let selection = frame.edit(field).map(TextEdit::selection);
        if let (Some((target, position)), Some(selection)) = (place, selection)
            && target == field
        {
            if (selection.start..=selection.end).contains(&position) {
                return;
            }
            let removed = if position > selection.end {
                selection.len()
            } else {
                0
            };
            self.act(app, Action::Edit(field, EditCommand::Delete));
            let place = Motion::To(position - removed);
            self.act(app, Action::Edit(field, EditCommand::Move(place)));
            self.pasting = Some(field);
        } else if self.can_write_at(app, at) {
            self.write_at(app, at);
        }
        self.paste(app, &text);
    }

    /// In questo punto c'è un campo, o una griglia, che riceve un testo.
    fn can_write_at(&mut self, app: &dyn Application, at: Point) -> bool {
        if let Some(id) = self.under(app, at)
            && self.grid_cell(app, id, at).is_some()
        {
            return true;
        }
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.text_at(at, &self.engine).is_some())
    }

    /// Porta qui il cursore, come un clic, per il testo che sta per arrivare.
    fn write_at(&mut self, app: &mut dyn Application, at: Point) {
        self.press(app, at, 1);
        self.send(app, UiEvent::PointerReleased(at));
        self.pasting = self.interaction.focus();
    }

    fn land_at(&mut self, landing: Option<Point>) {
        if landing.is_some() != self.landing.is_some() {
            self.answer = Some(landing.is_some());
        }
        self.landing = landing;
    }

    /// Risposta da dare al servizio, se è cambiata, su ciò che passa sopra alla finestra.
    pub fn take_answer(&mut self) -> Option<bool> {
        self.answer.take()
    }

    /// Ciò che può uscire dalla finestra in questo momento.
    #[must_use]
    pub fn cargo(&self, app: &dyn Application) -> Option<Cargo> {
        if self.lifted.as_ref().is_some_and(|lifted| lifted.has_moved) {
            return Some(Cargo::text());
        }
        let dragging = self.dragging.as_ref()?;
        dragging.has_moved.then(|| app.cargo(dragging.source))?
    }

    /// Il servizio grafico dice se è uscito.
    fn set_out(&mut self, app: &mut dyn Application, is_out: bool) {
        if let Some(lifted) = &mut self.lifted {
            lifted.is_out = is_out;
        }
        if let Some(dragging) = &mut self.dragging
            && dragging.has_moved
        {
            dragging.is_out = is_out;
            let at = dragging.at;
            self.move_drag(app, at, 0.0);
        }
    }

    /// Vero se c'era un trascinamento.
    fn cancel_drag(&mut self, app: &mut dyn Application) -> bool {
        let was_lifted = self.lifted.take().is_some_and(|lifted| lifted.has_moved);
        let was_moving = self.dragging.take().is_some_and(|drag| drag.has_moved);
        if was_moving {
            app.drag(Drag::Cancelled);
            self.frame = None;
        }
        was_moving || was_lifted
    }

    fn under(&mut self, app: &dyn Application, at: Point) -> Option<WidgetId> {
        self.frame(app)?.hit_test(at)?.widget
    }

    fn press(&mut self, app: &mut dyn Application, at: Point, clicks: u8) {
        self.send(app, UiEvent::PointerPressed(at));
        // Premere fuori da un menu lo chiude soltanto, anche se sotto c'è un campo.
        let focus = self.interaction.focus();
        self.frame(app);
        let place = self
            .frame
            .as_ref()
            .and_then(|frame| frame.text_at(at, &self.engine))
            .filter(|(id, _)| Some(*id) == focus);
        if let Some((id, position)) = place {
            let command = match clicks {
                2 => EditCommand::SelectWord(position),
                3 => EditCommand::SelectAll,
                _ => EditCommand::Move(Motion::To(position)),
            };
            self.act(app, Action::Edit(id, command));
        }
        // Ciò che si preme è già in vista.
        self.focus = self.interaction.focus();
    }

    /// Vero se questo dito serve a ingrandire un componente, e quindi non fa altro.
    fn touch_with_two(
        &mut self,
        app: &mut dyn Application,
        finger: u16,
        phase: Phase,
        at: Point,
    ) -> bool {
        let Some(first) = &self.touch else {
            return false;
        };
        let index = usize::from(finger != first.finger);
        if let Some(fingers) = &mut self.fingers {
            if index == 1 && finger != fingers.second {
                return true;
            }
            if phase != Phase::Moved {
                // Il dito che resta non riprende a trascinare: l'immagine salterebbe.
                self.fingers = None;
                self.touch = None;
                return true;
            }
            let (from, distance) = (fingers.center(), fingers.distance());
            fingers.places[index] = at;
            let (to, factor) = (fingers.center(), fingers.distance() / distance);
            let source = fingers.source;
            if let Some(bounds) = self.frame(app).and_then(|frame| frame.rect(source)) {
                app.pinch(Pinch {
                    source,
                    factor,
                    from,
                    to,
                    bounds,
                });
                self.frame = None;
            }
            return true;
        }
        if phase != Phase::Down || index == 0 || first.is_scrolling {
            return false;
        }
        let place = first.last;
        let source = self.under(app, place).filter(|id| app.can_pinch(*id));
        let Some(source) = source.filter(|source| self.under(app, at) == Some(*source)) else {
            return false;
        };
        self.cancel_drag(app);
        self.send(app, UiEvent::PointerLeft);
        self.fingers = Some(Fingers {
            second: finger,
            source,
            places: [place, at],
        });
        true
    }

    /// Fine dei cambiamenti di uno stesso istante. Chi ha tenuto il dito fermo su ciò che si può trascinare lo trascina;
    /// chi lo ha mosso subito scorre.
    fn touch_frame(&mut self, app: &mut dyn Application, time: Duration) {
        let Some(touch) = &mut self.touch else {
            return;
        };
        let start = *touch.time.get_or_insert(time);
        if !std::mem::take(&mut touch.is_undecided) {
            return;
        }
        let (start_place, at) = (touch.start, touch.last);
        if time.saturating_sub(start) >= HOLD_TO_DRAG {
            self.start_drag(app, start_place, |_| true);
            self.move_drag(app, at, 0.0);
        } else {
            touch.is_scrolling = true;
            self.send(app, UiEvent::PointerLeft);
            self.scroll(app, start_place, start_place.y - at.y);
        }
    }

    fn touch(&mut self, app: &mut dyn Application, finger: u16, phase: Phase, at: Point) {
        if self.touch_with_two(app, finger, phase, at) {
            return;
        }
        if phase == Phase::Down {
            if self.touch.is_none() {
                self.cancel_drag(app);
                let hit = self.frame(app).and_then(|frame| frame.hit_test(at));
                self.touch = Some(Touch {
                    finger,
                    start: at,
                    last: at,
                    is_scrolling: false,
                    is_dragging: hit.is_some_and(|hit| hit.drags),
                    time: None,
                    is_undecided: false,
                });
                self.press(app, at, 1);
                self.start_drag(app, at, |id| app.touch_drags(id));
            }
            return;
        }
        let Some(touch) = self.touch.as_mut().filter(|touch| touch.finger == finger) else {
            return;
        };
        if self.dragging.is_some() {
            match phase {
                Phase::Moved => {
                    touch.last = at;
                    self.move_drag(app, at, TOUCH_SLOP);
                    return;
                }
                Phase::Up => {
                    self.drop_dragged(app, at);
                    // Se non si è mosso è un tocco.
                    self.send(app, UiEvent::PointerReleased(at));
                }
                _ => {
                    self.cancel_drag(app);
                }
            }
            self.touch = None;
            self.send(app, UiEvent::PointerLeft);
            return;
        }
        // Si è spostato e alzato nello stesso istante.
        touch.is_scrolling |= touch.is_undecided && phase != Phase::Moved;
        let distance = (at.x - touch.start.x).hypot(at.y - touch.start.y);
        if phase == Phase::Moved && !touch.is_dragging {
            let begins = !touch.is_scrolling && distance > self.pointing.allowed(TOUCH_SLOP);
            let pressed = self.interaction.pressed();
            if begins && touch.time.is_some() && pressed.is_some_and(|id| app.hold_drags(id)) {
                // Decide `touch_frame`, che conosce l'ora.
                touch.last = at;
                touch.is_undecided = true;
                return;
            }
            touch.is_scrolling |= begins;
            if touch.is_scrolling {
                let (start, moved) = (touch.start, touch.last.y - at.y);
                touch.last = at;
                if begins {
                    self.send(app, UiEvent::PointerLeft);
                }
                self.scroll(app, start, moved);
            }
            return;
        }
        let is_scrolling = touch.is_scrolling;
        match phase {
            Phase::Moved => {
                self.send(app, UiEvent::PointerMoved(at));
                return;
            }
            Phase::Up if !is_scrolling => {
                self.send(app, UiEvent::PointerReleased(at));
                self.tap_page(app, at);
            }
            _ => {}
        }
        self.touch = None;
        // Un dito sollevato non resta sopra a nulla.
        self.send(app, UiEvent::PointerLeft);
    }

    fn scroll(&mut self, app: &mut dyn Application, at: Point, amount: f32) {
        if let Some(id) = self.under(app, at)
            && let Some(at) = self.grid_cell(app, id, at)
        {
            self.grid_event(app, GridEvent::Scrolled { at, amount });
            return;
        }
        if self.scroll_page(app, at, Point { x: 0.0, y: amount }) {
            return;
        }
        let action = self
            .frame(app)
            .and_then(|frame| frame.scroll_at(at, amount));
        if let Some(action) = action {
            self.act(app, action);
        }
    }

    /// Vero se l'evento ha prodotto un'azione.
    fn send(&mut self, app: &mut dyn Application, event: UiEvent) -> bool {
        let Some(frame) = self.frame.take().or_else(|| self.arrange(app)) else {
            // Senza dimensioni non c'è nulla da premere, ma il focus della finestra va ricordato.
            let empty = Frame::new(&self.theme, Vec::new(), &self.engine);
            self.interaction.handle(&empty, event);
            return false;
        };
        let action = self.interaction.handle(&frame, event);
        self.frame = Some(frame);
        if let Some(action) = action {
            self.act(app, action);
        }
        action.is_some()
    }

    fn act(&mut self, app: &mut dyn Application, action: Action) {
        app.act(action);
        self.frame = None;
        self.take_request(app);
    }

    /// Porta in vista il componente che ha appena ricevuto il focus dalla tastiera.
    fn reveal(&mut self, app: &mut dyn Application) {
        self.frame(app);
        let focus = self.interaction.focus();
        if focus == self.focus {
            return;
        }
        self.focus = focus;
        let action = focus.and_then(|id| self.frame(app)?.reveal(id));
        if let Some(action) = action {
            self.act(app, action);
        }
    }

    /// La schermata attuale, disposta di nuovo se serve.
    fn frame(&mut self, app: &dyn Application) -> Option<&Frame> {
        if self.frame.is_none() {
            self.frame = self.arrange(app);
        }
        self.frame.as_ref()
    }

    fn arrange(&mut self, app: &dyn Application) -> Option<Frame> {
        let (size, _) = self.size?;
        let layers = app.layers(&self.theme, size.width() as f32, size.height() as f32);
        let frame = Frame::new(&self.theme, layers, &self.engine);
        self.interaction.sync(&frame);
        if let Some((request, id)) = app.wanted_focus()
            && request != self.focus_request
        {
            self.focus_request = request;
            self.interaction.set_focus(&frame, id);
        }
        Some(frame)
    }

    /// Porta l'immagine all'ultimo stato e restituisce le zone cambiate, in pixel. Senza dimensioni non c'è
    /// un'immagine.
    pub fn draw(&mut self, app: &dyn Application) -> Result<Vec<Area>, String> {
        let Some((size, scale)) = self.size else {
            return Ok(Vec::new());
        };
        self.frame(app);
        let Some(frame) = &self.frame else {
            return Ok(Vec::new());
        };
        let mut scene = frame.paint(&self.interaction);
        if self.is_clear {
            // Dietro alla superficie c'è solo ciò che aggiunge il servizio grafico, già sfocato.
            let commands = &mut scene.commands;
            commands.retain(|command| !matches!(command, Command::Backdrop { .. }));
        }
        let Theme {
            colors, materials, ..
        } = self.theme.theme;
        if self.picture.is_none() {
            let pixels = size.scaled(scale).ok_or("finestra troppo grande")?;
            self.picture = Some(Retained::new(
                if self.is_clear {
                    Background::Clear
                } else {
                    Background::Color(colors.surface.with_opacity(materials.window))
                },
                pixels.width(),
                pixels.height(),
                f32::from(scale.percent()) / 100.0,
            ));
        }
        match &mut self.picture {
            Some(picture) => picture.update(scene, &mut self.engine, &mut self.icons),
            None => Ok(Vec::new()),
        }
    }

    /// Pixel dell'immagine, dopo [`Self::draw`]: rosso, verde, blu e opacità.
    pub fn image(&self) -> Option<&Retained> {
        self.picture.as_ref()
    }

    /// Ciò che un lettore schermo può dire e raggiungere: ruolo, nome e stato di ogni componente. Non serve
    /// disegnare.
    pub fn semantics(&mut self, app: &dyn Application) -> Vec<SemanticNode> {
        self.state(app)
            .map(|(frame, interaction)| frame.semantics(interaction))
            .unwrap_or_default()
    }

    /// Ciò che il lettore dello schermo deve dire dopo gli ultimi eventi. `None` se è spento, se la finestra non riceve
    /// la tastiera o se non è cambiato nulla.
    pub fn take_description(&mut self, app: &dyn Application) -> Option<String> {
        if !self.is_read_aloud || self.narrator.is_none() {
            return None;
        }
        let nodes = self.semantics(app);
        self.narrator.as_mut()?.update(&nodes)
    }

    /// Componente indicato dal puntatore, o dalla tastiera, e dove si trova.
    pub fn pointed(&mut self, app: &dyn Application) -> Option<(WidgetId, Rect)> {
        let (frame, interaction) = self.state(app)?;
        let id = interaction.pointed()?;
        Some((id, frame.rect(id)?))
    }

    /// La schermata attuale con lo stato dei componenti.
    pub fn state(&mut self, app: &dyn Application) -> Option<(&Frame, &Interaction)> {
        self.frame(app)?;
        Some((self.frame.as_ref()?, &self.interaction))
    }

    /// Puntatore adatto a ciò che sta sotto.
    pub fn cursor(&mut self, app: &dyn Application) -> Cursor {
        if let Some(cursor) = self.page_cursor(app) {
            return cursor;
        }
        let at = self.pointer;
        if self.lifted.as_ref().is_some_and(|lifted| lifted.has_moved) {
            return if self.can_write_at(app, at) {
                Cursor::Arrow
            } else {
                Cursor::Forbidden
            };
        }
        let hit = self.frame(app).and_then(|frame| frame.hit_test(at));
        if hit.is_some_and(|hit| hit.edits) {
            Cursor::Text
        } else {
            Cursor::default()
        }
    }
}

/// In punti.
fn point(position: nova_display_protocol::Point) -> Point {
    let unit = nova_display_protocol::Point::UNIT as f32;
    Point {
        x: position.x as f32 / unit,
        y: position.y as f32 / unit,
    }
}
