use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{
    Button, Cargo, Configuration, Cursor, EventKind, Load, Modifiers, Phase, Point, Scale, Size,
    WindowId,
};

use crate::{Action, Server};

const NOW: Duration = Duration::from_secs(1);
const WINDOW: WindowId = WindowId(1);

/// Un programma: scrive richieste e legge eventi.
struct Client {
    server: Server<()>,
    actions: Vec<Action>,
    received: Vec<u8>,
}

/// Le superfici sono opache, di un solo colore.
fn read((): &(), _: u64, target: &mut [u8]) -> bool {
    target.fill(200);
    true
}

fn text(value: &str) -> Vec<u32> {
    let mut data = value.as_bytes().to_vec();
    data.push(0);
    let length = data.len() as u32;
    data.resize(data.len().next_multiple_of(4), 0);
    let words = data.as_chunks().0.iter().copied();
    [length]
        .into_iter()
        .chain(words.map(u32::from_le_bytes))
        .collect()
}

impl Client {
    fn new() -> Self {
        Self {
            server: Server::default(),
            actions: Vec::new(),
            received: Vec::new(),
        }
    }

    fn collect(&mut self) {
        if self.server.wanted_keymap().is_some() {
            self.server.give_keymap(1, || ());
        }
        while let Some(action) = self.server.take_action() {
            self.actions.push(action);
        }
        while self.server.has_output() {
            self.received.extend(self.server.take_output(4096).0);
        }
    }

    fn send(&mut self, object: u32, kind: u32, values: &[u32]) {
        // Le richieste di tipo zero portano un file: chi non lo vuole lo ignora.
        self.send_all(object, kind, values, (kind == 0).then_some(()));
    }

    fn send_with_file(&mut self, object: u32, kind: u32, values: &[u32]) {
        self.send_all(object, kind, values, Some(()));
    }

    fn send_all(&mut self, object: u32, kind: u32, values: &[u32], file: Option<()>) {
        let length = 8 + 4 * values.len() as u32;
        let words = [object, length << 16 | kind];
        let words = words.iter().chain(values);
        let data: Vec<u8> = words.flat_map(|word| word.to_le_bytes()).collect();
        self.server.receive(&data, file, NOW, &read);
        self.collect();
    }

    fn event(&mut self, event: &EventKind) {
        self.server.handle(WINDOW, event, NOW);
        self.collect();
    }

    /// Eventi arrivati a un oggetto: tipo e contenuto.
    fn take(&mut self, object: u32) -> Vec<(u32, Vec<u32>)> {
        let mut result = Vec::new();
        let mut rest = &self.received[..];
        while let Some((head, _)) = rest.split_first_chunk::<8>() {
            let words = head.as_chunks().0;
            let [target, word] = [words[0], words[1]].map(u32::from_le_bytes);
            let (event, next) = rest.split_at((word >> 16) as usize);
            if target == object {
                let values = event[8..].as_chunks().0.iter();
                let values = values.map(|bytes| u32::from_le_bytes(*bytes)).collect();
                result.push((word & 0xffff, values));
            }
            rest = next;
        }
        self.received.clear();
        result
    }

    fn bind(&mut self, globals: &[(u32, Vec<u32>)], name: &[u32], version: u32, object: u32) {
        let found = globals.iter().find(|(_, values)| {
            values
                .get(1..=name.len())
                .is_some_and(|found| found == name)
        });
        let number = found.expect("oggetto offerto").1[0];
        let values = [&[number], name, &[version, object]].concat();
        self.send(REGISTRY, 0, &values);
    }

    /// Apre una finestra di 200 per 100, con puntatore e tastiera.
    fn with_window() -> Self {
        let mut client = Self::new();
        client.send(1, 1, &[REGISTRY]);
        let globals = client.take(REGISTRY);
        for (name, version, object) in [
            ("wl_compositor", 4, COMPOSITOR),
            ("wl_shm", 1, MEMORY),
            ("xdg_wm_base", 1, SHELL),
            ("wl_seat", 5, SEAT),
        ] {
            client.bind(&globals, &text(name), version, object);
        }
        client.send(SEAT, 0, &[POINTER]);
        client.send(SEAT, 1, &[KEYBOARD]);
        client.send(COMPOSITOR, 0, &[SURFACE]);
        client.send(SHELL, 2, &[SHELL_SURFACE, SURFACE]);
        client.send(SHELL_SURFACE, 1, &[TOPLEVEL]);
        client.send(SURFACE, 6, &[]);
        let configured = client.take(SHELL_SURFACE);
        let [(0, serial)] = &configured[..] else {
            panic!("la finestra non sa quando disegnare");
        };
        client.send(SHELL_SURFACE, 4, serial);
        client.send(MEMORY, 0, &[POOL, 200 * 100 * 4]);
        client.send(POOL, 0, &[PICTURE, 0, 200, 100, 800, 1]);
        client.send(SURFACE, 1, &[PICTURE, 0, 0]);
        client.send(SURFACE, 2, &[0, 0, 200, 100]);
        client.send(SURFACE, 6, &[]);
        client.event(&EventKind::Configured(Configuration {
            number: 1,
            size: Size::new(200, 100).unwrap(),
            scale: Scale::NORMAL,
        }));
        client.event(&EventKind::Focused(true));
        client
    }

