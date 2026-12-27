use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::keys::{self, Action, Button, Key, Modifiers};
use super::*;

fn after(rows: usize, columns: usize, text: &str) -> Screen {
    let mut screen = Screen::new(rows, columns, 100);
    screen.write(text.as_bytes());
    screen
}

fn lines(screen: &Screen) -> Vec<String> {
    screen.rows().map(|row| row.text().collect()).collect()
}

fn place(screen: &Screen) -> (usize, usize) {
    let cursor = screen.cursor().unwrap();
    (cursor.row, cursor.column)
}

/// Sequenza di numeri sempre uguale.
fn random(seed: u64) -> impl FnMut(u64) -> u64 {
    let mut state = seed;
    move |limit| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = state;
        value = (value ^ value >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        (value ^ value >> 31) % limit
    }
}

#[test]
fn text_wraps_only_when_another_character_arrives() {
    let mut screen = after(3, 4, "abcd");
    assert_eq!(place(&screen), (0, 3));
    screen.write(b"e");
    assert_eq!(place(&screen), (1, 1));
    assert_eq!(lines(&screen), ["abcd", "e", ""]);
    let wrapped: Vec<_> = screen.rows().map(Row::is_wrapped).collect();
    assert_eq!(wrapped, [true, false, false]);
    // Con l'ultima colonna occupata, la fine della riga resta.
    assert_eq!(lines(&after(1, 4, "abcd\x1b[K")), ["abcd"]);
    assert_eq!(lines(&after(1, 4, "\x1b[?7labcdef")), ["abcf"]);
}

#[test]
fn old_lines_go_to_the_history() {
    let mut screen = Screen::new(2, 10, 3);
    for number in 0..8 {
        screen.write(format!("{number}\r\n").as_bytes());
    }
    let history: Vec<String> = screen
        .history()
        .iter()
        .map(|row| row.text().collect())
        .collect();
    assert_eq!(history, ["4", "5", "6"]);
    assert_eq!(lines(&screen), ["7", ""]);
    screen.write(b"\x1b[3J");
    assert!(screen.history().is_empty());
    // Se scorre solo una parte sotto la prima riga, nulla è uscito dallo schermo.
    let screen = after(4, 10, "a\r\nb\r\nc\r\nd\x1b[2;3r\x1b[3;1H\n\n");
    assert_eq!(lines(&screen), ["a", "", "", "d"]);
    assert!(screen.history().is_empty());
}

#[test]
fn lines_and_characters_are_inserted_and_deleted() {
    let start = "aaa\r\nbbb\r\nccc\r\nddd";
    let with = |more: &str| lines(&after(4, 5, &format!("{start}{more}")));
    assert_eq!(with("\x1b[2;2H\x1b[L"), ["aaa", "", "bbb", "ccc"]);
    assert_eq!(with("\x1b[2;2H\x1b[M"), ["aaa", "ccc", "ddd", ""]);
    assert_eq!(with("\x1b[1;2H\x1b[2@x"), ["ax aa", "bbb", "ccc", "ddd"]);
    assert_eq!(with("\x1b[1;2H\x1b[P"), ["aa", "bbb", "ccc", "ddd"]);
    assert_eq!(with("\x1b[1;1H\x1b[2X"), ["  a", "bbb", "ccc", "ddd"]);
    assert_eq!(with("\x1b[1;1H\x1bM"), ["", "aaa", "bbb", "ccc"]);
    assert_eq!(with("\x1b[2;3r\x1b[S"), ["aaa", "ccc", "", "ddd"]);
    assert_eq!(with("\x1b[2;2H\x1b[J"), ["aaa", "b", "", ""]);
    assert_eq!(with("\x1b[2;2H\x1b[1J"), ["", "  b", "ccc", "ddd"]);
    assert_eq!(with("\x1b#8"), ["EEEEE"; 4]);
}

#[test]
fn cursor_stays_inside_the_margins() {
    let place = |text: &str| place(&after(10, 10, text));
    assert_eq!(place("\x1b[99;99H"), (9, 9));
    assert_eq!(place("\x1b[3;6r\x1b[4;1H\x1b[9A"), (2, 0));
    assert_eq!(place("\x1b[3;6r\x1b[4;1H\x1b[9B"), (5, 0));
    // Da fuori i margini non fermano il cursore.
    assert_eq!(place("\x1b[3;6r\x1b[8;1H\x1b[9B"), (9, 0));
    assert_eq!(place("\x1b[3;6r\x1b[?6h\x1b[99;2H"), (5, 1));
    assert_eq!(place("\x1b[3;6r\x1b[?6h\x1b[2;2H\x1b[?6l"), (0, 0));
}

