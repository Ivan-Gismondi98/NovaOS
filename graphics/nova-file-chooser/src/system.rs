//! Parte che usa i servizi di NOVA OS.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use nova_display_client::Size;
use nova_file_choice::{Asker, Offer, Request};
use nova_rt::ipc::Handle;
use nova_ui::Options;

use crate::{FOLDER_TITLE, MINIMUM, Owner, SAVE_TITLE, SIZE, TITLE};

pub fn options(request: &Request) -> Result<Options<'static>, &'static str> {
    let size = |(width, height)| Size::new(width, height);
    Ok(Options {
        title: match request {
            Request::Open(_) | Request::OpenParts(_) | Request::OpenPath(_) => TITLE,
            Request::FolderPath => FOLDER_TITLE,
            Request::Save(_) | Request::SavePath(_) => SAVE_TITLE,
        },
        size: size(SIZE).ok_or("dimensioni non valide")?,
        minimum: size(MINIMUM).ok_or("dimensioni minime non valide")?,
        portable: false,
    })
}

/// L'applicazione che ha chiesto il file.
pub struct Client {
    asker: Asker,
    offer: Option<Offer>,
}

impl Client {
    #[must_use]
    pub fn new(asker: Asker) -> Self {
        Self { asker, offer: None }
    }
}

/// Riempie `buffer`, tranne che alla fine del file.
fn read_part(file: &mut File, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
    file.seek(SeekFrom::Start(offset))?;
    let mut count = 0;
    while count < buffer.len() {
        match file.read(&mut buffer[count..])? {
            0 => break,
            more => count += more,
        }
    }
    Ok(count)
}

const NOT_GIVEN: &str = "Il file non si può consegnare: può mancare memoria.";

impl Owner for Client {
    fn send(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        self.asker.send(name, content).map_err(|error| {
            eprintln!("File non consegnato: {error:?}");
            NOT_GIVEN.into()
        })
    }

    fn offer(&mut self, name: &str, length: u64) -> Result<(), String> {
        let offer = self.asker.offer(name, length).map_err(|error| {
            eprintln!("File non consegnato: {error:?}");
            NOT_GIVEN
        })?;
        self.offer = Some(offer);
        Ok(())
    }

    fn serve(&mut self, mut file: File) {
        let Some(offer) = self.offer.take() else {
            return;
        };
        self.asker.serve(&offer, |offset, buffer| {
            let read = read_part(&mut file, offset, buffer);
            read.inspect_err(|error| eprintln!("File non letto: {error}"))
                .ok()
        });
    }

    fn saved(&mut self, name: &str) {
        // Il file c'è: l'applicazione può solo non saperne il nome.
        let _ = self.asker.saved(name);
    }

    fn give_path(&mut self, path: &str) -> Result<(), String> {
        self.asker.give_path(path).map_err(|error| {
            eprintln!("Percorso non consegnato: {error:?}");
            "L'applicazione non può usare questo file: prova con un nome o una cartella più brevi."
                .into()
        })
    }

    fn is_gone(&self) -> bool {
        self.asker.is_gone()
    }

    fn handle(&self) -> &Handle {
        self.asker.handle()
    }
}
