//! Usa la scrivania come una persona, con mouse, tastiera e tocco, e controlla ciò che mostra.
//!
//! Le azioni e le immagini attese vengono dalla stessa scrivania eseguita su Linux: le scrive
//! `graphics/nova-desktop-test`, `examples/scrivania/`. I messaggi sono di `src/program.rs`. Vanno cambiati insieme.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nova_audit_log::date::Date;

use crate::check::{POLL_INTERVAL, wait_for};
use crate::interaction::User;
use crate::scenario::Interface;
use crate::screen::{Place, save};
use crate::windows::SCREEN;
use crate::{
    Error, components, crafts, engine, host_text, hotplug, installation, linux, network, usb,
    volume, writings,
};

/// L'ora parte dall'accensione, così la barra è prevedibile.
const CLOCK: &str = "base=2026-12-26T09:30:00,clock=vm";

/// Come QEMU deve regolare l'orologio della macchina.
pub(crate) fn clock(script: Option<Script>) -> String {
    if script != Some(Script::BrowserReal) {
        return CLOCK.into();
    }
    // I certificati dei siti veri valgono pochi mesi: serve la data di oggi. La stessa è in `graphics/nova-desktop-test`,
    // `examples/scrivania/session.rs`.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok();
    let today = Date(now).to_string();
    let day = today.split('T').next().unwrap_or_default();
    format!("base={day}T09:30:00,clock=vm")
}

/// Più del suono più lungo tra quelli di accesso e quelli ascoltati.
const SOUND: Duration = Duration::from_secs(3);

type Pixels = Vec<[u8; 4]>;

/// Parte della barra che cambia ogni minuto.
struct Clock {
    left: usize,
    width: usize,
    /// Una per minuto.
    images: Vec<Pixels>,
}

