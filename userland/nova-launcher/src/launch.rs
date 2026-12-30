//! Avvio su NOVA OS.

use std::fs;
use std::io;
use std::mem;
use std::num::NonZero;
use std::os::nova::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use nova_audio_client::{Access as AudioAccess, Audio};
use nova_display_client::{Program, ProgramRights, Title};
use nova_net_client::{Access, Network};
use nova_permissions::{Resource, Resources};
use nova_rt::ipc::Channel;
use nova_secrets_client::Secrets;
use nova_system_sounds_client::SystemSounds;

use nova_app_manifest::{PROGRAM, Platform};

use crate::application::Application;

/// Thread di un'applicazione e dei programmi che avvia.
const MAX_THREADS: NonZero<u32> = NonZero::new(64).unwrap();
/// Con il motore delle pagine, che da solo ne ha 96: il resto è per la finestra.
const MANY_THREADS: NonZero<u32> = NonZero::new(112).unwrap();
/// Per i grandi programmi per Linux, che li dividono tra molti processi: la metà di quelli della sessione.
const SHARED_THREADS: NonZero<u32> = NonZero::new(384).unwrap();
/// Memoria in più per il motore: la sua, `nova_engine_client::MEMORY`, e le immagini della pagina che scambia con il
/// browser. È un limite. Con meno finirebbe prima quella del browser, che si chiuderebbe insieme al motore.
const ENGINE_MEMORY: u64 = (2560 + 128) << 20;
/// Attesa del servizio dei suoni, senza il quale l'applicazione parte comunque.
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

/// Cartella con il programma che esegue quelli per Linux, e il suo percorso.
const COMPATIBILITY: &str = "/programmi/compatibilita";
const TRANSLATOR: &str = "/programmi/compatibilita/linux";
/// Dove un programma per Linux tiene ciò che è suo, se la sua cartella iniziale è quella dei documenti.
const PRIVATE_FOLDERS: [(&str, &str); 4] = [
    ("XDG_CONFIG_HOME", "/dati/.config"),
    ("XDG_DATA_HOME", "/dati/.local/share"),
    ("XDG_STATE_HOME", "/dati/.local/state"),
    ("XDG_CACHE_HOME", "/dati/.cache"),
];
/// RustyTerminal, per le applicazioni che si usano da un terminale.
const TERMINAL: &str = "/programmi/compatibilita/terminale";
/// Comandi della shell, nella cartella dell'applicazione, e dove la shell li vede: avvia solo ciò che si trova lì.
const COMMANDS: &str = "comandi";
const SHELL_COMMANDS: &str = "/programmi";
/// Memoria di un'applicazione per Linux, che di solito carica anche le proprie librerie. È un limite, da dividere tra i
/// suoi processi.
const LINUX_MEMORY: u64 = 128 << 20;

/// Memoria di un programma con finestre: due immagini di un intero schermo 4K occupano 64 MiB, leggerlo altri
/// 32. È un limite: la memoria si occupa solo quando serve, così restano aperte molte applicazioni.
pub const DISPLAY_MEMORY: u64 = 128 << 20;

