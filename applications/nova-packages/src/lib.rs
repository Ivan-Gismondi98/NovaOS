//! Applicazioni installate: installazione, aggiornamento e rimozione.
//!
//! Tutto avviene in una sola cartella, che contiene una cartella per ogni applicazione e i file di lavoro,
//! con nomi che nessuna applicazione può avere:
//!
//! | Nome | Contenuto |
//! |---|---|
//! | [`INCOMING`] e un numero | Applicazione in arrivo |
//! | [`NEW`] | Applicazione arrivata per intero, che sta per prendere il proprio posto |
//! | [`SWAP`] | Identificativo di quella in [`NEW`] |
//! | [`OLD`] | Applicazione da eliminare |
//! | [`PUBLISHERS`] | Chiave di chi ha pubblicato ogni applicazione |
//!
//! Dopo un'interruzione [`Packages::open`] completa o annulla ciò che era in corso: ogni applicazione è
//! quella di prima o quella nuova, per intero.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod incoming;
mod publishers;
mod storage;

use alloc::string::String;
use alloc::vec::Vec;

use incoming::Incoming;
use nova_app_manifest::{FILE, Kind, Manifest, Processor, SEAL, Version};
use nova_package::{Author, FONT, Fingerprint, Package, PublicKey, is_successor};
use publishers::Publishers;

pub use storage::Storage;

pub const INCOMING: &str = ".nuova-";
pub const NEW: &str = ".nuova";
pub const OLD: &str = ".vecchia";
pub const SWAP: &str = ".scambio";
pub const PUBLISHERS: &str = ".editori";
/// Pacchetti che possono arrivare insieme. Ognuno si indica con un numero, a partire da zero.
pub const MAX_INCOMING: usize = 5;
/// Applicazioni installate, e identificativi di cui si ricorda la chiave.
pub const MAX_APPLICATIONS: usize = 1024;

/// Motivo per cui non si può procedere. Nulla è cambiato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Package(nova_package::Error),
    /// Il contenuto non corrisponde all'elenco firmato, o non è completo.
    Content,
    /// Richiede una versione più recente di NOVA OS.
    System(Version),
    /// I suoi programmi sono per quest'altro processore.
    Processor(Processor),
    /// È firmato da una chiave diversa da quella dell'applicazione con lo stesso identificativo, che non l'ha
    /// autorizzata, oppure da quella accettata dall'utente. Un pacchetto di caratteri è firmato da chi non è il
    /// progetto NOVA OS.
    Publisher,
    /// È già installata una versione successiva.
    Older(Version),
    /// Manca un'applicazione necessaria, o la sua versione non è compatibile.
    Missing(String),
    /// Quest'altra applicazione ne ha bisogno.
    Needed(String),
    NotFound,
    /// Prima va concluso o annullato ciò che è in corso, o non c'è nulla in corso.
    Order,
    /// Troppe applicazioni.
    Limit,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Refused(Refusal),
    /// Lo stato sul disco non è più noto: serve [`Packages::open`].
    Storage(E),
}

impl<E> From<E> for Error<E> {
    fn from(error: E) -> Self {
        Self::Storage(error)
    }
}

/// Applicazione installata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub manifest: Manifest,
    /// Chi l'ha firmata. Manca se non viene da un pacchetto.
    pub key: Option<PublicKey>,
}

/// Ciò che l'utente deve sapere prima di accettare un pacchetto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub manifest: Manifest,
    pub key: PublicKey,
    pub author: Author,
    /// Versione che verrebbe sostituita.
    pub previous: Option<Version>,
    /// Byte da ricevere dopo l'intestazione.
    pub content_length: u64,
}

pub struct Packages<S> {
    storage: S,
    /// Versione di NOVA OS.
    system: Version,
    /// Processore di questo computer.
    processor: Processor,
    /// Chiave del progetto NOVA OS, il solo che pubblica caratteri e modelli. Se manca non se ne installano.
    project: Option<PublicKey>,
    /// In ordine di identificativo.
    installed: Vec<Installed>,
    publishers: Publishers,
    incoming: [Option<Incoming>; MAX_INCOMING],
}

