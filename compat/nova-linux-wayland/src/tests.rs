use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{
    Button, Configuration, EventKind, Modifiers, Phase, Point, Scale, Size, WindowId,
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
        assert_eq!(client.take(FRAME), by_the_system);
    }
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
    // Con un'altra disposizione il tasto è lo stesso, ma il carattere no.
    client.key(SEMICOLON, true, none);
    client.event(&EventKind::Text('ò'));
    client.key(SEMICOLON, false, none);
    let keys = client.keys();
    let [(pressed, 1), (released, 0)] = keys[..] else {
        panic!("tasti inattesi: {keys:?}");
    };
    assert!(pressed == released && pressed >= 0x300);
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

/// Oggetto, richiesta e valori: nuovo oggetto, superficie, immagine, scala, formato, misura e numero qualsiasi.
const REQUESTS: [(u32, u32, &str); 38] = [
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
        for (kind, values) in client.take(MENU_SHELL) {
            assert_eq!(kind, 0);
            client.send(MENU_SHELL, 4, &values);
        }
        let mut next = DEVICE + 1;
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
            client.event(&match random(5) {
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
            for action in core::mem::take(&mut client.actions) {
                if let Action::Present(window, area) = action {
                    client.server.draw(window, area, |_, _, _| {});
                }
            }
        }
        longest = longest.max(count);
    }
    assert!(longest > 30, "nessuna connessione è durata");
}
