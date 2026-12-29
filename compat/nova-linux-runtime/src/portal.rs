//! Il portale a cui molti programmi chiedono la finestra per scegliere un file. Come per `zenity`, si apre quella di NOVA OS.
//!
//! La presa sembra quella di D-Bus, ma dietro c'è soltanto il portale. Esiste per chi ha le finestre e il permesso di usare
//! i documenti.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use nova_display_client::Door;
use nova_file_choice::Pending;
use nova_linux_abi::{Dialog, Errno};
use nova_linux_bus::{Chooser, Server};

use crate::dialogs;
use crate::files::{ENDED, HUNG_UP, INPUT, OUTPUT};
use crate::sockets::Waited;

/// Con cui i programmi trovano la presa.
pub(crate) const VARIABLE: &str = "DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/bus-0";
/// La presa, che non è un file vero.
pub(crate) const SOCKET: &[u8] = b"/tmp/bus-0";

/// Connessione del programma, con le finestre che ha chiesto.
pub(crate) struct Portal(RefCell<Server<Entrance>>);

struct Entrance(Rc<Door>);

/// Finestra aperta.
struct Window(Rc<Pending>);

impl Chooser for Entrance {
    type Pending = Window;

    fn choose(&self, dialog: &Dialog) -> Option<Window> {
        let channel = self.0.choose_file().ok()?;
        let pending = dialogs::open(channel, dialog).ok()?;
        Some(Window(Rc::new(pending)))
    }
}

impl nova_linux_bus::Pending for Window {
    fn path(&self) -> Option<Option<String>> {
        let path = self.0.path()?;
        Some(path.and_then(|path| String::from_utf8(dialogs::place(&path)).ok()))
    }
}

impl Portal {
    pub(crate) fn new(door: Rc<Door>) -> Self {
        Self(RefCell::new(Server::new(Entrance(door))))
    }

    /// Byte inviati dal programma.
    pub(crate) fn send(&self, data: &[u8]) -> Result<usize, Errno> {
        let server = &mut *self.0.borrow_mut();
        if server.is_broken() {
            return Err(Errno::Pipe);
        }
        server.receive(data);
        Ok(data.len())
    }

    /// Al massimo `limit` byte per il programma. Niente quando la connessione è finita.
    pub(crate) fn receive(&self, limit: usize, changed: &Cell<bool>) -> Result<Vec<u8>, Errno> {
        let server = &mut *self.0.borrow_mut();
        if server.update() {
            changed.set(true);
        }
        let data = server.take_output(limit);
        if data.is_empty() && !server.is_broken() {
            return Err(Errno::TryAgain);
        }
        Ok(data)
    }

    /// Eventi di `poll` già veri.
    pub(crate) fn events(&self, changed: &Cell<bool>) -> u16 {
        let server = &mut *self.0.borrow_mut();
        if server.update() {
            changed.set(true);
        }
        let mut events = OUTPUT;
        if server.has_output() {
            events |= INPUT;
        }
        if server.is_broken() {
            events |= INPUT | ENDED | HUNG_UP;
        }
        events
    }

    /// Aggiunge gli oggetti da attendere.
    pub(crate) fn waited(&self, list: &mut Vec<Waited>) {
        let server = self.0.borrow();
        let windows = server.dialogs().map(|window| Rc::clone(&window.0));
        list.extend(windows.map(Waited::Choice));
    }
}
