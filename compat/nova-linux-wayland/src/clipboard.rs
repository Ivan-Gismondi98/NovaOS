//! Appunti. Al programma si offre sempre un testo: che cosa contengano, e se lui li possa leggere, lo dice il servizio
//! grafico quando li chiede. Ciò che copia si ritira subito, così resta anche dopo la sua fine.
//!
//! Alcuni programmi non passano dalle proprie finestre: aprono ogni volta un'altra connessione e usano
//! `ext_data_control_v1`. Qui serve solo a raggiungere gli stessi appunti con le stesse regole, non a leggerli di
//! nascosto.

use alloc::vec::Vec;

use crate::objects::{MAX_OBJECTS, Object};
use crate::server::{Action, Server};
use crate::wire::Event;

/// Nomi con cui i programmi indicano un testo UTF-8, dal migliore.
pub(crate) const TEXTS: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
/// Con cui i gestori delle password chiedono di non conservare un testo.
const SECRET: &[u8] = b"x-kde-passwordManagerHint";
/// Formati di una sorgente, al massimo.
const MAX_FORMATS: usize = 256;

/// Ciò che un programma mette negli appunti, o trascina.
#[derive(Clone, Debug, Default)]
pub(crate) struct Copied {
    /// Posizione in [`TEXTS`] del nome migliore.
    text: Option<usize>,
    is_secret: bool,
    /// Tutti i formati, che servono per trascinare.
    pub(crate) formats: Vec<Vec<u8>>,
    /// Azioni possibili trascinando.
    pub(crate) actions: u32,
}

impl Copied {
    pub(crate) fn has_text(&self) -> bool {
        self.text.is_some()
    }

    /// Nome migliore con cui chiedere il testo.
    pub(crate) fn text_format(&self) -> Option<&'static str> {
        self.text.map(|text| TEXTS[text])
    }

    pub(crate) fn add(&mut self, format: &[u8]) {
        let text = TEXTS.iter().position(|text| text.as_bytes() == format);
        self.text = self.text.into_iter().chain(text).min();
        self.is_secret |= format == SECRET;
        if self.formats.len() < MAX_FORMATS {
            self.formats.push(format.to_vec());
        }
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
        let (is_text, is_secret) = (copied.text.is_some(), copied.is_secret);
        self.selection = Some(source);
        if is_text {
            self.actions.push_back(Action::Copy { source, is_secret });
            self.offer_clipboard();
        }
    }

    /// Come [`Self::select`], con `ext_data_control_v1`.
    pub(crate) fn select_from_control(&mut self, source: u32) {
        let Some((_, Object::ControlSource(copied))) = self.objects.get(&source) else {
            return;
        };
        if copied.text.is_some() {
            let is_secret = copied.is_secret;
            self.actions.push_back(Action::Copy { source, is_secret });
        } else {
            self.finish_copy(source);
        }
    }

    /// Chiede al programma di scrivere in un file il testo di [`Action::Copy`]. Lo chiude quando ha finito, e allora
    /// serve [`Self::finish_copy`].
    pub fn collect(&mut self, source: u32, file: F) {
        let (copied, code) = match self.objects.get(&source) {
            Some((_, Object::DataSource(copied))) => (copied, 1),
            Some((_, Object::ControlSource(copied))) => (copied, 0),
            _ => return,
        };
        if let Some(text) = copied.text {
            self.send(Event::new(source, code).text(TEXTS[text]));
            self.sent_files.push_back(file);
        }
    }

    /// Il testo è già negli appunti. Chi usa `ext_data_control_v1` attende di sapere che la sorgente non serve più:
    /// senza, resterebbe un thread per ogni copia.
    pub fn finish_copy(&mut self, source: u32) {
        if let Some((_, Object::ControlSource(_))) = self.objects.get(&source) {
            self.send(Event::new(source, 1));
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

    /// Un oggetto creato dal servizio. Un programma che non elimina le offerte vecchie non ne riceve di nuove.
    pub(crate) fn new_offer(&mut self, version: u32, object: Object<F>) -> Option<u32> {
        if self.objects.len() >= MAX_OBJECTS || self.last_offer >= u32::MAX - 1 {
            return None;
        }
        self.last_offer += 1;
        self.objects.insert(self.last_offer, (version, object));
        Some(self.last_offer)
    }

    pub(crate) fn offer_to(&mut self, device: u32, version: u32) {
        self.offer(device, version, Object::DataOffer, 5);
    }

    /// Chi non ha finestre riceve l'offerta subito e una volta sola: di solito chiude la connessione dopo l'uso.
    pub(crate) fn offer_to_control(&mut self, device: u32, version: u32) {
        self.offer(device, version, Object::ControlOffer, 1);
    }

    /// `selection` è il codice dell'evento che la indica come contenuto degli appunti.
    fn offer(&mut self, device: u32, version: u32, object: Object<F>, selection: u16) {
        let Some(offer) = self.new_offer(version, object) else {
            return;
        };
        self.send(Event::new(device, 0).number(offer));
        for text in TEXTS {
            self.send(Event::new(offer, 0).text(text));
        }
        self.send(Event::new(device, selection).number(offer));
    }
}