/// Può eseguire le applicazioni per Linux.
#[must_use]
pub fn supports_linux() -> bool {
    Path::new(TRANSLATOR).exists()
}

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
/// `audio` è il canale che chi avvia le ha riservato con [`audio_access`], e il cui numero permette di
/// regolarne il volume e di toglierle il microfono mentre è in uso. L'applicazione lo riceve come servizio
/// `audio`.
///
/// `sounds` è il canale verso i suoni di sistema di chi avvia. L'applicazione ne riceve uno proprio, come
/// servizio `suoni`, solo se può inviare notifiche: può chiedere soltanto i suoni generici, non quelli che
/// indicano un evento del sistema.
/// `display` è l'ingresso al servizio grafico, che l'applicazione riceve come servizio `display`. Dall'altra
/// parte chi avvia risponde con `nova_display_client::answer_door`, e i diritti di [`display_access`].
///
/// L'applicazione vede `/dati`, una cartella soltanto sua, e `/documenti` se concessi. In sola lettura vede i
/// propri file in `/applicazione` e quelli delle applicazioni che richiede in `/richieste/<nome>`. Non
/// riceve altre cartelle, né altri canali di chi la avvia, né le sue variabili.
///
/// Un'applicazione per Linux è eseguita dal traduttore delle sue chiamate, che si trova nel suo stesso
/// processo. In più vede le cartelle di [`Application::roots`] e `/tmp`, e parte dalla cartella `/dati`. Tra i
/// servizi riceve soltanto la rete: non saprebbe usare gli altri. Se si usa da un terminale parte RustyTerminal, con
/// ciò che spetta all'applicazione e una finestra: la avvia lui, e tiene per sé lo schermo.
///
/// La shell di NOVA OS si apre allo stesso modo. Riceve i documenti concessi, in cui comincia, la sua cartella `/dati` e i
/// comandi in `/programmi`, in sola lettura. Nessun servizio: né rete, né audio, né segreti.
///
/// Un'applicazione con il motore delle pagine riceve anche quel traduttore, per avviarlo: il motore vede solo ciò che lei
/// gli dà, e consuma i suoi thread e la sua memoria.
pub fn command(
    application: &Application,
    home: &Path,
    allowed: Resources,
    secrets: Option<Secrets>,
    network: Option<&Network>,
    audio: Option<Audio>,
    sounds: Option<&SystemSounds>,
    display: Option<Channel>,
) -> io::Result<Command> {
    let private = home
        .join("applicazioni")
        .join(application.profile.name())
        .join(&application.name);
    fs::create_dir_all(&private)?;
    let is_linux = application.manifest.platform == Platform::Linux;
    let is_shell = !is_linux && application.manifest.uses_terminal;
    let mut command = if is_linux {
        let mut command = linux_command(application, &private)?;
        if application.manifest.opens_windows && allowed.contains(Resource::DocumentChanges) {
            // Chi salva un file parte da qui: in `/dati` l'utente non lo ritroverebbe. Ciò che il programma scrive per sé
            // resta dov'era.
            command.env("HOME", "/documenti");
            for (name, folder) in PRIVATE_FOLDERS {
                command.env(name, folder);
            }
        }
        command
    } else if is_shell {
        let has_documents = [Resource::Documents, Resource::DocumentChanges];
        shell_command(
            application,
            has_documents.iter().any(|one| allowed.contains(*one)),
        )?
    } else {
        let mut command = Command::new(application.directory.join(PROGRAM));
        command.env_clear();
        command
    };
    let uses_engine = application.manifest.uses_engine;
    if uses_engine {
        command
            .many_threads(MANY_THREADS)
            .folder(COMPATIBILITY, COMPATIBILITY, false);
    } else if application.manifest.memory.is_some() {
        command.many_threads(SHARED_THREADS);
    } else {
        command.max_threads(MAX_THREADS);
    }
    command
        .folder("/dati", private, true)
        .folder("/applicazione", &application.directory, false);
    for (requirement, directory) in application
        .manifest
        .requirements
        .iter()
        .zip(&application.requirements)
    {
        command.folder(
            Path::new("/richieste").join(&requirement.name),
            directory,
            false,
        );
    }
    let can_change = allowed.contains(Resource::DocumentChanges);
    if can_change || allowed.contains(Resource::Documents) {
        let documents = home.join("documenti");
        fs::create_dir_all(&documents)?;
        command.folder("/documenti", documents, can_change);
    }
    if let Some(secrets) = secrets.filter(|_| !is_linux && !is_shell) {
        give(&mut command, nova_secrets_client::SERVICE, secrets.0);
    }
    if let Some(audio) = audio.filter(|_| !is_shell) {
        give(&mut command, nova_audio_client::SERVICE, audio.0);
    }
    if allowed.contains(Resource::Notifications)
        && !is_linux
        && !is_shell
        && let Some(Ok(sounds)) = sounds.map(|sounds| sounds.share_application(TIMEOUT))
    {
        give(&mut command, nova_system_sounds_client::SERVICE, sounds.0);
    }
    if let Some(display) = display.filter(|_| application.manifest.has_window()) {
        command.share_memory(DISPLAY_MEMORY + own_memory(application));
        give(&mut command, nova_display_client::SERVICE, display);
    }
    let access = Access {
        can_listen: allowed.contains(Resource::Listening),
        has_local: allowed.contains(Resource::LocalNetwork),
    };
    if allowed.contains(Resource::Network)
        && !is_shell
        && let Some(Ok(network)) = network.map(|network| {
            let application = nova_net_client::Application {
                profile: application.profile as u8,
                name: &application.name,
            };
            network.share_application(access, application)
        })
    {
        give(&mut command, nova_net_client::SERVICE, network.0);
    }
    Ok(command)
}