    fn key(&mut self, code: u16, is_pressed: bool, modifiers: Modifiers) {
        self.event(&EventKind::Key {
            code,
            is_pressed,
            is_repeated: false,
            modifiers,
            time: NOW,
        });
    }

    /// Tasti arrivati al programma, e se sono premuti.
    fn keys(&mut self) -> Vec<(u32, u32)> {
        let events = self.take(KEYBOARD).into_iter();
        let keys = events.filter(|(kind, _)| *kind == 3);
        keys.map(|(_, values)| (values[2], values[3])).collect()
    }
}

const REGISTRY: u32 = 2;
const COMPOSITOR: u32 = 3;
const MEMORY: u32 = 4;
const SHELL: u32 = 5;
const SEAT: u32 = 6;
const POINTER: u32 = 7;
const KEYBOARD: u32 = 8;
const SURFACE: u32 = 9;
const SHELL_SURFACE: u32 = 10;
const TOPLEVEL: u32 = 11;
const POOL: u32 = 12;
const PICTURE: u32 = 13;
const LAYERS: u32 = 14;
const LAYER_SURFACE: u32 = 15;
const LAYER: u32 = 16;
const PLACE: u32 = 17;
const MENU_SURFACE: u32 = 18;
const MENU_SHELL: u32 = 19;
const MENU: u32 = 20;
const CLIPBOARD: u32 = 21;
const DEVICE: u32 = 22;
const SOURCE: u32 = 23;
const ICON: u32 = 24;
const OFFER: u32 = 0xff00_0000;

#[test]
fn a_window_opens_and_closes() {
    let mut client = Client::with_window();
    assert!(!client.server.is_broken());
    assert!(matches!(
        client.actions[..],
        [
            Action::Open { window: WINDOW, .. },
            Action::Present(WINDOW, _),
            ..
        ]
    ));
    let mut count = 0;
    let area = crate::Rect {
        x: 0,
        y: 0,
        width: 200,
        height: 100,
    };
    client.server.draw(WINDOW, area, |_, _, pixels| {
        assert!(
            pixels
                .as_chunks()
                .0
                .iter()
                .all(|pixel| *pixel == [200, 200, 200, 255])
        );
        count += pixels.len();
    });
    assert_eq!(count, 200 * 100 * 4);
    // Le immagini già copiate tornano subito al programma.
    assert_eq!(client.take(PICTURE).len(), 1);
    client.event(&EventKind::CloseRequested);
    assert_eq!(client.take(TOPLEVEL), [(1, vec![])]);
    client.send(TOPLEVEL, 0, &[]);
    assert_eq!(client.actions.last(), Some(&Action::Close(WINDOW)));
}

#[test]
fn the_system_draws_the_frame() {
    const MANAGER: u32 = 200;
    const FRAME: u32 = 201;
    let by_the_system = [(0, vec![2])];
    for (name, request, window) in [
        ("zxdg_decoration_manager_v1", 1, TOPLEVEL),
        ("org_kde_kwin_server_decoration_manager", 0, SURFACE),
    ] {
        let mut client = Client::with_window();
        client.send(1, 1, &[REGISTRY + 100]);
        let globals = client.take(REGISTRY + 100);
        client.bind(&globals, &text(name), 1, MANAGER);
        if window == SURFACE {
            // GTK decide prima ancora di aprire la finestra.
            assert_eq!(client.take(MANAGER), by_the_system);
        }
        client.send(MANAGER, request, &[FRAME, window]);
        assert_eq!(client.take(FRAME), by_the_system);
        // Il programma chiede di disegnarla da sé.
        client.send(FRAME, 1, &[1]);
        if window == SURFACE {
            // GTK insiste finché la risposta non è la sua.
            assert_eq!(client.take(FRAME), [(0, vec![1])]);
        } else {
            assert_eq!(client.take(FRAME), by_the_system);
        }
    }
}

/// Un puntatore animato chiede di continuo quando disegnare la prossima immagine.
#[test]
fn hidden_surfaces_follow_the_pace_of_a_screen() {
    const CURSOR: u32 = 210;
    const CALLBACK: u32 = 211;
    let mut client = Client::with_window();
    client.send(COMPOSITOR, 0, &[CURSOR]);
    client.send(CURSOR, 3, &[CALLBACK]);
    client.send(CURSOR, 6, &[]);
    assert!(client.take(CALLBACK).is_empty());
    let time = client.server.next_time().unwrap();
    assert!(time > NOW && time < NOW + Duration::from_millis(20));
    assert!(!client.server.advance(NOW));
    assert!(client.server.advance(time));
    client.collect();
    assert_eq!(client.take(CALLBACK).len(), 1);
    assert_eq!(client.server.next_time(), None);
}

