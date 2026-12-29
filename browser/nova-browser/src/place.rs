//! La finestra di sistema con cui l'utente sceglie dove salvare un file. Il browser non vede le cartelle.

use std::rc::Rc;

use nova_browser::Keeper;
use nova_display_client::{Door, Error};
use nova_file_choice::Pending;
use nova_rt::ipc::Handle;

const NO_WINDOW: &str = "La finestra per scegliere dove salvarlo non si è aperta. Riprova.";

pub(crate) struct Places {
    door: Rc<Door>,
    pending: Option<Pending>,
}

impl Places {
    pub(crate) fn new(door: Rc<Door>) -> Self {
        Self {
            door,
            pending: None,
        }
    }
}

impl Keeper for Places {
    fn ask(&mut self, name: &str, content: &[u8]) -> Result<(), &'static str> {
        let channel = self.door.save_file().map_err(|error| match error {
            Error::Full => {
                "Un'altra applicazione sta già aspettando un file: rispondi prima a lei."
            }
            _ => NO_WINDOW,
        })?;
        self.pending = Some(Pending::save(channel, name, content).map_err(|_| NO_WINDOW)?);
        Ok(())
    }

    fn answer(&mut self) -> Option<Option<String>> {
        let answer = self.pending.as_ref()?.saved()?;
        self.pending = None;
        Some(answer)
    }

    fn handle(&self) -> Option<&Handle> {
        self.pending.as_ref().map(Pending::handle)
    }
}
