extern crate std;
use std::string::{String, ToString};
use std::vec::Vec;
use std::{format, vec};

use super::*;

/// Le risposte a `asked` contenute in `line`, con il loro testo.
fn read(decoder: &mut Decoder, line: &[u8], asked: Option<u32>) -> Vec<Option<String>> {
    let mut memory = vec![0; MAX_TEXT];
    let mut answers = Vec::new();
    for byte in line {
        let answer = decoder.push(*byte, asked, &mut |at, byte| memory[at] = byte);
        answers.extend(answer.map(|answer| match answer {
            Answer::Same => None,
            Answer::Text(length) => Some(String::from_utf8(memory[..length].into()).unwrap()),
        }));
    }
    answers
}

fn escaped(text: &str) -> Vec<u8> {
    text.bytes()
        .flat_map(|byte| {
            let (bytes, length) = escape(byte);
            bytes.into_iter().take(length)
        })
        .collect()
}

#[test]
fn a_text_arrives_as_it_was() {
    for text in ["", "però 👋", "due\nrighe\n", r"C:\nova\n", "\\\n\\"] {
        let line = [b"testo 7 ", &escaped(text)[..], b"\n"].concat();
        assert!(!line[..line.len() - 1].contains(&b'\n'));
        let found = read(&mut Decoder::new(), &line, Some(7));
        assert_eq!(found, [Some(text.to_string())]);
    }
    assert_eq!(read(&mut Decoder::new(), b"uguale 7\n", Some(7)), [None]);
}

#[test]
fn wrong_lines_are_ignored() {
    let long = format!("testo 7 {}", "a".repeat(MAX_TEXT + 1));
    let lines = [
        "",
        "testo",
        "testo ",
        "testo  a",
        "testo 7",
        "uguale",
        "uguale ",
        "uguale 7 ",
        "testo 8 vecchio",
        "uguale 8",
        "testo 4294967303 a",
        "testo -7 a",
        "testo 7 a\\",
        "testo 7 a\\x",
        "testo7 a",
        "copia 7 a",
        "testotesto 7 a",
        "\0\u{ff}",
        &long,
    ];
    for line in lines {
        let mut decoder = Decoder::new();
        assert_eq!(
            read(&mut decoder, line.as_bytes(), Some(7)),
            [],
            "{line:.20}"
        );
        assert_eq!(read(&mut decoder, b"\n", Some(7)), [], "{line:.20}");
        let next = read(&mut decoder, b"testo 7 dopo\n", Some(7));
        assert_eq!(next, [Some("dopo".to_string())], "{line:.20}");
    }
}

#[test]
fn nobody_is_waiting_for_a_late_answer() {
    let mut decoder = Decoder::new();
    assert_eq!(read(&mut decoder, b"testo 7 tardi\nuguale 7\n", None), []);
    // La domanda scade a metà della risposta.
    assert_eq!(read(&mut decoder, b"testo 7 ta", Some(7)), []);
    assert_eq!(read(&mut decoder, b"rdi\n", None), []);
}

#[test]
fn the_longest_text_fits() {
    let text = "\n".repeat(MAX_TEXT);
    let line = [b"testo 0 ", &escaped(&text)[..], b"\n"].concat();
    assert_eq!(read(&mut Decoder::new(), &line, Some(0)), [Some(text)]);
}

#[test]
fn questions_have_a_number() {
    for number in [0, 7, 10, 1_000_000_000, u32::MAX] {
        let (line, length) = ask(number);
        assert_eq!(line[..length], *format!("\nchiedi {number}\n").as_bytes());
    }
}