/// Chi copia e incolla da una connessione senza finestre.
#[test]
fn text_moves_without_a_window() {
    const FIRST: u32 = 202;
    const SECOND: u32 = 203;
    let mut client = Client::new();
    client.send(1, 1, &[REGISTRY]);
    let globals = client.take(REGISTRY);
    client.bind(&globals, &text("wl_seat"), 2, SEAT);
    let manager = text("ext_data_control_manager_v1");
    client.bind(&globals, &manager, 1, CLIPBOARD);
    client.send(CLIPBOARD, 1, &[DEVICE, SEAT]);
    assert_eq!(client.take(DEVICE), [(0, vec![OFFER]), (1, vec![OFFER])]);
    client.send_with_file(OFFER, 0, &text("text/plain;charset=utf-8"));
    assert_eq!(client.server.take_paste(), Some(()));
    client.send(OFFER, 1, &[]);

    client.send(CLIPBOARD, 0, &[FIRST]);
    client.send(FIRST, 0, &text("text/plain"));
    client.send(DEVICE, 0, &[FIRST]);
    let copy = Action::Copy {
        source: FIRST,
        is_secret: false,
    };
    assert_eq!(client.actions, [copy]);
    client.server.collect(FIRST, ());
    client.collect();
    assert_eq!(client.take(FIRST), [(0, text("text/plain"))]);
    // Ritirato il testo, la sorgente non serve più.
    client.server.finish_copy(FIRST);
    client.collect();
    assert_eq!(client.take(FIRST), [(1, vec![])]);
    client.send(FIRST, 1, &[]);

    // Un'immagine non si copia, e il programma non deve attendere.
    client.actions.clear();
    client.send(CLIPBOARD, 0, &[SECOND]);
    client.send(SECOND, 0, &text("image/png"));
    client.send(DEVICE, 0, &[SECOND]);
    assert!(client.actions.is_empty());
    assert_eq!(client.take(SECOND), [(1, vec![])]);
    assert!(!client.server.is_broken());
}

#[test]
fn text_moves_through_the_clipboard() {
    const FIRST: u32 = 202;
    const SECOND: u32 = 203;
    let mut client = Client::with_window();
    client.send(1, 1, &[REGISTRY + 100]);
    let globals = client.take(REGISTRY + 100);
    client.bind(&globals, &text("wl_data_device_manager"), 3, CLIPBOARD);
    client.send(CLIPBOARD, 1, &[DEVICE, SEAT]);
    assert_eq!(client.take(DEVICE), [(0, vec![OFFER]), (5, vec![OFFER])]);

    // Il programma incolla.
    client.send_with_file(OFFER, 1, &text("text/plain"));
    assert_eq!(client.server.take_paste(), Some(()));
    client.send_with_file(OFFER, 1, &text("image/png"));
    assert_eq!(client.server.take_paste(), None);
    client.send(OFFER, 2, &[]);

    // Il programma copia, con due nomi: si usa il migliore.
    client.actions.clear();
    client.send(CLIPBOARD, 0, &[FIRST]);
    client.send(FIRST, 0, &text("text/plain"));
    client.send(FIRST, 0, &text("UTF8_STRING"));
    client.send(DEVICE, 1, &[FIRST, 0]);
    let copy = |source, is_secret| Action::Copy { source, is_secret };
    assert_eq!(client.actions, [copy(FIRST, false)]);
    assert_eq!(client.take(DEVICE).len(), 2);
    client.server.collect(FIRST, ());
    client.collect();
    assert_eq!(client.take(FIRST), [(1, text("UTF8_STRING"))]);

    // Una password, al posto del testo di prima.
    client.actions.clear();
    client.send(CLIPBOARD, 0, &[SECOND]);
    client.send(SECOND, 0, &text("text/plain"));
    client.send(SECOND, 0, &text("x-kde-passwordManagerHint"));
    client.send(DEVICE, 1, &[SECOND, 0]);
    assert_eq!(client.actions, [copy(SECOND, true)]);
    assert_eq!(client.take(FIRST), [(2, vec![])]);

    // Nel frattempo un altro programma può aver copiato.
    client.event(&EventKind::Focused(false));
    client.event(&EventKind::Focused(true));
    assert_eq!(client.take(SECOND), [(2, vec![])]);
    client.send(SECOND, 1, &[]);
    client.server.collect(SECOND, ());
    client.collect();
    assert_eq!(client.take(SECOND), []);
    assert!(!client.server.is_broken());
}