impl<S: Storage> Packages<S> {
    /// Completa o annulla ciò che un'interruzione ha lasciato a metà e legge le applicazioni installate.
    /// Quelle con un manifesto errato non compaiono.
    pub fn open(
        mut storage: S,
        system: Version,
        processor: Processor,
        project: Option<PublicKey>,
    ) -> Result<Self, S::Error> {
        let name = storage.read(SWAP, nova_app_manifest::MAX_LENGTH)?;
        if let Some(name) = name.and_then(|name| String::from_utf8(name).ok())
            && storage.exists(NEW)?
        {
            swap(&mut storage, &name)?;
        }
        // Se resta qualcosa in arrivo non va installato. Si libera spazio prima di scrivere: il disco può
        // essere pieno.
        if storage.exists(NEW)? {
            storage.remove(SWAP)?;
            storage.sync()?;
            storage.remove(NEW)?;
        }
        for name in storage.list("")? {
            if name.starts_with(INCOMING) {
                storage.remove(&name)?;
            }
        }
        storage.remove(OLD)?;
        let mut publishers = Publishers::load(&mut storage)?;
        let mut installed = Vec::new();
        for name in storage.list("")? {
            if let Some(application) = read(&mut storage, &name)? {
                installed.push(application);
            }
        }
        installed.sort_by(|one, other| one.manifest.name.cmp(&other.manifest.name));
        // L'interruzione può essere avvenuta prima di ricordare la chiave.
        for application in &installed {
            if let Some(key) = application.key {
                publishers.remember(&application.manifest.name, key);
            }
        }
        publishers.save(&mut storage)?;
        storage.remove(SWAP)?;
        storage.sync()?;
        Ok(Self {
            storage,
            system,
            processor,
            project,
            installed,
            publishers,
            incoming: [const { None }; MAX_INCOMING],
        })
    }

    /// In ordine di identificativo.
    #[must_use]
    pub fn installed(&self) -> &[Installed] {
        &self.installed
    }

    /// Applicazione che si sta ricevendo in quel posto.
    #[must_use]
    pub fn incoming(&self, place: usize) -> Option<&Manifest> {
        let incoming = self.incoming.get(place)?.as_ref();
        incoming.map(|incoming| &incoming.package().manifest)
    }

    /// Comincia a ricevere un pacchetto dalla sua intestazione, in un posto libero minore di [`MAX_INCOMING`].
    pub fn begin(&mut self, place: usize, head: &[u8]) -> Result<Proposal, Error<S::Error>> {
        if !self.incoming.get(place).is_some_and(Option::is_none) {
            return Err(Error::Refused(Refusal::Order));
        }
        let package =
            Package::parse(head).map_err(|error| Error::Refused(Refusal::Package(error)))?;
        self.check(&package).map_err(Error::Refused)?;
        let name = &package.manifest.name;
        let proposal = Proposal {
            manifest: package.manifest.clone(),
            key: package.key,
            author: self.author(&package),
            previous: self.find(name).map(|known| known.manifest.version),
            content_length: package.content_length(),
        };
        let folder = folder(place);
        let incoming = Incoming::start(&mut self.storage, folder, package, head)?;
        self.incoming[place] = Some(incoming);
        // Conclude i file vuoti con cui può iniziare l'elenco.
        self.receive(place, &[])?;
        Ok(proposal)
    }

    /// Riceve la parte successiva del contenuto. Se è errata il pacchetto viene abbandonato.
    pub fn receive(&mut self, place: usize, data: &[u8]) -> Result<(), Error<S::Error>> {
        let incoming = self.incoming.get_mut(place).and_then(Option::as_mut);
        let incoming = incoming.ok_or(Error::Refused(Refusal::Order))?;
        if !incoming.receive(&mut self.storage, data)? {
            self.cancel(place)?;
            return Err(Error::Refused(Refusal::Content));
        }
        Ok(())
    }

