//! Appunti e cattura dello schermo: ciò che un programma può sapere degli altri, con il permesso
//! dell'utente.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{
    Copied, Denial, EventKind, Modifiers, Operation, ScreenInfo, Size, Title, TransparencyCost,
    WindowId,
};

use crate::history::History;
use crate::{ClientId, Violation, WindowKey, WindowManager};

/// Per quanto si indica chi ha letto lo schermo, dopo l'ultima volta.
pub const NOTICE_TIME: Duration = Duration::from_secs(3);

/// Tasto della lettera V nella pagina 7 delle tabelle USB HID.
const PASTE: u16 = 0x19;

#[derive(Debug)]
struct Clipboard {
    /// Assente se il testo viene dal computer che ospita NOVA OS in una macchina virtuale.
    owner: Option<ClientId>,
    text: Arc<[u8]>,
    /// Quando sparisce, se è una password.
    until: Option<Duration>,
}

/// Ciò che l'utente ha copiato, per il computer che ospita NOVA OS in una macchina virtuale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outgoing<'a> {
    Text(&'a [u8]),
    /// Una password, che resta qui.
    Private,
}

/// Da dove un programma può incollare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteSource {
    /// Ha già ricevuto un rifiuto.
    Nothing,
    /// Solo da ciò che ha copiato da sé: il resto gli è vietato.
    Own,
    /// Da ogni copia, anche del computer che ospita NOVA OS.
    Any,
}

/// Programma che ha letto lo schermo da poco. Resta anche se nel frattempo è finito.
#[derive(Debug)]
struct Reader {
    name: Title,
    until: Duration,
}

#[derive(Debug, Default)]
pub(crate) struct Sharing {
    clipboard: Option<Clipboard>,
    /// Copiato dopo l'ultima chiamata a [`WindowManager::take_outgoing`].
    is_new: bool,
    /// Programma in cui l'utente ha appena premuto Ctrl+V: può leggere gli appunti una volta.
    invited: Option<ClientId>,
    /// Programmi che attendono un'immagine dello schermo, in ordine di arrivo.
    captures: Vec<(ClientId, u32)>,
    readers: Vec<Reader>,
    pub(crate) history: History,
}

impl Sharing {
    pub(crate) fn disconnect(&mut self, client: ClientId) {
        self.captures.retain(|(waiting, _)| *waiting != client);
        self.history.disconnect(client);
    }

    /// Chi attende un'immagine non la riceverà. Gli avvisi non servono più: nomi di programmi della sessione.
    pub(crate) fn take_captures(&mut self) -> Vec<ClientId> {
        self.readers.clear();
        let captures = self.captures.drain(..);
        captures.map(|(client, _)| client).collect()
    }
}

impl WindowManager {
    /// Copia un testo negli appunti, se l'utente sta usando il programma. Solo allora chiama `read`. Con `until` il testo
    /// sparisce in quel momento, vedere [`Self::next_clipboard_end`].
    pub fn copy(
        &mut self,
        client: ClientId,
        until: Option<Duration>,
        read: impl FnOnce() -> Vec<u8>,
    ) -> Result<(), Violation> {
        if !self.is_in_use(client) {
            return self.answer(client, EventKind::Denied(Operation::Copy, Denial::Focus));
        }
        let text = read();
        if str::from_utf8(&text).is_err() {
            return Err(Violation);
        }
        let text: Arc<[u8]> = text.into();
        if until.is_none() {
            self.sharing.history.remember(&text);
        }
        self.sharing.clipboard = Some(Clipboard {
            owner: Some(client),
            text,
            until,
        });
        self.sharing.is_new = true;
        Ok(())
    }

    /// Vero se [`Self::take_outgoing`] restituirebbe qualcosa.
    #[must_use]
    pub fn has_outgoing(&self) -> bool {
        self.sharing.is_new && self.sharing.clipboard.is_some()
    }

