//! La finestra di sistema con cui l'utente sceglie dove salvare.

use std::rc::Rc;

use nova_display_client::{Door, Error};
use nova_file_choice::Pending;
use nova_rt::ipc::Handle;

use crate::Places;

pub struct System {
    door: Rc<Door>,
    pending: Option<Pending>,
}

impl System {
    #[must_use]
    pub fn new(door: Rc<Door>) -> Self {
        Self {
            door,
            pending: None,
        }
    }
}

impl Places for System {
    fn ask(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        const NO_WINDOW: &str =
            "La finestra per scegliere dove salvare non si apre. Riprova tra poco.";
        let channel = self.door.save_file().map_err(|error| match error {
            Error::Full => {
                "Un'altra applicazione sta già aspettando un file: rispondi prima a lei."
            }
            _ => NO_WINDOW,
        })?;
        self.pending = Some(Pending::save(channel, name, file).map_err(|_| NO_WINDOW)?);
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