/// Scenario con lo stesso programma di prova e azioni diverse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    /// Barra, dock e menu di tre utenti, e una scrivania che si interrompe.
    Desktop,
    /// Launcher, riavvio e spegnimento.
    Launcher,
    /// Ricerca di applicazioni, impostazioni e comandi sopra a ogni finestra.
    Finder,
    /// Documenti cercati per nome.
    Documents,
    /// Impostazioni vere, con preferenze e permessi salvati.
    Settings,
    /// Pagina della rete, con una scheda e un router finto.
    Network,
    /// VPN aggiunta da un file, usata ed eliminata.
    Vpn,
    /// Reti Wi-Fi scelte dalle Impostazioni e dai Controlli rapidi, con un router vero.
    Wifi,
    /// Una nuova versione del sistema installata da un file, e provata dopo il riavvio.
    Updates,
    /// Una nuova versione cercata in rete, annunciata sulla scrivania e scaricata.
    Search,
    /// Applicazioni installate da un file, aggiornate e rimosse.
    Packages,
    /// Intelligenza artificiale locale, con un modello minuscolo.
    Intelligence,
    /// Comandi e domande in NOVA Assistant.
    Assistant,
    /// Una cartella riordinata dopo aver confermato l'elenco.
    Tidy,
    /// Schede collegate a computer acceso, da autorizzare.
    Cards,
    /// File veri, con una chiavetta.
    Files,
    /// Processore e memoria di ogni applicazione, e una da fermare.
    Monitor,
    /// Un'applicazione lavora senza sosta.
    Advice,
    /// Immagini dello schermo, salvate o scartate.
    Shot,
    /// Applicazioni aperte finché la memoria sta per finire.
    FullMemory,
    /// NOVA Browser con il motore vero e le pagine che contiene.
    Browser,
    /// NOVA Browser con il motore vero e siti simulati.
    BrowserSites,
    /// Una password di RustyVault in una pagina.
    BrowserPasswords,
    /// NOVA Browser con il motore vero e siti di altri, su Internet.
    BrowserReal,
    /// NOVA Browser con un video e il suo suono.
    BrowserVideo,
    /// NOVA Browser con un motore che si comporta male.
    BrowserFaults,
    /// NOVA Browser con lo stesso motore, che apre alcune pagine da ricordare.
    BrowserHistory,
    /// NOVA Browser con lo stesso motore, che si collega a siti con il nome nascosto e no.
    BrowserHidden,
    /// NOVA Browser su un computer senza memoria per il motore.
    BrowserMemory,
    /// Un programma per Linux con una finestra propria.
    LinuxWindows,
    /// Un testo e un documento trascinati tra quel programma e RustyFiles.
    Exchange,
    /// Un'applicazione di ArtCraft, un programma vero per Linux che disegna con Vulkan.
    /// Indica quale in [`crate::crafts::CRAFTS`].
    Craft(usize),
    /// Git e un'estensione nuova in VSCodium.
    CodeWork,
    /// Claude Code, nella versione ufficiale: la prima schermata, senza rete.
    ClaudeCode,
    /// La shell di NOVA OS in RustyTerminal.
    Shell,
    /// Nomi e documenti cinesi, giapponesi e coreani nel Launcher e nella shell, con i caratteri installati a parte.
    Writings,
    /// Come [`Self::Shell`], con gli appunti in comune con un altro computer simulato.
    SharedClipboard,
    /// La shell di NOVA OS, con testi incollati dalla cronologia degli appunti.
    ClipboardHistory,
    /// Una shell per Linux in RustyTerminal.
    Terminal,
    /// Come la precedente, con git e Python, più memoria e la rete solo se concessa.
    Tools,
    /// Permessi chiesti al primo avvio di un'applicazione.
    Permissions,
    /// Notifiche di un'applicazione e del sistema, e le scelte dell'utente.
    Notifications,
    /// Controlli rapidi, con una scheda di rete e una audio.
    Controls,
    /// Fuso orario scelto da ogni utente.
    Zone,
    /// Data e ora da un server.
    NetworkTime,
    /// Nomi tradotti da un server cifrato.
    Names,
    /// Tutto più grande, a scelta di ogni utente.
    Zoom,
    Previews,
    /// Una finestra a schermo intero, con barra e dock richiamati dal bordo.
    FullScreen,
    /// Le tre parti del dock e il Cestino.
    Dock,
    /// Scorciatoie scelte da ogni utente.
    Shortcuts,
    /// Gesti scelti dall'utente.
    Gestures,
    /// Modifica del dock.
    Layout,
    /// Pagina dei suoni, con una scheda audio.
    Sounds,
    /// Disco delle copie di sicurezza, chiave di recupero e ripristino.
    Copies,
    FileChoice,
    /// Suoni di finestre, menu, notifiche e Cestino.
    Heard,
    /// Senza suoni di avvio e spegnimento, o in silenzio.
    Quiet,
    /// Desktop virtuali.
    VirtualDesktops,
    /// Vera schermata di accesso, blocco dello schermo e guasti a schermo bloccato.
    Login,
    /// Tastiera e lettore dello schermo, con testo doppio e contrasto aumentato. La voce scrive nel registro.
    Reader,
    /// La voce del sistema, ascoltata da una scheda audio.
    Voice,
    /// Come sopra, con la voce naturale.
    NaturalVoice,
    /// Come [`Self::Voice`], con una voce naturale troppo lenta.
    SlowVoice,
    /// Lo schermo si blocca da solo se nessuno usa il computer.
    Idle,
    /// Il computer si sospende due volte, e al risveglio funziona tutto. Il sistema è su un disco di questo tipo.
    Suspension(Interface),
    /// Controllo e riparazione di un disco esterno, anche con il lettore dello schermo.
    Repairs,
    /// Protezioni e registro delle operazioni.
    Security,
    /// RustySecurity con Secure Boot attivo.
    Protected,
    /// Immagini in una finestra, aperte da RustyFiles e dal launcher.
    Photos,
    /// Applicazioni e aggiornamenti da un archivio.
    Store,
    /// Password in un archivio cifrato.
    Vault,
    /// Lo stesso archivio, ripreso da una copia.
    VaultCopy,
    /// Installazione dal supporto.
    Setup,
    /// Come sopra, con la sola tastiera e la voce del lettore dello schermo.
    SpokenSetup,
    /// Come [`Self::Setup`], in un computer senza firmware UEFI.
    OldSetup,
    /// Come [`Self::Setup`], con i documenti cifrati, e poi il primo avvio dal disco.
    EncryptedSetup,
    Repair,
    /// Come [`Self::Repair`], con i documenti cifrati.
    EncryptedRepair,
    /// Il sistema vero, usato da una persona con `cargo nova desktop`. Non è una prova.
    Real,
}

