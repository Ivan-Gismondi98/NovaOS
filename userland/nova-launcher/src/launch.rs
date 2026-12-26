//! Avvio su NOVA OS.

use std::fs;
use std::io;
use std::mem;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::Command;

use nova_net_client::{Access, Network};
use nova_permissions::{Resource, Resources};
use nova_rt::ipc::Channel;
use nova_secrets_client::Secrets;

use crate::application::{Application, PROGRAM};

/// Thread di un'applicazione e dei programmi che avvia: la metà di quelli della sessione.
const MAX_THREADS: NonZero<u32> = NonZero::new(64).unwrap();

/// Prepara l'avvio. `home` è la cartella personale dell'utente e `allowed` ciò che il servizio dei
/// permessi ha concesso.
///
/// `secrets` è il canale verso i segreti di questa sola applicazione, che non richiede un permesso: vi
/// trova soltanto ciò che vi ha messo lei. L'applicazione lo riceve come servizio `segreti`.
///
/// `network` è il canale verso la rete di chi avvia. L'applicazione ne riceve uno proprio, come servizio
/// `rete`, solo se il permesso è concesso e la rete è disponibile. Può accettare connessioni solo con il
/// permesso `connessioni-in-ingresso`, e raggiungere i dispositivi della rete locale solo con `rete-locale`.
///
/// L'applicazione vede `/dati`, una cartella soltanto sua, e `/documenti` se concessi. Non riceve altre
/// cartelle, né altri canali di chi la avvia, né le sue variabili.
pub fn command(
    application: &Application,
    home: &Path,
    allowed: Resources,
    secrets: Option<Secrets>,
    network: Option<&Network>,
) -> io::Result<Command> {
    let private = home
        .join("applicazioni")
        .join(application.profile.name())
        .join(&application.name);
    fs::create_dir_all(&private)?;
    let mut command = Command::new(application.directory.join(PROGRAM));
    command
        .env_clear()
        .max_threads(MAX_THREADS)
        .folder("/dati", private, true);
    let can_change = allowed.contains(Resource::DocumentChanges);
    if can_change || allowed.contains(Resource::Documents) {
        let documents = home.join("documenti");
        fs::create_dir_all(&documents)?;
        command.folder("/documenti", documents, can_change);
    }
    if let Some(secrets) = secrets {
        give(&mut command, nova_secrets_client::SERVICE, secrets.0);
    }
    let access = Access {
        can_listen: allowed.contains(Resource::Listening),
        has_local: allowed.contains(Resource::LocalNetwork),
    };
    if allowed.contains(Resource::Network)
        && let Some(Ok(network)) = network.map(|network| network.share(access))
    {
        give(&mut command, nova_net_client::SERVICE, network.0);
    }
    Ok(command)
}

fn give(command: &mut Command, name: &str, channel: Channel) {
    command.service(name, channel.0.raw());
    // Ora appartiene al comando.
    mem::forget(channel);
}
