//! Appunti. Al programma si offre sempre un testo: che cosa contengano, e se lui li possa leggere, lo dice il servizio
//! grafico quando li chiede. Ciò che copia si ritira subito, così resta anche dopo la sua fine.

use crate::objects::{MAX_OBJECTS, Object};
use crate::server::{Action, Server};
use crate::wire::Event;

/// Nomi con cui i programmi indicano un testo UTF-8, dal migliore.
const TEXTS: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
/// Con cui i gestori delle password chiedono di non conservare un testo.
const SECRET: &[u8] = b"x-kde-passwordManagerHint";

/// Ciò che un programma mette negli appunti.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Copied {
    /// Posizione in [`TEXTS`] del nome migliore.
    text: Option<usize>,
    is_secret: bool,
}

impl Copied {
    pub(crate) fn add(&mut self, format: &[u8]) {
        let text = TEXTS.iter().position(|text| text.as_bytes() == format);
        self.text = self.text.into_iter().chain(text).min();
        self.is_secret |= format == SECRET;
    }
}

/// Vero se il nome è uno di quelli offerti.
pub(crate) fn is_text(format: &[u8]) -> bool {
    TEXTS.iter().any(|text| text.as_bytes() == format)
}

impl<F> Server<F> {
    /// Il programma ha copiato qualcosa, oppure niente se `source` è zero.
    pub(crate) fn select(&mut self, source: u32) {
        if self.selection == Some(source) {
            return;
        }
        self.cancel_selection();
        let Some((_, Object::DataSource(copied))) = self.objects.get(&source) else {
            return;
        };
        let copied = *copied;
        self.selection = Some(source);
        if copied.text.is_some() {
            self.actions.push_back(Action::Copy {
                source,
                is_secret: copied.is_secret,
            });
            self.offer_clipboard();
        }
    }

    /// Chiede al programma di scrivere in un file il testo di [`Action::Copy`]. Lo chiude quando ha finito.
    pub fn collect(&mut self, source: u32, file: F) {
        if let Some((_, Object::DataSource(copied))) = self.objects.get(&source)
            && let Some(text) = copied.text
        {
            self.send(Event::new(source, 1).text(TEXTS[text]));
            self.sent_files.push_back(file);
        }
    }

    /// Un file in cui il programma attende il testo degli appunti.
    pub fn take_paste(&mut self) -> Option<F> {
        self.pastes.pop_front()
    }

    /// Mentre il programma non era in uso, gli appunti possono essere cambiati.
    pub(crate) fn renew_clipboard(&mut self) {
        self.cancel_selection();
        self.offer_clipboard();
    }

    fn cancel_selection(&mut self) {
        if let Some(source) = self.selection.take() {
            self.send(Event::new(source, 2));
        }
    }

    fn offer_clipboard(&mut self) {
        for (device, version) in self.objects_like(|object| matches!(object, Object::DataDevice)) {
            self.offer_to(device, version);
        }
    }

    pub(crate) fn offer_to(&mut self, device: u32, version: u32) {
        // Un programma che non elimina le offerte vecchie non ne riceve di nuove.
        if self.objects.len() >= MAX_OBJECTS || self.last_offer == u32::MAX {
            return;
        }
        self.last_offer += 1;
        let offer = self.last_offer;
        self.objects.insert(offer, (version, Object::DataOffer));
        self.send(Event::new(device, 0).number(offer));
        for text in TEXTS {
            self.send(Event::new(offer, 0).text(text));
        }
        self.send(Event::new(device, 5).number(offer));
    }
}
