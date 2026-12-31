//! Richieste del programma.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use nova_display_protocol::{Cargo, Cursor, Load, Scale, Size, Title, WindowId};

use crate::clipboard::{Copied, is_text};
use crate::drag::Drag;
use crate::input::Input;
use crate::objects::{DISPLAY, Global, LAST, MAX_OBJECTS, Object};
use crate::pixels::{Format, PIXEL, Picture, Rect, background};
use crate::surface::{Buffer, Pool, Positioner, Role, Shell, Surface, Window};
use crate::wire::{Arguments, Event, Malformed, Message, next};

/// Che cosa eseguire con il servizio grafico di NOVA OS, nell'ordine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open {
        window: WindowId,
        size: Size,
        minimum: Size,
        title: Title,
    },
    /// Il programma ha scelto altre dimensioni.
    Resize(WindowId, Size),
    SetTitle(WindowId, Title),
    /// Questa zona della finestra, in pixel, va ridisegnata con [`Server::draw`]. Può essere vuota: il programma vuole
    /// comunque sapere quando è il momento della prossima immagine.
    Present(WindowId, Rect),
    SetCursor(WindowId, Cursor),
    Close(WindowId),
    /// Il programma ha copiato un testo, da chiedergli con [`Server::collect`].
    Copy {
        source: u32,
        is_secret: bool,
    },
    /// Ciò che l'utente trascina può uscire dalla finestra, o non più.
    Carry(WindowId, Option<Cargo>),
    /// La finestra riceverebbe, o no, ciò che l'utente le trascina sopra.
    Accept(WindowId, bool),
    /// L'utente ha lasciato su un'altra applicazione il testo di questa sorgente, da chiedere con [`Server::collect`].
    /// Poi serve [`Server::finish_give`].
    Give(u32),
    /// L'utente ha lasciato qui qualcosa di un'altra applicazione, da scrivere nei file di [`Server::take_drop`].
    Receive(Load),
}

/// Legge la memoria del programma: file, posizione e destinazione. Falso se non è possibile.
pub type Reader<'a, F> = &'a dyn Fn(&F, u64, &mut [u8]) -> bool;

/// Errore che chiude la connessione: oggetto, codice e spiegazione per chi sviluppa il programma.
pub(crate) struct Failure {
    object: u32,
    code: u32,
    reason: &'static str,
}

/// Codici comuni, dell'oggetto `wl_display`.
const INVALID_OBJECT: u32 = 0;
const INVALID_METHOD: u32 = 1;
const NO_MEMORY: u32 = 2;

type Outcome<T = ()> = Result<T, Failure>;

/// Tra un'immagine e l'altra di chi non è visibile.
const FRAME_TIME: Duration = Duration::from_micros(16_667);
const MAX_LATE: usize = 1024;
/// Lato di un'immagine, al massimo.
const MAX_SIDE: i32 = 8192;
/// Superfici una dentro l'altra, al massimo.
const DEPTH: usize = 16;

/// Il servizio grafico, visto da un programma. `F` rappresenta un file condiviso con lui.
pub struct Server<F> {
    pub(crate) objects: BTreeMap<u32, (u32, Object<F>)>,
    pub(crate) surfaces: BTreeMap<u32, Surface>,
    received: Vec<u8>,
    files: VecDeque<F>,
    pub(crate) sent: Vec<u8>,
    pub(crate) sent_files: VecDeque<F>,
    pub(crate) actions: VecDeque<Action>,
    pub(crate) input: Input,
    serial: u32,
    last_window: u32,
    scale: Scale,
    pub(crate) now: Duration,
    /// Dopo un errore non si ascolta più nulla.
    is_broken: bool,
    /// File per le descrizioni della tastiera, che crea chi usa il servizio.
    pub(crate) wants_keymap: Vec<u32>,
    /// Ciò che il programma ha copiato, finché nessun altro copia.
    pub(crate) selection: Option<u32>,
    /// Numero dell'ultima offerta degli appunti.
    pub(crate) last_offer: u32,
    pub(crate) pastes: VecDeque<F>,
    /// Attese di chi disegna senza essere visibile, con il momento in cui finiscono.
    late: VecDeque<(Duration, u32)>,
    pub(crate) drag: Option<Drag>,
    pub(crate) takes_files: bool,
    /// File in cui il programma attende ciò che gli passa sopra, e se l'utente glielo ha lasciato.
    pub(crate) drops: VecDeque<F>,
    pub(crate) has_landed: bool,
}

impl Failure {
    pub(crate) fn new(object: u32, code: u32, reason: &'static str) -> Self {
        Self {
            object,
            code,
            reason,
        }
    }
}

impl From<Malformed> for Failure {
    fn from(_: Malformed) -> Self {
        Self::new(DISPLAY, INVALID_METHOD, "argomenti errati")
    }
}

fn unknown(object: u32) -> Failure {
    Failure::new(object, INVALID_METHOD, "richiesta sconosciuta")
}

impl<F> Default for Server<F> {
    fn default() -> Self {
        Self {
            objects: BTreeMap::from([(DISPLAY, (1, Object::Display))]),
            surfaces: BTreeMap::new(),
            received: Vec::new(),
            files: VecDeque::new(),
            sent: Vec::new(),
            sent_files: VecDeque::new(),
            actions: VecDeque::new(),
            input: Input::default(),
            serial: 0,
            last_window: 0,
            scale: Scale::NORMAL,
            now: Duration::ZERO,
            is_broken: false,
            wants_keymap: Vec::new(),
            selection: None,
            last_offer: LAST,
            pastes: VecDeque::new(),
            late: VecDeque::new(),
            drag: None,
            takes_files: false,
            drops: VecDeque::new(),
            has_landed: false,
        }
    }
}

impl<F> Server<F> {
    /// Byte e file inviati dal programma. `now` è il tempo dall'avvio.
    pub fn receive(
        &mut self,
        data: &[u8],
        files: impl IntoIterator<Item = F>,
        now: Duration,
        reader: Reader<'_, F>,
    ) {
        self.now = now;
        self.files.extend(files);
        if self.is_broken {
            return;
        }
        self.received.extend(data);
        loop {
            let result = match next(&mut self.received) {
                Ok(Some(message)) => self.answer(&message, reader),
                Ok(None) => return,
                Err(malformed) => Err(malformed.into()),
            };
            if let Err(failure) = result {
                self.fail(&failure);
                return;
            }
        }
    }

    fn fail(&mut self, failure: &Failure) {
        self.is_broken = true;
        self.received.clear();
        self.files.clear();
        let event = Event::new(DISPLAY, 0).number(failure.object);
        self.send(event.number(failure.code).text(failure.reason));
    }