#[test]
fn keys_and_characters_match() {
    const A: u16 = 4;
    const Q: u16 = 0x14;
    const SEMICOLON: u16 = 0x33;
    let mut client = Client::with_window();
    client.take(KEYBOARD);
    let none = Modifiers::default();
    client.key(A, true, none);
    // Il carattere non è ancora noto.
    assert_eq!(client.keys(), []);
    client.event(&EventKind::Text('a'));
    client.key(A, false, none);
    assert_eq!(client.keys(), [(30, 1), (30, 0)]);
    // Con un'altra disposizione il tasto è lo stesso, ma il carattere no. Dalla seconda volta il programma lo conosce.
    for times in 0..2 {
        client.key(SEMICOLON, true, none);
        client.event(&EventKind::Text('ò'));
        assert_eq!(client.keys().contains(&(39, 0)), times == 0);
        client.key(SEMICOLON, false, none);
        client.take(KEYBOARD);
    }
    // Un carattere che nessun tasto produce ne usa uno che la tastiera non ha.
    for _ in 0..2 {
        client.event(&EventKind::Text('α'));
        assert_eq!(client.keys(), [(183, 1), (183, 0)]);
    }
    // Una scorciatoia non attende alcun carattere.
    let control = Modifiers {
        control: true,
        ..none
    };
    client.key(Q, true, control);
    assert_eq!(client.keys(), [(16, 1)]);
    // Chi perde la tastiera non riceve altro.
    client.event(&EventKind::Focused(false));
    client.key(A, true, none);
    client.event(&EventKind::Text('a'));
    assert_eq!(client.keys(), []);
}

#[test]
fn a_finger_acts_as_the_pointer_for_programs_without_touch() {
    let mut client = Client::with_window();
    client.take(POINTER);
    let position = Point { x: 2560, y: 5120 };
    for (finger, phase) in [
        (1, Phase::Down),
        (2, Phase::Down),
        (2, Phase::Up),
        (1, Phase::Up),
    ] {
        client.event(&EventKind::Touch {
            finger,
            phase,
            position,
        });
    }
    let events = client.take(POINTER).into_iter();
    let events: Vec<_> = events.filter(|(kind, _)| *kind != 5).collect();
    assert_eq!(events[0].0, 0);
    assert_eq!(events[0].1[1..], [SURFACE, 2560, 5120]);
    let buttons = events.iter().filter(|(kind, _)| *kind == 3);
    let buttons: Vec<_> = buttons.map(|(_, values)| (values[2], values[3])).collect();
    assert_eq!(buttons, [(0x110, 1), (0x110, 0)]);
}

impl Client {
    /// Come [`Self::with_window`], con un trascinamento pronto a cominciare: due formati e due azioni.
    fn with_drag(version: u32) -> Self {
        let mut client = Self::with_window();
        client.send(1, 1, &[REGISTRY + 100]);
        let globals = client.take(REGISTRY + 100);
        let name = text("wl_data_device_manager");
        client.bind(&globals, &name, version, CLIPBOARD);
        client.send(CLIPBOARD, 1, &[DEVICE, SEAT]);
        client.send(CLIPBOARD, 0, &[SOURCE]);
        client.send(SOURCE, 0, &text("text/plain"));
        client.send(SOURCE, 0, &text("x-scheda"));
        if version >= 3 {
            client.send(SOURCE, 2, &[COPY | MOVE]);
        }
        client.send(COMPOSITOR, 0, &[ICON]);
        client.point(10, 10);
        client.take(DEVICE);
        client.actions.clear();
        client
    }

    fn point(&mut self, x: i32, y: i32) {
        let position = Point {
            x: x * Point::UNIT,
            y: y * Point::UNIT,
        };
        self.event(&EventKind::PointerMoved {
            position,
            time: NOW,
        });
    }

    fn press(&mut self, is_pressed: bool) {
        self.event(&EventKind::PointerButton {
            button: Button::Primary,
            is_pressed,
            time: NOW,
        });
    }

    /// Eventi in `received` senza toglierli.
    fn peek(&mut self, object: u32) -> Vec<(u32, Vec<u32>)> {
        let received = self.received.clone();
        let events = self.take(object);
        self.received = received;
        events
    }
}

const COPY: u32 = 1;
const MOVE: u32 = 2;
/// Offerta durante un trascinamento: la prima è quella degli appunti.
const DRAGGED: u32 = OFFER + 1;

