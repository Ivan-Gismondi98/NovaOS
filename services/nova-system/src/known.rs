//! Elenco delle schede autorizzate in modo permanente, conservato nel volume dei dati.

use alloc::string::ToString;
use alloc::vec;

use nova_device_access::{FILE, FOLDER, Known, MAX_SIZE, Registry};
use nova_program::files::{Access, Folder};

use crate::Problem;
use crate::volumes::Volumes;

const TRANSFER: usize = 16 << 10;

#[derive(Default)]
pub(crate) struct KnownCards {
    registry: Registry,
}

impl KnownCards {
    /// Legge l'elenco. Se è danneggiato o non si può leggere, nessuna scheda è conosciuta e ognuna va autorizzata di nuovo:
    /// allora il secondo valore è vero.
    pub(crate) fn load(volumes: &Volumes) -> (Self, bool) {
        match read(volumes) {
            Ok(registry) => (Self { registry }, false),
            Err(problem) => {
                log!("Schede autorizzate non leggibili: {problem:?}");
                (Self::default(), true)
            }
        }
    }

    pub(crate) fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Falso se non si può conservare: allora non cambia nulla.
    pub(crate) fn add(&mut self, volumes: &Volumes, known: Known) -> bool {
        let mut registry = self.registry.clone();
        registry.add(known) && self.replace(volumes, registry)
    }

    /// Dimentica una scheda. Falso se non si può conservare: vale comunque fino allo spegnimento.
    pub(crate) fn remove(&mut self, volumes: &Volumes, serial: u64) -> bool {
        let mut registry = self.registry.clone();
        registry.remove(serial);
        self.registry = registry.clone();
        self.replace(volumes, registry)
    }

    fn replace(&mut self, volumes: &Volumes, registry: Registry) -> bool {
        match write(volumes, &registry) {
            Ok(()) => {
                self.registry = registry;
                true
            }
            Err(problem) => {
                log!("Schede autorizzate non salvate: {problem:?}");
                false
            }
        }
    }
}

fn read(volumes: &Volumes) -> Result<Registry, Problem> {
    let mut folder = Folder::new(volumes.open(Access::READ, FOLDER)?, TRANSFER)?;
    let mut content = vec![0; MAX_SIZE];
    let Some(length) = folder.read_whole(FILE.as_bytes(), &mut content)? else {
        return Ok(Registry::default());
    };
    let text = content
        .get(..length)
        .and_then(|text| str::from_utf8(text).ok());
    text.and_then(Registry::parse)
        .ok_or(Problem::Missing("elenco delle schede valido"))
}

fn write(volumes: &Volumes, registry: &Registry) -> Result<(), Problem> {
    let mut folder = Folder::new(volumes.open(Access::ALL, FOLDER)?, TRANSFER)?;
    folder.replace(FILE.as_bytes(), b"nuovo", registry.to_string().as_bytes())?;
    Ok(())
}