impl Script {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Desktop => "scrivania",
            Self::Launcher => "launcher",
            Self::Finder => "ricerca",
            Self::Documents => "ricerca-documenti",
            Self::Settings => "impostazioni",
            Self::Network => "impostazioni-rete",
            Self::Vpn => "impostazioni-vpn",
            Self::Wifi => "impostazioni-wifi",
            Self::Updates => "impostazioni-aggiornamenti",
            Self::Search => "impostazioni-ricerca",
            Self::Packages => "impostazioni-applicazioni",
            Self::Intelligence => "intelligenza",
            Self::Assistant => "assistente",
            Self::Tidy => "riordino",
            Self::Cards => "impostazioni-schede",
            Self::Files => "rustyfiles",
            Self::Monitor => "monitor",
            Self::Advice => "consigli",
            Self::Shot => "schermata",
            Self::FullMemory => "memoria-piena",
            Self::Browser => "browser",
            Self::BrowserSites => "browser-siti",
            Self::BrowserPasswords => "browser-password",
            Self::BrowserReal => "browser-veri",
            Self::BrowserVideo => "browser-video",
            Self::BrowserFaults => "browser-guasti",
            Self::BrowserHistory => "browser-cronologia",
            Self::BrowserHidden => "browser-nome-nascosto",
            Self::BrowserMemory => "browser-memoria",
            Self::LinuxWindows => "linux-finestre",
            Self::Exchange => "trascinamento",
            Self::Craft(index) => crafts::CRAFTS[index].name,
            Self::CodeWork => "codium-git",
            Self::ClaudeCode => "claude-code",
            Self::Shell => "shell-dal-vivo",
            Self::Writings => "scritture-scrivania",
            Self::SharedClipboard => "appunti-condivisi",
            Self::ClipboardHistory => "cronologia-appunti",
            Self::Terminal => "terminale",
            Self::Tools => "terminale-strumenti",
            Self::Permissions => "primo-avvio",
            Self::Shortcuts => "scorciatoie",
            Self::Zone => "fuso-orario",
            Self::NetworkTime => "ora-di-rete",
            Self::Names => "nomi-cifrati",
            Self::Zoom => "ingrandimento",
            Self::Previews => "anteprime",
            Self::FullScreen => "schermo-intero",
            Self::Dock => "dock",
            Self::Notifications => "notifiche",
            Self::Controls => "controlli",
            Self::Gestures => "gesti",
            Self::Layout => "disposizione",
            Self::Sounds => "impostazioni-suoni",
            Self::Copies => "impostazioni-copie",
            Self::FileChoice => "scelta-file",
            Self::Heard => "suoni-scrivania",
            Self::Quiet => "suoni-spenti",
            Self::VirtualDesktops => "desktop",
            Self::Login => "accesso",
            Self::Reader => "lettore",
            Self::Voice => "voce",
            Self::NaturalVoice => "voce-naturale",
            Self::SlowVoice => "voce-riserva",
            Self::Idle => "inattivita",
            Self::Suspension(_) => "sospensione-scrivania",
            Self::Repairs => "rustydisks",
            Self::Security => "rustysecurity",
            Self::Protected => "rustysecurity-protetto",
            Self::Photos => "rustyphotos",
            Self::Store => "rustystore",
            Self::Vault => "rustyvault",
            Self::VaultCopy => "rustyvault-copia",
            Self::Setup => "installazione-guidata",
            Self::SpokenSetup => "installazione-voce",
            Self::OldSetup => "installazione-bios",
            Self::EncryptedSetup => "installazione-cifrata",
            Self::Repair => "riparazione-guidata",
            Self::EncryptedRepair => "riparazione-cifrata",
            Self::Real => "desktop-vero",
        }
    }
}

