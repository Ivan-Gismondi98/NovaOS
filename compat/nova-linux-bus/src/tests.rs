extern crate std;

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use nova_linux_abi::Dialog;

use crate::message::{self, Message, Sent};
use crate::wire::{Reader, Writer};
use crate::{Chooser, Pending, Server};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const BUS: &str = "org.freedesktop.DBus";
const ENTRY: &[u8] = b"\0AUTH EXTERNAL 31303030\r\nNEGOTIATE_UNIX_FD\r\nBEGIN\r\n";

/// Ciò che l'utente ha deciso, e le finestre aperte finora.
#[derive(Clone, Default)]
struct User {
    choice: Rc<RefCell<Option<Option<String>>>>,
    opened: Rc<RefCell<Vec<Dialog>>>,
    is_denied: bool,
}

impl Chooser for User {
    type Pending = Self;

    fn choose(&self, dialog: &Dialog) -> Option<Self> {
        self.opened.borrow_mut().push(dialog.clone());
        (!self.is_denied).then(|| self.clone())
    }
}

impl Pending for User {
    fn path(&self) -> Option<Option<String>> {
        self.choice.borrow().clone()
    }
}

/// Una richiesta, come la scriverebbe un programma.
fn call(target: [&str; 4], signature: &str, body: &[u8]) -> Vec<u8> {
    let [destination, path, interface, member] = target;
    let mut data = Vec::new();
    Sent::signal(path, interface, member).write(7, ":1.1", destination, signature, body, &mut data);
    // Il tipo, e la richiesta di una risposta.
    data[1] = message::CALL;
    data[2] = 0;
    data
}

fn ask(member: &str, write: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut body = Writer::default();
    body.text("");
    body.text("Titolo");
    body.list(b'{', write);
    call([PORTAL, "/x", CHOOSER, member], "ssa{sv}", &body.0)
}

fn option(body: &mut Writer, name: &str, value: &str) {
    body.align(8);
    body.text(name);
    body.signature("s");
    body.text(value);
}

/// Il tipo, il membro o l'errore, e il primo testo o numero di ogni messaggio.
fn read(mut data: &[u8]) -> Vec<(u8, String, Vec<u8>)> {
    let mut messages = Vec::new();
    while let Some(length) = message::length(data).unwrap() {
        let message = Message::read(&data[..length]).unwrap();
        assert_eq!(message.destination, ":1.1");
        messages.push((message.kind, message.member.into(), message.body.into()));
        data = &data[length..];
    }
    assert_eq!(data, []);
    messages
}

fn enter(user: &User) -> Server<User> {
    let mut server = Server::new(user.clone());
    server.receive(ENTRY);
    let output = server.take_output(usize::MAX);
    let output = str::from_utf8(&output).unwrap();
    let lines: Vec<_> = output.split("\r\n").collect();
    assert!(lines[0].starts_with("OK ") && lines[0].len() == 35);
    assert_eq!(lines[1..], ["ERROR", ""]);
    server
}

fn first(body: &[u8]) -> &str {
    Reader::new(body).text().unwrap()
}

#[test]
fn a_chosen_file_becomes_an_address() {
    let user = User::default();
    let mut server = enter(&user);
    // Anche un byte alla volta.
    for byte in ask("OpenFile", |body| option(body, "handle_token", "nova_1")) {
        server.receive(&[byte]);
    }
    let messages = read(&server.take_output(usize::MAX));
    let [(2, _, body)] = &messages[..] else {
        panic!("{messages:?}");
    };
    let path = "/org/freedesktop/portal/desktop/request/1_1/nova_1";
    assert_eq!(first(body), path);
    assert_eq!(*user.opened.borrow(), [Dialog::Open(vec![])]);
    assert!(!server.update() && server.dialogs().count() == 1);

    *user.choice.borrow_mut() = Some(Some("/documenti/Perché no.txt".into()));
    assert!(server.update() && server.dialogs().count() == 0);
    let messages = read(&server.take_output(usize::MAX));
    let [(4, member, body)] = &messages[..] else {
        panic!("{messages:?}");
    };
    assert_eq!(member, "Response");
    let mut reader = Reader::new(body);
    assert_eq!(reader.number(), Some(0));
    let mut found = Vec::new();
    let read = reader.list(b'{', |reader| {
        assert_eq!(reader.text()?, "uris");
        assert_eq!(reader.variant()?, "as");
        reader.list(b's', |reader| {
            found.push(String::from(reader.text()?));
            Some(())
        })
    });
    assert!(read.is_some() && reader.offset() == body.len());
    assert_eq!(found, ["file:///documenti/Perch%C3%A9%20no.txt"]);
    assert!(!server.update());
}

