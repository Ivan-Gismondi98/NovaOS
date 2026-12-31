//! Una finestra, con il protocollo Wayland e senza librerie: disegno in memoria condivisa, una superficie dentro
//! l'altra, un menu, puntatore, tastiera, appunti e trascinamento.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::fs::File;
use std::io::{self, PipeReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::{env, ptr, slice};

use crate::drawing::{DRAGGED, Drawing, MENU, MINIMUM, SHIFT, SIZE, TEXT};
use crate::{READ, WRITE, mmap, munmap};

const DISPLAY: u32 = 1;
const SHARED: c_int = 1;
const ESCAPE: u32 = 1;
const BACKSPACE: u32 = 14;
const COPY: u32 = 46;
const PASTE: u32 = 47;
/// Formato dei testi negli appunti.
const TEXT_FORMAT: &str = "text/plain;charset=utf-8";
/// L'unica azione di chi trascina e di chi riceve.
const COPY_ACTION: i32 = 1;
const PRIMARY: u32 = 0x110;
const SECONDARY: u32 = 0x111;

#[repr(C)]
pub(crate) struct Part {
    pub(crate) address: *mut c_void,
    pub(crate) length: usize,
}

#[repr(C)]
pub(crate) struct Message {
    pub(crate) name: *mut c_void,
    pub(crate) name_length: usize,
    pub(crate) parts: *mut Part,
    pub(crate) count: usize,
    pub(crate) control: *mut c_void,
    pub(crate) control_length: usize,
    pub(crate) options: usize,
}

/// Dati di controllo con un solo file.
#[repr(C)]
struct Control {
    length: usize,
    level: c_int,
    kind: c_int,
    file: c_int,
    _rest: c_int,
}

unsafe extern "C" {
    fn memfd_create(name: *const c_char, options: c_uint) -> c_int;
    pub(crate) fn sendmsg(socket: c_int, message: *const Message, options: c_int) -> isize;
    pub(crate) fn recvmsg(socket: c_int, message: *mut Message, options: c_int) -> isize;
}

/// Un messaggio da inviare.
struct Request(Vec<u8>);

impl Request {
    fn new(object: u32, kind: u16) -> Self {
        Self([object.to_le_bytes(), u32::from(kind).to_le_bytes()].concat())
    }

    fn with(mut self, values: &[i32]) -> Self {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
        self
    }

    fn text(mut self, text: &str) -> Self {
        self.0.extend((text.len() as u32 + 1).to_le_bytes());
        self.0.extend(text.as_bytes());
        self.0.push(0);
        self.0.resize(self.0.len().next_multiple_of(4), 0);
        self
    }
}

struct Connection {
    stream: UnixStream,
    received: Vec<u8>,
    file: Option<File>,
    last: u32,
}

impl Connection {
    fn open() -> io::Result<Self> {
        let folder = env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
        let name = env::var_os("WAYLAND_DISPLAY").ok_or(io::ErrorKind::NotFound)?;
        Ok(Self {
            stream: UnixStream::connect(PathBuf::from(folder).join(name))?,
            received: Vec::new(),
            file: None,
            last: DISPLAY,
        })
    }

    /// Un numero per un oggetto nuovo.
    fn object(&mut self) -> u32 {
        self.last += 1;
        self.last
    }

    fn send(&mut self, request: Request, file: Option<&File>) -> io::Result<()> {
        let mut data = request.0;
        let length = data.len() as u32;
        let kind = u32::from_le_bytes(data[4..8].try_into().unwrap());
        data[4..8].copy_from_slice(&(length << 16 | kind).to_le_bytes());
        let mut part = Part {
            address: data.as_mut_ptr().cast(),
            length: data.len(),
        };
        let mut control = Control {
            length: 20,
            level: 1,
            kind: 1,
            file: file.map_or(-1, AsRawFd::as_raw_fd),
            _rest: 0,
        };
        let message = Message {
            name: ptr::null_mut(),
            name_length: 0,
            parts: &raw mut part,
            count: 1,
            control: file.map_or(ptr::null_mut(), |_| (&raw mut control).cast()),
            control_length: file.map_or(0, |_| size_of::<Control>()),
            options: 0,
        };
        // SAFETY: gli indirizzi restano validi per tutta la chiamata, con le lunghezze indicate.
        let sent = unsafe { sendmsg(self.stream.as_raw_fd(), &raw const message, 0) };
        if sent < 0 {
            return Err(io::Error::last_os_error());
        }
        assert_eq!(sent as usize, data.len());
        Ok(())
    }

    /// Attende il prossimo evento: oggetto, tipo e contenuto. `None` se la connessione è finita.
    fn receive(&mut self) -> io::Result<Option<(u32, u32, Vec<u8>)>> {
        loop {
            if let Some(head) = self.received.first_chunk::<8>() {
                let object = u32::from_le_bytes(head[..4].try_into().unwrap());
                let word = u32::from_le_bytes(head[4..].try_into().unwrap());
                let length = (word >> 16) as usize;
                if self.received.len() >= length {
                    let rest = self.received.split_off(length);
                    let event = std::mem::replace(&mut self.received, rest);
                    return Ok(Some((object, word & 0xffff, event[8..].to_vec())));
                }
            }
            let mut data = [0; 4096];
            let mut part = Part {
                address: data.as_mut_ptr().cast(),
                length: data.len(),
            };
            let mut control = Control {
                length: 0,
                level: 0,
                kind: 0,
                file: -1,
                _rest: 0,
            };
            let mut message = Message {
                name: ptr::null_mut(),
                name_length: 0,
                parts: &raw mut part,
                count: 1,
                control: (&raw mut control).cast(),
                control_length: size_of::<Control>(),
                options: 0,
            };
            // SAFETY: come sopra, e la memoria è modificabile.
            let count = unsafe { recvmsg(self.stream.as_raw_fd(), &raw mut message, 0) };
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            if count == 0 {
                return Ok(None);
            }
            if message.control_length > 0 && control.file >= 0 {
                // SAFETY: il file è appena arrivato, e non è di nessun altro.
                self.file = Some(unsafe { File::from_raw_fd(control.file) });
            }
            self.received.extend(&data[..count as usize]);
        }
    }
}

fn number(data: &[u8], index: usize) -> i32 {
    i32::from_le_bytes(data[index * 4..index * 4 + 4].try_into().unwrap())
}

/// Posizione in 1/256 di punto.
fn position(data: &[u8], index: usize) -> (i32, i32) {
    (number(data, index) / 256, number(data, index + 1) / 256)
}

/// Oggetti globali offerti dal servizio, con il numero che li indica.
#[derive(Default)]
struct Globals(HashMap<String, (i32, i32)>);

struct Window {
    connection: Connection,
    compositor: u32,
    memory: u32,
    shell: u32,
    seat: u32,
    pointer: u32,
    keyboard: u32,
    surface: u32,
    shell_surface: u32,
    window: u32,
    /// Superficie del testo.
    text: u32,
    menu: Option<Menu>,
    size: (i32, i32),
    drawing: Drawing,
    /// Superficie sotto il puntatore, e dove.
    pointed: (u32, (i32, i32)),
    keys: HashMap<u32, [char; 2]>,
    is_shifted: bool,
    is_controlled: bool,
    clipboard: u32,
    /// Da cui arrivano gli appunti, che sono l'ultima offerta.
    device: u32,
    offer: u32,
    /// Ciò che il programma ha copiato.
    copied: (u32, String),
    dragged: Option<Dragged>,
    /// Ultima offerta, con il suo primo formato.
    latest: (u32, String),
    /// Quella che un'altra applicazione trascina qui sopra.
    incoming: (u32, String),
    /// Ciò che un'altra applicazione trascina sopra alla finestra: superficie e posizione.
    passing: (u32, (i32, i32)),
}

/// Il testo che l'utente sta trascinando.
struct Dragged {
    source: u32,
    icon: u32,
    offer: u32,
    /// Superficie sotto il puntatore, e dove.
    pointed: (u32, (i32, i32)),
    /// Da cui arriva il testo, dopo il rilascio.
    reader: Option<PipeReader>,
}

struct Menu {
    surface: u32,
    shell_surface: u32,
    menu: u32,
}

/// Apre la finestra e la usa finché l'utente non la chiude.
pub(crate) fn run() -> io::Result<()> {
    let mut connection = Connection::open()?;
    let registry = connection.object();
    connection.send(Request::new(DISPLAY, 1).with(&[registry as i32]), None)?;
    let done = connection.object();
    connection.send(Request::new(DISPLAY, 0).with(&[done as i32]), None)?;
    let mut globals = Globals::default();
    while let Some((object, _, data)) = connection.receive()? {
        if object == done {
            break;
        }
        if object == registry {
            let text = CStr::from_bytes_until_nul(&data[8..]).unwrap();
            let version = number(&data, data.len() / 4 - 1);
            let name = text.to_str().unwrap().to_owned();
            globals.0.insert(name, (number(&data, 0), version));
        }
    }
    let mut bind = |name: &str, version: i32| {
        let (number, latest) = globals.0[name];
        assert!(latest >= version, "{name}: versione {latest}");
        let object = connection.object();
        let request = Request::new(registry, 0).with(&[number]).text(name);
        connection.send(request.with(&[version, object as i32]), None)?;
        io::Result::Ok(object)
    };
    let [compositor, memory, shell, seat, layers, clipboard] = [
        bind("wl_compositor", 4)?,
        bind("wl_shm", 1)?,
        bind("xdg_wm_base", 1)?,
        bind("wl_seat", 5)?,
        bind("wl_subcompositor", 1)?,
        bind("wl_data_device_manager", 3)?,
    ];
    let [
        pointer,
        keyboard,
        surface,
        shell_surface,
        window,
        text,
        layer,
        device,
    ] = [(); 8].map(|()| connection.object());
    for request in [
        Request::new(seat, 0).with(&[pointer as i32]),
        Request::new(seat, 1).with(&[keyboard as i32]),
        Request::new(clipboard, 1).with(&[device as i32, seat as i32]),
        Request::new(compositor, 0).with(&[surface as i32]),
        Request::new(shell, 2).with(&[shell_surface as i32, surface as i32]),
        Request::new(shell_surface, 1).with(&[window as i32]),
        Request::new(window, 2).text("Finestre"),
        Request::new(window, 8).with(&[MINIMUM.0, MINIMUM.1]),
        Request::new(compositor, 0).with(&[text as i32]),
        Request::new(layers, 1).with(&[layer as i32, text as i32, surface as i32]),
        Request::new(layer, 1).with(&[TEXT[0], TEXT[1]]),
        // La striscia cambia per conto proprio.
        Request::new(layer, 5),
        Request::new(surface, 6),
    ] {
        connection.send(request, None)?;
    }
    let mut window = Window {
        connection,
        compositor,
        memory,
        shell,
        seat,
        pointer,
        keyboard,
        surface,
        shell_surface,
        window,
        text,
        menu: None,
        size: SIZE,
        drawing: Drawing::default(),
        pointed: (0, (0, 0)),
        keys: HashMap::new(),
        is_shifted: false,
        is_controlled: false,
        clipboard,
        device,
        offer: 0,
        copied: (0, String::new()),
        dragged: None,
        latest: (0, String::new()),
        incoming: (0, String::new()),
        passing: (0, (0, 0)),
    };
    while let Some((object, kind, data)) = window.connection.receive()? {
        if !window.handle(object, kind, &data)? {
            println!("Finestra chiusa");
            return Ok(());
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

impl Window {
    fn send(&mut self, object: u32, kind: u16, values: &[i32]) -> io::Result<()> {
        self.connection
            .send(Request::new(object, kind).with(values), None)
    }

    /// Falso se la finestra va chiusa.
    fn handle(&mut self, object: u32, kind: u32, data: &[u8]) -> io::Result<bool> {
        let menu = self.menu.as_ref();
        match kind {
            0 if object == DISPLAY => {
                let reason = String::from_utf8_lossy(&data[12..]);
                panic!("errore di protocollo: {reason}");
            }
            0 if object == self.shell => self.send(self.shell, 3, &[number(data, 0)])?,
            0 if object == self.window => {
                let size = (number(data, 0), number(data, 1));
                if size != (0, 0) {
                    self.size = size;
                }
            }
            1 if object == self.window => return Ok(false),
            0 if object == self.shell_surface => {
                self.send(self.shell_surface, 4, &[number(data, 0)])?;
                self.draw()?;
                self.draw_text()?;
            }
            0 if menu.is_some_and(|menu| menu.shell_surface == object) => {
                self.send(object, 4, &[number(data, 0)])?;
                if let Some(Menu { surface, .. }) = self.menu {
                    self.show(surface, MENU, |_, x, y| Drawing::menu(x, y))?;
                }
            }
            1 if menu.is_some_and(|menu| menu.menu == object) => self.close_menu()?,
            1 if object == self.copied.0 => {
                let mut file = self.connection.file.take().ok_or(io::ErrorKind::NotFound)?;
                file.write_all(self.copied.1.as_bytes())?;
            }
            _ if self
                .dragged
                .as_ref()
                .is_some_and(|dragged| dragged.source == object) =>
            {
                self.give(kind)?;
            }
            0 if object == self.device => {
                self.latest = (number(data, 0) as u32, String::new());
            }
            0 if object == self.latest.0 => {
                if self.latest.1.is_empty() {
                    let format = CStr::from_bytes_until_nul(&data[4..]).unwrap();
                    self.latest.1 = format.to_str().unwrap().to_owned();
                }
            }
            1..=4 if object == self.device && self.dragged.is_none() => {
                self.receive_foreign(kind, data)?;
            }
            1..=4 if object == self.device => self.receive_dragged(kind, data)?,
            5 if object == self.device => self.offer = number(data, 0) as u32,
            _ if object == self.pointer => self.point(kind, data)?,
            _ if object == self.keyboard => return self.press(kind, data),
            _ => {}
        }
        Ok(true)
    }

    fn point(&mut self, kind: u32, data: &[u8]) -> io::Result<()> {
        match kind {
            0 => self.pointed = (number(data, 1) as u32, position(data, 2)),
            1 => self.pointed.0 = 0,
            2 => self.pointed.1 = position(data, 1),
            3 if number(data, 3) == 1 => {
                let (surface, (x, y)) = self.pointed;
                let button = number(data, 2) as u32;
                if self
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.surface == surface)
                {
                    self.drawing.choose(y);
                    self.close_menu()?;
                    self.draw_text()?;
                } else if surface == self.text && button == PRIMARY {
                    if !self.drawing.text.is_empty() {
                        return self.drag(number(data, 0));
                    }
                } else if surface == self.surface && button == PRIMARY {
                    self.drawing.marks.push((x, y));
                } else if surface == self.surface && button == SECONDARY {
                    return self.open_menu(x, y, number(data, 0));
                }
                self.draw()?;
            }
            _ => {}
        }
        Ok(())
    }

    fn press(&mut self, kind: u32, data: &[u8]) -> io::Result<bool> {
        match kind {
            0 => {
                let mut text = vec![0; number(data, 1) as usize];
                let file = self.connection.file.take().ok_or(io::ErrorKind::NotFound)?;
                // Chi lo ha scritto può averne spostato la posizione.
                file.read_exact_at(&mut text, 0)?;
                self.keys = read_keys(&String::from_utf8_lossy(&text));
            }
            3 if number(data, 3) == 1 => {
                let key = number(data, 2) as u32;
                match key {
                    ESCAPE => return Ok(false),
                    BACKSPACE => drop(self.drawing.text.pop()),
                    COPY if self.is_controlled => self.copy(number(data, 0))?,
                    PASTE if self.is_controlled => self.paste()?,
                    _ => {
                        let letters = self.keys.get(&key);
                        let letter = letters.map(|letters| letters[usize::from(self.is_shifted)]);
                        self.drawing.text.extend(letter);
                    }
                }
                self.draw_text()?;
            }
            4 => {
                self.is_shifted = number(data, 1) & 1 != 0;
                self.is_controlled = number(data, 1) & 4 != 0;
            }
            _ => {}
        }
        Ok(true)
    }

    fn copy(&mut self, serial: i32) -> io::Result<()> {
        let source = self.connection.object();
        self.copied = (source, self.drawing.text.clone());
        self.send(self.clipboard, 0, &[source as i32])?;
        let request = Request::new(source, 0).text(TEXT_FORMAT);
        self.connection.send(request, None)?;
        self.send(self.device, 1, &[source as i32, serial])
    }

    /// Aggiunge gli appunti al testo. Intanto non ascolta altro, come fanno alcune librerie.
    fn paste(&mut self) -> io::Result<()> {
        let (mut reader, writer) = io::pipe()?;
        let request = Request::new(self.offer, 1).text(TEXT_FORMAT);
        let writer = File::from(OwnedFd::from(writer));
        self.connection.send(request, Some(&writer))?;
        drop(writer);
        reader.read_to_string(&mut self.drawing.text)?;
        Ok(())
    }

    /// Trascina il testo, con un'immagine che segue il puntatore.
    fn drag(&mut self, serial: i32) -> io::Result<()> {
        let [source, icon] = [(); 2].map(|()| self.connection.object());
        self.send(self.clipboard, 0, &[source as i32])?;
        let request = Request::new(source, 0).text(TEXT_FORMAT);
        self.connection.send(request, None)?;
        self.send(source, 2, &[COPY_ACTION])?;
        self.send(self.compositor, 0, &[icon as i32])?;
        let start = [source, self.text, icon].map(u32::cast_signed);
        self.send(self.device, 0, &[&start[..], &[serial]].concat())?;
        self.dragged = Some(Dragged {
            source,
            icon,
            offer: 0,
            pointed: (0, (0, 0)),
            reader: None,
        });
        self.show_at(icon, SHIFT, DRAGGED, Drawing::dragged)
    }

    /// Il puntatore che trascina passa sulle superfici, o lascia il testo.
    fn receive_dragged(&mut self, kind: u32, data: &[u8]) -> io::Result<()> {
        let Some(dragged) = &mut self.dragged else {
            return Ok(());
        };
        match kind {
            1 => {
                dragged.pointed = (number(data, 1) as u32, position(data, 2));
                dragged.offer = number(data, 4) as u32;
                let offer = dragged.offer;
                // Il testo non si può lasciare dov'è già.
                if dragged.pointed.0 == self.surface {
                    self.send(offer, 4, &[COPY_ACTION, COPY_ACTION])?;
                    let request = Request::new(offer, 0).with(&[number(data, 0)]);
                    self.connection.send(request.text(TEXT_FORMAT), None)?;
                }
            }
            2 => {
                let offer = std::mem::take(&mut dragged.offer);
                self.send(offer, 2, &[])?;
            }
            3 => dragged.pointed.1 = position(data, 1),
            4 => {
                let (reader, writer) = io::pipe()?;
                dragged.reader = Some(reader);
                let request = Request::new(dragged.offer, 1).text(TEXT_FORMAT);
                let writer = File::from(OwnedFd::from(writer));
                self.connection.send(request, Some(&writer))?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Lo stesso, per ciò che trascina un'altra applicazione: un testo, o un documento.
    fn receive_foreign(&mut self, kind: u32, data: &[u8]) -> io::Result<()> {
        if kind == 1 {
            self.incoming = self.latest.clone();
        }
        // Al rilascio la finestra passa davanti, e riceve anche l'offerta degli appunti.
        let (offer, format) = self.incoming.clone();
        match kind {
            1 => {
                self.passing = (number(data, 1) as u32, position(data, 2));
                if self.passing.0 == self.surface {
                    self.send(offer, 4, &[COPY_ACTION, COPY_ACTION])?;
                    let request = Request::new(offer, 0).with(&[number(data, 0)]);
                    self.connection.send(request.text(&format), None)?;
                }
            }
            2 => self.send(offer, 2, &[])?,
            3 => self.passing.1 = position(data, 1),
            4 => {
                let (mut reader, writer) = io::pipe()?;
                let writer = File::from(OwnedFd::from(writer));
                let request = Request::new(offer, 1).text(&format);
                self.connection.send(request, Some(&writer))?;
                drop(writer);
                let mut text = String::new();
                reader.read_to_string(&mut text)?;
                self.send(offer, 3, &[])?;
                self.send(offer, 2, &[])?;
                let is_document = format == "text/uri-list";
                if is_document {
                    println!("Documento ricevuto: {}", text.trim_end());
                    let path = text.trim_end().strip_prefix("file://");
                    text = std::fs::read_to_string(path.ok_or(io::ErrorKind::InvalidData)?)?;
                }
                self.drawing.receive(self.passing.1, &text, is_document);
                self.draw_text()?;
                self.draw()?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Risponde a chi riceve il testo: questo stesso programma, o un'altra applicazione.
    fn give(&mut self, kind: u32) -> io::Result<()> {
        match kind {
            1 => {
                let mut file = self.connection.file.take().ok_or(io::ErrorKind::NotFound)?;
                file.write_all(self.drawing.text.as_bytes())?;
                drop(file);
                let Some(dragged) = &mut self.dragged else {
                    return Ok(());
                };
                let Some(mut reader) = dragged.reader.take() else {
                    return Ok(());
                };
                let mut text = String::new();
                reader.read_to_string(&mut text)?;
                let (offer, place) = (dragged.offer, dragged.pointed.1);
                self.drawing.drop_text(place, &text);
                self.send(offer, 3, &[])?;
                self.send(offer, 2, &[])?;
                self.draw_text()?;
                self.draw()
            }
            // Annullato, oppure finito.
            2 | 4 => {
                if let Some(dragged) = self.dragged.take() {
                    self.send(dragged.source, 1, &[])?;
                    self.send(dragged.icon, 0, &[])?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn open_menu(&mut self, x: i32, y: i32, serial: i32) -> io::Result<()> {
        const TOP_LEFT: i32 = 5;
        const BOTTOM_RIGHT: i32 = 8;
        self.close_menu()?;
        let [place, surface, shell_surface, menu] = [(); 4].map(|()| self.connection.object());
        self.send(self.shell, 1, &[place as i32])?;
        self.send(place, 1, &[MENU.0, MENU.1])?;
        self.send(place, 2, &[x, y, 1, 1])?;
        self.send(place, 3, &[TOP_LEFT])?;
        self.send(place, 4, &[BOTTOM_RIGHT])?;
        self.send(self.compositor, 0, &[surface as i32])?;
        self.send(self.shell, 2, &[shell_surface as i32, surface as i32])?;
        let parent = self.shell_surface as i32;
        self.send(shell_surface, 2, &[menu as i32, parent, place as i32])?;
        self.send(place, 0, &[])?;
        self.send(menu, 1, &[self.seat as i32, serial])?;
        self.send(surface, 6, &[])?;
        self.menu = Some(Menu {
            surface,
            shell_surface,
            menu,
        });
        Ok(())
    }

    fn close_menu(&mut self) -> io::Result<()> {
        if let Some(menu) = self.menu.take() {
            for object in [menu.menu, menu.shell_surface, menu.surface] {
                self.send(object, 0, &[])?;
            }
        }
        Ok(())
    }

    fn draw(&mut self) -> io::Result<()> {
        self.show(self.surface, self.size, Drawing::background)
    }

    fn draw_text(&mut self) -> io::Result<()> {
        self.show(self.text, (TEXT[2], TEXT[3]), Drawing::letter)
    }

    /// Mostra una nuova immagine su una superficie.
    fn show(
        &mut self,
        surface: u32,
        size: (i32, i32),
        paint: impl Fn(&Drawing, i32, i32) -> [u8; 3],
    ) -> io::Result<()> {
        self.show_at(surface, (0, 0), size, paint)
    }

    /// Come [`Self::show`], spostando la superficie.
    fn show_at(
        &mut self,
        surface: u32,
        shift: (i32, i32),
        (width, height): (i32, i32),
        paint: impl Fn(&Drawing, i32, i32) -> [u8; 3],
    ) -> io::Result<()> {
        /// Blu, verde, rosso e un byte che non conta.
        const FORMAT: i32 = 1;
        let length = (width * height * 4) as usize;
        // SAFETY: il nome termina con uno zero.
        let file = unsafe { memfd_create(c"immagine".as_ptr().cast(), 1) };
        if file < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: il file è appena stato creato, e non è di nessun altro.
        let file = unsafe { File::from_raw_fd(file) };
        file.set_len(length as u64)?;
        // SAFETY: il sistema sceglie un indirizzo libero.
        let address = unsafe {
            mmap(
                ptr::null_mut(),
                length,
                READ | WRITE,
                SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if address.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: la memoria è appena stata ottenuta, con questa lunghezza, e la usa solo questa funzione.
        let pixels = unsafe { slice::from_raw_parts_mut(address.cast::<u8>(), length) };
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let index = index as i32;
            let [red, green, blue] = paint(&self.drawing, index % width, index / width);
            *pixel = [blue, green, red, 0];
        }
        let [pool, picture] = [(); 2].map(|()| self.connection.object());
        // Il file si consegna con la richiesta, ma non è uno dei suoi numeri.
        let request = Request::new(self.memory, 0).with(&[pool as i32, length as i32]);
        self.connection.send(request, Some(&file))?;
        self.send(
            pool,
            0,
            &[picture as i32, 0, width, height, width * 4, FORMAT],
        )?;
        self.send(pool, 1, &[])?;
        self.send(surface, 1, &[picture as i32, shift.0, shift.1])?;
        self.send(surface, 2, &[0, 0, width, height])?;
        self.send(surface, 6, &[])?;
        self.send(picture, 0, &[])?;
        // SAFETY: nessuno usa più questi indirizzi. Il servizio ha un proprio riferimento al file.
        unsafe { munmap(address, length) };
        Ok(())
    }
}

/// Caratteri di ogni tasto, senza e con Maiusc, dalla descrizione della tastiera: solo le righe che indicano caratteri.
fn read_keys(text: &str) -> HashMap<u32, [char; 2]> {
    /// Differenza tra i numeri di XKB e quelli degli eventi.
    const OFFSET: u32 = 8;
    let mut numbers = HashMap::new();
    let mut keys = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((name, number)) = line.split_once(" = ")
            && name.starts_with('<')
        {
            let number: u32 = number.trim_end_matches(';').parse().unwrap();
            numbers.insert(name, number - OFFSET);
        }
        let Some((name, symbols)) = line
            .strip_prefix("key ")
            .and_then(|key| key.split_once(' '))
        else {
            continue;
        };
        let symbols = symbols.trim_matches(|character| " {}[];".contains(character));
        let mut letters = symbols.split(", ").filter_map(|symbol| {
            let code = u32::from_str_radix(symbol.strip_prefix('U')?, 16).ok()?;
            char::from_u32(code)
        });
        if let Some(first) = letters.next() {
            keys.insert(numbers[name], [first, letters.next().unwrap_or(first)]);
        }
    }
    keys
}