fn expected(directory: &Path) -> PathBuf {
    directory.join("scrivania")
}

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path, script: Script) -> Result<(), Error> {
    let path = expected(directory);
    let path = path.to_str().ok_or("percorso temporaneo non valido")?;
    let arguments = ["run", "--", path, script.name()];
    match script {
        Script::Browser
        | Script::BrowserSites
        | Script::BrowserPasswords
        | Script::BrowserReal
        | Script::BrowserVideo => {
            let (motor, fonts) = engine::reference(&directory.join("caratteri.xml"))?;
            volume::reference_browser(&arguments, &motor, Some(&fonts))
        }
        Script::BrowserFaults | Script::BrowserHistory | Script::BrowserHidden => {
            volume::reference_browser(&arguments, &linux::fake_engine()?, None)
        }
        Script::Writings => volume::reference_fonts(&arguments, &writings::fonts()?),
        _ => volume::reference_desktop(&arguments),
    }
}

pub(crate) fn check_desktop(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Desktop, directory, log, end)
}

pub(crate) fn check_launcher(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Launcher, directory, log, end)
}

pub(crate) fn check_finder(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Finder, directory, log, end)
}

pub(crate) fn check_documents(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Documents, directory, log, end)
}

pub(crate) fn check_settings(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Settings, directory, log, end)
}

pub(crate) fn check_network(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Network, directory, log, end)
}

pub(crate) fn check_vpn(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Vpn, directory, log, end)
}

pub(crate) fn check_wifi(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Wifi, directory, log, end)
}

pub(crate) fn check_updates(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Updates, directory, log, end)
}

pub(crate) fn check_search(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Search, directory, log, end)
}

pub(crate) fn check_packages(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Packages, directory, log, end)
}

pub(crate) fn check_intelligence(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Intelligence, directory, log, end)
}

pub(crate) fn check_assistant(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Assistant, directory, log, end)
}

pub(crate) fn check_tidy(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Tidy, directory, log, end)
}

pub(crate) fn check_cards(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Cards, directory, log, end)
}

pub(crate) fn check_copies(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Copies, directory, log, end)
}

pub(crate) fn check_files(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Files, directory, log, end)
}

pub(crate) fn check_monitor(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Monitor, directory, log, end)
}

pub(crate) fn check_advice(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Advice, directory, log, end)
}

pub(crate) fn check_shot(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Shot, directory, log, end)
}

/// Confronta un'immagine salvata da un utente con ciò che lo schermo doveva mostrare. `part` è il riquadro che l'utente
/// ha scelto: `sinistra,alto,larghezza,altezza`.
pub(crate) fn compare_shot(
    directory: &Path,
    saved: &Path,
    name: &str,
    part: Option<&str>,
) -> Result<(), Error> {
    let path = expected(directory);
    let [path, saved] = [&*path, saved].map(|path| path.to_str().unwrap_or_default());
    let mut arguments = vec!["run", "--", path, "confronta", saved, name];
    arguments.extend(part);
    volume::reference_desktop(&arguments)
}

pub(crate) fn check_shell(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Shell, directory, log, end)
}

pub(crate) fn check_writings(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Writings, directory, log, end)
}

pub(crate) fn check_tools(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Tools, directory, log, end)
}

pub(crate) fn check_terminal(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Terminal, directory, log, end)
}

pub(crate) fn check_shortcuts(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Shortcuts, directory, log, end)
}

pub(crate) fn check_zoom(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Zoom, directory, log, end)
}

pub(crate) fn check_full_memory(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::FullMemory, directory, log, end)
}

pub(crate) fn check_previews(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Previews, directory, log, end)
}

pub(crate) fn check_full_screen(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::FullScreen, directory, log, end)
}

pub(crate) fn check_dock(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Dock, directory, log, end)
}

pub(crate) fn check_zone(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Zone, directory, log, end)
}

pub(crate) fn check_network_time(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::NetworkTime, directory, log, end)
}

pub(crate) fn check_names(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Names, directory, log, end)
}

pub(crate) fn check_permissions(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Permissions, directory, log, end)
}

pub(crate) fn check_notifications(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Notifications, directory, log, end)
}

pub(crate) fn check_controls(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Controls, directory, log, end)
}

pub(crate) fn check_gestures(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Gestures, directory, log, end)
}

