//! Ricerca di un testo nella pagina. Servo non ne ha una: la fa un programma eseguito nella pagina.

use std::fmt::Write as _;
use std::rc::Rc;

use nova_engine_protocol::{Event, Step};
use servo::{JSValue, WebView};

use crate::page::Page;

const PROGRAM: &str = include_str!("cerca.js");

pub(crate) fn find(text: &str, step: Step, view: &WebView, page: &Rc<Page>) {
    let step = match step {
        Step::Here => 0,
        Step::Next => 1,
        Step::Previous => 2,
    };
    let page = page.clone();
    view.evaluate_javascript(
        format!("{PROGRAM}(\"{}\", {step})", escaped(text)),
        move |result| {
            let found = match &result {
                Ok(JSValue::String(text)) => read(text),
                _ => None,
            };
            let (place, count) = found.unwrap_or_default();
            page.send(&Event::Found(place, count));
        },
    );
}

/// Nessun carattere può chiudere la stringa del programma.
fn escaped(text: &str) -> String {
    text.encode_utf16().fold(String::new(), |mut all, unit| {
        let _ = write!(all, "\\u{unit:04x}");
        all
    })
}

/// La risposta passa dalla pagina: vale solo se ha senso.
fn read(text: &str) -> Option<(u32, u32)> {
    let (place, count) = text.split_once('/')?;
    let (place, count) = (place.parse().ok()?, count.parse().ok()?);
    ((1..=count).contains(&place)).then_some((place, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cannot_leave_its_string() {
        assert_eq!(escaped("\"\\😀"), "\\u0022\\u005c\\ud83d\\ude00");
    }

    #[test]
    fn an_answer_without_sense_is_no_result() {
        assert_eq!(read("2/3"), Some((2, 3)));
        for text in ["", "0/0", "0/3", "4/3", "1/-1", "1", "a/b", "1/99999999999"] {
            assert_eq!(read(text), None);
        }
    }
}
