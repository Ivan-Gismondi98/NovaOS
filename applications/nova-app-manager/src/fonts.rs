//! Caratteri installati a parte, prestati alle applicazioni.
//!
//! La sessione ne tiene una sola copia per pacchetto, che ogni applicazione può soltanto leggere. Un'applicazione
//! conserva quelli che riceve all'avvio, anche se poi il pacchetto si rimuove.

use std::fs;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use nova_app_manifest::{Kind, Version};
use nova_app_protocol::FONTS;
use nova_package::{FONT, MAX_FONT};
use nova_package_client::{Error, Packages, Refusal};
use nova_rt::Rights;
use nova_rt::memory::SharedMemory;

/// Byte di una pagina, di cui la memoria condivisa è un multiplo.
const PAGE: u64 = 4096;
/// Attesa massima del servizio dei pacchetti: qui dentro nessuno risponde alla scrivania.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

struct Font {
    name: String,
    version: Version,
    /// Manca se il pacchetto è alterato: finché non cambia versione non si rilegge.
    memory: Option<SharedMemory>,
}

#[derive(Default)]
pub(crate) struct Fonts(Vec<Font>);

impl Fonts {
    /// Legge i pacchetti nuovi o aggiornati, e lascia quelli rimossi. Se il servizio non risponde resta ciò che c'è.
    pub(crate) fn refresh(&mut self, packages: &Packages) {
        let installed = match installed(packages) {
            Ok(installed) => installed,
            Err(error) => {
                eprintln!("Caratteri installati non letti: {error:?}");
                return;
            }
        };
        self.0.retain(|font| {
            installed
                .iter()
                .any(|(name, version)| (name, version) == (&font.name, &font.version))
        });
        for (name, version) in installed {
            if self.0.iter().any(|font| font.name == name) {
                continue;
            }
            let memory = match read(packages, &name) {
                Ok(memory) => Some(memory),
                Err(error) => {
                    eprintln!("Caratteri «{name}» non utilizzabili: {error:?}");
                    if error != Error::Refused(Refusal::Package) {
                        // Al prossimo avvio potrebbe riuscire.
                        continue;
                    }
                    None
                }
            };
            self.0.push(Font {
                name,
                version,
                memory,
            });
        }
    }

    /// Li consegna a un'applicazione, che non li può modificare: li usano anche le altre.
    pub(crate) fn give(&self, command: &mut Command) {
        let memories = self.0.iter().filter_map(|font| font.memory.as_ref());
        let handles =
            memories.filter_map(|memory| memory.0.duplicate(Rights::READ | Rights::TRANSFER).ok());
        for (service, handle) in FONTS.into_iter().zip(handles) {
            // Ora appartiene al comando.
            command.service(service, ManuallyDrop::new(handle).raw());
        }
    }
}

/// Nome e versione dei pacchetti di caratteri installati.
fn installed(packages: &Packages) -> Result<Vec<(String, Version)>, Error> {
    let mut found = Vec::new();
    for index in 0.. {
        let Some(package) = packages.get(index, TIMEOUT)? else {
            break;
        };
        if package.kind == Kind::Fonts {
            found.push((package.name, package.version));
        }
    }
    Ok(found)
}

/// Il servizio controlla firma e contenuto mentre li copia.
fn read(packages: &Packages, name: &str) -> Result<SharedMemory, Error> {
    let path = Path::new(nova_launcher::INSTALLED).join(name).join(FONT);
    let length = fs::metadata(path).map(|metadata| metadata.len());
    // Un file sparito o troppo grande: il servizio direbbe lo stesso.
    let length = length.ok().filter(|length| (1..=MAX_FONT).contains(length));
    let length = length.ok_or(Error::Refused(Refusal::Package))?;
    let memory = SharedMemory::new(length.next_multiple_of(PAGE) as usize)?;
    packages.read_font(name, &memory, TIMEOUT)?;
    // Da qui nessuno la modifica più: chi la riceve ne usa il contenuto senza copiarlo.
    let rights = Rights::READ | Rights::DUPLICATE | Rights::TRANSFER;
    Ok(SharedMemory(memory.0.duplicate(rights)?))
}