pub(crate) fn check_layout(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Layout, directory, log, end)
}

pub(crate) fn check_quiet(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Quiet, directory, log, end)
}

pub(crate) fn check_heard(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Heard, directory, log, end)
}

pub(crate) fn check_file_choice(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::FileChoice, directory, log, end)
}

pub(crate) fn check_sounds(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Sounds, directory, log, end)
}

pub(crate) fn check_virtual_desktops(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::VirtualDesktops, directory, log, end)
}

pub(crate) fn check_login(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Login, directory, log, end)
}

pub(crate) fn check_reader(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Reader, directory, log, end)
}

pub(crate) fn check_voice(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Voice, directory, log, end)?;
    check_uninterrupted(log)
}

pub(crate) fn check_natural_voice(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::NaturalVoice, directory, log, end)?;
    check_uninterrupted(log)
}

pub(crate) fn check_slow_voice(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::SlowVoice, directory, log, end)?;
    check_uninterrupted(log)?;
    if fs::read_to_string(log)?.contains("Voce naturale: prima frase") {
        return Err("la voce naturale non doveva arrivare in tempo".into());
    }
    Ok(())
}

fn check_uninterrupted(log: &Path) -> Result<(), Error> {
    if fs::read_to_string(log)?.contains("Lettore dello schermo interrotto") {
        return Err("la voce si è interrotta".into());
    }
    Ok(())
}

pub(crate) fn check_shared_clipboard(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::SharedClipboard, directory, log, end)
}

pub(crate) fn check_clipboard_history(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::ClipboardHistory, directory, log, end)
}

pub(crate) fn check_idle(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Idle, directory, log, end)
}

pub(crate) fn check_suspension(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    // Le azioni sono le stesse con ogni disco.
    check(Script::Suspension(Interface::Virtio), directory, log, end)
}

pub(crate) fn check_photos(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Photos, directory, log, end)
}

pub(crate) fn check_security(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Security, directory, log, end)
}

pub(crate) fn check_protected(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Protected, directory, log, end)
}

pub(crate) fn check_linux_windows(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::LinuxWindows, directory, log, end)
}

pub(crate) fn check_exchange(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Exchange, directory, log, end)
}

fn check_craft<const INDEX: usize>(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::Craft(INDEX), directory, log, end)
}

/// Controlla ciò che una macchina virtuale mostra, vedere [`check`].
type Check = fn(&Path, &Path, Instant) -> Result<(), Error>;

/// Una funzione per ogni applicazione in [`crafts::CRAFTS`].
pub(crate) const CHECKS_OF_CRAFTS: [Check; crafts::CRAFTS.len()] = [
    check_craft::<0>,
    check_craft::<1>,
    check_craft::<2>,
    check_craft::<3>,
    check_craft::<4>,
    check_craft::<5>,
    check_craft::<6>,
    check_craft::<7>,
    check_craft::<8>,
    check_craft::<9>,
    check_craft::<10>,
    check_craft::<11>,
    check_craft::<12>,
    check_craft::<13>,
    check_craft::<14>,
    check_craft::<15>,
    check_craft::<16>,
    check_craft::<17>,
    check_craft::<18>,
    check_craft::<19>,
    check_craft::<20>,
    check_craft::<21>,
];

pub(crate) fn check_code_work(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::CodeWork, directory, log, end)
}

pub(crate) fn check_claude_code(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::ClaudeCode, directory, log, end)
}

pub(crate) fn check_browser(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Browser, directory, log, end)
}

pub(crate) fn check_browser_sites(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::BrowserSites, directory, log, end)
}

pub(crate) fn check_browser_passwords(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::BrowserPasswords, directory, log, end)
}

pub(crate) fn check_browser_real(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::BrowserReal, directory, log, end)
}

pub(crate) fn check_browser_video(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::BrowserVideo, directory, log, end)
}

/// Dopo la prova: i siti devono aver visto ciò che hanno visto preparando le immagini attese.
pub(crate) fn check_visits(directory: &Path) -> Result<(), Error> {
    let expected = fs::read_to_string(expected(directory).join("visite.txt"))?;
    network::check_sites(directory, &expected)
}