#[test]
fn data_is_dragged_inside_the_program() {
    let mut client = Client::with_drag(3);
    client.press(true);
    client.take(POINTER);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, ICON, 1]);
    // Il puntatore lascia la superficie, che diventa una possibile destinazione.
    let kinds = |events: &[(u32, Vec<u32>)]| events.iter().map(|event| event.0).collect::<Vec<_>>();
    assert_eq!(kinds(&client.peek(POINTER)), [1, 5]);
    let offered = client.peek(DRAGGED);
    assert_eq!(
        offered,
        [
            (0, text("text/plain")),
            (0, text("x-scheda")),
            (1, vec![COPY | MOVE])
        ]
    );
    let entered = client.take(DEVICE);
    assert_eq!(entered[0], (0, vec![DRAGGED]));
    assert_eq!(entered[1].1[1..], [SURFACE, 2560, 2560, DRAGGED]);
    assert_eq!(
        client.actions,
        [
            Action::Carry(WINDOW, Some(Cargo::text())),
            Action::SetCursor(WINDOW, Cursor::Forbidden)
        ]
    );

    client.send(DRAGGED, 4, &[COPY | MOVE, MOVE]);
    assert_eq!(client.peek(SOURCE), [(5, vec![MOVE])]);
    assert_eq!(client.take(DRAGGED), [(2, vec![MOVE])]);
    client.send(DRAGGED, 0, &[&[1], &text("x-scheda")[..]].concat());
    assert_eq!(client.take(SOURCE), [(0, text("x-scheda"))]);
    assert_eq!(
        client.actions.last(),
        Some(&Action::SetCursor(WINDOW, Cursor::Arrow))
    );
    // Con Ctrl si copia.
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    client.key(0xe0, true, control);
    assert_eq!(client.take(DRAGGED), [(2, vec![COPY])]);

    client.point(20, 30);
    assert_eq!(client.peek(DEVICE), [(3, vec![1000, 5120, 7680])]);
    assert_eq!(client.take(POINTER), []);
    client.press(false);
    assert_eq!(client.peek(SOURCE), [(3, vec![])]);
    assert_eq!(client.peek(DEVICE), [(4, vec![])]);
    // Il puntatore torna al programma, senza il rilascio.
    assert_eq!(kinds(&client.take(POINTER)), [0, 5]);

    // I dati passano dal flusso di chi riceve a chi trascina.
    client.send_with_file(DRAGGED, 1, &text("x-scheda"));
    assert_eq!(client.take(SOURCE), [(1, text("x-scheda"))]);
    client.send_with_file(DRAGGED, 1, &text("altro"));
    assert_eq!(client.take(SOURCE), []);
    client.send(DRAGGED, 3, &[]);
    assert_eq!(client.take(SOURCE), [(4, vec![])]);
    client.send(DRAGGED, 2, &[]);
    client.send(SOURCE, 1, &[]);
    assert!(!client.server.is_broken());
}

#[test]
fn a_drag_can_be_refused_or_cancelled() {
    let start = [SOURCE, SURFACE, 0, 1];
    // Nessuno ha accettato.
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &start);
    client.take(DEVICE);
    client.press(false);
    assert_eq!(client.peek(DEVICE), [(2, vec![])]);
    assert_eq!(client.take(SOURCE), [(2, vec![])]);

    // Esc annulla: il programma non riceve più nulla fino al rilascio.
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &start);
    client.take(KEYBOARD);
    client.key(0x29, true, Modifiers::default());
    assert_eq!(client.peek(SOURCE), [(2, vec![])]);
    assert_eq!(client.keys(), []);
    client.point(30, 30);
    assert_eq!(client.peek(DEVICE), []);
    assert_eq!(client.take(POINTER), []);
    client.press(false);
    assert_eq!(client.take(POINTER)[0].0, 0);

    // Senza un pulsante premuto non comincia.
    let mut client = Client::with_drag(3);
    client.send(DEVICE, 0, &start);
    assert_eq!(client.peek(SOURCE), [(2, vec![])]);
    assert_eq!(client.take(DEVICE), []);

    // Fuori dalla finestra, e poi la finestra si chiude.
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &start);
    client.take(DEVICE);
    client.point(500, 10);
    assert_eq!(client.take(DEVICE), [(2, vec![])]);
    client.send(TOPLEVEL, 0, &[]);
    assert_eq!(client.take(SOURCE), [(2, vec![])]);
    assert!(client.server.drag.is_none() && !client.server.is_broken());
}

/// Prima della versione 3 si poteva solo copiare, e basta accettare un formato.
#[test]
fn older_programs_can_drag() {
    let mut client = Client::with_drag(1);
    client.press(true);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, 0, 1]);
    assert_eq!(client.take(DRAGGED).len(), 2);
    client.send(DRAGGED, 0, &[&[1], &text("text/plain")[..]].concat());
    client.take(SOURCE);
    client.press(false);
    assert_eq!(client.peek(DEVICE), [(4, vec![])]);
    assert_eq!(client.take(SOURCE), []);
    // Ciò che resta dentro il programma non ha una sorgente.
    client.send(DRAGGED, 2, &[]);
    client.press(true);
    client.send(DEVICE, 0, &[0, SURFACE, 0, 1]);
    let entered = client.take(DEVICE);
    assert_eq!(entered[0].1[1..], [SURFACE, 2560, 2560, 0]);
    client.press(false);
    assert_eq!(client.take(DEVICE), [(4, vec![])]);
}

#[test]
fn the_picture_follows_the_pointer() {
    const SMALL: u32 = 210;
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, ICON, 1]);
    client.send(POOL, 0, &[SMALL, 0, 20, 10, 80, 0]);
    client.actions.clear();
    client.send(ICON, 1, &[SMALL, 5, 6]);
    client.send(ICON, 6, &[]);
    let area = |x, y, width, height| crate::Rect {
        x,
        y,
        width,
        height,
    };
    let drawn = |client: &Client| match client.actions[..] {
        [Action::Present(WINDOW, area)] => area,
        ref other => panic!("azioni inattese: {other:?}"),
    };
    // La prima immagine ridisegna tutto ciò che sta sotto e a destra, anche dal posto di prima.
    assert_eq!(drawn(&client), area(10, 10, 190, 90));
    client.actions.clear();
    client.point(40, 10);
    // Il posto di prima e quello nuovo.
    assert_eq!(drawn(&client), area(15, 16, 50, 10));
    // Sotto l'immagine c'è comunque la finestra.
    client.take(DEVICE);
    client.point(50, 20);
    assert_eq!(client.take(DEVICE)[0].0, 3);
    client.press(false);
    assert!(client.server.layers(SURFACE).len() == 1);
    // Una finestra non può seguire il puntatore.
    client.press(true);
    client.send(DEVICE, 0, &[0, SURFACE, SURFACE, 1]);
    assert!(client.server.is_broken());
}