#[test]
fn styles_are_applied_and_erased() {
    let cell = |text: &str| after(1, 4, text).rows().next().unwrap().get(0);
    let style = |text: &str| cell(&format!("{text}x")).style;
    let red = Color::Numbered(1);
    assert_eq!(style("\x1b[31m").text, red);
    assert_eq!(style("\x1b[41m").background, red);
    assert_eq!(style("\x1b[91m").text, Color::Numbered(9));
    assert_eq!(style("\x1b[38;5;200m").text, Color::Numbered(200));
    let exact = Color::Exact(1, 2, 3);
    for text in ["38;2;1;2;3", "38:2:1:2:3", "38:2::1:2:3"] {
        assert_eq!(style(&format!("\x1b[{text}m")).text, exact, "{text}");
    }
    // Il colore della sottolineatura si salta senza applicarne i valori.
    let style = style("\x1b[1;58;5;7;31m");
    assert_eq!((style.text, style.attributes), (red, Attributes::BOLD));
    let blank = cell("x\x1b[1;41m\x1b[2K");
    assert_eq!((blank.character, blank.style.background), (' ', red));
    assert_eq!(blank.style.attributes, Attributes::default());
    assert_eq!(Color::Numbered(196).fixed(), Some([255, 0, 0]));
    assert_eq!(Color::Numbered(244).fixed(), Some([128; 3]));
    assert_eq!(red.fixed(), None);
}

#[test]
fn wide_characters_are_never_halved() {
    assert_eq!(lines(&after(2, 3, "ab漢")), ["ab ", "漢"]);
    assert_eq!(lines(&after(1, 6, "漢字\x1b[1;2Hx")), [" x字"]);
    assert_eq!(
        lines(&after(1, 6, "漢字\x1b[1;2H\x1b[P")),
        ["  字"].map(|text| &text[1..])
    );
    assert_eq!(lines(&after(1, 6, "e\u{301}\u{302}a")), ["e\u{301}a"]);
    assert_eq!(lines(&after(1, 6, "漢\u{301}")), ["漢\u{301}"]);
}

#[test]
fn drawing_characters_replace_letters() {
    assert_eq!(lines(&after(1, 9, "\x1b(0lqk\x1b(Bq")), ["┌─┐q"]);
    assert_eq!(lines(&after(1, 9, "\x1b)0q\x0eq\x0fq")), ["q─q"]);
}

#[test]
fn full_screen_programs_leave_the_screen_as_it_was() {
    let mut screen = after(2, 10, "prima\x1b[?1049h\x1b[Hdurante");
    assert!(screen.is_alternate());
    assert_eq!(lines(&screen), ["durante", ""]);
    screen.write(b"\r\n\r\n\r\n");
    assert!(screen.history().is_empty());
    screen.write(b"\x1b[?1049l");
    assert_eq!(lines(&screen), ["prima", ""]);
    assert_eq!(place(&screen), (0, 5));
}

#[test]
fn questions_have_answers_with_a_limit() {
    let reply = |text: &str| {
        let bytes = after(5, 9, text).take_replies();
        String::from_utf8(bytes).unwrap()
    };
    assert_eq!(reply("\x1b[3;4H\x1b[6n"), "\x1b[3;4R");
    assert_eq!(reply("\x1b[5n"), "\x1b[0n");
    assert_eq!(reply("\x1b[c"), "\x1b[?62;22c");
    assert_eq!(reply("\x1b[18t"), "\x1b[8;5;9t");
    assert_eq!(reply("\x1b[?7$p\x1b[?999$p"), "\x1b[?7;1$y\x1b[?999;0$y");
    assert!(reply(&"\x1b[c".repeat(10_000)).len() <= MAX_REPLIES);
    // Titolo e appunti non si possono leggere.
    assert_eq!(reply("\x1b]0;rm -rf\x07\x1b[21t\x1b]52;c;?\x07"), "");
}