#[test]
fn filters_and_names_reach_the_window() {
    let user = User::default();
    let mut server = enter(&user);
    let filters = |body: &mut Writer, kind, pattern: &str| {
        body.align(8);
        body.text("filters");
        body.signature("a(sa(us))");
        body.list(b'(', |body| {
            body.align(8);
            body.text("Testi");
            body.list(b'(', |body| {
                for (kind, pattern) in [(0, "*.txt"), (kind, pattern)] {
                    body.align(8);
                    body.number(kind);
                    body.text(pattern);
                }
            });
        });
    };
    server.receive(&ask("OpenFile", |body| filters(body, 0, "*.MD")));
    server.receive(&ask("OpenFile", |body| filters(body, 1, "text/plain")));
    server.receive(&ask("SaveFile", |body| {
        filters(body, 0, "*.md");
        option(body, "current_name", "Appunti");
        // Un'opzione sconosciuta non cambia le altre.
        body.align(8);
        body.text("altro");
        body.signature("a{sv}");
        body.list(b'{', |body| option(body, "a", "b"));
        option(body, "accept_label", "Salva");
    }));
    let expected = [
        Dialog::Open(vec!["txt".into(), "md".into()]),
        Dialog::Open(vec![]),
        Dialog::Save("Appunti.txt".into()),
    ];
    assert_eq!(*user.opened.borrow(), expected);
}

#[test]
fn what_cannot_be_shown_ends_at_once() {
    let user = User {
        is_denied: true,
        ..User::default()
    };
    let mut server = enter(&user);
    let folder = ask("OpenFile", |body| {
        body.align(8);
        body.text("directory");
        body.signature("b");
        body.number(1);
    });
    for (request, opened) in [(folder, 1), (ask("SaveFile", |_| ()), 2)] {
        server.receive(&request);
        let messages = read(&server.take_output(usize::MAX));
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].1, "Response");
        assert_eq!(Reader::new(&messages[1].2).number(), Some(2));
        assert_eq!(user.opened.borrow().len(), opened);
        assert_eq!(server.dialogs().count(), 0);
    }
    assert_eq!(user.opened.borrow()[0], Dialog::Folder);
    // Un nome che uscirebbe dal suo posto.
    server.receive(&ask("OpenFile", |body| option(body, "handle_token", "a/b")));
    assert_eq!(read(&server.take_output(usize::MAX))[0].0, 3);
    assert!(!server.is_broken());
}

#[test]
fn windows_can_be_closed_and_are_few() {
    let user = User::default();
    let mut server = enter(&user);
    for _ in 0..6 {
        server.receive(&ask("OpenFile", |body| option(body, "handle_token", "a")));
    }
    let kinds: Vec<_> = read(&server.take_output(usize::MAX))
        .iter()
        .map(|message| message.0)
        .collect();
    assert_eq!(kinds, [2, 2, 2, 2, 3, 3]);
    let path = "/org/freedesktop/portal/desktop/request/1_1/a";
    let request = "org.freedesktop.portal.Request";
    server.receive(&call([PORTAL, path, request, "Close"], "", &[]));
    assert_eq!(server.dialogs().count(), 0);
}

