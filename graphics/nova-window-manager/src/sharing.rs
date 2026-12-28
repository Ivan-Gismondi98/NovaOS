//! Appunti e cattura dello schermo: ciò che un programma può sapere degli altri, con il permesso
//! dell'utente.

use alloc::vec::Vec;
use core::time::Duration;

use nova_display_protocol::{
    Denial, EventKind, Modifiers, Operation, ScreenInfo, Size, Title, TransparencyCost, WindowId,
};

use crate::{ClientId, Violation, WindowKey, WindowManager};

/// Per quanto si indica chi ha letto lo schermo, dopo l'ultima volta.
pub const NOTICE_TIME: Duration = Duration::from_secs(3);

/// Tasto della lettera V nella pagina 7 delle tabelle USB HID.
const PASTE: u16 = 0x19;

#[derive(Debug)]
struct Clipboard {
    owner: ClientId,
    text: Vec<u8>,
    /// Quando sparisce, se è una password.
    until: Option<Duration>,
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
    /// Programma in cui l'utente ha appena premuto Ctrl+V: può leggere gli appunti una volta.
    invited: Option<ClientId>,
    /// Programmi che attendono un'immagine dello schermo, in ordine di arrivo.
    captures: Vec<(ClientId, u32)>,
    readers: Vec<Reader>,
}

impl Sharing {
    pub(crate) fn disconnect(&mut self, client: ClientId) {
        self.captures.retain(|(waiting, _)| *waiting != client);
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
        self.sharing.clipboard = Some(Clipboard {
            owner: client,
            text,
            until,
        });
        Ok(())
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
        let can_paste = self.program(client).is_some_and(|it| it.rights.can_paste);
        let clipboard = self.sharing.clipboard.as_ref();
        let is_own = clipboard.is_some_and(|clipboard| clipboard.owner == client);
        let is_invited = self.sharing.invited.take() == Some(client);
        let answer = if !can_paste && !is_own && !is_invited {
            EventKind::Denied(Operation::Paste, Denial::Permission)
        } else if self.is_locked() {
            EventKind::Denied(Operation::Paste, Denial::Locked)
        } else if !self.is_in_use(client) {
            EventKind::Denied(Operation::Paste, Denial::Focus)
        } else {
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

    /// Svuota gli appunti, per esempio quando finisce la sessione di un utente.
    pub fn clear_clipboard(&mut self) {
        self.sharing.clipboard = None;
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

    fn answer(&mut self, client: ClientId, event: EventKind) -> Result<(), Violation> {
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