    /// Mette l'applicazione al suo posto, se l'utente ha accettato proprio questa chiave.
    ///
    /// Un rifiuto non abbandona il pacchetto: si può riprovare, per esempio dopo aver installato ciò che
    /// manca. Se la chiave è cambiata, da questo momento quella precedente non vale più.
    pub fn commit(&mut self, place: usize, accepted: PublicKey) -> Result<Author, Error<S::Error>> {
        let incoming = self.incoming.get(place).and_then(Option::as_ref);
        let incoming = incoming.ok_or(Error::Refused(Refusal::Order))?;
        if !incoming.is_complete() {
            return Err(Error::Refused(Refusal::Content));
        }
        let package = incoming.package();
        if package.key != accepted {
            return Err(Error::Refused(Refusal::Publisher));
        }
        self.check(package).map_err(Error::Refused)?;
        let author = self.author(package);
        let new = Installed {
            manifest: package.manifest.clone(),
            key: Some(package.key),
        };
        let name = new.manifest.name.clone();

        self.storage.rename(&folder(place), NEW)?;
        self.storage.sync()?;
        self.storage.write(SWAP, name.as_bytes())?;
        self.storage.sync()?;
        // Da qui un'interruzione completa l'installazione invece di annullarla.
        swap(&mut self.storage, &name)?;
        self.publishers.remember(&name, accepted);
        self.publishers.save(&mut self.storage)?;
        self.storage.remove(SWAP)?;
        self.storage.sync()?;
        self.storage.remove(OLD)?;

        self.incoming[place] = None;
        match self.position(&name) {
            Ok(index) => self.installed[index] = new,
            Err(index) => self.installed.insert(index, new),
        }
        Ok(author)
    }

    /// Abbandona il pacchetto in arrivo in quel posto, se c'è.
    pub fn cancel(&mut self, place: usize) -> Result<(), S::Error> {
        if let Some(incoming) = self.incoming.get_mut(place) {
            *incoming = None;
            // La cartella può esserci anche se l'inizio non è riuscito, per esempio con il disco pieno.
            self.storage.remove(&folder(place))?;
        }
        Ok(())
    }

    /// Rimuove un'applicazione. I dati degli utenti e la chiave di chi l'ha pubblicata restano: nessun
    /// altro potrà usarne l'identificativo per leggere quei dati.
    pub fn uninstall(&mut self, name: &str) -> Result<(), Error<S::Error>> {
        let index = self.position(name);
        let index = index.map_err(|_| Error::Refused(Refusal::NotFound))?;
        let needs = |other: &&Installed| {
            let mut requirements = other.manifest.requirements.iter();
            other.manifest.name != name && requirements.any(|required| required.name == name)
        };
        if let Some(other) = self.installed.iter().find(needs) {
            return Err(Error::Refused(Refusal::Needed(other.manifest.name.clone())));
        }
        self.storage.remove(OLD)?;
        self.storage.rename(name, OLD)?;
        self.storage.sync()?;
        self.storage.remove(OLD)?;
        self.installed.remove(index);
        Ok(())
    }

    /// Consegna a `fill` i caratteri di un pacchetto installato, un pezzo alla volta e in ordine, e ne restituisce la
    /// lunghezza. Se il file non è più quello firmato lo dice solo alla fine: ciò che `fill` ha ricevuto va eliminato.
    pub fn read_font(
        &mut self,
        name: &str,
        limit: u64,
        mut fill: impl FnMut(u64, &[u8]),
    ) -> Result<u64, Error<S::Error>> {
        let known = self.find(name);
        let is_font = known.is_some_and(|known| {
            known.manifest.kind == Kind::Fonts && known.key.is_some() && known.key == self.project
        });
        if !is_font {
            return Err(Error::Refused(Refusal::NotFound));
        }
        // La firma si ricontrolla: dall'avvio il disco può essersi guastato.
        let seal = self
            .storage
            .read(&join(name, SEAL), nova_package::MAX_HEAD)?;
        let package = seal.and_then(|seal| Package::parse(&seal).ok());
        let file = package
            .filter(|package| Some(package.key) == self.project && package.manifest.name == name)
            .and_then(|package| package.files.into_iter().find(|file| file.path == FONT));
        let file = file.ok_or(Error::Refused(Refusal::Content))?;
        if file.length > limit {
            return Err(Error::Refused(Refusal::Limit));
        }
        let mut fingerprint = Fingerprint::default();
        let mut length = 0;
        self.storage.read_parts(&join(name, FONT), &mut |part| {
            // Un file cresciuto non deve superare la memoria di chi lo riceve.
            if length + part.len() as u64 <= file.length {
                fingerprint.update(part);
                fill(length, part);
            }
            length += part.len() as u64;
        })?;
        if length != file.length || fingerprint.finish() != file.fingerprint {
            return Err(Error::Refused(Refusal::Content));
        }
        Ok(length)
    }