#[test]
fn only_the_portal_exists() {
    let mut server = enter(&User::default());
    let mut ask = |member, name: &str| {
        let mut body = Writer::default();
        body.text(name);
        server.receive(&call([BUS, "/", BUS, member], "s", &body.0));
        let messages = read(&server.take_output(usize::MAX));
        (messages[0].0, String::from(first(&messages[0].2)))
    };
    assert_eq!(ask("Hello", ""), (2, ":1.1".into()));
    assert_eq!(ask("GetNameOwner", PORTAL), (2, ":1.0".into()));
    assert_eq!(ask("GetNameOwner", "org.a11y.Bus").0, 3);
    assert_eq!(ask("StartServiceByName", "org.a11y.Bus").0, 3);
    server.receive(&call(["org.a11y.Bus", "/", "a.b", "C"], "", &[]));
    assert_eq!(read(&server.take_output(usize::MAX))[0].0, 3);
}

/// Ogni richiesta, con un byte cambiato, si rifiuta o si esegue: il programma non si interrompe.
#[test]
fn hostile_messages_are_harmless() {
    let good = ask("SaveFile", |body| {
        option(body, "current_name", "a");
        option(body, "handle_token", "b");
    });
    let mut state = 1_u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let mut broken = 0;
    for _ in 0..20_000 {
        let mut data = good.clone();
        for _ in 0..1 + random() % 3 {
            let place = random() as usize % data.len();
            data[place] = random() as u8;
        }
        let mut server = Server::new(User::default());
        server.receive(ENTRY);
        server.receive(&data);
        server.receive(&good);
        broken += u32::from(server.is_broken());
    }
    assert!(broken > 1000);
    // Tipi uno dentro l'altro oltre il limite.
    let mut body = Writer::default();
    body.text("");
    body.text("");
    body.list(b'{', |body| {
        body.text("a");
        for _ in 0..100 {
            body.signature("v");
        }
    });
    let mut server = enter(&User::default());
    server.receive(&call(
        [PORTAL, "/", CHOOSER, "OpenFile"],
        "ssa{sv}",
        &body.0,
    ));
    assert_eq!(read(&server.take_output(usize::MAX))[0].0, 3);
}

/// Certi programmi ricavano il formato in cui salvare dal gruppo che accompagna la risposta.
#[test]
fn the_answer_names_a_filter() {
    let write = |body: &mut Writer, name: &str, pattern: &str| {
        body.align(8);
        body.text(name);
        body.list(b'(', |body| {
            body.align(8);
            body.number(0);
            body.text(pattern);
        });
    };
    let answer = |current: Option<&str>, path: &str| {
        let user = User::default();
        let mut server = enter(&user);
        server.receive(&ask("SaveFile", |body| {
            body.align(8);
            body.text("filters");
            body.signature("a(sa(us))");
            body.list(b'(', |body| {
                for (name, pattern) in [
                    ("Uno", "*.[dD][oO][cC][xX]"),
                    ("Due", "*.docx"),
                    ("Testi", "*.txt"),
                ] {
                    write(body, name, pattern);
                }
            });
            if let Some(name) = current {
                body.align(8);
                body.text("current_filter");
                body.signature("(sa(us))");
                write(body, name, "*.docx");
            }
        }));
        server.take_output(usize::MAX);
        *user.choice.borrow_mut() = Some(Some(path.into()));
        assert!(server.update());
        let messages = read(&server.take_output(usize::MAX));
        let mut reader = Reader::new(&messages[0].2);
        let mut found = None;
        reader.number().unwrap();
        let result = reader.list(b'{', |reader| {
            if reader.text()? == "current_filter" {
                assert_eq!(reader.variant()?, "(sa(us))");
                reader.align(8)?;
                found = Some(String::from(reader.text()?));
                reader.skip(b"a(us)")
            } else {
                let kind = reader.variant()?;
                reader.skip(kind.as_bytes())
            }
        });
        assert!(result.is_some());
        found
    };
    assert_eq!(
        answer(Some("Due"), "/documenti/a.DOCX").as_deref(),
        Some("Due")
    );
    assert_eq!(answer(None, "/documenti/a.docx").as_deref(), Some("Uno"));
    assert_eq!(
        answer(Some("Due"), "/documenti/a.txt").as_deref(),
        Some("Testi")
    );
    assert_eq!(
        answer(Some("Due"), "/documenti/a.altro").as_deref(),
        Some("Due")
    );
}
