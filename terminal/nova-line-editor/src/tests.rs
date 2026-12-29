use alloc::string::ToString;
use alloc::vec;

use super::*;

/// Uno schermo che capisce solo ciò che l'editor scrive.
struct Screen {
    columns: usize,
    rows: Vec<Vec<char>>,
    at: Place,
    /// L'ultima cella è piena: si va a capo con il prossimo carattere.
    is_full: bool,
}

impl Screen {
    fn new(columns: usize) -> Self {
        Self {
            columns,
            rows: vec![Vec::new()],
            at: (0, 0),
            is_full: false,
        }
    }

    fn put(&mut self, character: char) {
        let width = character.width().unwrap_or(0);
        if self.is_full || self.at.1 + width > self.columns {
            self.at = (self.at.0 + 1, 0);
            self.is_full = false;
        }
        while self.rows.len() <= self.at.0 {
            self.rows.push(Vec::new());
        }
        let row = &mut self.rows[self.at.0];
        while row.len() < self.at.1 + width {
            row.push(' ');
        }
        row[self.at.1] = character;
        self.at.1 += width;
        if self.at.1 == self.columns {
            self.at.1 -= 1;
            self.is_full = true;
        }
    }

    fn write(&mut self, text: &str) {
        let mut characters = text.chars();
        while let Some(character) = characters.next() {
            match character {
                '\r' => {
                    self.at.1 = 0;
                    self.is_full = false;
                }
                '\n' => {
                    self.at.0 += 1;
                    self.is_full = false;
                    while self.rows.len() <= self.at.0 {
                        self.rows.push(Vec::new());
                    }
                }
                '\x1b' => {
                    assert_eq!(characters.next(), Some('['));
                    let mut number = String::new();
                    let last = characters
                        .find(|c| {
                            number.push(*c);
                            c.is_ascii_alphabetic()
                        })
                        .unwrap();
                    number.pop();
                    let count = number.parse().unwrap_or(1);
                    match last {
                        'A' => self.at.0 -= count,
                        'C' => self.at.1 += count,
                        'H' => self.at = (0, 0),
                        'J' if number == "2" => self.rows = vec![Vec::new()],
                        'J' => {
                            self.rows.truncate(self.at.0 + 1);
                            self.rows[self.at.0].truncate(self.at.1);
                        }
                        'h' | 'l' | 'm' => {}
                        _ => panic!("{last}"),
                    }
                }
                _ => self.put(character),
            }
        }
    }

    fn text(&self) -> String {
        let rows = self.rows.iter().map(|row| row.iter().collect::<String>());
        let rows: Vec<_> = rows.map(|row| row.trim_end().to_string()).collect();
        rows.join("\n")
    }
}

struct Session {
    editor: Editor,
    screen: Screen,
}

impl Session {
    fn new(columns: usize, history: &[&str]) -> Self {
        let history = history.iter().map(ToString::to_string).collect();
        let mut session = Self {
            editor: Editor::new(columns, history),
            screen: Screen::new(columns),
        };
        session.editor.start("> ", false);
        session.show();
        session
    }

    fn show(&mut self) {
        self.screen.write(&self.editor.take_output());
    }

    fn keys(&mut self, text: &str) -> Option<Event> {
        let mut last = None;
        for byte in text.bytes() {
            last = self.editor.feed(byte);
            self.show();
        }
        last
    }

    fn line(&self) -> String {
        self.editor.line().0
    }
}

#[test]
fn a_line_is_corrected_in_the_middle() {
    let mut session = Session::new(20, &[]);
    session.keys("ecco cioo\x1b[D\x7fa");
    assert_eq!(session.line(), "ecco ciao");
    assert_eq!(session.screen.text(), "> ecco ciao");
    assert_eq!(session.screen.at, (0, 10));
    session.keys("\x01\x1b[3~\x1b[3~\x05!");
    assert_eq!(session.line(), "co ciao!");
    session.keys("\x17mondo");
    assert_eq!(session.line(), "co mondo");
    session.keys("\x1b[1;5D\x0b");
    assert_eq!(session.line(), "co ");
    session.keys("\x19\x15");
    assert_eq!(session.line(), "");
    session.keys("\x19");
    assert_eq!(session.line(), "co mondo");
    assert_eq!(session.screen.text(), "> co mondo");
}

#[test]
fn a_long_line_wraps_and_the_cursor_follows() {
    for length in 5..40 {
        let mut session = Session::new(10, &[]);
        let text: String = ('a'..='z').cycle().take(length).collect();
        session.keys(&text);
        let all: Vec<char> = "> ".chars().chain(text.chars()).collect();
        let rows: Vec<String> = all.chunks(10).map(|row| row.iter().collect()).collect();
        assert_eq!(session.screen.text().trim_end(), rows.join("\n"));
        assert_eq!(session.screen.at, ((length + 2) / 10, (length + 2) % 10));
        session.keys("\x01X");
        assert_eq!(session.screen.at, (0, 3));
        assert_eq!(session.line(), alloc::format!("X{text}"));
        session.keys("\x05\x15");
        assert_eq!(session.screen.text(), ">");
    }
}

#[test]
fn wide_and_accented_characters_have_their_place() {
    let mut session = Session::new(7, &[]);
    session.keys("è世界!");
    assert_eq!(session.line(), "è世界!");
    // La cella 6 resta vuota: il secondo carattere largo non ci sta.
    assert_eq!(session.screen.at, (1, 1));
    session.keys("\x7f\x7f\x7f");
    assert_eq!(session.line(), "è");
    assert_eq!(session.screen.at, (0, 3));
}

