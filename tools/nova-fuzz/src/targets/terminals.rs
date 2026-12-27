//! Ciò che un programma scrive in un terminale, e i tasti dell'utente.

use nova_terminal::{MAX_INPUT, Settings, Terminal};
use nova_terminal_screen::Screen;

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "schermo-terminale",
        seeds: || SCREENS.map(<[u8]>::to_vec).into(),
        run: show,
        is_fixed: false,
    },
    Target {
        name: "terminale",
        seeds: || {
            vec![
                [
                    &Settings::default().encode()[..],
                    b"\0ls\n\x01uno\ttre\n\0a\x7f\x03\x04",
                ]
                .concat(),
            ]
        },
        run: talk,
        is_fixed: false,
    },
];

/// Dimensione dello schermo, poi testo e sequenze. Il byte 0xff precede una nuova dimensione.
const SCREENS: [&[u8]; 3] = [
    b"\x18\x50uno\r\ndue\ttre\x1b[1;31mrosso\x1b[0m\x1b[2;5H\x1b[3J\x1b]0;titolo\x07\x1b[6n",
    b"\x05\x0a\x1b[?1049h\x1b[2;4r\x1b[4L\x1b[3@\x1b[99b\x1bM\x1b[?2004h\xff\x02\x03\x1b[?1049l",
    b"\x03\x08\xe6\xbc\xa2\xe5\xad\x97e\xcc\x81\x1b[38;2;1;2;3m\x1b[4:3m\x1b[2P\x1b[5X\xff\x40\x40\x1b[2S\x1b[2T",
];

fn show(data: &[u8]) {
    const HISTORY: usize = 50;
    /// Oltre questo le risposte si perdono: chi non le legge non deve consumare memoria.
    const REPLIES: usize = 4096;
    let Some(([rows, columns], text)) = data.split_first_chunk() else {
        return;
    };
    let mut screen = Screen::new((*rows).into(), (*columns).into(), HISTORY);
    // 0xff non compare mai nel testo in UTF-8.
    for (index, part) in text.split(|byte| *byte == 0xff).enumerate() {
        let part = match part {
            [rows, columns, rest @ ..] if index > 0 => {
                screen.resize((*rows).into(), (*columns).into());
                rest
            }
            _ => part,
        };
        screen.write(part);
        let (rows, columns) = screen.size();
        assert_eq!(screen.rows().len(), rows, "righe");
        assert!(screen.history().len() <= HISTORY, "cronologia");
        if let Some(cursor) = screen.cursor() {
            assert!(cursor.row < rows && cursor.column < columns, "cursore");
        }
        let changed = screen.take_changed();
        assert!(changed.iter().all(|row| *row < rows), "righe cambiate");
        for row in screen.rows().chain(screen.history()) {
            let _ = row.text().count();
        }
        assert!(!screen.title().contains(char::is_control), "titolo");
        assert!(screen.take_replies().len() <= REPLIES, "risposte");
    }
}

/// Impostazioni, poi righe che iniziano con chi parla: l'utente se il primo byte è pari, il programma altrimenti.
fn talk(data: &[u8]) {
    let Some((settings, data)) = data.split_first_chunk() else {
        return;
    };
    let settings = Settings::decode(settings);
    let mut terminal = Terminal::new(settings);
    for part in data.split_inclusive(|byte| *byte == b'\n') {
        let (who, text) = (part[0], &part[1..]);
        match who % 8 {
            0 | 2 | 4 => terminal.type_bytes(text, |_| ()),
            // Il programma cambia modo, come fa un editor.
            6 => {
                let options = settings.options.map(|option| option ^ u32::from(who >> 3));
                terminal.set(Settings {
                    options,
                    ..settings
                });
            }
            _ => terminal.write(text),
        }
        assert!(terminal.available() <= MAX_INPUT, "tasti in attesa");
        let _ = terminal.take_shown();
        let mut target = [0; 7];
        if who >= 128
            && let Some(count) = terminal.read(&mut target)
        {
            assert!(count <= target.len(), "lettura");
        }
    }
    // Ciò che resta si legge in un numero finito di volte.
    let mut target = [0; 64];
    for _ in 0..=2 * MAX_INPUT {
        if terminal.read(&mut target).is_none() {
            return;
        }
    }
    panic!("lettura senza fine");
}