    /// Vero dopo un errore del programma: ciò che resta da inviare lo spiega, poi la connessione è finita.
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.is_broken
    }

    #[must_use]
    pub fn has_output(&self) -> bool {
        !self.sent.is_empty()
    }

    /// Byte e file da consegnare al programma, al massimo `limit` byte. I file accompagnano i primi.
    pub fn take_output(&mut self, limit: usize) -> (Vec<u8>, VecDeque<F>) {
        let count = limit.min(self.sent.len());
        if count == 0 {
            return Default::default();
        }
        let rest = self.sent.split_off(count);
        let data = core::mem::replace(&mut self.sent, rest);
        (data, core::mem::take(&mut self.sent_files))
    }

    pub fn take_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    pub(crate) fn send(&mut self, event: Event) {
        event.push_to(&mut self.sent);
    }

    pub(crate) fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    /// Oggetti di un tipo, con la loro versione.
    pub(crate) fn objects_like(&self, is_wanted: impl Fn(&Object<F>) -> bool) -> Vec<(u32, u32)> {
        let objects = self.objects.iter();
        objects
            .filter(|(_, (_, object))| is_wanted(object))
            .map(|(id, (version, _))| (*id, *version))
            .collect()
    }

    fn create(&mut self, id: u32, version: u32, object: Object<F>) -> Outcome {
        if id == 0 || id > LAST || self.objects.contains_key(&id) {
            return Err(Failure::new(DISPLAY, INVALID_OBJECT, "numero già usato"));
        }
        if self.objects.len() >= MAX_OBJECTS {
            return Err(Failure::new(DISPLAY, NO_MEMORY, "troppi oggetti"));
        }
        self.objects.insert(id, (version, object));
        Ok(())
    }

    fn remove(&mut self, id: u32) {
        if self.objects.remove(&id).is_some() {
            self.send(Event::new(DISPLAY, 1).number(id));
        }
    }

    /// Un oggetto usa e getta: si comunica l'evento e scompare.
    pub(crate) fn finish_callback(&mut self, id: u32, value: u32) {
        self.send(Event::new(id, 0).number(value));
        self.send(Event::new(DISPLAY, 1).number(id));
    }

    pub(crate) fn milliseconds(&self) -> u32 {
        self.now.as_millis() as u32
    }

    fn surface(&mut self, id: u32) -> Outcome<&mut Surface> {
        let surface = self.surfaces.get_mut(&id);
        surface.ok_or(Failure::new(DISPLAY, INVALID_OBJECT, "superficie assente"))
    }

    fn file(&mut self) -> Outcome<F> {
        let file = self.files.pop_front();
        file.ok_or(Failure::new(DISPLAY, INVALID_METHOD, "file mancante"))
    }

    fn answer(&mut self, message: &Message, reader: Reader<'_, F>) -> Outcome {
        let id = message.object;
        let Some((version, object)) = self.objects.get(&id) else {
            return Err(Failure::new(DISPLAY, INVALID_OBJECT, "oggetto assente"));
        };
        let version = *version;
        let mut arguments = Arguments(&message.arguments);
        let arguments = &mut arguments;
        let code = message.code;
        match object {
            Object::Display => self.answer_display(code, arguments),
            Object::Registry => self.bind(id, code, arguments),
            Object::Compositor => match code {
                0 => {
                    let new = arguments.number()?;
                    self.create(new, version, Object::Surface)?;
                    self.surfaces.insert(new, Surface::default());
                    Ok(())
                }
                1 => self.create(arguments.number()?, version, Object::Region(Vec::new())),
                _ => Err(unknown(id)),
            },
            Object::Region(_) => self.change_region(id, code, arguments),
            Object::Surface => self.answer_surface(id, code, arguments, reader),
            Object::Subcompositor => match code {
                0 => {
                    self.remove(id);
                    Ok(())
                }
                1 => {
                    let [new, surface, parent] = arguments.numbers()?;
                    self.add_part(id, new, surface, parent)
                }
                _ => Err(unknown(id)),
            },
            &Object::Part(surface) => self.change_part(id, surface, code, arguments),
            Object::SharedMemory if code == 0 => {
                let new = arguments.number()?;
                let length = u64::try_from(arguments.signed()?).unwrap_or(0);
                let file = self.file()?;
                if length == 0 {
                    return Err(Failure::new(id, 1, "dimensione errata"));
                }
                let length = Cell::new(length);
                self.create(new, version, Object::Pool(Rc::new(Pool { file, length })))
            }
            Object::Pool(pool) => {
                let pool = Rc::clone(pool);
                self.answer_pool(id, &pool, code, arguments)
            }
            Object::Seat => match code {
                0 => self.create(arguments.number()?, version, Object::Pointer),
                1 => {
                    let new = arguments.number()?;
                    self.create(new, version, Object::Keyboard)?;
                    self.add_keyboard(new, version);
                    Ok(())
                }
                2 => self.create(arguments.number()?, version, Object::Touch),
                3 => {
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::Pointer => match code {
                0 => {
                    let [_, surface, _, _] = arguments.numbers()?;
                    if let Some(surface) = self.surfaces.get_mut(&surface) {
                        surface.role = Role::Cursor;
                    }
                    let cursor = if surface == 0 {
                        Cursor::Hidden
                    } else {
                        Cursor::Arrow
                    };
                    self.set_cursor(cursor);
                    Ok(())
                }
                1 => {
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::Shape if code == 1 => {
                let [_, shape] = arguments.numbers()?;
                self.set_cursor(shape_cursor(shape));
                Ok(())
            }
            Object::WindowBase => match code {
                1 => self.create(
                    arguments.number()?,
                    version,
                    Object::Positioner(Positioner::default()),
                ),
                2 => {
                    let [new, surface] = arguments.numbers()?;
                    let state = self.surface(surface)?;
                    if state.shell.is_some() || state.role != Role::None {
                        return Err(Failure::new(id, 0, "superficie già usata"));
                    }
                    state.shell = Some(Shell {
                        surface: new,
                        ..Shell::default()
                    });
                    self.create(new, version, Object::WindowSurface(surface))
                }
                // Risposta a una domanda che qui non si fa mai.
                3 => Ok(()),
                0 => {
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::Positioner(_) => self.change_positioner(id, code, arguments),
            &Object::WindowSurface(surface) => {
                self.answer_window_surface(id, version, surface, code, arguments)
            }
            &Object::Window(surface) => self.answer_window(id, surface, code, arguments),
            &Object::Popup(surface) => match code {
                0 => {
                    self.close_popup(surface);
                    self.remove(id);
                    Ok(())
                }
                1 => {
                    if let Role::Popup { is_grabbing, .. } = &mut self.surface(surface)?.role {
                        *is_grabbing = true;
                    }
                    self.move_focus();
                    Ok(())
                }
                2 => {
                    let [positioner, token] = arguments.numbers()?;
                    self.send(Event::new(id, 2).number(token));
                    self.place_popup(surface, positioner)
                }
                _ => Err(unknown(id)),
            },
            Object::DecorationManager if code == 1 => {
                let [new, window] = arguments.numbers()?;
                self.create(new, version, Object::Decoration(window))?;
                self.decorate(new);
                Ok(())
            }
            // Il titolo e i bordi li disegna sempre NOVA OS, qualunque cosa chieda il programma.
            &Object::Decoration(window) if code == 1 || code == 2 => {
                self.decorate(id);
                if let Some((_, Object::Window(surface))) = self.objects.get(&window) {
                    let surface = *surface;
                    self.configure(surface);
                }
                Ok(())
            }
            Object::FrameManager if code == 0 => {
                let [new, _] = arguments.numbers()?;
                self.create(new, version, Object::Frame)?;
                self.decorate(new);
                Ok(())
            }
            // GTK ripete la richiesta finché la risposta non è quella che si aspetta: qui conta solo fermarlo, perché
            // il titolo lo disegna comunque NOVA OS.
            Object::Frame if code == 1 => {
                let wanted = arguments.number()?;
                self.send(Event::new(id, 0).number(wanted));
                Ok(())
            }
            Object::ShapeManager if code == 1 || code == 2 => {
                self.create(arguments.number()?, version, Object::Shape)
            }
            Object::DataManager => match code {
                0 => {
                    let source = Object::DataSource(Copied::default());
                    self.create(arguments.number()?, version, source)
                }
                1 => {
                    let new = arguments.number()?;
                    self.create(new, version, Object::DataDevice)?;
                    if self.input.focused.is_some() {
                        self.offer_to(new, version);
                    }
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::DataSource(_) => match code {
                0 => {
                    let format = arguments.text()?;
                    if let Some((_, Object::DataSource(copied))) = self.objects.get_mut(&id) {
                        copied.add(format);
                    }
                    Ok(())
                }
                1 => {
                    self.selection.take_if(|selection| *selection == id);
                    self.remove(id);
                    self.forget_dragged(id);
                    Ok(())
                }
                2 => {
                    let actions = arguments.number()?;
                    if let Some((_, Object::DataSource(copied))) = self.objects.get_mut(&id) {
                        copied.actions = actions;
                    }
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::DataOffer => match code {
                1 => {
                    let format = arguments.text()?;
                    let file = self.file()?;
                    if is_text(format) {
                        self.pastes.push_back(file);
                    }
                    Ok(())
                }
                2 => {
                    // Il numero è del servizio: il programma non deve riaverlo.
                    self.objects.remove(&id);
                    Ok(())
                }
                0 | 3 | 4 => Ok(()),
                _ => Err(unknown(id)),
            },
            Object::ControlManager => match code {
                0 => {
                    let source = Object::ControlSource(Copied::default());
                    self.create(arguments.number()?, version, source)
                }
                1 => {
                    let new = arguments.number()?;
                    self.create(new, version, Object::ControlDevice)?;
                    self.offer_to_control(new, version);
                    Ok(())
                }
                2 => {
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::ControlSource(_) => match code {
                0 => {
                    let format = arguments.text()?;
                    if let Some((_, Object::ControlSource(copied))) = self.objects.get_mut(&id) {
                        copied.add(format);
                    }
                    Ok(())
                }
                1 => {
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::ControlDevice => match code {
                0 => {
                    let source = arguments.number()?;
                    self.select_from_control(source);
                    Ok(())
                }
                1 => {
                    self.remove(id);
                    Ok(())
                }
                2 => {
                    // Il testo selezionato non si offre agli altri programmi.
                    let source = arguments.number()?;
                    self.finish_copy(source);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::ControlOffer => match code {
                0 => {
                    let format = arguments.text()?;
                    let file = self.file()?;
                    if is_text(format) {
                        self.pastes.push_back(file);
                    }
                    Ok(())
                }
                1 => {
                    self.objects.remove(&id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::DragOffer(_) => match code {
                0 => {
                    let _serial = arguments.number()?;
                    self.accept(id, arguments.optional_text()?);
                    Ok(())
                }
                1 => {
                    let format = arguments.text()?;
                    let file = self.file()?;
                    self.request_dragged(id, format, file);
                    Ok(())
                }
                2 => {
                    self.remove_offer(id);
                    Ok(())
                }
                3 => {
                    self.finish_offer(id, true);
                    Ok(())
                }
                4 => {
                    let [actions, preferred] = arguments.numbers()?;
                    self.set_offer_actions(id, actions, preferred);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            Object::DataDevice => match code {
                0 => {
                    let [source, _origin, icon] = arguments.numbers()?;
                    self.start_drag(id, source, icon)
                }
                1 => {
                    let source = arguments.number()?;
                    self.select(source);
                    Ok(())
                }
                2 => {
                    self.forget_dragged(id);
                    self.remove(id);
                    Ok(())
                }
                _ => Err(unknown(id)),
            },
            // Per tutti gli altri l'unica richiesta è di eliminarli, e non sempre con lo stesso codice.
            Object::Keyboard
            | Object::Touch
            | Object::Output
            | Object::Buffer(_)
            | Object::Decoration(_)
            | Object::DecorationManager
            | Object::Frame
            | Object::ShapeManager
            | Object::Shape
                if code == 0 =>
            {
                self.remove(id);
                Ok(())
            }
            _ => Err(unknown(id)),
        }
    }

    fn answer_display(&mut self, code: u16, arguments: &mut Arguments<'_>) -> Outcome {
        let new = arguments.number()?;
        match code {
            0 => {
                if new == 0 || new > LAST || self.objects.contains_key(&new) {
                    return Err(Failure::new(DISPLAY, INVALID_OBJECT, "numero già usato"));
                }
                self.finish_callback(new, self.serial);
                Ok(())
            }
            1 => {
                self.create(new, 1, Object::Registry)?;
                for (number, global) in (1..).zip(Global::ALL) {
                    let (name, version) = global.interface();
                    let event = Event::new(new, 0).number(number).text(name);
                    self.send(event.number(version));
                }
                Ok(())
            }
            _ => Err(unknown(DISPLAY)),
        }
    }

    fn bind(&mut self, id: u32, code: u16, arguments: &mut Arguments<'_>) -> Outcome {
        if code != 0 {
            return Err(unknown(id));
        }
        let number = arguments.number()?;
        let interface = arguments.text()?;
        let [version, new] = arguments.numbers()?;
        let global = (number as usize).checked_sub(1);
        let global = global.and_then(|index| Global::ALL.get(index)).copied();
        let global = global.filter(|global| {
            let (name, last) = global.interface();
            name.as_bytes() == interface && (1..=last).contains(&version)
        });
        let global = global.ok_or(Failure::new(id, 0, "servizio assente"))?;
        self.create(new, version, global.object())?;
        match global {
            Global::SharedMemory => {
                for format in Format::ALL {
                    self.send(Event::new(new, 0).number(format as u32));
                }
            }
            Global::Seat => {
                const POINTER_KEYBOARD_TOUCH: u32 = 7;
                self.send(Event::new(new, 0).number(POINTER_KEYBOARD_TOUCH));
                if version >= 2 {
                    self.send(Event::new(new, 1).text("nova"));
                }
            }
            Global::Output => self.describe_screen(new, version),
            Global::FrameManager => self.decorate(new),
            _ => {}
        }
        Ok(())
    }

    /// Lo schermo, come se fosse grande quanto le finestre più grandi: un programma non ha bisogno di sapere altro.
    fn describe_screen(&mut self, output: u32, version: u32) {
        const SIZE: (i32, i32) = (1920, 1080);
        const CURRENT: u32 = 1;
        let factor = self.factor();
        let place = [0; 5]
            .into_iter()
            .fold(Event::new(output, 0), Event::signed);
        self.send(place.text("NOVA OS").text("schermo").signed(0));
        let mode = Event::new(output, 1).number(CURRENT);
        let mode = mode.signed(SIZE.0 * factor).signed(SIZE.1 * factor);
        self.send(mode.signed(60_000));
        if version >= 2 {
            self.send(Event::new(output, 3).signed(factor));
            self.send(Event::new(output, 2));
        }
    }

    /// Ingrandimento per il programma, che conosce solo numeri interi: meglio ridurre un'immagine che ingrandirla.
    fn factor(&self) -> i32 {
        i32::from(self.scale.percent().div_ceil(100))
    }

    /// NOVA OS ha cambiato l'ingrandimento.
    fn set_scale(&mut self, scale: Scale) {
        let old = self.factor();
        self.scale = scale;
        if self.factor() != old {
            for (output, version) in self.objects_like(|object| matches!(object, Object::Output)) {
                self.describe_screen(output, version);
            }
        }
    }

    fn change_region(&mut self, id: u32, code: u16, arguments: &mut Arguments<'_>) -> Outcome {
        const MAX: usize = 1024;
        if code == 0 {
            self.remove(id);
            return Ok(());
        }
        let area = Rect::new(arguments.numbers()?.map(u32::cast_signed));
        match self.objects.get_mut(&id) {
            Some((_, Object::Region(region))) if code <= 2 && region.len() < MAX => {
                region.push((code == 1, area));
                Ok(())
            }
            _ => Err(unknown(id)),
        }
    }

    fn answer_pool(
        &mut self,
        id: u32,
        pool: &Rc<Pool<F>>,
        code: u16,
        arguments: &mut Arguments<'_>,
    ) -> Outcome {
        const INVALID_FORMAT: u32 = 0;
        const INVALID_SIZE: u32 = 1;
        match code {
            0 => {
                let new = arguments.number()?;
                let [offset, width, height, stride] = arguments.numbers()?.map(u32::cast_signed);
                let format = arguments.number()?;
                let wrong = Failure::new(id, INVALID_SIZE, "immagine fuori dalla memoria");
                if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
                    return Err(wrong);
                }
                let (Ok(offset), Ok(stride)) = (u64::try_from(offset), u64::try_from(stride))
                else {
                    return Err(wrong);
                };
                let end = offset + stride * height as u64;
                if stride < width as u64 * PIXEL as u64 || end > pool.length.get() {
                    return Err(wrong);
                }
                let format = Format::ALL.get(format as usize);
                let buffer = Buffer {
                    pool: Rc::clone(pool),
                    offset,
                    width,
                    height,
                    stride,
                    format: *format.ok_or(Failure::new(id, INVALID_FORMAT, "formato assente"))?,
                };
                self.create(new, 1, Object::Buffer(Rc::new(buffer)))
            }
            1 => {
                self.remove(id);
                Ok(())
            }
            2 => {
                let length = u64::try_from(arguments.signed()?).unwrap_or(0);
                if length < pool.length.get() {
                    return Err(Failure::new(
                        id,
                        INVALID_SIZE,
                        "la memoria può solo crescere",
                    ));
                }
                pool.length.set(length);
                Ok(())
            }
            _ => Err(unknown(id)),
        }
    }

    fn answer_surface(
        &mut self,
        id: u32,
        code: u16,
        arguments: &mut Arguments<'_>,
        reader: Reader<'_, F>,
    ) -> Outcome {
        const MAX_CALLBACKS: usize = 256;
        match code {
            0 => {
                self.drop_surface(id);
                self.remove(id);
                return Ok(());
            }
            1 => {
                let buffer = arguments.number()?;
                let offset = arguments.numbers()?.map(u32::cast_signed);
                self.surface(id)?.pending.buffer = Some(buffer);
                self.shift(id, offset)?;
            }
            2 | 9 => {
                let area = Rect::new(arguments.numbers()?.map(u32::cast_signed));
                let pending = &mut self.surface(id)?.pending;
                let damage = if code == 2 {
                    &mut pending.damage
                } else {
                    &mut pending.buffer_damage
                };
                *damage = damage.joined(area);
            }
            3 => {
                let callback = arguments.number()?;
                if callback == 0 || callback > LAST || self.objects.contains_key(&callback) {
                    return Err(Failure::new(DISPLAY, INVALID_OBJECT, "numero già usato"));
                }
                let callbacks = &mut self.surface(id)?.pending.callbacks;
                if callbacks.len() >= MAX_CALLBACKS {
                    return Err(Failure::new(DISPLAY, NO_MEMORY, "troppe attese"));
                }
                callbacks.push(callback);
            }
            // Le parti opache servono solo a disegnare più in fretta.
            4 => {}
            10 => {
                let offset = arguments.numbers()?.map(u32::cast_signed);
                self.shift(id, offset)?;
            }
            5 => {
                let region = match arguments.number()? {
                    0 => None,
                    region => match self.objects.get(&region) {
                        Some((_, Object::Region(region))) => Some(region.clone()),
                        _ => return Err(Failure::new(id, INVALID_OBJECT, "regione assente")),
                    },
                };
                self.surface(id)?.pending.input = Some(region);
            }
            6 => return self.commit(id, reader),
            7 => {
                if arguments.number()? != 0 {
                    return Err(Failure::new(id, 1, "orientamento non disponibile"));
                }
            }
            8 => {
                let scale = arguments.signed()?;
                if !(1..=16).contains(&scale) {
                    return Err(Failure::new(id, 0, "ingrandimento errato"));
                }
                self.surface(id)?.pending.scale = Some(scale);
            }
            _ => return Err(unknown(id)),
        }
        Ok(())
    }

    /// Sposta l'immagine rispetto a prima. Conta solo per quella che segue il puntatore.
    fn shift(&mut self, id: u32, [x, y]: [i32; 2]) -> Outcome {
        self.surface(id)?.pending.offset = (x, y);
        Ok(())
    }

    /// Ciò che il programma ha preparato diventa visibile.
    fn commit(&mut self, id: u32, reader: Reader<'_, F>) -> Outcome {
        let pending = core::mem::take(&mut self.surface(id)?.pending);
        let buffer = match pending.buffer {
            None => None,
            Some(0) => Some(None),
            Some(number) => match self.objects.get(&number) {
                Some((_, Object::Buffer(buffer))) => Some(Some((number, Rc::clone(buffer)))),
                _ => return Err(Failure::new(id, INVALID_OBJECT, "immagine assente")),
            },
        };
        let surface = self.surface(id)?;
        let old_size = surface.size();
        if let Some(scale) = pending.scale {
            surface.scale = scale;
        }
        if let Some(geometry) = pending.geometry {
            surface.geometry = Some(geometry);
        }
        if let Some(input) = pending.input {
            surface.input = input;
        }
        surface.callbacks.extend(pending.callbacks);
        let (x, y) = pending.offset;
        let is_moved = (x, y) != (0, 0);
        surface.offset.0 = surface.offset.0.saturating_add(x);
        surface.offset.1 = surface.offset.1.saturating_add(y);
        let mut damage = pending.damage;
        let factor = surface.scale;
        if !pending.buffer_damage.is_empty() {
            let area = pending.buffer_damage;
            let start = |value: i32| value.div_euclid(factor);
            let end = |value: i32| value.saturating_add(factor - 1).div_euclid(factor);
            let (x, y) = (start(area.x), start(area.y));
            damage = damage.joined(Rect::new([
                x,
                y,
                end(area.right()).saturating_sub(x),
                end(area.bottom()).saturating_sub(y),
            ]));
        }
        let mut released = None;
        match buffer {
            None => {}
            Some(None) => {
                surface.picture = None;
                damage = Rect::sized(MAX_SIDE, MAX_SIDE);
            }
            Some(Some((number, buffer))) => {
                let is_copied = copy_picture(surface, &buffer, &mut damage, reader);
                is_copied.map_err(|reason| Failure::new(id, NO_MEMORY, reason))?;
                released = Some(number);
            }
        }
        if surface.size() != old_size {
            damage = Rect::sized(MAX_SIDE, MAX_SIDE);
        }
        if let Some(number) = released {
            // L'immagine è già copiata: il programma può riusarne subito la memoria.
            self.send(Event::new(number, 0));
        }
        if is_moved && self.is_dragged(id) {
            self.place_icon();
        }
        self.show(id, damage)
    }

    /// Dopo un cambiamento: apre la finestra o la ridisegna. Chi non è visibile prosegue al ritmo di uno schermo: con una
    /// risposta immediata un puntatore animato occuperebbe tutto il tempo del programma.
    fn show(&mut self, id: u32, damage: Rect) -> Outcome {
        let surface = self.surface(id)?;
        let has_picture = surface.picture.is_some();
        let geometry = surface.window_geometry();
        let is_first = match &mut surface.shell {
            Some(shell) if shell.role != 0 && !shell.is_configured => {
                shell.is_configured = true;
                true
            }
            _ => false,
        };
        if is_first {
            self.configure(id);
        }
        let surface = self.surface(id)?;
        if let Role::Window(window) = &mut surface.role {
            let size = Size::new(geometry.width as u32, geometry.height as u32);
            if has_picture && !window.is_open {
                let size = size.ok_or(Failure::new(id, 0, "finestra vuota"))?;
                window.is_open = true;
                window.asked = Some((geometry.width, geometry.height));
                let action = Action::Open {
                    window: window.id,
                    size,
                    minimum: window.minimum.unwrap_or(size_of_smallest()),
                    title: window.title,
                };
                self.actions.push_back(action);
            } else if !has_picture && window.is_open {
                self.close_window(id);
            } else if let (Some((place, _)), Some(size)) = (window.place, size)
                && place != size
                && window.asked != Some((geometry.width, geometry.height))
            {
                window.asked = Some((geometry.width, geometry.height));
                let action = Action::Resize(window.id, size);
                self.actions.push_back(action);
            }
        }
        match self.window_of(id) {
            Some((window, x, y)) => self.damage(window, damage.moved(x, y)),
            None => {
                let callbacks = core::mem::take(&mut self.surface(id)?.callbacks);
                // Una finestra che si sta aprendo risponde dopo la prima immagine.
                if matches!(&self.surface(id)?.role, Role::Window(window) if window.is_open) {
                    self.surface(id)?.callbacks = callbacks;
                } else {
                    let time = self.now + FRAME_TIME;
                    let late = callbacks.into_iter().map(|callback| (time, callback));
                    self.late.extend(late);
                    while self.late.len() > MAX_LATE {
                        if let Some((_, callback)) = self.late.pop_front() {
                            self.finish_callback(callback, self.milliseconds());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// La finestra visibile che contiene una superficie, e la posizione della superficie al suo interno, in punti.
    pub(crate) fn window_of(&self, id: u32) -> Option<(u32, i32, i32)> {
        let (mut x, mut y) = (0_i32, 0_i32);
        let mut current = id;
        for _ in 0..DEPTH {
            let surface = self.surfaces.get(&current)?;
            if let Role::Window(window) = &surface.role {
                let geometry = surface.window_geometry();
                let place = (
                    current,
                    x.saturating_sub(geometry.x),
                    y.saturating_sub(geometry.y),
                );
                return window.place.map(|_| place);
            }
            x = x.saturating_add(surface.position.0);
            y = y.saturating_add(surface.position.1);
            current = surface.parent()?;
        }
        None
    }

    /// Una zona di una finestra è cambiata, in punti.
    pub(crate) fn damage(&mut self, window: u32, area: Rect) {
        let Some(Role::Window(window)) = self.surfaces.get(&window).map(|surface| &surface.role)
        else {
            return;
        };
        let Some((size, scale)) = window.place else {
            return;
        };
        let area = area.within(Rect::sized(size.width() as i32, size.height() as i32));
        let area = area.scaled(scale.percent().into());
        let pixels = size.scaled(scale).unwrap_or(size);
        let area = area.within(Rect::sized(pixels.width() as i32, pixels.height() as i32));
        let id = window.id;
        if let Some(Action::Present(last, old)) = self.actions.back_mut()
            && *last == id
        {
            *old = old.joined(area);
            return;
        }
        self.actions.push_back(Action::Present(id, area));
    }

    /// Superfici di una finestra dalla più lontana, con la loro posizione.
    pub(crate) fn layers(&self, window: u32) -> Vec<(u32, i32, i32)> {
        fn add(
            surfaces: &BTreeMap<u32, Surface>,
            id: u32,
            (x, y): (i32, i32),
            depth: usize,
            layers: &mut Vec<(u32, i32, i32)>,
        ) {
            let Some(surface) = surfaces.get(&id) else {
                return;
            };
            if depth == 0 || surface.picture.is_none() {
                return;
            }
            let add_all = |children: &[u32], layers: &mut Vec<_>| {
                for child in children {
                    if let Some(part) = surfaces.get(child) {
                        let (left, top) = part.position;
                        let place = (x.saturating_add(left), y.saturating_add(top));
                        add(surfaces, *child, place, depth - 1, layers);
                    }
                }
            };
            add_all(&surface.below, layers);
            layers.push((id, x, y));
            add_all(&surface.above, layers);
        }
        let mut layers = Vec::new();
        if let Some(surface) = self.surfaces.get(&window) {
            let geometry = surface.window_geometry();
            let origin = (-geometry.x, -geometry.y);
            add(&self.surfaces, window, origin, DEPTH, &mut layers);
        }
        layers
    }

    pub(crate) fn find_window(&self, id: WindowId) -> Option<u32> {
        let mut surfaces = self.surfaces.iter();
        let found = surfaces
            .find(|(_, surface)| matches!(&surface.role, Role::Window(window) if window.id == id));
        found.map(|(surface, _)| *surface)
    }

    /// Disegna una zona di una finestra, in pixel. `write` riceve colonna, riga e pixel consecutivi.
    pub fn draw(&self, window: WindowId, area: Rect, mut write: impl FnMut(u32, u32, &[u8])) {
        let Some(surface) = self.find_window(window) else {
            return;
        };
        let Some(Role::Window(state)) = self.surfaces.get(&surface).map(|surface| &surface.role)
        else {
            return;
        };
        let Some((_, scale)) = state.place else {
            return;
        };
        if area.is_empty() || area.x < 0 || area.y < 0 {
            return;
        }
        let percent = i32::from(scale.percent());
        let layers: Vec<_> = self
            .layers(surface)
            .into_iter()
            .filter_map(|(id, x, y)| {
                let surface = self.surfaces.get(&id)?;
                let (width, height) = surface.size();
                let picture = surface.picture.as_ref()?;
                let mut place = Rect::new([x, y, width, height]).scaled(percent);
                if percent == 100 * surface.scale {
                    // Un'immagine già della misura giusta non va adattata, nemmeno di un pixel.
                    (place.width, place.height) = (picture.width, picture.height);
                }
                Some((picture, place))
            })
            .collect();
        let empty = background(area.width as usize);
        let mut row = empty.clone();
        for y in area.y..area.bottom() {
            row.copy_from_slice(&empty);
            for (picture, place) in &layers {
                picture.draw(*place, y, area.x, &mut row);
            }
            write(area.x as u32, y as u32, &row);
        }
    }

    fn add_part(&mut self, id: u32, new: u32, surface: u32, parent: u32) -> Outcome {
        self.surface(parent)?;
        let is_inside = self.chain(parent).contains(&surface);
        let state = self.surface(surface)?;
        if state.role != Role::None || is_inside {
            return Err(Failure::new(id, 0, "superficie già usata"));
        }
        state.role = Role::Part { parent };
        self.surface(parent)?.above.push(surface);
        self.create(new, 1, Object::Part(surface))
    }

    /// Una superficie e tutte quelle che la contengono.
    pub(crate) fn chain(&self, id: u32) -> Vec<u32> {
        let mut chain = Vec::from([id]);
        while let Some(parent) = chain
            .last()
            .and_then(|last| self.surfaces.get(last))
            .and_then(Surface::parent)
            .filter(|_| chain.len() < DEPTH)
        {
            chain.push(parent);
        }
        chain
    }

    fn change_part(
        &mut self,
        id: u32,
        surface: u32,
        code: u16,
        arguments: &mut Arguments<'_>,
    ) -> Outcome {
        match code {
            0 => {
                self.detach(surface);
                self.remove(id);
            }
            1 => {
                let [x, y] = arguments.numbers()?.map(u32::cast_signed);
                if let Some(surface) = self.surfaces.get_mut(&surface) {
                    surface.position = (x, y);
                }
                self.damage_whole(surface);
            }
            2 | 3 => {
                let sibling = arguments.number()?;
                self.restack(surface, sibling, code == 2)
                    .ok_or(Failure::new(id, 0, "superficie non vicina"))?;
                self.damage_whole(surface);
            }
            // Ogni parte cambia quando il programma la conferma.
            4 | 5 => {}
            _ => return Err(unknown(id)),
        }
        Ok(())
    }

    /// Mette una parte subito sopra o sotto un'altra, o la superficie che le contiene.
    fn restack(&mut self, id: u32, sibling: u32, is_above: bool) -> Option<()> {
        let parent_id = self.surfaces.get(&id)?.parent()?;
        let parent = self.surfaces.get_mut(&parent_id)?;
        let is_known = sibling == parent_id
            || parent.below.contains(&sibling)
            || parent.above.contains(&sibling);
        if !is_known || sibling == id {
            return None;
        }
        parent.below.retain(|child| *child != id);
        parent.above.retain(|child| *child != id);
        if sibling == parent_id {
            if is_above {
                parent.above.insert(0, id);
            } else {
                parent.below.push(id);
            }
            return Some(());
        }
        for list in [&mut parent.below, &mut parent.above] {
            if let Some(position) = list.iter().position(|child| *child == sibling) {
                list.insert(position + usize::from(is_above), id);
            }
        }
        Some(())
    }

    pub(crate) fn damage_whole(&mut self, id: u32) {
        if let Some((window, ..)) = self.window_of(id) {
            self.damage(window, Rect::sized(MAX_SIDE, MAX_SIDE));
        }
    }

    /// Toglie una superficie da quella che la contiene.
    pub(crate) fn detach(&mut self, id: u32) {
        self.damage_whole(id);
        let parent = self.surfaces.get(&id).and_then(Surface::parent);
        if let Some(parent) = parent.and_then(|parent| self.surfaces.get_mut(&parent)) {
            parent.below.retain(|child| *child != id);
            parent.above.retain(|child| *child != id);
        }
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.role = Role::None;
        }
    }

    fn close_popup(&mut self, id: u32) {
        self.detach(id);
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.shell = surface.shell.map(|shell| Shell {
                role: 0,
                is_configured: false,
                ..shell
            });
        }
        self.move_focus();
    }

    fn close_window(&mut self, id: u32) {
        if let Some(Role::Window(window)) = self.surfaces.get(&id).map(|surface| &surface.role) {
            self.forget_dragging_window(window.id);
        }
        let last = &mut self.last_window;
        if let Some(Role::Window(window)) =
            self.surfaces.get_mut(&id).map(|surface| &mut surface.role)
            && window.is_open
        {
            self.actions.push_back(Action::Close(window.id));
            // Un numero non si usa due volte.
            *last += 1;
            **window = Window {
                id: WindowId(*last),
                is_open: false,
                place: None,
                asked: None,
                is_focused: false,
                ..(**window).clone()
            };
        }
        self.move_focus();
    }

    fn drop_surface(&mut self, id: u32) {
        self.close_window(id);
        self.detach(id);
        if let Some(surface) = self.surfaces.remove(&id) {
            for child in surface.below.into_iter().chain(surface.above) {
                if let Some(child) = self.surfaces.get_mut(&child) {
                    child.role = Role::None;
                }
            }
            for callback in surface
                .callbacks
                .into_iter()
                .chain(surface.pending.callbacks)
            {
                self.send(Event::new(DISPLAY, 1).number(callback));
            }
        }
        self.forget_surface(id);
    }

    fn change_positioner(&mut self, id: u32, code: u16, arguments: &mut Arguments<'_>) -> Outcome {
        if code == 0 {
            self.remove(id);
            return Ok(());
        }
        let Some((_, Object::Positioner(positioner))) = self.objects.get_mut(&id) else {
            return Err(unknown(id));
        };
        match code {
            1 => {
                let [width, height] = arguments.numbers()?.map(u32::cast_signed);
                if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
                    return Err(Failure::new(id, 0, "dimensioni errate"));
                }
                positioner.size = (width, height);
            }
            2 => {
                positioner.anchor_area = Rect::new(arguments.numbers()?.map(u32::cast_signed));
            }
            3 => positioner.anchor = arguments.number()?,
            4 => positioner.gravity = arguments.number()?,
            5 => positioner.adjustment = arguments.number()?,
            6 => positioner.offset = (arguments.signed()?, arguments.signed()?),
            7..=9 => {}
            _ => return Err(unknown(id)),
        }
        Ok(())
    }

    fn answer_window_surface(
        &mut self,
        id: u32,
        version: u32,
        surface: u32,
        code: u16,
        arguments: &mut Arguments<'_>,
    ) -> Outcome {
        const ALREADY: u32 = 2;
        match code {
            0 => {
                if let Some(surface) = self.surfaces.get_mut(&surface) {
                    surface.shell = None;
                }
                self.remove(id);
                return Ok(());
            }
            1 | 2 => {
                let new = arguments.number()?;
                let state = self.surface(surface)?;
                if state.role != Role::None {
                    return Err(Failure::new(id, ALREADY, "superficie già usata"));
                }
                state.shell = Some(Shell {
                    surface: id,
                    role: new,
                    is_configured: false,
                });
                if code == 2 {
                    let [parent, positioner] = arguments.numbers()?;
                    let Some(&(_, Object::WindowSurface(parent))) = self.objects.get(&parent)
                    else {
                        return Err(Failure::new(id, ALREADY, "menu senza finestra"));
                    };
                    if self.chain(parent).contains(&surface) {
                        return Err(Failure::new(id, ALREADY, "menu dentro sé stesso"));
                    }
                    self.surface(parent)?.above.push(surface);
                    self.surface(surface)?.role = Role::Popup {
                        parent,
                        is_grabbing: false,
                        size: (1, 1),
                    };
                    self.create(new, version, Object::Popup(surface))?;
                    return self.place_popup(surface, positioner);
                }
                self.last_window += 1;
                let window = Window {
                    id: WindowId(self.last_window),
                    title: Title::new(""),
                    minimum: None,
                    is_open: false,
                    place: None,
                    asked: None,
                    is_focused: false,
                };
                self.surface(surface)?.role = Role::Window(Box::new(window));
                return self.create(new, version, Object::Window(surface));
            }
            3 => {
                let geometry = Rect::new(arguments.numbers()?.map(u32::cast_signed));
                self.surface(surface)?.pending.geometry = Some(geometry);
            }
            // Le dimensioni nuove valgono dalla prossima immagine, che dice da sé quanto è grande.
            4 => {}
            _ => return Err(unknown(id)),
        }
        Ok(())
    }

    fn answer_window(
        &mut self,
        id: u32,
        surface: u32,
        code: u16,
        arguments: &mut Arguments<'_>,
    ) -> Outcome {
        match code {
            0 => {
                self.close_window(surface);
                if let Some(surface) = self.surfaces.get_mut(&surface) {
                    surface.role = Role::None;
                }
                self.remove(id);
            }
            2 => {
                let title = Title::new(&String::from_utf8_lossy(arguments.text()?));
                if let Role::Window(window) = &mut self.surface(surface)?.role {
                    window.title = title;
                    if window.is_open {
                        let action = Action::SetTitle(window.id, title);
                        self.actions.push_back(action);
                    }
                }
            }
            8 => {
                let [width, height] = arguments.numbers()?;
                if let Role::Window(window) = &mut self.surface(surface)?.role {
                    window.minimum = Size::new(width.max(1), height.max(1));
                }
            }
            // Dimensioni, posizione e bordi li decidono l'utente e NOVA OS. Il programma attende comunque una risposta.
            9..=12 => self.configure(surface),
            1 | 3..=7 | 13 => {}
            _ => return Err(unknown(id)),
        }
        Ok(())
    }

    fn place_popup(&mut self, surface: u32, positioner: u32) -> Outcome {
        let Some((_, Object::Positioner(positioner))) = self.objects.get(&positioner) else {
            return Err(Failure::new(DISPLAY, INVALID_OBJECT, "posizione assente"));
        };
        let positioner = *positioner;
        let Role::Popup { parent, .. } = self.surface(surface)?.role else {
            return Ok(());
        };
        // Le posizioni si contano dall'angolo della finestra, senza le ombre.
        let geometry = self.surface(parent)?.window_geometry();
        let bounds = self.window_of(parent).and_then(|(window, x, y)| {
            let window = self.surfaces.get(&window)?.window_geometry();
            let (x, y) = (x.saturating_add(geometry.x), y.saturating_add(geometry.y));
            Some(Rect::sized(window.width, window.height).moved(-x, -y))
        });
        let place = positioner.place(bounds.unwrap_or(Rect::sized(MAX_SIDE, MAX_SIDE)));
        let state = self.surface(surface)?;
        state.position = (
            place.x.saturating_add(geometry.x),
            place.y.saturating_add(geometry.y),
        );
        if let Role::Popup { size, .. } = &mut state.role {
            *size = positioner.size;
        }
        let shell = state.shell.unwrap_or_default();
        let event = Event::new(shell.role, 0).signed(place.x).signed(place.y);
        self.send(event.signed(place.width).signed(place.height));
        if shell.is_configured {
            let serial = self.next_serial();
            self.send(Event::new(shell.surface, 0).number(serial));
            self.damage_whole(surface);
        }
        Ok(())
    }

    /// Comunica dimensioni e stato di una finestra o di un menu.
    pub(crate) fn configure(&mut self, id: u32) {
        const ACTIVE: u32 = 4;
        let Some(surface) = self.surfaces.get(&id) else {
            return;
        };
        let Some(shell) = surface.shell.filter(|shell| shell.is_configured) else {
            return;
        };
        if let Role::Window(window) = &surface.role {
            // Con zero le sceglie il programma.
            let size = window.place.map(|(size, _)| (size.width(), size.height()));
            let (width, height) = size.unwrap_or((0, 0));
            let states: &[u32] = if window.is_focused { &[ACTIVE] } else { &[] };
            let event = Event::new(shell.role, 0).number(width).number(height);
            self.send(event.array(states));
        }
        let serial = self.next_serial();
        self.send(Event::new(shell.surface, 0).number(serial));
    }

    fn decorate(&mut self, id: u32) {
        const BY_THE_SYSTEM: u32 = 2;
        self.send(Event::new(id, 0).number(BY_THE_SYSTEM));
    }

    /// NOVA OS ha scelto dimensioni e ingrandimento di una finestra, che va ridisegnata tutta.
    pub(crate) fn set_place(&mut self, id: WindowId, size: Size, scale: Scale) {
        self.set_scale(scale);
        let Some(surface) = self.find_window(id) else {
            return;
        };
        let is_new = self.surfaces.get_mut(&surface).is_some_and(|state| {
            let geometry = state.window_geometry();
            let Role::Window(window) = &mut state.role else {
                return false;
            };
            window.place = Some((size, scale));
            window.asked = None;
            (geometry.width, geometry.height) != (size.width() as i32, size.height() as i32)
        });
        if is_new {
            self.configure(surface);
        }
        self.damage(surface, Rect::sized(MAX_SIDE, MAX_SIDE));
    }

    /// Quando va chiamata [`Self::advance`].
    #[must_use]
    pub fn next_time(&self) -> Option<Duration> {
        self.late.front().map(|(time, _)| *time)
    }

    /// Avvisa chi non è visibile che può preparare la prossima immagine. Vero se c'era qualcuno.
    pub fn advance(&mut self, now: Duration) -> bool {
        self.now = now;
        let mut is_changed = false;
        while let Some((_, callback)) = self.late.pop_front_if(|(time, _)| *time <= now) {
            self.finish_callback(callback, now.as_millis() as u32);
            is_changed = true;
        }
        is_changed
    }

    /// L'ultima immagine di una finestra è sullo schermo: le sue parti possono preparare la prossima.
    pub(crate) fn finish_frame(&mut self, id: WindowId, time: Duration) {
        self.now = time;
        let Some(window) = self.find_window(id) else {
            return;
        };
        let time = self.milliseconds();
        for (surface, ..) in self.layers(window) {
            let callbacks = self.surfaces.get_mut(&surface);
            let callbacks = callbacks.map(|surface| core::mem::take(&mut surface.callbacks));
            for callback in callbacks.unwrap_or_default() {
                self.finish_callback(callback, time);
            }
        }
    }

    fn set_cursor(&mut self, cursor: Cursor) {
        if let Some((window, ..)) = self
            .input
            .pointed
            .and_then(|surface| self.window_of(surface))
            && let Some(Role::Window(window)) =
                self.surfaces.get(&window).map(|surface| &surface.role)
        {
            let action = Action::SetCursor(window.id, cursor);
            self.actions.push_back(action);
        }
    }
}

fn size_of_smallest() -> Size {
    const SMALLEST: Size = match Size::new(1, 1) {
        Some(size) => size,
        None => panic!("dimensioni errate"),
    };
    SMALLEST
}

/// Copia dalla memoria del programma le parti cambiate. `damage` è in punti, e diventa tutta l'immagine se quella
/// precedente non si può riusare.
fn copy_picture<F>(
    surface: &mut Surface,
    buffer: &Buffer<F>,
    damage: &mut Rect,
    reader: Reader<'_, F>,
) -> Result<(), &'static str> {
    let whole = Rect::sized(buffer.width, buffer.height);
    let old = surface.picture.take();
    let old = old.filter(|old| (old.width, old.height) == (buffer.width, buffer.height));
    let mut picture = match old {
        Some(picture) => picture,
        None => {
            *damage = Rect::sized(MAX_SIDE, MAX_SIDE);
            Picture::new(buffer.width, buffer.height).ok_or("memoria esaurita")?
        }
    };
    let area = damage.scaled(100 * surface.scale).within(whole);
    for y in area.y..area.bottom() {
        let Some(row) = picture.row_mut(area.x, y, area.width) else {
            break;
        };
        let position = buffer.offset + buffer.stride * y as u64 + area.x as u64 * PIXEL as u64;
        if !reader(&buffer.pool.file, position, row) {
            return Err("memoria non leggibile");
        }
        buffer.format.convert(row);
    }
    surface.picture = Some(picture);
    Ok(())
}

/// Il puntatore di NOVA OS più vicino a uno dei nomi di `wp_cursor_shape_device_v1`.
fn shape_cursor(shape: u32) -> Cursor {
    match shape {
        4 => Cursor::Hand,
        5 | 6 => Cursor::Wait,
        9 | 10 => Cursor::Text,
        14 | 15 => Cursor::Forbidden,
        18 | 25 | 26 | 30 => Cursor::ResizeHorizontal,
        19 | 22 | 27 | 31 => Cursor::ResizeVertical,
        20 | 24 | 28 => Cursor::ResizeRising,
        21 | 23 | 29 => Cursor::ResizeFalling,
        _ => Cursor::Arrow,
    }
}