#[test]
fn the_history_keeps_the_new_line() {
    let mut session = Session::new(20, &["uno", "due"]);
    session.keys("nuova\x1b[A");
    assert_eq!(session.line(), "due");
    session.keys("\x1b[A\x1b[A");
    assert_eq!(session.line(), "uno");
    session.keys("\x1bOB\x1b[B");
    assert_eq!(session.line(), "nuova");
    session.keys("\x1b[B");
    assert_eq!(session.line(), "nuova");
    let editor = &mut session.editor;
    assert!(editor.remember("tre"));
    for ignored in ["tre", "", "  ", " segreto"] {
        assert!(!editor.remember(ignored), "{ignored}");
    }
    assert_eq!(editor.history(), ["uno", "due", "tre"]);
    for index in 0..2 * HISTORY {
        editor.remember(&alloc::format!("riga {index}"));
    }
    assert_eq!(editor.history().len(), HISTORY);
    assert_eq!(editor.history()[0], alloc::format!("riga {HISTORY}"));
}

#[test]
fn special_keys_are_reported() {
    let mut session = Session::new(20, &[]);
    assert_eq!(session.keys("\x04"), Some(Event::End));
    let mut session = Session::new(20, &[]);
    assert_eq!(session.keys("ab\x01\x04"), None);
    assert_eq!(session.line(), "b");
    assert_eq!(session.keys("\t"), Some(Event::Complete));
    assert_eq!(session.keys("\r"), Some(Event::Enter));
    assert_eq!(session.editor.accept(), "b");
    // Anche dopo un tasto rimasto a metà.
    session.editor.start("> ", true);
    session.keys("rm tutto\x1b[");
    assert_eq!(session.keys("\x03"), Some(Event::Interrupted));
    assert_eq!(session.line(), "");
    assert_eq!(session.screen.text(), "> b\n> rm tutto^C\n");
}

#[test]
fn pasted_lines_wait_for_enter() {
    let mut session = Session::new(20, &[]);
    let event = session.keys("\x1b[200~ls\rrm -r è\x03\x1b[201~");
    assert_eq!(event, None);
    assert_eq!(session.line(), "ls\nrm -r è");
    assert_eq!(session.screen.text(), "> ls\nrm -r è");
    session.keys("\x1b[D\x1b[D\x1b[Dx");
    assert_eq!(session.line(), "ls\nrm -xr è");
    assert_eq!(session.keys("\r"), Some(Event::Enter));
    session.editor.continue_line();
    session.show();
    assert_eq!(session.line(), "ls\nrm -xr è\n");
    assert_eq!(session.screen.at, (2, 0));
}

#[test]
fn a_prompt_starts_on_its_own_row() {
    let mut session = Session::new(10, &[]);
    for (output, expected) in [
        ("", "> \n> "),
        ("a", "> \na\n> "),
        ("123456789", "> \n123456789\n> "),
        ("1234567890", "> \n1234567890\n> "),
    ] {
        session.screen = Screen::new(10);
        session.editor.start("> ", false);
        session.editor.accept();
        session.show();
        session.screen.write(output);
        session.editor.start("\x1b[32m>\x1b[0m ", true);
        session.show();
        let expected: Vec<_> = expected.lines().map(str::trim_end).collect();
        assert_eq!(session.screen.text(), expected.join("\n"), "{output}");
        assert_eq!(session.screen.at.1, 2);
    }
}

#[test]
fn words_are_completed() {
    let mut session = Session::new(24, &[]);
    session.keys("cat è le");
    let (line, cursor) = session.editor.line();
    assert_eq!((line.as_str(), cursor), ("cat è le", 9));
    session.editor.replace(7, "lettera\\ 1.txt ");
    session.show();
    assert_eq!(session.line(), "cat è lettera\\ 1.txt ");
    session.keys("\x15r");
    session
        .editor
        .propose(["rm", "read", "rustfmt"].into_iter());
    session.show();
    let expected = "> r\nrm       read\nrustfmt\n> r";
    assert_eq!(session.screen.text(), expected);
}

#[test]
fn another_width_redraws_the_line() {
    let mut session = Session::new(10, &[]);
    session.keys("abcdefghijkl");
    session.editor.resize(40);
    session.screen.columns = 40;
    session.show();
    assert_eq!(session.screen.text(), "> abcdefghijkl");
}

/// Qualunque byte arrivi, il cursore sullo schermo è dove l'editor crede.
#[test]
fn any_bytes_keep_the_screen_right() {
    let mut seed = 1_u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let keys = [
        "a",
        "è",
        "世",
        " ",
        "\x7f",
        "\x1b[D",
        "\x1b[C",
        "\x1b[H",
        "\x1b[F",
        "\x1b[A",
        "\x1b[B",
        "\x17",
        "\x0b",
        "\x15",
        "\x19",
        "\x1b[3~",
        "\x1b[200~x\ry\x1b[201~",
        "\x1b[1;5C",
        "\x1b[1;5D",
        "\x04",
    ];
    for _ in 0..200 {
        let mut session = Session::new(2 + random() as usize % 12, &["uno", "una riga lunga"]);
        session.keys("a");
        for _ in 0..60 {
            session.keys(keys[random() as usize % keys.len()]);
            let (line, cursor) = session.editor.line();
            let mut place = session.editor.after((0, 0), '>');
            place = session.editor.after(place, ' ');
            for (index, character) in line.char_indices() {
                if index < cursor {
                    place = session.editor.after(place, character);
                }
            }
            if place.1 == session.editor.columns {
                place = (place.0 + 1, 0);
            }
            assert_eq!(session.editor.place, place);
            assert_eq!(session.screen.at, place, "{line:?} {cursor}");
            if line.is_empty() {
                session.keys("a");
            }
        }
    }
}
