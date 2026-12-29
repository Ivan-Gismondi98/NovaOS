//! Testi che l'utente ha copiato da quando è entrato, per incollarli di nuovo. Stanno solo in memoria: spariscono
//! quando esce o spegne.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use nova_display_protocol::{Copied, Title};

use crate::ClientId;

/// Testi conservati, al massimo.
const MAX_COPIES: usize = 50;
/// Byte di tutti i testi insieme, al massimo.
const MAX_COPIES_LENGTH: usize = 8 << 20;

#[derive(Debug)]
struct Copy {
    number: u32,
    text: Arc<[u8]>,
}

#[derive(Debug, Default)]
pub(crate) struct History {
    /// Dal più recente, ognuno una volta sola.
    copies: Vec<Copy>,
    next_number: u32,
    /// Chi ha chiesto l'elenco, e quanti testi ha già ricevuto.
    listing: Option<(ClientId, usize)>,
}

impl History {
    /// Un testo già presente torna in cima. Uno vuoto non serve a nulla.
    pub(crate) fn remember(&mut self, text: &Arc<[u8]>) {
        if text.trim_ascii().is_empty() {
            return;
        }
        self.copies.retain(|copy| copy.text != *text);
        let number = self.next_number;
        self.next_number = number.wrapping_add(1);
        let text = text.clone();
        self.copies.insert(0, Copy { number, text });
        self.copies.truncate(MAX_COPIES);
        let length = |copies: &[Copy]| copies.iter().map(|copy| copy.text.len()).sum::<usize>();
        while self.copies.len() > 1 && length(&self.copies) > MAX_COPIES_LENGTH {
            self.copies.pop();
        }
    }

    /// Il testo con questo numero, che torna in cima.
    pub(crate) fn take(&mut self, number: u32) -> Option<Arc<[u8]>> {
        let index = self.copies.iter().position(|copy| copy.number == number)?;
        let copy = self.copies.remove(index);
        let text = copy.text.clone();
        self.copies.insert(0, copy);
        Some(text)
    }

    pub(crate) fn list(&mut self, client: ClientId) {
        self.listing = Some((client, 0));
    }

    /// Prossimo testo da descrivere a chi li ha chiesti, poi `Some(None)`. Dopo l'invio serve [`Self::sent`].
    pub(crate) fn next(&self, client: ClientId) -> Option<Option<Copied>> {
        let (_, index) = self.listing.filter(|(waiting, _)| *waiting == client)?;
        Some(self.copies.get(index).map(describe))
    }

    pub(crate) fn sent(&mut self, has_more: bool) {
        let listing = self.listing.take().filter(|_| has_more);
        self.listing = listing.map(|(client, index)| (client, index + 1));
    }

    pub(crate) fn disconnect(&mut self, client: ClientId) {
        self.listing.take_if(|(waiting, _)| *waiting == client);
    }
}

fn describe(copy: &Copy) -> Copied {
    // È stato controllato quando è stato copiato.
    let text = str::from_utf8(&copy.text).unwrap_or_default().trim();
    let mut preview = String::new();
    for word in text.split_whitespace() {
        if !preview.is_empty() {
            preview.push(' ');
        }
        // Una parola sola può essere lunga quanto tutto il testo.
        preview.extend(word.chars().take(Title::MAX_LENGTH));
        if preview.len() >= Title::MAX_LENGTH {
            break;
        }
    }
    Copied {
        number: copy.number,
        lines: text.lines().count() as u32,
        preview: Title::new(&preview),
    }
}
