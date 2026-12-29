//! File che i siti danno da salvare. Li salva il browser: qui si leggono soltanto, e solo se li vuole.

use std::collections::HashMap;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use net::nova::{Offer, set_offered};
use nova_engine_protocol::{Event, FIRST_TAB, MAX_HOST, MAX_PART, MAX_TEXT};
use servo::WebViewId;
use tokio::sync::watch;

use crate::output::Output;
use crate::page::shorten;

/// File proposti e non ancora finiti. Oltre, si rifiutano da soli.
const MAX_OPEN: usize = 4;

#[derive(Default)]
struct State {
    last: u32,
    /// Vero quando il browser vuole il file. Toglierlo da qui lo interrompe.
    open: HashMap<u32, watch::Sender<bool>>,
    tabs: HashMap<WebViewId, u32>,
}

#[derive(Clone)]
pub(crate) struct Downloads {
    output: Output,
    state: Arc<Mutex<State>>,
}

impl Downloads {
    /// Da creare una volta sola, prima di Servo.
    pub(crate) fn new(output: Output) -> Self {
        let downloads = Self {
            output,
            state: Arc::default(),
        };
        let own = downloads.clone();
        let is_first = set_offered(Box::new(move |offer| Box::pin(own.clone().carry(offer))));
        assert!(is_first, "gli scaricamenti si preparano una volta sola");
        downloads
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_tab(&self, view: WebViewId, tab: u32) {
        self.state().tabs.insert(view, tab);
    }

    /// Un file già proposto si può salvare anche dopo.
    pub(crate) fn forget_tab(&self, view: WebViewId) {
        self.state().tabs.remove(&view);
    }

    pub(crate) fn answer(&self, number: u32, is_wanted: bool) {
        let mut state = self.state();
        if !is_wanted {
            state.open.remove(&number);
        } else if let Some(open) = state.open.get(&number) {
            open.send_replace(true);
        }
    }

    async fn carry(self, offer: Offer) {
        let Offer {
            view,
            address,
            disposition,
            length,
            mut parts,
        } = offer;
        let (wanted, mut answer) = watch::channel(false);
        let (number, tab) = {
            let mut state = self.state();
            if state.open.len() >= MAX_OPEN {
                return;
            }
            state.last = state.last.wrapping_add(1);
            let number = state.last;
            state.open.insert(number, wanted);
            let tab = view.and_then(|view| state.tabs.get(&view).copied());
            (number, tab.unwrap_or(FIRST_TAB))
        };
        let name = disposition.as_deref().and_then(given_name);
        let name = name.unwrap_or_else(|| last_part(address.path()));
        self.output.send(&Event::Download {
            number,
            tab,
            host: shorten(address.host_str().unwrap_or_default().into(), MAX_HOST),
            name: shorten(name, MAX_TEXT),
            length,
        });
        if answer.wait_for(|is_wanted| *is_wanted).await.is_err() {
            return;
        }
        let is_complete = loop {
            let mut stopped = pin!(answer.changed());
            let part = std::future::poll_fn(|context| {
                if stopped.as_mut().poll(context).is_ready() {
                    return std::task::Poll::Ready(None);
                }
                parts.as_mut().poll_next(context).map(Some)
            });
            match part.await {
                // Il browser non lo vuole più, e non aspetta altro.
                None => return,
                Some(Some(Ok(part))) => {
                    for piece in part.chunks(MAX_PART) {
                        self.output.send(&Event::Piece(number, piece.into()));
                    }
                }
                Some(Some(Err(_))) => break false,
                Some(None) => break true,
            }
        };
        if self.state().open.remove(&number).is_some() {
            self.output.send(&Event::Downloaded(number, is_complete));
        }
    }
}

/// `%C3%A8` diventa «è». Ciò che non è UTF-8 si legge come Latin-1, che molti server usano ancora.
fn decode(text: &[u8]) -> String {
    let digit = |byte: Option<&u8>| char::from(*byte?).to_digit(16);
    let mut bytes = Vec::with_capacity(text.len());
    let mut place = 0;
    while let Some(byte) = text.get(place) {
        let pair = digit(text.get(place + 1)).zip(digit(text.get(place + 2)));
        match pair.filter(|_| *byte == b'%') {
            Some((high, low)) => {
                bytes.push((high * 16 + low) as u8);
                place += 3;
            }
            None => {
                bytes.push(*byte);
                place += 1;
            }
        }
    }
    text_of(&bytes)
}

fn text_of(bytes: &[u8]) -> String {
    match str::from_utf8(bytes) {
        Ok(text) => text.into(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

fn last_part(path: &str) -> String {
    decode(path.rsplit('/').next().unwrap_or_default().as_bytes())
}

/// Il nome in un'intestazione come `attachment; filename="a b.pdf"; filename*=UTF-8''a%20b.pdf`. Il secondo modo vale di più.
fn given_name(header: &[u8]) -> Option<String> {
    let mut plain = None;
    let mut rest = header;
    while let Some(start) = rest.iter().position(|byte| *byte == b';') {
        rest = rest[start + 1..].trim_ascii_start();
        let end = rest
            .iter()
            .position(|byte| b"=;".contains(byte))
            .unwrap_or(rest.len());
        let key = rest[..end].trim_ascii().to_ascii_lowercase();
        rest = &rest[end..];
        let Some(after) = rest.strip_prefix(b"=") else {
            continue;
        };
        rest = after.trim_ascii_start();
        let mut value = Vec::new();
        if let Some(quoted) = rest.strip_prefix(b"\"") {
            let mut place = 0;
            while let Some(byte) = quoted.get(place).filter(|byte| **byte != b'"') {
                // Una barra rovesciata protegge le virgolette. Prima di altro è parte di un percorso di Windows.
                let is_mark = *byte == b'\\' && matches!(quoted.get(place + 1), Some(b'"' | b'\\'));
                place += usize::from(is_mark);
                value.extend(quoted.get(place));
                place += 1;
            }
            rest = quoted.get(place + 1..).unwrap_or_default();
        } else {
            let end = rest.iter().position(|byte| *byte == b';');
            let (own, after) = rest.split_at(end.unwrap_or(rest.len()));
            value.extend(own.trim_ascii());
            rest = after;
        }
        match key.as_slice() {
            b"filename*" => {
                let mut parts = value.splitn(3, |byte| *byte == b'\'');
                if let (Some(_), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next()) {
                    return Some(decode(name));
                }
            }
            // Molti server scrivono anche qui i caratteri speciali come in un indirizzo.
            b"filename" => plain = Some(decode(&value)),
            _ => {}
        }
    }
    plain.filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_in_the_header() {
        for (header, name) in [
            ("attachment", None),
            ("attachment; filename=", None),
            ("attachment; filename=conto.pdf", Some("conto.pdf")),
            (
                "attachment; FileName = \"a; b.pdf\" ; size=3",
                Some("a; b.pdf"),
            ),
            ("attachment; filename=\"a\\\"b\"", Some("a\"b")),
            (
                "attachment; filename=\"C:\\doc\\a.txt\"",
                Some("C:\\doc\\a.txt"),
            ),
            ("attachment; filename=\"a", Some("a")),
            (
                "attachment; filename=a.txt; filename*=UTF-8''perch%C3%A9.txt",
                Some("perché.txt"),
            ),
            ("attachment; filename*=UTF-8''%E", Some("%E")),
            ("attachment; filename*=x; filename=b", Some("b")),
            ("attachment; filename=100%.txt", Some("100%.txt")),
            (";;=;\"", None),
        ] {
            assert_eq!(given_name(header.as_bytes()).as_deref(), name, "{header}");
        }
        assert_eq!(
            given_name(b"attachment; filename=\"\xe8.txt\"").as_deref(),
            Some("è.txt")
        );
        assert_eq!(last_part("/a/b%20c.zip"), "b c.zip");
        assert_eq!(last_part("/"), "");
    }
}
