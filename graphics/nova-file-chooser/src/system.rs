//! Parte che usa i servizi di NOVA OS.

use nova_display_client::Size;
use nova_file_choice::Asker;
use nova_rt::ipc::Handle;
use nova_ui::Options;

use crate::{MINIMUM, Owner, SIZE, TITLE};

pub fn options() -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| Size::new(width, height);
    Ok(Options {
        title: TITLE,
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

    fn is_gone(&self) -> bool {
        Asker::is_gone(self)
    }

    fn handle(&self) -> &Handle {
        Asker::handle(self)
    }
}