pub(crate) fn check_browser_faults(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::BrowserFaults, directory, log, end)
}

pub(crate) fn check_browser_hidden(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::BrowserHidden, directory, log, end)
}

pub(crate) fn check_browser_history(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::BrowserHistory, directory, log, end)
}

pub(crate) fn check_browser_memory(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::BrowserMemory, directory, log, end)
}

pub(crate) fn check_vault(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Vault, directory, log, end)
}

pub(crate) fn check_vault_copy(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::VaultCopy, directory, log, end)
}

pub(crate) fn check_store(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Store, directory, log, end)
}

pub(crate) fn check_repairs(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Repairs, directory, log, end)
}

pub(crate) fn check_setup(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Setup, directory, log, end)
}

pub(crate) fn check_old_setup(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    installation::start_from_disk(directory, log, end)?;
    check(Script::OldSetup, directory, log, end)
}

pub(crate) fn check_spoken_setup(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::SpokenSetup, directory, log, end)
}

pub(crate) fn check_encrypted_setup(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::EncryptedSetup, directory, log, end)
}

/// Frasi che la prova lascia finire, una per riga.
pub(crate) fn phrases(directory: &Path) -> Result<String, Error> {
    Ok(fs::read_to_string(expected(directory).join("frasi.txt"))?)
}

pub(crate) fn check_repair(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    check(Script::Repair, directory, log, end)
}

pub(crate) fn check_encrypted_repair(
    directory: &Path,
    log: &Path,
    end: Instant,
) -> Result<(), Error> {
    check(Script::EncryptedRepair, directory, log, end)
}

fn check(script: Script, directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    // Il controller USB dei dischi può avere una tastiera.
    let has_usb = matches!(
        script,
        Script::Files | Script::Copies | Script::Repairs | Script::Repair | Script::EncryptedRepair
    );
    let count = match script {
        // Anche la tastiera e il mouse della scheda madre.
        Script::OldSetup => 5,
        _ if has_usb => 4,
        _ => 3,
    };
    wait_for(log, &format!("Dispositivi di input pronti: {count}"), end)?;
    let expected = expected(directory);
    let actions = fs::read_to_string(expected.join("azioni.txt"))?;
    let first = actions.lines().next().and_then(message);
    wait_for(log, first.ok_or("azioni assenti")?, end)?;
    let mut user = User::connect(script.name(), directory, log, end)?;
    let mut clock = None;
    let mut host = None;
    if script == Script::SharedClipboard {
        host = Some(host_text::Simulated::connect(directory)?);
    }
    let mut messages: Vec<&str> = Vec::new();
    for (number, line) in (1..).zip(actions.lines()) {
        // Dopo un riavvio lo stesso messaggio si attende di nuovo.
        if let Some(message) = message(line) {
            messages.push(message);
            let count = messages.iter().filter(|other| **other == message).count();
            user.wait_count(message, count)?;
            continue;
        }
        let is_for_host = |line: &str| line.starts_with("altro-computer ");
        if let Some(host) = host.as_ref().filter(|_| is_for_host(line)) {
            host.act(line, user.next_limit())
                .map_err(|error| format!("azione {number}, \"{line}\": {error}"))?;
            continue;
        }
        run(&mut user, &expected, line, &mut clock)
            .map_err(|error| format!("azione {number}, \"{line}\": {error}"))?;
    }
    Ok(())
}

fn message(line: &str) -> Option<&str> {
    line.strip_prefix("attendi ")
}