/// Byte per un'applicazione, oltre a quelli della sua finestra. Il manifesto li indica solo per i programmi per Linux.
fn own_memory(application: &Application) -> u64 {
    let manifest = &application.manifest;
    let other = if manifest.platform == Platform::Linux || manifest.uses_terminal {
        LINUX_MEMORY
    } else if manifest.uses_engine {
        ENGINE_MEMORY
    } else {
        0
    };
    manifest
        .memory
        .map_or(other, |memory| u64::from(memory) << 20)
}

/// RustyTerminal con la shell del sistema. Un'applicazione installata non può ancora chiederlo: per funzionare in un
/// terminale un programma di NOVA OS deve conoscerne il servizio, che non è tra quelli offerti a chi le scrive.
fn shell_command(application: &Application, has_documents: bool) -> io::Result<Command> {
    if !application.is_system {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let program = Path::new("/applicazione").join(PROGRAM);
    let home = if has_documents { "/documenti" } else { "/dati" };
    let mut command = Command::new(TERMINAL);
    command
        .args([
            &application.manifest.title,
            &own_memory(application).to_string(),
        ])
        .arg(program)
        .env_clear()
        .env("HOME", home)
        .env("PATH", SHELL_COMMANDS)
        .env("LANG", "C.UTF-8")
        // La shell comincia da `HOME`: chi la avvia vede i documenti in un altro percorso.
        .folder(SHELL_COMMANDS, application.directory.join(COMMANDS), false);
    Ok(command)
}

fn linux_command(application: &Application, private: &Path) -> io::Result<Command> {
    let temporary = private.join("tmp");
    fs::create_dir_all(&temporary)?;
    let program = Path::new("/applicazione").join(PROGRAM);
    let mut command = if application.manifest.uses_terminal {
        let mut command = Command::new(TERMINAL);
        command
            .args([
                &application.manifest.title,
                &own_memory(application).to_string(),
            ])
            .arg(TRANSLATOR);
        command
    } else {
        let mut command = Command::new(TRANSLATOR);
        command.can_place();
        command
    };
    command
        .args([&program, &program])
        .env_clear()
        .env("HOME", "/dati")
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .current_dir("/dati")
        .share_memory(LINUX_MEMORY)
        // Lo stesso percorso che ha qui: il traduttore si riavvia per ogni programma avviato da questo.
        .folder(COMPATIBILITY, COMPATIBILITY, false)
        .folder("/tmp", temporary, true);
    for (name, directory) in &application.roots {
        command.folder(Path::new("/").join(name), directory, false);
    }
    Ok(command)
}

/// Ciò che un'applicazione può fare con l'audio. Può sempre riprodurre: chi non vuole sentirla ne abbassa
/// il volume.
#[must_use]
pub fn audio_access(allowed: Resources) -> AudioAccess {
    AudioAccess {
        can_play: true,
        can_record: allowed.contains(Resource::Microphone),
        can_control: false,
    }
}

/// Ciò che un'applicazione può fare sullo schermo. Può sempre mostrare finestre, con il nome del proprio
/// manifesto.
#[must_use]
pub fn display_access(application: &Application, allowed: Resources) -> Program {
    Program {
        rights: ProgramRights {
            can_capture: allowed.contains(Resource::Screen),
            // Nel terminale incolla solo l'utente: l'applicazione non può chiedere gli appunti.
            can_paste: allowed.contains(Resource::Clipboard) || application.manifest.uses_terminal,
            is_desktop: false,
            can_notify: allowed.contains(Resource::Notifications),
            is_guard: false,
            is_terminal: application.manifest.uses_terminal,
        },
        application: Title::new(&application.name),
        ..Program::new(&application.manifest.title)
    }
}

fn give(command: &mut Command, name: &str, channel: Channel) {
    command.service(name, channel.0.raw());
    // Ora appartiene al comando.
    mem::forget(channel);
}
