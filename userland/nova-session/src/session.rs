//! Parte che usa i servizi di NOVA OS.

use std::error::Error;
use std::fs::{self, File};
use std::io::Write;
use std::os::nova::take_service;
use std::path::Path;
use std::process::Child;
use std::thread;
use std::time::Duration;

use nova_app_manager::Channels;
use nova_audio_client::Audio;
use nova_clock_client::Clock;
use nova_device_access_client::Cards;
use nova_display_client::Door;
use nova_external_disks::ExternalDisks;
use nova_identity_client::{Identity, Reply, Request, Role};
use nova_net_client::{Access, Network};
use nova_package_client::Packages;
use nova_permissions_client::Permissions;
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::Secrets;
use nova_session_door::Door as Services;
use nova_supervision::session::MACHINE;
use nova_system_sounds_client::SystemSounds;
use nova_update_client::Updates;
use nova_update_search_control::Search;

/// Programma con cui l'utente usa il computer.
const DESKTOP: &str = "/programmi/scrivania";
/// Permette alle prove di interrompere il sistema mentre la sessione è attiva.
const DURATION: Duration = Duration::from_secs(1);
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(30));

fn service(name: &str) -> Option<Channel> {
    take_service(name).and_then(Handle::from_raw).map(Channel)
}

/// Copie automatiche, in secondo piano, e il canale con cui le Impostazioni le comandano. Senza di loro la sessione
/// continua.
fn start_backups(
    disks: &ExternalDisks,
    secrets: &Secrets,
    sounds: Option<&SystemSounds>,
) -> Option<(Child, Option<Channel>)> {
    let (near, far) = Channel::pair().map(|[near, far]| (near, far)).ok().unzip();
    let command = nova_backup_agent::disks::command(disks, secrets, sounds, far);
    let started = command.and_then(|mut command| Ok(command.spawn()?));
    match started {
        Ok(child) => Some((child, near)),
        Err(error) => {
            println!("Copie automatiche non avviate: {error}");
            None
        }
    }
}

/// Ricerca delle nuove versioni del sistema, in secondo piano. Non raggiunge la rete locale e nessuno la raggiunge.
fn start_search(network: &Network, updates: &Updates) -> Option<(Child, Search)> {
    let access = Access {
        can_listen: false,
        has_local: false,
    };
    let (network, updates) = (network.share(access).ok()?, updates.share(TIMEOUT).ok()?);
    nova_update_search::command::start(network, updates)
        .inspect_err(|error| println!("Ricerca di nuove versioni non avviata: {error}"))
        .ok()
}

/// Restituisce il codice con cui finire.
fn run_desktop(identity: Channel) -> Result<i32, Box<dyn Error>> {
    let permissions = service(nova_permissions_client::SERVICE);
    let secrets = service(nova_secrets_client::SERVICE);
    let secrets = Secrets(secrets.ok_or("servizio dei segreti assente")?);
    let disks = service(nova_external_disks::SERVICE).map(ExternalDisks);
    let sounds = service(nova_system_sounds_client::SERVICE).map(SystemSounds);
    let backups = disks
        .as_ref()
        .and_then(|disks| start_backups(disks, &secrets, sounds.as_ref()));
    let (backups, control) = backups.unzip();
    let packages = service(nova_package_client::SERVICE).map(Packages);
    let network = service(nova_net_client::SERVICE).map(Network);
    let updates = service(nova_update_client::SERVICE).map(Updates);
    let search = network
        .as_ref()
        .zip(updates.as_ref())
        .and_then(|(network, updates)| start_search(network, updates));
    let (searcher, search) = search.unzip();
    let channels = Channels {
        permissions: Permissions(permissions.ok_or("servizio dei permessi assente")?),
        secrets,
        network,
        audio: service(nova_audio_client::SERVICE).map(Audio),
        sounds,
        updates,
        search,
        packages: packages
            .as_ref()
            .and_then(|packages| packages.share(TIMEOUT).ok()),
        clock: service(nova_clock_client::SERVICE).map(Clock),
        cards: service(nova_device_access_client::SERVICE).map(Cards),
        display: service(nova_display_client::SERVICE).map(Door),
        repairs: disks.as_ref().and_then(|disks| disks.share_repair().ok()),
        door: service(nova_session_door::SERVICE).map(Services),
        machine: take_service(MACHINE).and_then(Handle::from_raw),
    };
    let mut services = vec![("identita", identity)];
    services.extend(packages.map(|packages| (nova_package_client::SERVICE, packages.0)));
    for name in [
        nova_preferences_client::SERVICE,
        nova_vpn_client::SERVICE,
        nova_wifi_client::SERVICE,
    ] {
        services.extend(service(name).map(|channel| (name, channel)));
    }
    // Le applicazioni non ricevono il diritto di riparare un disco, che passa sopra ai suoi file.
    let shared = disks.as_ref().and_then(|disks| disks.share().ok());
    services.extend(shared.map(|disks| (nova_external_disks::SERVICE, disks.0)));
    services.extend(
        control
            .flatten()
            .map(|channel| (nova_backup_control::SERVICE, channel)),
    );
    let status = nova_app_manager::run(Path::new(DESKTOP), channels, services);
    // Una copia interrotta non compare tra le altre, e la prossima ne riusa le parti. Una versione scaricata a metà non si
    // prova.
    for mut child in backups.into_iter().chain(searcher) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = status?;
    println!("Scrivania terminata: {status}");
    // Senza un codice la scrivania si è interrotta troppe volte.
    Ok(status.code().unwrap_or(1))
}

pub(crate) fn run() -> Result<i32, Box<dyn Error>> {
    let identity = service("identita").ok_or("servizio di identità assente")?;
    if fs::exists(DESKTOP)? {
        return run_desktop(identity);
    }
    let identity = Identity(identity);
    let user = match identity.ask(&Request::WhoAmI, TIMEOUT) {
        Ok((Reply::User(user), _)) => user,
        other => return Err(format!("utente sconosciuto: {other:?}").into()),
    };
    println!("Sessione avviata per {}", user.name);
    if user.role == Role::Guest {
        // Fallisce se la cartella contiene ancora ciò che ha lasciato un ospite precedente.
        let mut file = File::create_new("/dati/appunti.txt")?;
        writeln!(file, "Appunti temporanei")?;
        file.sync_all()?;
    }
    thread::sleep(DURATION);
    println!("Sessione terminata");
    Ok(0)
}