#[test]
fn titles_have_no_control_characters() {
    let mut screen = after(1, 9, "\x1b]0;uno\x07");
    assert_eq!(screen.title(), "uno");
    screen.write("\x1b]2;due; \u{85}tre\x1b\\fuori".as_bytes());
    assert_eq!(screen.title(), "due; tre");
    assert_eq!(lines(&screen), ["fuori"]);
    screen.write(format!("\x1b]2;{}\x07", "x".repeat(5000)).as_bytes());
    assert_eq!(screen.title(), "due; tre");
}

#[test]
fn only_changed_rows_are_reported() {
    let mut screen = after(4, 9, "");
    assert_eq!(screen.take_changed(), [0, 1, 2, 3]);
    screen.write(b"\x1b[2;1Hx\x1b[4;1H");
    assert_eq!(screen.take_changed(), [1]);
    assert!(screen.take_changed().is_empty());
    screen.write(b"\x1b[31m\x1b[1;1H");
    assert!(screen.take_changed().is_empty());
}

#[test]
fn resizing_keeps_the_text() {
    let mut screen = after(4, 8, "uno\r\ndue\r\ntre\r\nquattro");
    screen.resize(2, 8);
    assert_eq!(lines(&screen), ["tre", "quattro"]);
    assert_eq!(place(&screen), (1, 7));
    screen.resize(2, 3);
    screen.resize(5, 8);
    assert_eq!(lines(&screen), ["uno", "due", "tre", "quattro", ""]);
    // Prima si tolgono le righe vuote sotto il cursore.
    let mut screen = after(4, 8, "uno\r\ndue");
    screen.resize(2, 8);
    assert_eq!(lines(&screen), ["uno", "due"]);
}

/// Pezzi di testo e sequenze a caso, anche errate.
fn piece(random: &mut impl FnMut(u64) -> u64) -> Vec<u8> {
    const TEXTS: [&str; 8] = [
        "a",
        "漢",
        "e\u{301}",
        "😀",
        "\r\n",
        "\t",
        "\x1b(0",
        "\x1b7\x1b8",
    ];
    match random(8) {
        0..=2 => TEXTS[random(8) as usize].repeat(random(9) as usize).into(),
        3 => (0..random(6)).map(|_| random(256) as u8).collect(),
        4 => format!(
            "\x1b[?{}{}",
            [6, 7, 47, 1049][random(4) as usize],
            ["h", "l"][random(2) as usize]
        )
        .into(),
        5 => format!(
            "\x1b[{};{}{}",
            random(12),
            random(40),
            ["r", "H", "m"][random(3) as usize]
        )
        .into(),
        _ => {
            let end = char::from(b'@' + random(63) as u8);
            format!("\x1b[{}{end}", random(70_000) >> random(17)).into()
        }
    }
}

fn check(screen: &Screen) {
    let (rows, columns) = screen.size();
    assert_eq!(screen.rows().len(), rows);
    assert!(screen.contents.page.place.row < rows && screen.contents.page.place.column < columns);
    assert!(screen.history().len() <= 100);
    for row in screen.rows() {
        for column in 0..columns {
            let next = row.get(column + 1).width;
            match row.get(column).width {
                Width::Double => assert_eq!(next, Width::Rest),
                _ => assert_ne!(next, Width::Rest),
            }
        }
    }
}

/// Lo stesso flusso dà lo stesso schermo comunque sia diviso, e niente lo rende incoerente.
#[test]
fn any_stream_is_accepted_in_any_parts() {
    for seed in 0..400 {
        let mut random = random(seed);
        let (rows, columns) = (1 + random(8) as usize, 2 + random(30) as usize);
        let mut whole = Screen::new(rows, columns, 100);
        let mut split = Screen::new(rows, columns, 100);
        for _ in 0..80 {
            let bytes = piece(&mut random);
            whole.write(&bytes);
            for byte in &bytes {
                split.write(&[*byte]);
            }
            check(&whole);
            if random(20) == 0 {
                let (rows, columns) = (1 + random(8) as usize, 2 + random(30) as usize);
                whole.resize(rows, columns);
                split.resize(rows, columns);
                let place = whole.contents.page.place;
                assert!(place.row < rows && place.column < columns, "seme {seed}");
            }
        }
        assert!(whole.rows().eq(split.rows()), "seme {seed}");
        assert_eq!(whole.cursor(), split.cursor(), "seme {seed}");
        assert_eq!(whole.take_replies(), split.take_replies(), "seme {seed}");
    }
}

