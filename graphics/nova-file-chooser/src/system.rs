//! Parte che usa i servizi di NOVA OS.

use nova_display_client::Size;
use nova_file_choice::{Asker, Request};
use nova_rt::ipc::Handle;
use nova_ui::Options;

use crate::{MINIMUM, Owner, SAVE_TITLE, SIZE, TITLE};

pub fn options(request: &Request) -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| Size::new(width, height);
    Ok(Options {
        title: match request {
            Request::Open(_) => TITLE,
            Request::Save(_) => SAVE_TITLE,
        },
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

impl Owner for Asker {
    fn send(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        Asker::send(self, name, content).map_err(|error| {
            eprintln!("File non consegnato: {error:?}");
            "Il file non si può consegnare: può mancare memoria.".into()
        })
    }

    fn saved(&mut self, name: &str) {
        // Il file c'è: l'applicazione può solo non saperne il nome.
        let _ = Asker::saved(self, name);
    }

    fn is_gone(&self) -> bool {
        Asker::is_gone(self)
    }

    fn handle(&self) -> &Handle {
        Asker::handle(self)
    }
}