#[test]
fn a_finger_drags_too() {
    const TOUCH: u32 = 211;
    let mut client = Client::with_drag(3);
    client.send(SEAT, 2, &[TOUCH]);
    let touch = |client: &mut Client, phase, x| {
        let position = Point {
            x: x * Point::UNIT,
            y: 2560,
        };
        client.event(&EventKind::Touch {
            finger: 4,
            phase,
            position,
        });
    };
    touch(&mut client, Phase::Down, 10);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, 0, 1]);
    client.send(DRAGGED, 4, &[COPY, COPY]);
    client.send(DRAGGED, 0, &[&[1], &text("text/plain")[..]].concat());
    client.received.clear();
    touch(&mut client, Phase::Moved, 50);
    assert_eq!(client.peek(TOUCH), []);
    assert_eq!(client.take(DEVICE), [(3, vec![1000, 12800, 2560])]);
    touch(&mut client, Phase::Up, 50);
    assert_eq!(client.take(DEVICE), [(4, vec![])]);
}

fn over(load: Load, x: i32) -> EventKind {
    let position = Point {
        x: x * Point::UNIT,
        y: 2560,
    };
    EventKind::CargoOver { load, position }
}

#[test]
fn a_text_leaves_for_another_application() {
    for version in [1, 3] {
        let mut client = Client::with_drag(version);
        client.press(true);
        client.send(DEVICE, 0, &[SOURCE, SURFACE, 0, 1]);
        client.take(DEVICE);
        client.event(&EventKind::CargoOut(Some(Load::Text)));
        assert_eq!(client.take(DEVICE), [(2, vec![])]);
        // Fuori, anche dove un'altra finestra copre la sua, il programma non sa più nulla.
        client.point(20, 20);
        assert_eq!(client.peek(DEVICE), []);
        client.take(SOURCE);
        client.actions.clear();
        client.event(&EventKind::CargoWanted);
        let mut expected = vec![(0, text("text/plain"))];
        if version >= 3 {
            expected.extend([(5, vec![COPY]), (3, vec![])]);
        }
        assert_eq!(client.take(SOURCE), expected);
        assert_eq!(client.actions, [Action::Give(SOURCE)]);
        client.press(false);
        assert_eq!(client.peek(SOURCE), []);
        client.server.collect(SOURCE, ());
        client.collect();
        assert_eq!(client.take(SOURCE), [(1, text("text/plain"))]);
        client.server.finish_give(SOURCE);
        client.collect();
        let end = if version >= 3 {
            vec![(4, vec![])]
        } else {
            vec![]
        };
        assert_eq!(client.take(SOURCE), end);
        assert!(client.server.drag.is_none());
    }

    // Tornato nella finestra, e poi annullato.
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, 0, 1]);
    client.event(&EventKind::CargoOut(Some(Load::Text)));
    client.take(DEVICE);
    client.point(20, 10);
    client.event(&EventKind::CargoOut(None));
    assert_eq!(client.take(DEVICE)[1].1[1..4], [SURFACE, 5120, 2560]);
    client.actions.clear();
    client.key(0x29, true, Modifiers::default());
    assert!(client.actions.contains(&Action::Carry(WINDOW, None)));
    client.event(&EventKind::CargoWanted);
    client.press(false);
    assert_eq!(client.take(SOURCE), [(2, vec![])]);
}

#[test]
fn what_the_program_does_not_describe_as_text_stays_inside() {
    let mut client = Client::with_drag(3);
    client.press(true);
    client.send(DEVICE, 0, &[0, SURFACE, 0, 1]);
    let carried = Action::Carry(WINDOW, Some(Cargo::private()));
    assert_eq!(client.actions[0], carried);
    // Un'altra finestra dello stesso programma: qui è la stessa, che ne fa le veci.
    client.event(&EventKind::CargoOut(Some(Load::Private)));
    client.take(DEVICE);
    client.actions.clear();
    client.event(&over(Load::Private, 30));
    assert_eq!(client.take(DEVICE)[0].1[1..], [SURFACE, 7680, 2560, 0]);
    assert_eq!(client.actions, [Action::Accept(WINDOW, true)]);
    client.event(&EventKind::CargoWanted);
    client.press(false);
    assert_eq!(client.take(DEVICE), [(4, vec![])]);
}