fn run(
    user: &mut User<'_>,
    expected: &Path,
    line: &str,
    clock: &mut Option<Clock>,
) -> Result<(), Error> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["orologio", name, count, left, "0", width, _] => {
            let count: usize = count.parse()?;
            let images = (0..count)
                .map(|minute| read(&expected.join(format!("orologio-{name}-{minute}.bgrx"))));
            *clock = Some(Clock {
                left: left.parse()?,
                width: width.parse()?,
                images: images.collect::<Result<_, _>>()?,
            });
            Ok(())
        }
        ["guarda", name] => {
            let clock = clock.as_ref().ok_or("orologio non indicato")?;
            see(user, expected, name, Some(clock))
        }
        ["con-calma"] => {
            user.expect_work();
            Ok(())
        }
        // Il lavoro di cui si attende la fine può durare quanto tutta la prova.
        ["attendi-con-calma", ..] => {
            let message = line.split_once(' ').map_or("", |(_, message)| message);
            user.wait_patiently(message)
        }
        // Un programma di altri disegna a modo suo: conta che lo schermo cambi, e poi resti fermo.
        ["cambia", name, points] => user.see_change(name, points.parse()?),
        ["scorre", name, points] => user.see_motion(name, points.parse()?),
        // Mentre la scrivania non c'è manca anche la barra.
        ["guarda-senza-barra", name] => see(user, expected, name, None),
        ["tre-dita-su", x, y] => user.swipe(3, (x.parse()?, y.parse()?)),
        ["guasto", x, y] => {
            user.point(x.parse()?, y.parse()?)?;
            user.wait_after("Servizio grafico interrotto", "Servizio grafico pronto")?;
            user.center_pointer();
            Ok(())
        }
        ["scheda", name] => hotplug::plug_named(&mut user.qmp, name),
        ["togli-scheda", name] => usb::unplug(&mut user.qmp, (name, "")),
        ["cavo", state] => user.set_cable(*state == "collegato"),
        // Finisce ogni suono: gli altri possono uscirne insieme.
        ["pausa"] => {
            thread::sleep(SOUND);
            Ok(())
        }
        // Nessuno usa il computer.
        ["riposa", seconds] => {
            thread::sleep(Duration::from_secs(seconds.parse()?));
            Ok(())
        }
        // Con un altro ingrandimento il puntatore resta dov'era, ma i punti dello schermo sono altri.
        ["puntatore", x, y] => {
            user.set_pointer((x.parse()?, y.parse()?));
            Ok(())
        }
        // Come sopra, per chi entra con il proprio ingrandimento.
        ["schermo-ingrandito", percent] => {
            user.enlarge(percent.parse()?);
            Ok(())
        }
        ["velocita", percent] => {
            user.set_speed(percent.parse()?);
            Ok(())
        }
        ["spento"] => user.see_dark(),
        ["risveglia"] => user.wake(),
        ["puntatore-al-centro"] => {
            user.center_pointer();
            Ok(())
        }
        words => components::act(user, words),
    }
}

/// Pixel nell'ordine rosso, verde e blu.
fn read(path: &Path) -> Result<Pixels, Error> {
    let mut pixels = fs::read(path)?.as_chunks().0.to_vec();
    for pixel in &mut pixels {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

/// Attende la schermata di accesso di un computer senza utenti, disegnata da [`prepare`] con [`Script::Login`].
pub(crate) fn see_welcome(user: &mut User<'_>, directory: &Path) -> Result<(), Error> {
    see(user, &expected(directory), "prima-benvenuto", None)
}

/// Attende l'immagine indicata, con l'ora di uno dei minuti possibili se c'è l'orologio.
fn see(
    user: &mut User<'_>,
    expected: &Path,
    name: &str,
    clock: Option<&Clock>,
) -> Result<(), Error> {
    let picture = read(&expected.join(format!("{name}.bgrx")))?;
    let pictures: Vec<Pixels> = match clock {
        Some(clock) => {
            let minutes = clock.images.iter();
            minutes
                .map(|image| with_clock(&picture, clock, image))
                .collect()
        }
        None => vec![picture],
    };
    let whole = Place {
        corner: (0, 0),
        size: SCREEN,
    };
    let end = user.next_limit();
    loop {
        let found = user.photo()?;
        let result = found.compare_any(&whole, &pictures);
        if result.is_ok() || Instant::now() >= end {
            let label = if result.is_ok() { name } else { "errata" };
            save(&found, &user.output(label))?;
            user.remember(found);
            return result;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn with_clock(picture: &[[u8; 4]], clock: &Clock, image: &[[u8; 4]]) -> Pixels {
    let mut pixels = picture.to_vec();
    for (y, row) in image.chunks(clock.width).enumerate() {
        let start = y * SCREEN.0 as usize + clock.left;
        pixels[start..start + clock.width].copy_from_slice(row);
    }
    pixels
}
