//! Archivio per RustyStore: lo stesso elenco che `tools/nova-dev`, `volume.rs`, pubblica per la macchina virtuale.

use std::fs;
use std::path::{Path, PathBuf};

use nova_package::PublicKey;
use nova_package_protocol::Application;
use nova_repository::Index;
use rusty_store::{Archive, Failure, Installation, Job, Services as StoreServices};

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
    pub(crate) installation: Option<Result<(), (usize, Failure)>>,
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

    fn install(&mut self, password: &str, jobs: Vec<Job>) {
        let result = if password == MARIO {
            for Job { entry, .. } in jobs {
                self.services.add_package(entry.manifest);
            }
            Ok(())
        } else {
            Err((0, Failure::Password))
        };
        self.installation = Some(result);
    }

    fn installation(&mut self) -> Installation {
        let result = self.installation.take();
        result.map_or(Installation::Running(0, 0), Installation::Ended)
    }

    fn stop(&mut self) {}
}

fn read(output: &Path, key: &PublicKey) -> Outcome<Index> {
    let data = fs::read(
        output
            .with_file_name("archivio")
            .join(nova_repository::FILE),
    )?;
    Index::parse(&data, key, 0, 0).map_err(|error| format!("{error:?}").into())
}