#[test]
fn a_text_arrives_from_another_application() {
    let mut client = Client::with_drag(3);
    // Senza il permesso di vedere i documenti non arrivano.
    client.event(&over(Load::Files, 10));
    client.event(&over(Load::Application, 10));
    assert_eq!(client.take(DEVICE), []);
    client.event(&over(Load::Text, 10));
    let entered = client.peek(DEVICE);
    assert_eq!(entered[1].1[1..], [SURFACE, 2560, 2560, DRAGGED]);
    let offered = client.take(DRAGGED);
    assert_eq!(offered[0], (0, text("text/plain;charset=utf-8")));
    assert_eq!(offered[3], (1, vec![COPY]));
    assert_eq!(client.actions, []);
    client.send(DRAGGED, 4, &[COPY | MOVE, MOVE]);
    client.send(DRAGGED, 0, &[&[1], &text("text/plain")[..]].concat());
    assert_eq!(client.take(DRAGGED), [(2, vec![COPY])]);
    assert_eq!(client.actions, [Action::Accept(WINDOW, true)]);
    // Il puntatore è di un altro: nemmeno Esc lo riguarda.
    client.key(0x29, true, Modifiers::default());
    client.event(&over(Load::Text, 20));
    assert_eq!(client.take(DEVICE), [(3, vec![1000, 5120, 2560])]);
    // Chi chiede il testo prima del rilascio attende.
    client.send_with_file(DRAGGED, 1, &text("text/plain"));
    client.send_with_file(DRAGGED, 1, &text("image/png"));
    assert_eq!(client.server.take_drop(), None);
    client.actions.clear();
    client.event(&EventKind::CargoLanded);
    assert_eq!(client.take(DEVICE), [(4, vec![])]);
    assert_eq!(client.actions, [Action::Receive(Load::Text)]);
    client.send_with_file(DRAGGED, 1, &text("UTF8_STRING"));
    let files = [(); 3].map(|()| client.server.take_drop());
    assert_eq!(files, [Some(()), Some(()), None]);
    client.send(DRAGGED, 3, &[]);
    client.send(DRAGGED, 2, &[]);
    // Ora può trascinare lui.
    client.press(true);
    client.send(DEVICE, 0, &[SOURCE, SURFACE, 0, 1]);
    assert!(client.take(DEVICE).len() > 1 && !client.server.is_broken());
}

#[test]
fn documents_arrive_where_they_are_visible_and_can_be_refused() {
    let mut client = Client::with_drag(3);
    client.server.take_files();
    client.event(&over(Load::Files, 10));
    let offered = client.take(DRAGGED);
    assert_eq!(offered[0], (0, text("text/uri-list")));
    assert_eq!(offered.len(), 2);
    client.send_with_file(DRAGGED, 1, &text("text/uri-list"));
    // L'utente ci ripensa.
    client.event(&EventKind::CargoLeft);
    assert_eq!(client.take(DEVICE), [(2, vec![])]);
    client.event(&EventKind::CargoLanded);
    assert_eq!(client.server.take_drop(), None);
    assert_eq!(client.actions, []);
    // Lasciato dove il programma non lo vuole.
    client.event(&over(Load::Files, 10));
    client.event(&EventKind::CargoLanded);
    assert_eq!(client.take(DEVICE).last(), Some(&(2, vec![])));
    assert_eq!(client.actions, []);
}

/// Oggetto, richiesta e valori: nuovo oggetto, superficie, immagine, scala, formato, misura e numero qualsiasi.
const REQUESTS: [(u32, u32, &str); 42] = [
    (DEVICE, 0, "dsix"),
    (DEVICE, 0, "fsix"),
    (ICON, 1, "pxx"),
    (ICON, 6, ""),
    (CLIPBOARD, 0, "n"),
    (CLIPBOARD, 1, "n"),
    (DEVICE, 1, "xx"),
    (OFFER, 1, "x"),
    (COMPOSITOR, 0, "n"),
    (COMPOSITOR, 1, "n"),
    (MEMORY, 0, "nx"),
    (POOL, 0, "nxwwxf"),
    (POOL, 2, "x"),
    (SURFACE, 1, "pff"),
    (SURFACE, 2, "xxxx"),
    (SURFACE, 3, "n"),
    (SURFACE, 6, ""),
    (SURFACE, 8, "c"),
    (SURFACE, 9, "xxxx"),
    (SHELL, 1, "n"),
    (SHELL_SURFACE, 3, "xxww"),
    (TOPLEVEL, 7, "xx"),
    (TOPLEVEL, 8, "ww"),
    (POINTER, 0, "xsxx"),
    (LAYER, 1, "xx"),
    (LAYER, 2, "s"),
    (LAYER, 3, "s"),
    (LAYER, 4, ""),
    (LAYER, 5, ""),
    (LAYER_SURFACE, 1, "pff"),
    (LAYER_SURFACE, 2, "xxxx"),
    (LAYER_SURFACE, 5, "f"),
    (LAYER_SURFACE, 6, ""),
    (MENU_SURFACE, 1, "pff"),
    (MENU_SURFACE, 9, "xxxx"),
    (MENU_SURFACE, 6, ""),
    (PLACE, 1, "ww"),
    (PLACE, 2, "xxww"),
    (PLACE, 3, "w"),
    (PLACE, 6, "xx"),
    (LAYER_SURFACE, 8, "c"),
    (SURFACE, 7, "c"),
];