    /// Ciò che l'utente ha copiato dall'ultima chiamata.
    pub fn take_outgoing(&mut self) -> Option<Outgoing<'_>> {
        if !core::mem::take(&mut self.sharing.is_new) {
            return None;
        }
        let clipboard = self.sharing.clipboard.as_ref()?;
        Some(match clipboard.until {
            None => Outgoing::Text(&clipboard.text),
            Some(_) => Outgoing::Private,
        })
    }

    /// Mette negli appunti un testo copiato nel computer che ospita NOVA OS. Falso, senza cambiare nulla, se non è UTF-8
    /// o se intanto l'utente ha copiato altro.
    pub fn copy_from_outside(&mut self, text: Vec<u8>) -> bool {
        if self.has_outgoing() || str::from_utf8(&text).is_err() {
            return false;
        }
        let text: Arc<[u8]> = text.into();
        self.sharing.history.remember(&text);
        self.sharing.clipboard = Some(Clipboard {
            owner: None,
            text,
            until: None,
        });
        true
    }

    /// La scrivania vuole mostrare i testi copiati.
    pub(crate) fn list_copies(&mut self, client: ClientId) {
        self.sharing.history.list(client);
    }

    /// Prossima parte della risposta a [`Self::list_copies`].
    pub(crate) fn next_copied(&self, client: ClientId) -> Option<Option<Copied>> {
        self.sharing.history.next(client)
    }

    pub(crate) fn copied_sent(&mut self, has_more: bool) {
        self.sharing.history.sent(has_more);
    }

    /// Rimette negli appunti un testo già copiato, e lo incolla nell'ultima finestra usata con i tasti che lei conosce:
    /// vale per ogni programma, senza dargli altri permessi.
    pub(crate) fn paste_copy(&mut self, number: u32) {
        if self.is_locked() {
            return;
        }
        let text = self.sharing.history.take(number);
        self.return_keyboard();
        self.follow_full_screens();
        let Some(text) = text else {
            return;
        };
        self.sharing.clipboard = Some(Clipboard {
            owner: None,
            text,
            until: None,
        });
        self.sharing.is_new = true;
        let Some(window) = self.active() else {
            return;
        };
        let program = self.program(window.client);
        let modifiers = Modifiers {
            control: true,
            shift: program.is_some_and(|program| program.rights.is_terminal),
            ..Modifiers::default()
        };
        let time = self.now;
        self.key(PASTE, true, false, modifiers, time);
        self.key(PASTE, false, false, Modifiers::default(), time);
    }

    /// Un tasto premuto in un programma. Con Ctrl+V è l'utente a volere che legga gli appunti.
    pub(crate) fn invite(&mut self, client: ClientId, code: u16, modifiers: Modifiers) {
        let is_paste = code == PASTE
            && modifiers.control
            && !(modifiers.shift || modifiers.alt || modifiers.system);
        self.sharing.invited = is_paste.then_some(client);
    }

    /// Consegna gli appunti a `write`, se il programma può leggerli. Senza permesso può leggere ciò che ha copiato da
    /// sé e, una volta, ciò che l'utente gli incolla con Ctrl+V.
    pub fn paste(&mut self, client: ClientId, write: impl FnOnce(&[u8])) -> Result<(), Violation> {
        match self.request_paste(client)? {
            PasteSource::Nothing => Ok(()),
            PasteSource::Own | PasteSource::Any => self.finish_paste(client, write),
        }
    }

    /// Prima parte di [`Self::paste`]: decide se il programma può leggere gli appunti. Se può, segue
    /// [`Self::finish_paste`], anche più tardi.
    pub fn request_paste(&mut self, client: ClientId) -> Result<PasteSource, Violation> {
        let can_paste = self.program(client).is_some_and(|it| it.rights.can_paste);
        let clipboard = self.sharing.clipboard.as_ref();
        let is_own = clipboard.is_some_and(|clipboard| clipboard.owner == Some(client));
        let is_invited = self.sharing.invited.take() == Some(client);
        if can_paste || is_invited {
            Ok(PasteSource::Any)
        } else if is_own {
            Ok(PasteSource::Own)
        } else {
            let denied = EventKind::Denied(Operation::Paste, Denial::Permission);
            self.answer(client, denied)?;
            Ok(PasteSource::Nothing)
        }
    }

    /// Consegna gli appunti a `write`, dopo [`Self::request_paste`], se l'utente sta ancora usando il programma.
    pub fn finish_paste(
        &mut self,
        client: ClientId,
        write: impl FnOnce(&[u8]),
    ) -> Result<(), Violation> {
        let answer = if self.is_locked() {
            EventKind::Denied(Operation::Paste, Denial::Locked)
        } else if !self.is_in_use(client) {
            EventKind::Denied(Operation::Paste, Denial::Focus)
        } else {
            let clipboard = self.sharing.clipboard.as_ref();
            let text = clipboard.map_or(&[][..], |clipboard| &clipboard.text);
            write(text);
            EventKind::Pasted(text.len() as u32)
        };
        self.answer(client, answer)
    }

    /// Svuota gli appunti se il loro tempo è scaduto, e dice quando scadrà.
    pub fn next_clipboard_end(&mut self, time: Duration) -> Option<Duration> {
        let clipboard = &mut self.sharing.clipboard;
        clipboard.take_if(|clipboard| clipboard.until.is_some_and(|until| until <= time));
        clipboard.as_ref()?.until
    }

    /// Svuota gli appunti e dimentica i testi copiati prima, per esempio quando finisce la sessione di un utente.
    pub fn clear_clipboard(&mut self) {
        self.sharing.clipboard = None;
        self.sharing.history = History::default();
    }

    /// Vero se il programma può leggere lo schermo indicato: l'immagine si prepara dopo il prossimo
    /// aggiornamento, vedere [`Self::next_capture`].
    pub fn request_capture(&mut self, client: ClientId, screen: u32) -> Result<bool, Violation> {
        let denial = if !self.program(client).is_some_and(|it| it.rights.can_capture) {
            Denial::Permission
        } else if self.is_locked() {
            Denial::Locked
        } else if screen as usize >= self.screens().len() {
            Denial::Screen
        } else {
            let captures = &mut self.sharing.captures;
            if captures.iter().any(|(waiting, _)| *waiting == client) {
                return Err(Violation);
            }
            captures.push((client, screen));
            return Ok(true);
        };
        self.answer(client, EventKind::Denied(Operation::Capture, denial))?;
        Ok(false)
    }

    /// Il programma che attende da più tempo e lo schermo che ha chiesto. Dopo va chiamato
    /// [`Self::captured`].
    pub fn next_capture(&self) -> Option<(ClientId, u32)> {
        self.sharing.captures.first().copied()
    }

    /// L'immagine è stata consegnata, oppure lo schermo non c'è più.
    pub fn captured(&mut self, client: ClientId, size: Option<Size>, time: Duration) {
        self.sharing.disconnect(client);
        let Some(program) = self.program(client) else {
            return;
        };
        let name = program.name;
        let answer = match size {
            Some(size) => EventKind::Captured(size),
            None => EventKind::Denied(Operation::Capture, Denial::Screen),
        };
        if size.is_some() {
            let readers = &mut self.sharing.readers;
            readers.retain(|reader| reader.name != name);
            let until = time + NOTICE_TIME;
            readers.push(Reader { name, until });
        }
        self.send(outside(client), answer);
    }

    /// Risponde a un programma che ha chiesto com'è fatto ogni schermo e quanto costa la trasparenza.
    pub fn describe_screens(
        &mut self,
        client: ClientId,
        screens: impl Iterator<Item = ScreenInfo>,
        cost: TransparencyCost,
    ) {
        for screen in screens {
            self.send(outside(client), EventKind::ScreenDescribed(screen));
        }
        self.send(outside(client), EventKind::TransparencyMeasured(cost));
    }

    /// Nomi dei programmi che hanno letto lo schermo da poco: l'utente deve poterli vedere.
    pub fn readers(&self, time: Duration) -> impl Iterator<Item = &str> {
        let readers = self.sharing.readers.iter();
        readers
            .filter(move |reader| reader.until > time)
            .map(|reader| reader.name.as_str())
    }

    /// Quando cambia il risultato di [`Self::readers`], se non arrivano altre richieste.
    pub fn next_reader_end(&mut self, time: Duration) -> Option<Duration> {
        self.sharing.readers.retain(|reader| reader.until > time);
        self.sharing.readers.iter().map(|reader| reader.until).min()
    }

    /// L'utente sta usando una finestra del programma.
    fn is_in_use(&self, client: ClientId) -> bool {
        self.focus.is_some_and(|focus| focus.client == client)
    }

    pub(crate) fn answer_later(&mut self, client: ClientId, event: EventKind) {
        self.send(outside(client), event);
    }

    pub(crate) fn answer(&mut self, client: ClientId, event: EventKind) -> Result<(), Violation> {
        self.send(outside(client), event);
        self.check_backlog(client)
    }
}

/// Destinazione di un evento che non riguarda una finestra.
fn outside(client: ClientId) -> WindowKey {
    WindowKey {
        client,
        window: WindowId(0),
    }
}
