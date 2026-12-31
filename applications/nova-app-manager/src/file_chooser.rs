//! La finestra di sistema con cui l'utente sceglie un file per un'applicazione.
//!
//! È un programma a parte: riceve i documenti, in sola lettura se non deve salvare, i dischi esterni e un canale verso l'applicazione, che
//! invece non riceve cartelle. Da qui non passano né la richiesta né il file.

use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

use nova_display_client::{Error, Program};
use nova_file_choice::{MAX_FILE, SERVICE};
use nova_rt::ipc::Channel;

use crate::display::Entrance;
use crate::fonts::Fonts;
use crate::manager::DOCUMENTS;
use crate::relay::Relay;

const PROGRAM: &str = "/programmi/scelta-file";
/// Numero del programma per i servizi che si inoltrano: nessuna applicazione lo ha.
pub(crate) const CHOOSER: u32 = u32::MAX - 1;

/// Finestra di sistema aperta, per un file o per una password: una sola alla volta, perché l'utente sappia sempre a chi
/// consegna ciò che sceglie.
pub(crate) struct SystemChooser {
    pub(crate) child: Child,
    /// Assente quando la finestra non ha più bisogno del servizio grafico.
    pub(crate) entrance: Option<Entrance>,
}

impl SystemChooser {
    /// Apre la finestra per l'applicazione `owner`, che con `has_documents` può già usare i documenti, e restituisce il canale da consegnarle. L'applicazione può finire
    /// prima: il canale si chiude, e la finestra termina da sola.
    pub(crate) fn open(
        owner: &str,
        has_documents: bool,
        is_saving: bool,
        relays: &mut [Relay],
        fonts: &Fonts,
    ) -> Result<(Self, Channel), Error> {
        let [near, far] = Channel::pair()?;
        let program = Program::new("Scelta dei file");
        let (entrance, display) = Entrance::new(program).ok_or(Error::Memory)?;
        let child = spawn(
            owner,
            has_documents,
            is_saving,
            relays,
            fonts,
            [(nova_display_client::SERVICE, display), (SERVICE, far)],
        );
        let child = child.map_err(|error| {
            eprintln!("Finestra per scegliere un file non avviata: {error}");
            for relay in relays {
                relay.close(CHOOSER);
            }
            Error::Unavailable
        })?;
        let chooser = Self {
            child,
            entrance: Some(entrance),
        };
        Ok((chooser, near))
    }
}

fn spawn(
    owner: &str,
    has_documents: bool,
    is_saving: bool,
    relays: &mut [Relay],
    fonts: &Fonts,
    services: [(&'static str, Channel); 2],
) -> io::Result<Child> {
    fs::create_dir_all(DOCUMENTS)?;
    let mut command = Command::new(PROGRAM);
    command
        .arg(owner)
        .args(has_documents.then_some(nova_file_choice::DOCUMENTS))
        // Un file alla volta, in due copie: quella letta e quella consegnata.
        .share_memory(nova_launcher::DISPLAY_MEMORY + 2 * u64::from(MAX_FILE))
        .folder("/documenti", Path::new(DOCUMENTS), is_saving);
    let mut relays = relays.iter_mut();
    let disks = relays.find(|relay| relay.name() == nova_external_disks::SERVICE);
    // Senza dischi esterni i documenti si usano comunque.
    let disks = disks.and_then(|relay| relay.open(CHOOSER).ok()?);
    for (name, channel) in services.into_iter().chain(disks) {
        // Ora appartiene al comando.
        command.service(name, ManuallyDrop::new(channel).0.raw());
    }
    fonts.give(&mut command);
    command.spawn()
}