    fn position(&self, name: &str) -> Result<usize, usize> {
        self.installed
            .binary_search_by(|application| application.manifest.name.as_str().cmp(name))
    }

    fn find(&self, name: &str) -> Option<&Installed> {
        self.position(name).ok().map(|index| &self.installed[index])
    }

    /// Chi firma un pacchetto che ha superato [`Self::check`].
    fn author(&self, package: &Package) -> Author {
        match self.publishers.get(&package.manifest.name) {
            None => Author::New,
            Some(key) if key == package.key => Author::Known,
            Some(_) => Author::Successor,
        }
    }

    /// Regole che dipendono da ciò che è già installato.
    fn check(&self, package: &Package) -> Result<(), Refusal> {
        let new = &package.manifest;
        if !new.runs_on(self.processor) {
            return Err(Refusal::Processor(new.processor));
        }
        if new.system > self.system {
            return Err(Refusal::System(new.system));
        }
        // I caratteri li interpreta ogni applicazione, anche quelle del sistema, e un modello risponde a nome di NOVA OS:
        // non basta che l'utente accetti chi li pubblica.
        if !new.kind.is_program() && self.project != Some(package.key) {
            return Err(Refusal::Publisher);
        }
        match self.publishers.get(&new.name) {
            Some(key) if key != package.key && !is_successor(new, &package.key, &key) => {
                return Err(Refusal::Publisher);
            }
            None if self.publishers.is_full() => return Err(Refusal::Limit),
            _ => {}
        }
        if let Some(old) = self.find(&new.name)
            && old.manifest.version > new.version
        {
            return Err(Refusal::Older(old.manifest.version));
        }
        for required in &new.requirements {
            let is_available = self
                .find(&required.name)
                .is_some_and(|other| other.manifest.satisfies(new, required));
            if !is_available {
                return Err(Refusal::Missing(required.name.clone()));
            }
        }
        for other in &self.installed {
            let mut requirements = other.manifest.requirements.iter();
            let is_broken = other.manifest.name != new.name
                && requirements.any(|required| {
                    required.name == new.name && !new.satisfies(&other.manifest, required)
                });
            if is_broken {
                return Err(Refusal::Needed(other.manifest.name.clone()));
            }
        }
        Ok(())
    }
}

/// Sostituisce `name` con [`NEW`]. Si può ripetere dopo un'interruzione in qualsiasi punto.
fn swap<S: Storage>(storage: &mut S, name: &str) -> Result<(), S::Error> {
    if storage.exists(name)? {
        storage.remove(OLD)?;
        storage.rename(name, OLD)?;
    }
    storage.rename(NEW, name)?;
    storage.sync()
}

fn read<S: Storage>(storage: &mut S, name: &str) -> Result<Option<Installed>, S::Error> {
    if name.starts_with('.') {
        return Ok(None);
    }
    let text = storage.read(&join(name, FILE), nova_app_manifest::MAX_LENGTH)?;
    let manifest = text
        .and_then(|text| String::from_utf8(text).ok())
        .and_then(|text| Manifest::parse(&text).ok());
    let Some(manifest) = manifest.filter(|manifest| manifest.name == name) else {
        return Ok(None);
    };
    let seal = storage.read(&join(name, SEAL), nova_package::MAX_HEAD)?;
    let key = seal
        .and_then(|seal| Package::parse(&seal).ok())
        .filter(|package| package.manifest == manifest)
        .map(|package| package.key);
    Ok(Some(Installed { manifest, key }))
}

/// Cartella di un'applicazione in arrivo.
fn folder(place: usize) -> String {
    alloc::format!("{INCOMING}{place}")
}

fn join(folder: &str, path: &str) -> String {
    alloc::format!("{folder}/{path}")
}