/// Richieste a caso, in parte sensate: possono chiudere la connessione, mai interrompere chi la serve.
#[test]
fn hostile_programs_only_break_their_connection() {
    let mut seed = 0x2026_1228_u64;
    let mut random = |limit: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as u32 % limit
    };
    let mut longest = 0;
    for _ in 0..1000 {
        let mut client = Client::with_window();
        client.send(1, 1, &[REGISTRY + 100]);
        let globals = client.take(REGISTRY + 100);
        client.bind(&globals, &text("wl_subcompositor"), 1, LAYERS);
        let clipboard = text("wl_data_device_manager");
        client.bind(&globals, &clipboard, 3, CLIPBOARD);
        client.send(CLIPBOARD, 1, &[DEVICE, SEAT]);
        client.send(CLIPBOARD, 0, &[SOURCE]);
        client.send(SOURCE, 0, &clipboard);
        client.send(SOURCE, 2, &[7]);
        client.send(COMPOSITOR, 0, &[ICON]);
        for (object, kind, values) in [
            (COMPOSITOR, 0, &[LAYER_SURFACE][..]),
            (LAYERS, 1, &[LAYER, LAYER_SURFACE, SURFACE]),
            (SHELL, 1, &[PLACE]),
            (PLACE, 1, &[40, 30]),
            (PLACE, 2, &[10, 10, 1, 1]),
            (COMPOSITOR, 0, &[MENU_SURFACE]),
            (SHELL, 2, &[MENU_SHELL, MENU_SURFACE]),
            (MENU_SHELL, 2, &[MENU, SHELL_SURFACE, PLACE]),
            (MENU_SURFACE, 6, &[]),
        ] {
            client.send(object, kind, values);
        }
        assert!(!client.server.is_broken());
        client.server.take_files();
        for (kind, values) in client.take(MENU_SHELL) {
            assert_eq!(kind, 0);
            client.send(MENU_SHELL, 4, &values);
        }
        let mut next = ICON + 1;
        let mut offer = None;
        let mut count = 0;
        while !client.server.is_broken() && count < 60 {
            count += 1;
            // Quasi sempre una richiesta ben formata, con numeri estremi.
            let (object, kind, shape) = match random(200) {
                0 => (
                    1 + random(next - 1),
                    random(12),
                    &"xxxx"[..random(5) as usize],
                ),
                _ => REQUESTS[random(REQUESTS.len() as u32) as usize],
            };
            let values: Vec<u32> = (shape.bytes())
                .map(|kind| match kind {
                    b'n' => {
                        next += 1;
                        next - 1
                    }
                    b's' => SURFACE,
                    b'd' => SOURCE,
                    b'i' => ICON * random(2),
                    b'p' => PICTURE,
                    b'c' => 1 + random(3),
                    b'f' => random(2),
                    b'w' => 1 + random(300),
                    _ => match random(4) {
                        0 => u32::MAX - random(300),
                        1 => i32::MAX as u32 - random(300),
                        2 => 1 << 31 | random(300),
                        _ => random(300),
                    },
                })
                .collect();
            client.send(object, kind, &values);
            let position = Point {
                x: random(60_000) as i32,
                y: random(30_000) as i32,
            };
            let is_pressed = random(2) == 0;
            let load = [Load::Text, Load::Files, Load::Private][random(3) as usize];
            client.event(&match random(10) {
                5 => EventKind::CargoOver { load, position },
                6 => EventKind::CargoLeft,
                7 => EventKind::CargoLanded,
                8 => EventKind::CargoWanted,
                9 => EventKind::CargoOut(is_pressed.then_some(load)),
                0 => EventKind::PointerMoved {
                    position,
                    time: NOW,
                },
                1 => EventKind::PointerButton {
                    button: Button::Primary,
                    is_pressed,
                    time: NOW,
                },
                2 => EventKind::Shown(NOW),
                3 => EventKind::Focused(is_pressed),
                _ => EventKind::Text('à'),
            });
            for (kind, values) in client.take(DEVICE) {
                if kind == 0 {
                    offer = Some(values[0]);
                }
            }
            if let Some(id) = offer {
                match random(6) {
                    0 => client.send(id, 0, &[&[1], &clipboard[..]].concat()),
                    1 => client.send_with_file(id, 1, &clipboard),
                    2 => {
                        client.send(id, 2, &[]);
                        offer = None;
                    }
                    3 => client.send(id, 3, &[]),
                    _ => client.send(id, 4, &[random(9), random(9)]),
                }
            }
            for action in core::mem::take(&mut client.actions) {
                match action {
                    Action::Present(window, area) => {
                        client.server.draw(window, area, |_, _, _| {});
                    }
                    Action::Give(source) => {
                        client.server.collect(source, ());
                        client.server.finish_give(source);
                    }
                    Action::Receive(_) => while client.server.take_drop().is_some() {},
                    _ => {}
                }
            }
        }
        longest = longest.max(count);
    }
    assert!(longest > 30, "nessuna connessione è durata");
}
