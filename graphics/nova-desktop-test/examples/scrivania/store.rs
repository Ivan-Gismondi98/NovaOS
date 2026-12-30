//! Archivio per RustyStore: lo stesso elenco che `tools/nova-dev`, `volume.rs`, pubblica per la macchina virtuale.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use nova_package::PublicKey;
use nova_package_protocol::Application;
use nova_repository::Index;
use rusty_store::{Archive, Event, Failure, Job, Services as StoreServices};

use crate::Outcome;
use crate::services::{MARIO, Services};

/// Indirizzo della cartella nella macchina virtuale.
pub(crate) const ADDRESS: &str = "http://198.51.100.1/archivio";

/// Lo stesso server con una connessione cifrata: il suo certificato è di un'autorità che NOVA OS non riconosce.
pub(crate) const WRONG: &str = "https://198.51.100.1/archivio";

/// Chiave di chi gestisce l'archivio, come la scrive l'utente.
pub(crate) fn key(output: &Path) -> Outcome<String> {
    Ok(fs::read_to_string(output.with_file_name("chiave.txt"))?)
}

/// Il mondo di RustyStore. Ogni lavoro finisce subito.
pub(crate) struct Shop {
    pub(crate) services: Services,
    /// Cartella delle immagini attese, accanto a quella pubblicata.
    pub(crate) output: PathBuf,
    pub(crate) arriving: Option<(u32, Result<Index, String>)>,
    pub(crate) events: VecDeque<(u32, Event)>,
}

impl StoreServices for Shop {
    fn archives(&mut self) -> Vec<Archive> {
        Vec::new()
    }

    fn save_archives(&mut self, _archives: &[Archive]) -> bool {
        true
    }

    fn installed(&mut self) -> Option<Vec<Application>> {
        rusty_settings::Services::packages(&mut self.services)
    }

    fn is_administrator(&mut self) -> bool {
        self.services.is_administrator()
    }

    fn fetch(&mut self, id: u32, archive: &Archive) {
        let result = if archive.address == WRONG {
            Err("Il certificato del server non è valido per questo indirizzo.".into())
        } else {
            read(&self.output, &archive.key).map_err(|error| error.to_string())
        };
        self.arriving = Some((id, result));
    }

    fn fetched(&mut self) -> Option<(u32, Result<Index, String>)> {
        self.arriving.take()
    }

    fn asks_password(&mut self) -> bool {
        rusty_settings::Services::asks_password(&mut self.services)
    }

    fn authorize(&mut self, id: u32, password: Option<&str>) {
        let is_right = password.map_or(!self.asks_password(), |password| password == MARIO);
        let result = is_right.then_some(()).ok_or(Failure::Password);
        self.events.push_back((id, Event::Authorized(result)));
    }

    fn install(&mut self, id: u32, jobs: Vec<Job>) -> bool {
        for Job { entry, .. } in jobs {
            self.services.add_package(entry.manifest);
        }
        self.events.push_back((id, Event::Ended(Ok(()))));
        true
    }

    fn event(&mut self) -> Option<(u32, Event)> {
        self.events.pop_front()
    }

    fn progress(&self, _id: u32) -> (usize, u64) {
        (0, 0)
    }

    fn stop(&mut self, _id: u32) {}
}

fn read(output: &Path, key: &PublicKey) -> Outcome<Index> {
    let data = fs::read(
        output
            .with_file_name("archivio")
            .join(nova_repository::FILE),
    )?;
    Index::parse(&data, key, 0, 0).map_err(|error| format!("{error:?}").into())
}