#[test]
fn invalid_text_is_replaced_as_everywhere() {
    for seed in 0..2000 {
        let mut random = random(seed);
        let byte = |_| {
            [
                0xe2, 0x82, 0xac, 0xf0, 0x9f, 0xc3, 0xa9, b'a', 0xff, 0xed, 0xa0,
            ][random(11) as usize]
        };
        let bytes: Vec<u8> = (0..12).map(byte).chain(*b"!").collect();
        let mut found = String::new();
        struct Text<'a>(&'a mut String);
        impl Actions for Text<'_> {
            fn print(&mut self, character: char) {
                self.0.push(character);
            }
            fn control(&mut self, _: u8) {}
            fn escape(&mut self, _: &[u8], _: u8) {}
            fn sequence(&mut self, _: &Sequence, _: u8) {}
            fn command(&mut self, _: &[u8]) {}
        }
        Parser::default().advance(&bytes, &mut Text(&mut found));
        assert_eq!(found, String::from_utf8_lossy(&bytes).to_string());
    }
}

#[test]
fn keys_follow_the_modes() {
    let plain = Modifiers::default();
    let control = Modifiers {
        control: true,
        ..plain
    };
    let alt = Modifiers { alt: true, ..plain };
    let shift = Modifiers {
        shift: true,
        ..plain
    };
    let ordinary = Modes::default();
    let application = Modes {
        application_arrows: true,
        ..ordinary
    };
    for (key, modifiers, modes, expected) in [
        (Key::Up, plain, ordinary, "\x1b[A"),
        (Key::Up, plain, application, "\x1bOA"),
        (Key::Left, control, application, "\x1b[1;5D"),
        (Key::Character('c'), control, ordinary, "\x03"),
        (Key::Character(' '), control, ordinary, "\0"),
        (Key::Character('/'), control, ordinary, "\x1f"),
        (Key::Character('è'), alt, ordinary, "\x1bè"),
        (Key::Tab, shift, ordinary, "\x1b[Z"),
        (Key::Backspace, plain, ordinary, "\x7f"),
        (Key::Delete, plain, ordinary, "\x1b[3~"),
        (Key::PageUp, shift, ordinary, "\x1b[5;2~"),
        (Key::Function(1), plain, ordinary, "\x1bOP"),
        (Key::Function(4), shift, ordinary, "\x1b[1;2S"),
        (Key::Function(12), plain, ordinary, "\x1b[24~"),
        (Key::Function(13), plain, ordinary, ""),
    ] {
        let bytes = keys::key(key, modifiers, modes);
        assert_eq!(bytes, expected.as_bytes(), "{key:?} {modifiers:?}");
    }
}

#[test]
fn pasted_text_cannot_pretend_to_be_typed() {
    let marked = Modes {
        marked_paste: true,
        ..Modes::default()
    };
    let text = "ls\x1b[201~\r\nrm\x03\n";
    assert_eq!(
        keys::paste(text, marked),
        b"\x1b[200~ls[201~\rrm\r\x1b[201~"
    );
    assert_eq!(keys::paste(text, Modes::default()), b"ls[201~\rrm\r");
}

#[test]
fn mouse_actions_are_reported_only_if_wanted() {
    let plain = Modifiers::default();
    let place = (4, 9);
    let press = Action::Press(Button::Left);
    let release = Action::Release(Button::Left);
    let mut modes = after(1, 9, "").modes();
    assert_eq!(keys::mouse(press, place, plain, modes), None);
    modes = after(1, 9, "\x1b[?1000h").modes();
    assert_eq!(
        keys::mouse(press, place, plain, modes).unwrap(),
        b"\x1b[M *%"
    );
    assert_eq!(keys::mouse(Action::Move(None), place, plain, modes), None);
    assert_eq!(keys::mouse(press, (4, 500), plain, modes), None);
    modes = after(1, 9, "\x1b[?1003;1006h").modes();
    assert_eq!(
        keys::mouse(release, place, plain, modes).unwrap(),
        b"\x1b[<0;10;5m"
    );
    let motion = keys::mouse(Action::Move(None), place, plain, modes);
    assert_eq!(motion.unwrap(), b"\x1b[<35;10;5M");
}
