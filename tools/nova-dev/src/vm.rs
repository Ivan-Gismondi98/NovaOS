//! Avvio di QEMU con il firmware OVMF, da solo o con un'immagine di NOVA OS.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, io, path, process, thread};

use crate::architecture::Architecture;
use crate::check::{Check, Function};
use crate::cli::{DesktopOptions, VmOptions};
use crate::desktop::Script;
use crate::scenario::{Devices, Interface, Medium, Program, Scenario, Second};
use crate::{
    Error, arm64, backups, components, crafts, desktop, disk, encrypted, external, host_text,
    hotplug, input, installation, installed, interaction, known_cards, linux, local_store,
    messages, network, portable, preferences, qmp, repairs, screen, sdk, secure_boot, sharing,
    sound, std_library, suspension, timing, usb, volume, wifi, windows, writings,
};

const DEFAULT_QEMU: &str = "qemu-system-x86_64";
/// Percorsi del pacchetto `ovmf` di Ubuntu 24.04.
const UBUNTU_OVMF_CODE: &str = "/usr/share/OVMF/OVMF_CODE_4M.fd";
pub(crate) const UBUNTU_OVMF_VARS: &str = "/usr/share/OVMF/OVMF_VARS_4M.fd";
/// OVMF lo scrive sulla seriale quando passa il controllo alla prima voce di avvio.
const FIRMWARE_READY: &[u8] = b"BdsDxe: starting";
/// Dispositivo con cui Linux offre KVM.
const KVM_DEVICE: &str = "/dev/kvm";
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const LOG_TAIL_LINES: usize = 20;

/// Verifica che il firmware parta, senza immagine.
pub(crate) fn run(options: &VmOptions) -> Result<(), Error> {
    let work_dir = WorkDir::create()?;
    let log = work_dir.0.join("serial.log");
    let started = Instant::now();
    let qemu = start(options, &work_dir, &log, None)?;
    wait_for_firmware(qemu, &log, options.timeout)?;
    println!(
        "Firmware UEFI avviato in QEMU dopo {:.1} s. Nessuna immagine di NOVA OS è stata avviata.",
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

/// Avvia l'immagine, attende che la macchina si spenga e controlla il risultato dello scenario.
/// Il log della seriale resta accanto all'immagine, con estensione `.log`.
pub(crate) fn boot(
    options: &VmOptions,
    scenario: &Scenario,
    image: &Path,
) -> Result<String, Error> {
    if !image.is_file() {
        return Err(format!("immagine non trovata: {}", image.display()).into());
    }
    let log = image.with_extension("log");
    if log == image {
        return Err("l'immagine non può avere estensione .log: è riservata alla seriale".into());
    }
    // Un log precedente non deve poter far riuscire la prova.
    match fs::remove_file(&log) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }

    if options.kvm {
        volume::expect_transparency();
    }
    let architecture = scenario.program.architecture();
    if architecture == Architecture::Arm64 {
        volume::expect_no_suspension();
    }
    let work_dir = WorkDir::create()?;
    let mut protected = None;
    let mut router = None;
    match scenario.devices {
        Devices::Disks(_)
        | Devices::UsbDisks
        | Devices::Usb2Disks
        | Devices::Usb1Disks
        | Devices::IntelUsb1Disks => disk::create(&work_dir.0)?,
        Devices::ExternalDisks => external::create(&work_dir.0)?,
        Devices::Volumes(Interface::Nvme) => {
            volume::create(&work_dir.0, &[])?;
            volume::use_large_sectors(&work_dir.0)?;
        }
        Devices::Volume | Devices::Volumes(_) => volume::create(&work_dir.0, &[])?,
        Devices::EncryptedVolume => encrypted::create(&work_dir.0)?,
        Devices::Programs => volume::create(&work_dir.0, &std_library::programs(architecture)?)?,
        Devices::Shell => volume::create_shell(&work_dir.0, &std_library::programs(architecture)?)?,
        Devices::Linux => volume::create(&work_dir.0, &linux::programs(architecture)?)?,
        Devices::LinuxTerminal => {
            volume::create(&work_dir.0, &linux::terminal_programs(architecture)?)?;
        }
        Devices::LinuxNetwork => {
            volume::create(&work_dir.0, &linux::programs(architecture)?)?;
            network::start(&work_dir.0, true)?;
        }
        Devices::Graphics => {
            volume::create_graphics(&work_dir.0, &std_library::programs(architecture)?)?
        }
        Devices::System => volume::create_system(
            &work_dir.0,
            &std_library::programs(architecture)?,
            architecture,
        )?,
        Devices::Identity => volume::create_identity(
            &work_dir.0,
            &std_library::programs(architecture)?,
            architecture,
        )?,
        Devices::Permissions => {
            volume::create_permissions(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            network::start(&work_dir.0, true)?;
            sound::create(&work_dir.0)?;
        }
        Devices::SoundFault => {
            volume::create_sound_fault(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            sound::create(&work_dir.0)?;
        }
        Devices::Restored => {
            volume::create_restored(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            network::start(&work_dir.0, false)?;
            sound::create(&work_dir.0)?;
        }
        Devices::Packages => volume::create_packages(
            &work_dir.0,
            &std_library::programs(architecture)?,
            architecture,
        )?,
        Devices::Windows => {
            volume::create_windows(
                &work_dir.0,
                &std_library::programs(architecture)?,
                "prova-finestre",
                architecture,
            )?;
            windows::prepare(&work_dir.0)?;
        }
        Devices::HotPlug { .. } => {
            volume::create_hotplug(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            interaction::prepare(&work_dir.0)?;
            external::create(&work_dir.0)?;
        }
        Devices::KnownCards => {
            volume::create_known_cards(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            external::create(&work_dir.0)?;
        }
        Devices::Interaction | Devices::UsbInteraction => {
            volume::create_interaction(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            interaction::prepare(&work_dir.0)?;
            if scenario.devices != Devices::Interaction {
                external::create(&work_dir.0)?;
            }
        }
        Devices::Backups => {
            volume::create_backups(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            backups::create(&work_dir.0)?;
        }
        Devices::Repairs => {
            volume::create_repairs(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            repairs::create(&work_dir.0)?;
        }
        Devices::Engine { is_real } => {
            volume::create_engine(
                &work_dir.0,
                &std_library::programs(architecture)?,
                is_real,
                architecture,
            )?;
        }
        Devices::Vpn => {
            volume::create_vpn(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            network::start_vpn(&work_dir.0)?;
        }
        Devices::Wifi => {
            volume::create_wifi(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            let output = image.parent().ok_or("immagine senza cartella")?;
            router = Some(wifi::start(&work_dir.0, output, &log, true)?);
        }
        Devices::Timing => {
            volume::create_windows(
                &work_dir.0,
                &std_library::programs(architecture)?,
                "prova-tempi",
                architecture,
            )?;
        }
        Devices::Components => {
            volume::create_windows(
                &work_dir.0,
                &std_library::programs(architecture)?,
                "prova-componenti",
                architecture,
            )?;
            components::prepare(&work_dir.0)?;
        }
        Devices::Desktop(script) => {
            let programs = std_library::programs(architecture)?;
            if script == Script::Updates {
                installed::create(
                    &work_dir.0,
                    image,
                    &programs,
                    Second::Chosen,
                    architecture,
                    |_| Ok(()),
                )?;
            } else if script == Script::Search {
                installed::create(
                    &work_dir.0,
                    image,
                    &programs,
                    Second::Announced,
                    architecture,
                    |_| Ok(()),
                )?;
            } else if script == Script::Protected {
                protected = Some(secure_boot::create(
                    options,
                    &work_dir.0,
                    image,
                    &programs,
                    architecture,
                )?);
            } else {
                volume::create_desktop(&work_dir.0, &programs, script, architecture)?;
            }
            if script == Script::Repairs {
                repairs::create(&work_dir.0)?;
            }
            desktop::prepare(&work_dir.0, script)?;
            if matches!(script, Script::Files | Script::Cards) {
                external::create(&work_dir.0)?;
            }
            if script == Script::Copies {
                backups::create(&work_dir.0)?;
            }
            if script == Script::Network {
                network::start(&work_dir.0, false)?;
            }
            if matches!(script, Script::Store | Script::Search) {
                network::start_repository(&work_dir.0)?;
            }
            if matches!(
                script,
                Script::BrowserSites
                    | Script::BrowserPasswords
                    | Script::BrowserVideo
                    | Script::Craft(crafts::BRAVE)
            ) {
                network::start_sites(&work_dir.0)?;
            }
            if script == Script::BrowserReal {
                network::start_real_sites(&work_dir.0)?;
            }
            if script == Script::BrowserHidden {
                network::start_hidden(&work_dir.0)?;
            }
            if script == Script::NetworkTime {
                network::start_time(&work_dir.0)?;
            }
            if script == Script::Names {
                network::start_names(&work_dir.0)?;
            }
            if script == Script::Wifi {
                let output = image.parent().ok_or("immagine senza cartella")?;
                router = Some(wifi::start(&work_dir.0, output, &log, false)?);
            }
            if script == Script::Vpn {
                network::start_vpn(&work_dir.0)?;
            }
            if has_sound(scenario.devices) {
                sound::create(&work_dir.0)?;
            }
        }
        Devices::Preferences => {
            volume::create_preferences(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            preferences::prepare(&work_dir.0)?;
        }
        Devices::Sharing { .. } => {
            volume::create_sharing(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            sharing::prepare(&work_dir.0)?;
        }
        Devices::Kit => {
            volume::create_kit(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            sound::create(&work_dir.0)?;
        }
        Devices::Writings => {
            volume::create_writings(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
            writings::prepare(&work_dir.0)?;
        }
        Devices::Fonts => volume::create_fonts(
            &work_dir.0,
            &std_library::programs(architecture)?,
            architecture,
        )?,
        Devices::Repository => {
            volume::create_repository(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
        }
        Devices::Slots(Second::Signed) => {
            let programs = std_library::programs(architecture)?;
            protected = Some(secure_boot::prepare(
                options,
                &work_dir.0,
                image,
                scenario,
                &programs,
                architecture,
            )?);
        }
        Devices::Slots(second) => {
            let programs = std_library::programs(architecture)?;
            installed::create(&work_dir.0, image, &programs, second, architecture, |_| {
                Ok(())
            })?;
        }
        Devices::Installed(_) | Devices::Repaired | Devices::Blank(_) | Devices::Damaged(_) => {
            let programs = std_library::programs(architecture)?;
            installation::create(
                &work_dir.0,
                image,
                &programs,
                scenario.devices,
                architecture,
            )?;
            match scenario.devices {
                Devices::Blank(Medium::Window) => desktop::prepare(&work_dir.0, Script::Setup)?,
                Devices::Blank(Medium::OldWindow) => {
                    desktop::prepare(&work_dir.0, Script::OldSetup)?;
                }
                Devices::Blank(Medium::Voice) => {
                    desktop::prepare(&work_dir.0, Script::SpokenSetup)?;
                }
                Devices::Blank(Medium::Encrypted) => {
                    desktop::prepare(&work_dir.0, Script::EncryptedSetup)?;
                }
                Devices::Damaged(Medium::Window) => {
                    desktop::prepare(&work_dir.0, Script::Repair)?;
                }
                Devices::Damaged(Medium::Encrypted) => {
                    desktop::prepare(&work_dir.0, Script::EncryptedRepair)?;
                }
                _ => {}
            }
        }
        Devices::Portable { .. } => {
            portable::prepare(
                &work_dir.0,
                image,
                portable::MIN_GIB,
                portable::Content::System,
            )?;
            portable::enlarge(&work_dir.0)?;
        }
        Devices::Applications => {
            volume::create_applications(
                &work_dir.0,
                &std_library::programs(architecture)?,
                architecture,
            )?;
        }
        Devices::LinuxApplications => {
            volume::create_linux_applications(
                &work_dir.0,
                &std_library::programs(architecture)?,
                &linux::programs(architecture)?,
                architecture,
            )?;
            network::start(&work_dir.0, true)?;
        }
        Devices::LinuxTools(script) | Devices::LinuxSound(script) => {
            volume::create_linux_tools(
                &work_dir.0,
                &std_library::programs(architecture)?,
                &linux::programs(architecture)?,
                script,
                has_sound(scenario.devices),
                architecture,
            )?;
            network::start(&work_dir.0, true)?;
            if has_sound(scenario.devices) {
                sound::create(&work_dir.0)?;
            }
        }
        Devices::Sound | Devices::HdaSound => sound::create(&work_dir.0)?,
        _ => {}
    }
    let options = protected.as_ref().unwrap_or(options);
    let started = Instant::now();
    let qemu = start(options, &work_dir, &log, Some((image, scenario)))?;
    let check: Option<Function> = match scenario.devices {
        Devices::Suspension => Some(suspension::check),
        Devices::Screens => Some(screen::check),
        Devices::KernelScreen => Some(messages::check),
        Devices::Inputs => Some(input::check),
        Devices::Ps2 => Some(input::check_ps2),
        Devices::SuspendedPs2 => Some(suspension::check_ps2),
        Devices::Usb | Devices::Usb1 | Devices::IntelUsb1 => Some(usb::check),
        Devices::UsbSound => Some(usb::check_sound),
        Devices::UsbDisks | Devices::IntelUsb1Disks => Some(usb::check_disks),
        Devices::Usb1Disks => Some(usb::check_slow_disks),
        Devices::Usb2Disks => Some(usb::check_disks_directly),
        Devices::Portable { .. } => Some(portable::use_it),
        Devices::Installed(Interface::Usb | Interface::Usb2) => Some(usb::replug_system),
        Devices::ExternalDisks => Some(external::exchange),
        Devices::Backups => Some(backups::exchange),
        Devices::Repairs => Some(repairs::exchange),
        Devices::Windows => Some(windows::check),
        Devices::Interaction => Some(interaction::check),
        Devices::UsbInteraction => Some(interaction::check_usb),
        Devices::HotPlug { is_isolated: true } => Some(hotplug::check),
        Devices::KnownCards => Some(known_cards::check),
        Devices::Timing => Some(timing::check),
        Devices::Components => Some(components::check),
        Devices::Writings => Some(writings::check),
        Devices::Desktop(Script::Desktop) => Some(desktop::check_desktop),
        Devices::Desktop(Script::Launcher) => Some(desktop::check_launcher),
        Devices::Desktop(Script::Finder) => Some(desktop::check_finder),
        Devices::Desktop(Script::Documents) => Some(desktop::check_documents),
        Devices::Desktop(Script::Settings) => Some(desktop::check_settings),
        Devices::Desktop(Script::Network) => Some(desktop::check_network),
        Devices::Desktop(Script::Vpn) => Some(desktop::check_vpn),
        Devices::Desktop(Script::Wifi) => Some(desktop::check_wifi),
        Devices::Desktop(Script::Updates) => Some(desktop::check_updates),
        Devices::Desktop(Script::Search) => Some(desktop::check_search),
        Devices::Desktop(Script::Packages) => Some(desktop::check_packages),
        Devices::Desktop(Script::Intelligence) => Some(desktop::check_intelligence),
        Devices::Desktop(Script::Assistant) => Some(desktop::check_assistant),
        Devices::Desktop(Script::Tidy) => Some(desktop::check_tidy),
        Devices::Desktop(Script::Files) => Some(desktop::check_files),
        Devices::Desktop(Script::Copies) => Some(desktop::check_copies),
        Devices::Desktop(Script::Cards) => Some(desktop::check_cards),
        Devices::Desktop(Script::Repairs) => Some(desktop::check_repairs),
        Devices::Desktop(Script::Security) => Some(desktop::check_security),
        Devices::Desktop(Script::Protected) => Some(desktop::check_protected),
        Devices::Desktop(Script::Photos) => Some(desktop::check_photos),
        Devices::Desktop(Script::Store) => Some(desktop::check_store),
        Devices::Desktop(Script::Vault) => Some(desktop::check_vault),
        Devices::Desktop(Script::VaultCopy) => Some(desktop::check_vault_copy),
        Devices::Desktop(Script::Monitor) => Some(desktop::check_monitor),
        Devices::Desktop(Script::Advice) => Some(desktop::check_advice),
        Devices::Desktop(Script::Shot) => Some(desktop::check_shot),
        Devices::Desktop(Script::FullMemory) => Some(desktop::check_full_memory),
        Devices::Desktop(Script::Browser) => Some(desktop::check_browser),
        Devices::Desktop(Script::BrowserSites) => Some(desktop::check_browser_sites),
        Devices::Desktop(Script::BrowserPasswords) => Some(desktop::check_browser_passwords),
        Devices::Desktop(Script::BrowserReal) => Some(desktop::check_browser_real),
        Devices::Desktop(Script::BrowserVideo) => Some(desktop::check_browser_video),
        Devices::Desktop(Script::BrowserFaults) => Some(desktop::check_browser_faults),
        Devices::Desktop(Script::BrowserHistory) => Some(desktop::check_browser_history),
        Devices::Desktop(Script::BrowserHidden) => Some(desktop::check_browser_hidden),
        Devices::Desktop(Script::BrowserMemory) => Some(desktop::check_browser_memory),
        Devices::Desktop(Script::Craft(index)) => Some(desktop::CHECKS_OF_CRAFTS[index]),
        Devices::Desktop(Script::CodeWork) => Some(desktop::check_code_work),
        Devices::Desktop(Script::ClaudeCode) => Some(desktop::check_claude_code),
        Devices::Desktop(Script::LinuxWindows) => Some(desktop::check_linux_windows),
        Devices::Desktop(Script::Exchange) => Some(desktop::check_exchange),
        Devices::Desktop(Script::Shell) => Some(desktop::check_shell),
        Devices::Desktop(Script::Writings) => Some(desktop::check_writings),
        Devices::Desktop(Script::SharedClipboard) => Some(desktop::check_shared_clipboard),
        Devices::Desktop(Script::ClipboardHistory) => Some(desktop::check_clipboard_history),
        Devices::Desktop(Script::Tools) => Some(desktop::check_tools),
        Devices::Desktop(Script::Terminal) => Some(desktop::check_terminal),
        Devices::Desktop(Script::Permissions) => Some(desktop::check_permissions),
        Devices::Desktop(Script::Shortcuts) => Some(desktop::check_shortcuts),
        Devices::Desktop(Script::Zone) => Some(desktop::check_zone),
        Devices::Desktop(Script::NetworkTime) => Some(desktop::check_network_time),
        Devices::Desktop(Script::Names) => Some(desktop::check_names),
        Devices::Desktop(Script::Zoom) => Some(desktop::check_zoom),
        Devices::Desktop(Script::Previews) => Some(desktop::check_previews),
        Devices::Desktop(Script::FullScreen) => Some(desktop::check_full_screen),
        Devices::Desktop(Script::Dock) => Some(desktop::check_dock),
        Devices::Desktop(Script::Notifications) => Some(desktop::check_notifications),
        Devices::Desktop(Script::Controls) => Some(desktop::check_controls),
        Devices::Desktop(Script::Gestures) => Some(desktop::check_gestures),
        Devices::Desktop(Script::Layout) => Some(desktop::check_layout),
        Devices::Desktop(Script::Sounds) => Some(desktop::check_sounds),
        Devices::Desktop(Script::FileChoice) => Some(desktop::check_file_choice),
        Devices::Desktop(Script::Heard) => Some(desktop::check_heard),
        Devices::Desktop(Script::Quiet) => Some(desktop::check_quiet),
        Devices::Desktop(Script::VirtualDesktops) => Some(desktop::check_virtual_desktops),
        Devices::Desktop(Script::Login) => Some(desktop::check_login),
        Devices::Desktop(Script::Reader) => Some(desktop::check_reader),
        Devices::Desktop(Script::Voice) => Some(desktop::check_voice),
        Devices::Desktop(Script::SlowVoice) => Some(desktop::check_slow_voice),
        Devices::Desktop(Script::NaturalVoice) => Some(desktop::check_natural_voice),
        Devices::Desktop(Script::Idle) => Some(desktop::check_idle),
        Devices::Desktop(Script::Suspension(_)) => Some(desktop::check_suspension),
        Devices::Blank(Medium::Window) => Some(desktop::check_setup),
        Devices::Blank(Medium::OldWindow) => Some(desktop::check_old_setup),
        Devices::Blank(Medium::Old) | Devices::Damaged(Medium::Old) => {
            Some(installation::start_from_disk)
        }
        Devices::Blank(Medium::Voice) => Some(desktop::check_spoken_setup),
        Devices::Blank(Medium::Encrypted) => Some(desktop::check_encrypted_setup),
        Devices::Damaged(Medium::Window) => Some(desktop::check_repair),
        Devices::Damaged(Medium::Encrypted) => Some(desktop::check_encrypted_repair),
        Devices::Preferences => Some(preferences::check),
        Devices::Kit if architecture == Architecture::Arm64 => Some(sdk::check_arm64),
        Devices::Kit => Some(sdk::check),
        Devices::Sharing { screens: 0 | 3 } => Some(sharing::check_firmware),
        Devices::Sharing { screens: 1 } => Some(sharing::check),
        Devices::Sharing { .. } => Some(sharing::check_two_screens),
        Devices::Disks(Interface::Virtio) => Some(disk::slow_down),
        Devices::Disks(Interface::Nvme) => Some(disk::slow_down_nvme),
        Devices::Disks(Interface::Sata) => Some(disk::slow_down_sata),
        _ => None,
    };
    // Attese vere, che si aggiungono al resto: un minuto senza usare il computer, e la fine di ogni suono o frase.
    let rest = match scenario.devices {
        Devices::Desktop(Script::Idle) => 60,
        Devices::Desktop(Script::Heard | Script::Voice) => 30,
        // Due sospensioni, con il firmware che riparte ogni volta.
        Devices::Desktop(Script::Suspension(_)) => 30,
        // L'emulazione prepara la voce naturale molto più lentamente di un processore vero.
        Devices::Desktop(Script::NaturalVoice) => 1500,
        Devices::Desktop(Script::SlowVoice) => 300,
        // Ricavare una chiave da una password è lento di proposito, e in emulazione ancora di più.
        Devices::Desktop(Script::Vault | Script::VaultCopy) => 60,
        // Un motore che non risponde, e le pagine di quello vero.
        Devices::Desktop(Script::BrowserFaults) => 90,
        Devices::Desktop(Script::Browser | Script::BrowserPasswords | Script::BrowserVideo) => 240,
        // Quasi ogni sito attende un motore nuovo.
        Devices::Desktop(Script::BrowserSites | Script::BrowserReal) => 900,
        // Due utenti con molti comandi, e domande a cui si risponde dopo una pausa.
        Devices::Desktop(Script::Shell) => 40,
        // Un consiglio arriva dopo un minuto di lavoro senza sosta.
        Devices::Desktop(Script::Advice) => 90,
        // Python e git leggono molti file.
        Devices::Desktop(Script::Tools) => 120,
        // Il programma si prepara a disegnare traducendo le proprie istruzioni, lentamente in emulazione.
        Devices::Desktop(Script::Craft(_) | Script::CodeWork) => 1200,
        // Il programma supera i 300 MB, e qui si legge e si traduce lentamente.
        Devices::Desktop(Script::ClaudeCode) => 600,
        Devices::Blank(Medium::Voice) => 120,
        // Ogni frase si prova con un calcolo reso lento apposta, e qui lo è ancora di più.
        Devices::Blank(Medium::Encrypted) => 240,
        Devices::Damaged(Medium::Encrypted) => 60,
        _ => 0,
    };
    // Lo stesso lavoro dura di più nell'emulazione di ARM64.
    let slower = if architecture == Architecture::Arm64 && scenario.devices.has_system() {
        60
    } else {
        0
    };
    let timeout = options.timeout + Duration::from_secs(rest + slower);
    let check = check.map(|function| Check::start(function, &work_dir.0, &log, timeout));
    let status = wait_for_shutdown(qemu, &log, timeout, check.as_ref());
    if let Some(check) = check {
        // Dopo un controllo fallito la macchina non prosegue: la causa va indicata per prima.
        check.finish().map_err(|error| match &status {
            Ok(_) => format!("controllo: {error}"),
            Err(other) => format!("controllo: {error}; {other}"),
        })?;
    }
    let status = status?;
    let output = read_log(&log)?;
    check_messages(scenario, &output)?;
    if status.code() != Some(scenario.exit_code) {
        return Err(format!(
            "QEMU è terminato in modo inatteso ({status}, atteso il codice {}){}",
            scenario.exit_code,
            log_tail(&output)
        )
        .into());
    }
    match scenario.devices {
        Devices::Disks(_)
        | Devices::UsbDisks
        | Devices::Usb2Disks
        | Devices::Usb1Disks
        | Devices::IntelUsb1Disks => disk::check(&work_dir.0)?,
        Devices::ExternalDisks => external::check_changed(&work_dir.0)?,
        Devices::UsbInteraction => {
            external::check(&work_dir.0)?;
            sound::check_usb_system(&work_dir.0)?;
        }
        Devices::HotPlug { is_isolated: true } => {
            external::check(&work_dir.0)?;
            sound::check_hotplug(&work_dir.0)?;
            volume::check_hotplug(&work_dir.0)?;
        }
        Devices::KnownCards => known_cards::check_result(&work_dir.0)?,
        Devices::Backups => backups::check(&work_dir.0, &String::from_utf8_lossy(&output))?,
        Devices::Repairs => repairs::check(&work_dir.0, &String::from_utf8_lossy(&output))?,
        Devices::Engine { is_real: true } => {
            volume::check_engine(&work_dir.0, &log.with_extension(""))?;
        }
        Devices::Vpn => {
            network::check_vpn(&work_dir.0)?;
            volume::check_vpn(&work_dir.0)?;
        }
        Devices::Wifi => {
            if let Some(router) = &router {
                router.check()?;
            }
        }
        Devices::Desktop(Script::Wifi) => {
            if let Some(router) = &router {
                router.check_page()?;
            }
            volume::check_wifi_page(&work_dir.0)?;
        }
        Devices::Volume => volume::check(&work_dir.0)?,
        Devices::Volumes(_) => volume::check_managed(&work_dir.0)?,
        Devices::EncryptedVolume => encrypted::check(&work_dir.0)?,
        Devices::Programs => volume::check_programs(&work_dir.0)?,
        Devices::Shell => volume::check_shell(&work_dir.0)?,
        Devices::Linux | Devices::LinuxNetwork => volume::check_linux(&work_dir.0)?,
        Devices::Graphics => {
            volume::check_graphics(architecture, &work_dir.0, &log.with_extension(""))?
        }
        Devices::System => volume::check_system(&work_dir.0, architecture)?,
        Devices::Identity => volume::check_identity(&work_dir.0)?,
        Devices::Preferences => volume::check_preferences(&work_dir.0)?,
        Devices::Desktop(Script::Settings) => volume::check_settings(&work_dir.0)?,
        Devices::Desktop(Script::Network) => volume::check_network(&work_dir.0)?,
        Devices::Desktop(Script::Updates) => installed::check(&work_dir.0, Second::Chosen)?,
        Devices::Desktop(Script::Search) => installed::check(&work_dir.0, Second::Announced)?,
        Devices::Desktop(Script::Store) => {
            volume::check_store(&work_dir.0, scenario.program.architecture())?
        }
        Devices::Desktop(Script::Vault) => volume::check_vault(&work_dir.0)?,
        Devices::Desktop(Script::VaultCopy) => volume::check_vault_copy(&work_dir.0)?,
        Devices::Desktop(Script::Dock) => volume::check_dock(&work_dir.0)?,
        Devices::Desktop(Script::Packages) => volume::check_chosen_packages(&work_dir.0)?,
        Devices::Desktop(Script::Vpn) => {
            network::check_vpn(&work_dir.0)?;
            volume::check_vpn_page(&work_dir.0)?;
        }
        Devices::Desktop(Script::Notifications) => volume::check_notifications(&work_dir.0)?,
        Devices::Desktop(Script::Permissions) => volume::check_first_start(&work_dir.0)?,
        Devices::Desktop(Script::Shortcuts) => volume::check_shortcuts(&work_dir.0)?,
        Devices::Desktop(Script::Zone) => volume::check_zone(&work_dir.0)?,
        Devices::Desktop(Script::NetworkTime) => {
            network::check_time(&work_dir.0)?;
            volume::check_network_time(&work_dir.0)?;
        }
        Devices::Desktop(Script::Names) => {
            network::check_names(&work_dir.0)?;
            volume::check_names(&work_dir.0)?;
        }
        Devices::Desktop(Script::Shell) => volume::check_shell_files(&work_dir.0)?,
        Devices::Desktop(Script::Zoom) => volume::check_zoom(&work_dir.0)?,
        Devices::Desktop(Script::Gestures) => volume::check_gestures(&work_dir.0)?,
        Devices::Desktop(Script::Craft(index)) => {
            volume::check_craft(&work_dir.0, index)?;
            if index == crafts::BRAVE {
                sound::check_film(&work_dir.0)?;
            }
        }
        Devices::Desktop(Script::CodeWork) => volume::check_code_work(&work_dir.0)?,
        Devices::Desktop(Script::Shot) => volume::check_shots(&work_dir.0)?,
        Devices::Desktop(Script::Layout) => volume::check_layout(&work_dir.0)?,
        Devices::Desktop(Script::Suspension(_)) => {
            volume::check_suspension(&work_dir.0)?;
            sound::check_suspension(&work_dir.0)?;
        }
        Devices::Desktop(Script::Files) => {
            external::check_files(&work_dir.0)?;
            volume::check_files(&work_dir.0)?;
        }
        Devices::Desktop(Script::Tidy) => volume::check_tidy(&work_dir.0)?,
        Devices::Desktop(Script::Cards) => volume::check_cards_page(&work_dir.0)?,
        Devices::Desktop(Script::Copies) => {
            backups::check_chosen(&work_dir.0)?;
            volume::check_restored(&work_dir.0)?;
        }
        Devices::Desktop(Script::FileChoice) => {
            volume::check_file_choice(&work_dir.0)?;
            sound::check_file_choice(&work_dir.0)?;
        }
        Devices::Desktop(Script::Security) => volume::check_security(&work_dir.0)?,
        Devices::Desktop(Script::Browser) => volume::check_browser(&work_dir.0)?,
        Devices::Desktop(Script::BrowserSites) => {
            desktop::check_visits(&work_dir.0)?;
            volume::check_download(&work_dir.0)?;
            volume::check_engine_programs(&work_dir.0)?;
        }
        Devices::Desktop(Script::BrowserHidden) => network::check_hidden(&work_dir.0)?,
        Devices::Desktop(Script::BrowserPasswords) => {
            desktop::check_visits(&work_dir.0)?;
            volume::check_passwords(&work_dir.0)?;
        }
        Devices::Desktop(Script::BrowserHistory) => volume::check_history(&work_dir.0)?,
        Devices::Desktop(Script::Repairs) => repairs::check_window(&work_dir.0)?,
        Devices::Desktop(Script::BrowserVideo) => sound::check_video(&work_dir.0)?,
        Devices::Desktop(Script::Heard) => sound::check_desktop(&work_dir.0)?,
        Devices::Desktop(Script::Quiet) => sound::check_silence(&work_dir.0)?,
        Devices::Desktop(Script::Voice | Script::SlowVoice) => {
            sound::check_voice(&work_dir.0, &sound::PHRASES)?;
        }
        Devices::Desktop(Script::NaturalVoice) => sound::check_natural_voice(&work_dir.0)?,
        Devices::Desktop(Script::Sounds) => {
            volume::check_sounds(&work_dir.0)?;
            sound::check_settings(&work_dir.0)?;
        }
        Devices::Packages => volume::check_packages(&work_dir.0)?,
        Devices::Applications => volume::check_applications(&work_dir.0)?,
        Devices::Kit => sound::check_recorder(&work_dir.0, &volume::check_kit(&work_dir.0)?)?,
        Devices::Permissions => {
            volume::check_permissions(&work_dir.0)?;
            sound::check_system(&work_dir.0)?;
        }
        Devices::LinuxSound(_) => sound::check_linux(&work_dir.0)?,
        Devices::SoundFault => sound::check_fault(&work_dir.0)?,
        Devices::LinuxApplications => volume::check_linux_applications(&work_dir.0)?,
        Devices::Repository => volume::check_repository(&work_dir.0)?,
        Devices::Slots(second) => installed::check(&work_dir.0, second)?,
        Devices::Installed(_) | Devices::Repaired => installation::check(&work_dir.0, true)?,
        Devices::Damaged(medium) => {
            if medium == Medium::Encrypted {
                installation::check_mended(&work_dir.0)?;
            } else {
                installation::check(&work_dir.0, true)?;
            }
            if scenario.devices.has_assistant() {
                installation::check_untouched(&work_dir.0)?;
                installation::check_saved(&work_dir.0)?;
            } else {
                installation::check_rescued(&work_dir.0)?;
            }
        }
        Devices::Portable { .. } => portable::check(&work_dir.0)?,
        Devices::Blank(medium) => {
            if medium == Medium::Encrypted {
                installation::check_encrypted(&work_dir.0)?;
            } else {
                installation::check(&work_dir.0, false)?;
            }
            if scenario.devices.has_assistant() {
                installation::check_untouched(&work_dir.0)?;
            }
            if medium == Medium::Voice {
                let phrases = desktop::phrases(&work_dir.0)?;
                let phrases: Vec<_> = phrases.lines().collect();
                sound::check_voice(&work_dir.0, &phrases)?;
            }
        }
        Devices::Sound => sound::check(&work_dir.0)?,
        Devices::HdaSound => sound::check_continuous(&work_dir.0)?,
        Devices::UsbSound => sound::check_usb(&work_dir.0)?,
        _ => {}
    }
    let accelerator = match Accelerator::choose(options.kvm, Some(scenario)) {
        Accelerator::Kvm => " con KVM",
        Accelerator::Tcg if options.kvm => " in emulazione",
        Accelerator::Tcg => "",
    };
    Ok(format!(
        "Scenario {}: risultato atteso in {:.1} s{accelerator}. Log: {}",
        scenario.name,
        started.elapsed().as_secs_f32(),
        log.display()
    ))
}

/// Messaggio del programma iniziale quando fa ripartire tutto.
const RESTART: &str = "Sistema interrotto";

/// I messaggi devono comparire tutti, nell'ordine indicato.
fn check_messages(scenario: &Scenario, output: &[u8]) -> Result<(), Error> {
    let text = String::from_utf8_lossy(output);
    let mut rest = &*text;
    for message in scenario.messages {
        let position = rest.find(message).ok_or_else(|| {
            format!(
                "la macchina si è spenta senza il messaggio \"{message}\"{}",
                log_tail(output)
            )
        })?;
        rest = &rest[position + message.len()..];
    }
    // Dopo un riavvio imprevisto i messaggi attesi possono comparire comunque.
    let is_expected = scenario
        .messages
        .iter()
        .any(|message| message.contains(RESTART));
    if !is_expected && let Some(line) = text.lines().find(|line| line.contains(RESTART)) {
        return Err(format!("riavvio imprevisto: {line}{}", log_tail(output)).into());
    }
    Ok(())
}

fn start(
    options: &VmOptions,
    work_dir: &WorkDir,
    log: &Path,
    image: Option<(&Path, &Scenario)>,
) -> Result<Qemu, Error> {
    start_in(options, &work_dir.0, log, image, |_, args| args)
}

fn start_in(
    options: &VmOptions,
    directory: &Path,
    log: &Path,
    image: Option<(&Path, &Scenario)>,
    changes: impl FnOnce(&mut Command, Vec<OsString>) -> Vec<OsString>,
) -> Result<Qemu, Error> {
    let arm64 = image.filter(|(_, scenario)| scenario.program == Program::Arm64Kernel);
    let (variables, defaults, package) = if arm64.is_some() {
        (
            arm64::FIRMWARE_VARIABLES,
            arm64::UBUNTU_FIRMWARE,
            "qemu-efi-aarch64",
        )
    } else {
        (
            ["NOVA_OVMF_CODE", "NOVA_OVMF_VARS"],
            [UBUNTU_OVMF_CODE, UBUNTU_OVMF_VARS],
            "ovmf",
        )
    };
    let firmware = Firmware::locate(
        options.ovmf_code.clone().or_else(|| env_path(variables[0])),
        options.ovmf_vars.clone().or_else(|| env_path(variables[1])),
        defaults,
        package,
    )?;
    let accelerator = Accelerator::choose(options.kvm, image.map(|(_, scenario)| scenario));
    if accelerator == Accelerator::Kvm {
        check_kvm()?;
    }
    let qemu = if arm64.is_some() {
        arm64::qemu()
    } else {
        env::var_os("NOVA_QEMU").unwrap_or_else(|| DEFAULT_QEMU.into())
    };

    // Il firmware scrive nelle proprie variabili: si lavora su una copia, mai sull'originale.
    let vars = directory.join("vars.fd");
    let source = fs::read(&firmware.vars)
        .map_err(|error| format!("impossibile leggere {}: {error}", firmware.vars.display()))?;
    fs::write(&vars, source)?;

    let mut command = Command::new(&qemu);
    if image.is_some_and(|(_, scenario)| has_sound(scenario.devices)) {
        command.env("ALSA_CONFIG_PATH", sound::configuration(directory));
    }
    let mut args = match arm64 {
        Some((image, scenario)) => {
            let mut args = arm64::qemu_args(&firmware.code, &vars, log, image, scenario)?;
            args.extend(device_args(
                scenario.devices,
                Architecture::Arm64,
                directory,
            )?);
            args
        }
        None => qemu_args(accelerator, &firmware.code, &vars, log, image)?,
    };
    if let Some(socket) = &options.debugger {
        let socket = format!("unix:{},server=on,wait=off", option_value(socket)?);
        args.extend(["-S", "-gdb", &socket].map(OsString::from));
    }
    let args = changes(&mut command, args);
    let child = command
        .args(args)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| {
            format!(
                "impossibile avviare {}: {error}. Installa QEMU o indica l'eseguibile con NOVA_QEMU",
                qemu.display()
            )
        })?;

    Ok(Qemu(child))
}

/// Porta della scheda audio, dopo quelle di schermo, tastiera, mouse e tocco.
const SOUND_PORT: u32 = 14;

/// Come QEMU esegue il codice della macchina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accelerator {
    /// Emulazione: funziona ovunque e non dipende dal processore reale.
    Tcg,
    /// Il codice gira sul processore reale.
    Kvm,
}

impl Accelerator {
    fn choose(kvm: bool, scenario: Option<&Scenario>) -> Self {
        let needs_emulation = scenario.is_some_and(|scenario| {
            scenario.processor.is_specific() || scenario.program == Program::Arm64Kernel
        });
        if kvm && !needs_emulation {
            Self::Kvm
        } else {
            Self::Tcg
        }
    }

    fn options(self) -> &'static str {
        match self {
            Self::Tcg => "tcg",
            // `split` serve all'IOMMU per controllare gli interrupt.
            Self::Kvm => "kvm,kernel-irqchip=split",
        }
    }

    /// Valore dell'opzione `-cpu`; se manca, QEMU usa il processore predefinito.
    fn processor(self, scenario: &Scenario) -> Option<&'static str> {
        match self {
            Self::Tcg => scenario.processor.model(),
            // La seconda parte serve per vedere che il contatore del processore ha una frequenza fissa: QEMU lo nasconde alle macchine
            // che si potrebbero spostare su un altro computer.
            Self::Kvm => Some("host,migratable=no"),
        }
    }
}

fn check_kvm() -> Result<(), Error> {
    fs::File::options()
        .read(true)
        .write(true)
        .open(KVM_DEVICE)
        .map_err(|error| {
            format!(
                "KVM non disponibile ({KVM_DEVICE}: {error}). Vedi \"Accelerazione KVM\" in \
                 docs/development/ambiente-windows-wsl.md, oppure togli --kvm"
            )
        })?;
    Ok(())
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name).map(PathBuf::from)
}

#[derive(Debug, PartialEq, Eq)]
struct Firmware {
    code: PathBuf,
    vars: PathBuf,
}

impl Firmware {
    /// Codice e variabili devono provenire dalla stessa build, quindi si indicano insieme.
    fn locate(
        code: Option<PathBuf>,
        vars: Option<PathBuf>,
        [default_code, default_vars]: [&str; 2],
        package: &str,
    ) -> Result<Self, Error> {
        let firmware = match (code, vars) {
            (Some(code), Some(vars)) => Self { code, vars },
            (None, None) => Self {
                code: default_code.into(),
                vars: default_vars.into(),
            },
            _ => return Err("indica insieme il codice e le variabili del firmware".into()),
        };
        for file in [&firmware.code, &firmware.vars] {
            if !file.is_file() {
                return Err(format!(
                    "firmware UEFI non trovato: {}. Installa il pacchetto {package} o indica i file \
                     con --ovmf-code e --ovmf-vars",
                    file.display()
                )
                .into());
            }
        }
        Ok(firmware)
    }
}

/// Mebibyte della macchina. Il servizio grafico ne riserva 218 e la scrivania 128; un'applicazione ne occupa di solito 16.
pub(crate) fn memory(devices: Option<Devices>) -> String {
    let real_memory = desktop_memory(host_memory()).to_string();
    let memory = match devices {
        Some(Devices::Desktop(Script::Real)) => real_memory.as_str(),
        // Ne può usare fino a 4 GB, e il disco si legge attraverso la memoria.
        Some(Devices::Desktop(
            Script::Craft(crafts::VSCODIUM | crafts::BRAVE) | Script::CodeWork,
        )) => "8192",
        // Il motore vero ne occupa fino a 640, e il disco si legge attraverso la memoria. NOVA Browser non si apre se
        // non ce n'è abbastanza, qualunque motore contenga.
        Some(
            Devices::Engine { is_real: true }
            | Devices::Desktop(
                Script::Browser
                | Script::BrowserVideo
                | Script::BrowserFaults
                | Script::BrowserHistory
                | Script::BrowserHidden
                | Script::Tools,
            ),
        ) => "2048",
        // Più di un motore, uno per ogni sito.
        Some(Devices::Desktop(Script::BrowserSites | Script::BrowserReal)) => "6144",
        // La voce naturale richiede molta memoria: vedere `pagine-facoltative` in `voice/nova-voice/servizio.txt`.
        Some(Devices::Desktop(
            Script::NaturalVoice | Script::SlowVoice | Script::Craft(_) | Script::ClaudeCode,
        )) => "4096",
        // Si riempie con l'ultima finestra della prova. Se il sistema cresce, e la prova non arriva a «quasi piena» o la
        // finestra viene rifiutata, va adattata: riesce per circa sette mebibyte in più o in meno.
        Some(Devices::Desktop(Script::FullMemory)) => "977",
        // Troppo poca per il motore, che va rifiutato.
        Some(Devices::Desktop(Script::BrowserMemory)) => "1024",
        // Quanta ne ha un computer vero modesto. QEMU la occupa solo man mano che serve.
        Some(
            Devices::Windows
            | Devices::System
            | Devices::Identity
            | Devices::Permissions
            | Devices::Packages
            | Devices::KnownCards
            | Devices::Backups
            | Devices::Repairs
            | Devices::Vpn
            | Devices::Wifi
            | Devices::Repository
            | Devices::Slots(_)
            | Devices::Installed(_)
            | Devices::Repaired
            | Devices::Interaction
            | Devices::Timing
            | Devices::Components
            | Devices::Desktop(_)
            | Devices::UsbInteraction
            | Devices::HotPlug { .. }
            | Devices::Preferences
            | Devices::Portable { .. }
            | Devices::Kit
            | Devices::Blank(_)
            | Devices::Damaged(_)
            | Devices::Writings
            | Devices::SoundFault
            | Devices::Sharing { .. },
        ) => "4096",
        Some(
            Devices::Graphics
            | Devices::Applications
            | Devices::LinuxApplications
            | Devices::LinuxTools(_)
            | Devices::LinuxSound(_)
            | Devices::Engine { is_real: false }
            | Devices::Fonts
            | Devices::Restored,
        ) => "512",
        _ => "256",
    };
    memory.into()
}

/// Mebibyte della macchina di `cargo nova desktop`: 15 GiB, purché al computer ne restino 8. QEMU li occupa man mano che
/// servono.
fn desktop_memory(host: u64) -> u64 {
    host.saturating_sub(8 << 10).clamp(4 << 10, 15 << 10)
}

/// Mebibyte del computer, o zero se non si conoscono.
fn host_memory() -> u64 {
    fs::read_to_string("/proc/meminfo").map_or(0, |content| total_memory(&content))
}

fn total_memory(meminfo: &str) -> u64 {
    let total = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:")?.trim().strip_suffix(" kB"));
    total
        .and_then(|total| total.parse::<u64>().ok())
        .map_or(0, |total| total >> 10)
}

fn qemu_args(
    accelerator: Accelerator,
    code: &Path,
    vars: &Path,
    log: &Path,
    image: Option<(&Path, &Scenario)>,
) -> Result<Vec<OsString>, Error> {
    let is_old = image.is_some_and(|(_, scenario)| scenario.devices.is_old());
    let has_ps2 = image.is_none_or(|(_, scenario)| {
        matches!(scenario.devices, Devices::Ps2 | Devices::SuspendedPs2)
    });
    let mut args: Vec<OsString> = [
        "-machine",
        match (is_old, has_ps2) {
            (true, _) => "pc",
            (false, true) => "q35",
            // Altrimenti tastiera e mouse PS/2 si aggiungono ai dispositivi che ogni scenario conta e usa.
            (false, false) => "q35,i8042=off",
        },
        "-accel",
        accelerator.options(),
        // Nessun dispositivo implicito: in particolare, nessuna scheda di rete.
        "-nodefaults",
        // Il kernel lo usa per chiudere QEMU con un esito: indirizzo in kernel/nova-hal.
        "-device",
        "isa-debug-exit,iobase=0xf4,iosize=0x04",
        "-display",
        "none",
    ]
    .map(OsString::from)
    .into();
    // Solo dove il riavvio è previsto: altrove nasconderebbe un errore.
    if !image.is_some_and(|(_, scenario)| scenario.devices.restarts()) {
        args.push("-no-reboot".into());
    }
    // Senza queste parti QEMU usa il proprio firmware, che non è UEFI.
    if !is_old {
        args.push("-drive".into());
        args.push(
            format!(
                "if=pflash,format=raw,unit=0,readonly=on,file={}",
                option_value(code)?
            )
            .into(),
        );
        args.push("-drive".into());
        args.push(format!("if=pflash,format=raw,unit=1,file={}", option_value(vars)?).into());
    }
    args.push("-chardev".into());
    args.push(format!("file,id=serial0,path={}", option_value(log)?).into());
    args.push("-serial".into());
    args.push("chardev:serial0".into());
    let memory = memory(image.map(|(_, scenario)| scenario.devices));
    args.extend(["-m".into(), memory.into()]);
    if let Some((image, scenario)) = image {
        if scenario.devices.has_secure_boot() {
            // Solo il firmware può cambiare le proprie variabili, e quindi le chiavi.
            let is_protected = "driver=cfi.pflash01,property=secure,value=on";
            args.extend(["-global", is_protected].map(OsString::from));
            args.extend(["-global", "ICH9-LPC.disable_s3=1"].map(OsString::from));
        }
        if scenario.optional_data {
            // La scheda grafica esiste, ma nessuna finestra ne mostra il contenuto.
            args.extend(["-device", "VGA"].map(OsString::from));
            // Data verificata dallo scenario.
            args.extend(["-rtc", "base=2030-01-02T03:04:00"].map(OsString::from));
        }
        if matches!(
            scenario.devices,
            Devices::Desktop(_) | Devices::Blank(Medium::Encrypted)
        ) {
            // La barra mostra l'ora.
            let script = match scenario.devices {
                Devices::Desktop(script) => Some(script),
                _ => None,
            };
            args.extend(["-rtc".into(), desktop::clock(script).into()]);
        }
        args.extend(device_args(
            scenario.devices,
            Architecture::X86_64,
            vars.parent().unwrap_or(vars),
        )?);
        args.push("-smp".into());
        args.push(scenario.processors.to_string().into());
        if let Some(model) = accelerator.processor(scenario) {
            args.extend(["-cpu", model].map(OsString::from));
        }
        if scenario.devices.has_slots() {
            // Il firmware parte dal disco preparato con `installed` o `installation`.
            return Ok(args);
        }
        // Sola lettura: la prova non deve modificare l'immagine.
        args.push("-drive".into());
        args.push(
            format!(
                "if=none,id=esp,format=raw,readonly=on,file={}",
                option_value(image)?
            )
            .into(),
        );
        args.push("-device".into());
        args.push("virtio-blk-pci,drive=esp".into());
    }
    Ok(args)
}

/// Contenuto dei dischi esterni, che si collegano con [`add_usb`] o a macchina accesa.
fn add_external_disks(
    add: &mut impl FnMut(&str, String),
    directory: &Path,
    count: u32,
) -> Result<(), Error> {
    for index in 0..count {
        let path = option_value(&external::path(directory, index))?;
        let source = format!("driver=raw,node-name=esterno{index},file.driver=file");
        add("-blockdev", format!("{source},file.filename={path}"));
    }
    Ok(())
}

/// Altrimenti QEMU offre gli alloggiamenti tramite ACPI, che NOVA OS non usa.
fn add_hotplug(add: &mut impl FnMut(&str, String)) {
    let property = "ICH9-LPC.acpi-pci-hotplug-with-bridge-support=off";
    add("-global", property.into());
}

/// Un controller USB con i dispositivi indicati, dietro un collegamento tutto suo.
fn add_usb(
    add: &mut impl FnMut(&str, String),
    port: String,
    index: usize,
    devices: &[(&str, &str)],
) {
    let controller = usb::CONTROLLER;
    add("-device", port);
    add(
        "-device",
        format!("qemu-xhci,id={controller},bus=port{index}"),
    );
    for (name, kind) in devices.iter().copied() {
        add("-device", usb::attached((name, kind)));
    }
}

/// Vero se la macchina ha un'unità che limita gli accessi dei dispositivi alla memoria.
pub(crate) fn needs_isolation(devices: Devices) -> bool {
    matches!(
        devices,
        Devices::Isolated
            | Devices::Suspension
            | Devices::Reserved
            | Devices::Disks(_)
            | Devices::Network
            | Devices::RealNetwork(_)
            | Devices::Sound
            | Devices::HdaSound
            | Devices::UsbSound
            | Devices::Screens
            | Devices::Inputs
            | Devices::Usb
            | Devices::UsbDisks
            | Devices::Usb2Disks
            | Devices::Usb1
            | Devices::Usb1Disks
            | Devices::IntelUsb1
            | Devices::IntelUsb1Disks
            | Devices::ExternalDisks
            | Devices::Volume
            | Devices::Volumes(_)
            | Devices::EncryptedVolume
            | Devices::Programs
            | Devices::Shell
            | Devices::Linux
            | Devices::LinuxTerminal
            | Devices::LinuxNetwork
            | Devices::Graphics
            | Devices::System
            | Devices::Identity
            | Devices::Permissions
            | Devices::SoundFault
            | Devices::Restored
            | Devices::Packages
            | Devices::Windows
            | Devices::Interaction
            | Devices::UsbInteraction
            | Devices::HotPlug { is_isolated: true }
            | Devices::KnownCards
            | Devices::Timing
            | Devices::Components
            | Devices::Desktop(_)
            | Devices::Preferences
            | Devices::Kit
            | Devices::Sharing { .. }
            | Devices::Applications
            | Devices::Fonts
            | Devices::Writings
            | Devices::LinuxApplications
            | Devices::LinuxTools(_)
            | Devices::LinuxSound(_)
            | Devices::Repository
            | Devices::Slots(_)
            | Devices::Backups
            | Devices::Repairs
            | Devices::Engine { .. }
            | Devices::Vpn
            | Devices::Wifi
            | Devices::Installed(_)
            | Devices::Portable { is_old: false, .. }
            | Devices::Repaired
            | Devices::Blank(_)
            | Devices::Damaged(_)
    )
}

/// Su ARM64 l'unità di [`needs_isolation`] è un'opzione della macchina, vedere `arm64.rs`.
fn device_args(
    devices: Devices,
    architecture: Architecture,
    directory: &Path,
) -> Result<Vec<OsString>, Error> {
    let mut args = Vec::new();
    let is_old = devices.is_old();
    let mut add = |option: &str, mut value: String| {
        // I computer senza firmware UEFI hanno un solo bus, senza porte.
        if is_old {
            if value.starts_with("pcie-root-port,") {
                return;
            }
            if let Some(start) = value.find(",bus=port") {
                let end = value[start + 1..]
                    .find(',')
                    .map_or(value.len(), |end| start + 1 + end);
                value.replace_range(start..end, "");
            }
        }
        args.extend([option.into(), value.into()]);
    };
    if architecture == Architecture::X86_64 && !is_old && needs_isolation(devices) {
        // Va indicata prima dei dispositivi che controlla.
        add("-device", "intel-iommu,intremap=on".into());
    } else if devices == Devices::IsolatedByAmd {
        add("-device", "amd-iommu,intremap=on".into());
    }
    if devices == Devices::Reserved {
        const CARD: u8 = 0x10;
        add("-device", format!("VGA,addr={CARD:#x}"));
        // Il kernel usa l'ultima tabella, e QEMU mette questa dopo la propria.
        let table = directory.join("isolamento.bin");
        fs::write(&table, isolation_table(CARD))?;
        let table = option_value(&table)?;
        add("-acpitable", format!("sig=DMAR,rev=1,data={table}"));
    }
    // Un dispositivo virtuale rispetta l'isolamento solo con `iommu_platform`.
    let isolated = "disable-legacy=on,iommu_platform=on";
    // Solo dietro una porta PCI Express un dispositivo offre il ripristino. Ciò che si può togliere a computer acceso resta
    // fermo finché qualcuno non lo autorizza: QEMU lo dichiara per ogni porta, se non si chiede il contrario.
    let bay = |index| format!("pcie-root-port,id=port{index},chassis={}", index + 1);
    let port = |index| format!("{},hotplug=off", bay(index));
    match devices {
        Devices::None
        | Devices::Network
        | Devices::RealNetwork(_)
        | Devices::Sound
        | Devices::HdaSound => {}
        Devices::Nodes => {
            add("-smp", "sockets=2,cores=2,threads=2".into());
            for (node, processors) in ["0-3", "4-7"].into_iter().enumerate() {
                add(
                    "-object",
                    format!("memory-backend-ram,id=node{node},size=128M"),
                );
                add(
                    "-numa",
                    format!("node,nodeid={node},cpus={processors},memdev=node{node}"),
                );
            }
        }
        Devices::FirmwareScreen => add("-device", "VGA".into()),
        Devices::KernelScreen => {
            add("-device", format!("VGA,id={}", screen::CARD));
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::Screens => {
            add("-device", port(0));
            add(
                "-device",
                format!(
                    "virtio-gpu-pci,{isolated},bus=port0,id={},max_outputs=2,xres=1280,yres=800",
                    screen::CARD
                ),
            );
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
            let trace = option_value(&screen::trace(directory))?;
            add(
                "-trace",
                format!("enable=virtio_gpu_update_cursor,file={trace}"),
            );
            for head in 0..2 {
                let path = option_value(&screen::path(directory, head))?;
                let card = screen::CARD;
                add("-vnc", format!("unix:{path},display={card},head={head}"));
            }
        }
        Devices::Inputs => {
            let kinds = ["keyboard", "mouse", "tablet", "multitouch"];
            for (index, kind) in (0..).zip(kinds) {
                add("-device", port(index));
                let device = format!("virtio-{kind}-pci,{isolated},bus=port{index}");
                add("-device", device);
            }
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::Ps2 | Devices::SuspendedPs2 => {
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::Usb
        | Devices::Usb1
        | Devices::UsbDisks
        | Devices::Usb2Disks
        | Devices::Usb1Disks
        | Devices::IntelUsb1
        | Devices::IntelUsb1Disks => {
            if !matches!(devices, Devices::Usb | Devices::Usb1 | Devices::IntelUsb1) {
                for index in 0..disk::COUNT {
                    let path = option_value(&disk::path(directory, index))?;
                    let source = disk::source(index, &path, true);
                    add("-blockdev", format!("{source},cache.no-flush=on"));
                }
            }
            match devices {
                Devices::Usb => add_usb(&mut add, port(0), 0, &usb::DEVICES),
                Devices::UsbDisks => add_usb(&mut add, port(0), 0, &usb::DISK_DEVICES),
                _ => {
                    let (controller, devices) = match devices {
                        Devices::Usb1 => (usb::oldest_controller(), usb::DEVICES),
                        Devices::Usb1Disks => (usb::oldest_controller(), usb::DISK_DEVICES),
                        Devices::IntelUsb1 => (usb::oldest_intel_controller(), usb::DEVICES),
                        Devices::IntelUsb1Disks => {
                            (usb::oldest_intel_controller(), usb::DISK_DEVICES)
                        }
                        _ => (usb::old_controller(), usb::DISK_DEVICES),
                    };
                    add("-device", controller);
                    for device in devices {
                        add("-device", usb::attached(device));
                    }
                }
            }
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::UsbSound => {
            add_usb(&mut add, port(0), 0, &usb::SOUND_DEVICES);
            for index in 0..usb::HEADPHONES.len() {
                let path = option_value(&sound::played_by_headphones(directory, index))?;
                add("-audiodev", play_to(&format!("cuffie{index}"), &path));
            }
            let path = option_value(&sound::played(directory))?;
            add("-audiodev", play_to("audio0", &path));
            add("-device", port(1));
            add(
                "-device",
                format!(
                    "virtio-sound-pci,{isolated},bus=port1,audiodev=audio0,streams=1,vectors=4"
                ),
            );
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::Portable { .. } => {
            let path = option_value(&disk::path(directory, 0))?;
            let source = "driver=raw,node-name=disco0,file.driver=file,cache.no-flush=on";
            add("-blockdev", format!("{source},file.filename={path}"));
            let inner = "driver=null-co,size=16777216,read-zeroes=on,node-name=interno";
            add("-blockdev", inner.into());
            if devices.is_old() {
                add(
                    "-device",
                    "virtio-blk-pci,disable-legacy=on,drive=interno".into(),
                );
                add("-device", usb::old_controller());
                for device in portable::DEVICES {
                    // Come dal menu di avvio: da solo questo firmware prova soltanto il primo disco.
                    let first = if device == usb::SYSTEM {
                        ",bootindex=1"
                    } else {
                        ""
                    };
                    add("-device", usb::attached(device) + first);
                }
            } else {
                for place in portable::UNUSED {
                    for function in 0..8 {
                        let position = format!("addr={place:#x}.{function},multifunction=on");
                        add("-device", format!("pci-testdev,{position}"));
                    }
                }
                add("-device", port(1));
                add(
                    "-device",
                    format!("virtio-blk-pci,{isolated},bus=port1,drive=interno"),
                );
                add_usb(&mut add, port(0), 0, &portable::DEVICES);
            }
            let card = screen::CARD;
            add("-device", format!("VGA,id={card}"));
            let path = option_value(&screen::path(directory, 0))?;
            add("-vnc", format!("unix:{path},display={card}"));
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::ExternalDisks => {
            add_external_disks(&mut add, directory, external::COUNT)?;
            add_usb(&mut add, port(0), 0, &external::DEVICES);
            let control = option_value(&qmp::path(directory))?;
            add("-qmp", format!("unix:{control},server=on,wait=off"));
        }
        Devices::Direct
        | Devices::Isolated
        | Devices::Suspension
        | Devices::IsolatedByAmd
        | Devices::Reserved => {
            if devices == Devices::Suspension {
                let control = option_value(&qmp::path(directory))?;
                add("-qmp", format!("unix:{control},server=on,wait=off"));
            }
            let options = if devices == Devices::Direct {
                "disable-legacy=on"
            } else {
                isolated
            };
            add("-device", port(0));
            for bus in ["port0", "pcie.0"] {
                add("-device", format!("virtio-rng-pci,{options},bus={bus}"));
            }
        }
        Devices::Disks(_)
        | Devices::Volume
        | Devices::Volumes(_)
        | Devices::EncryptedVolume
        | Devices::Programs
        | Devices::Shell
        | Devices::Linux
        | Devices::LinuxTerminal
        | Devices::LinuxNetwork
        | Devices::Graphics
        | Devices::System
        | Devices::Identity
        | Devices::Permissions
        | Devices::SoundFault
        | Devices::Restored
        | Devices::Packages
        | Devices::Windows
        | Devices::Interaction
        | Devices::UsbInteraction
        | Devices::HotPlug { .. }
        | Devices::KnownCards
        | Devices::Backups
        | Devices::Repairs
        | Devices::Engine { .. }
        | Devices::Vpn
        | Devices::Wifi
        | Devices::Timing
        | Devices::Components
        | Devices::Desktop(_)
        | Devices::Preferences
        | Devices::Kit
        | Devices::Sharing { .. }
        | Devices::Applications
        | Devices::Fonts
        | Devices::Writings
        | Devices::LinuxApplications
        | Devices::LinuxTools(_)
        | Devices::LinuxSound(_)
        | Devices::Repository
        | Devices::Slots(_)
        | Devices::Installed(_)
        | Devices::Repaired
        | Devices::Blank(_)
        | Devices::Damaged(_) => {
            let is_test = matches!(devices, Devices::Disks(_));
            let count = if is_test {
                disk::COUNT
            } else if matches!(
                devices,
                Devices::Damaged(_)
                    | Devices::Blank(
                        Medium::Window | Medium::Voice | Medium::Encrypted | Medium::OldWindow
                    )
            ) {
                3
            } else if devices.has_medium() {
                2
            } else {
                1
            };
            let is_sata = is_old && devices.has_medium()
                || matches!(
                    devices,
                    Devices::Disks(Interface::Sata)
                        | Devices::Installed(Interface::Sata)
                        | Devices::Desktop(Script::Suspension(Interface::Sata))
                );
            if matches!(devices, Devices::HotPlug { .. } | Devices::KnownCards) {
                // Il sistema è su un disco che si può togliere, e un altro viene prima.
                let index = hotplug::OTHER_DISK;
                add("-device", bay(index));
                let other = "driver=null-co,size=16777216,read-zeroes=on,node-name=altro";
                add("-blockdev", other.into());
                add(
                    "-device",
                    format!("nvme,serial=altro,bus=port{index},drive=altro"),
                );
                add("-device", bay(0));
            } else if !is_sata {
                for index in 0..count {
                    add("-device", port(index));
                }
            }
            if is_old {
                add("-device", "ahci,id=sata".into());
            }
            for index in 0..count {
                let path = option_value(&disk::path(directory, index))?;
                let source = if is_test {
                    disk::source(index, &path, !is_sata)
                } else {
                    format!(
                        "driver=raw,node-name=disco{index},file.driver=file,file.filename={path}"
                    )
                };
                // I dischi sono temporanei: QEMU non deve attendere la scrittura su quello del computer, che
                // sotto carico può superare i 5 secondi concessi dal driver.
                add("-blockdev", format!("{source},cache.no-flush=on"));
                // Il disco del sistema non deve essere il primo: va riconosciuto dal contenuto.
                let slot = if devices.has_medium() {
                    count - 1 - index
                } else {
                    index
                };
                let kind = match devices {
                    // Con 2^8 pagine accetta le stesse richieste del disco VirtIO.
                    Devices::Disks(Interface::Nvme) if index == 0 => "nvme,serial=prova,mdts=8",
                    Devices::Installed(Interface::Nvme)
                    | Devices::Desktop(Script::Suspension(Interface::Nvme)) => "nvme,serial=prova",
                    Devices::Volumes(Interface::Nvme) => {
                        "nvme,serial=prova,logical_block_size=4096,physical_block_size=4096"
                    }
                    _ if is_sata => "ide-hd",
                    _ => &format!("virtio-blk-pci,{isolated}"),
                };
                let has_usb2 = is_old || devices == Devices::Installed(Interface::Usb2);
                let is_system = matches!(
                    devices,
                    Devices::Installed(Interface::Usb | Interface::Usb2)
                );
                let is_usb =
                    is_system || index == 1 && (is_old || devices == Devices::Blank(Medium::Usb));
                let bus = match (is_sata, is_old) {
                    (true, true) => "sata.",
                    (true, false) => "ide.",
                    _ => "port",
                };
                let mut device = if is_usb {
                    // Il controller occupa il posto del disco.
                    let controller = if has_usb2 {
                        usb::old_controller()
                    } else {
                        format!("qemu-xhci,id={},bus={bus}{slot}", usb::CONTROLLER)
                    };
                    add("-device", controller);
                    let other = "driver=null-co,size=16777216,read-zeroes=on,node-name=altra";
                    add("-blockdev", other.into());
                    let bus = format!("bus={}.0", usb::CONTROLLER);
                    add("-device", format!("usb-storage,{bus},drive=altra"));
                    let (name, system) = usb::SYSTEM;
                    if is_system {
                        // Il firmware parte solo dalla chiavetta: il disco interno è vuoto.
                        let inner = "driver=null-co,size=16777216,read-zeroes=on,node-name=interno";
                        add("-blockdev", inner.into());
                        add(
                            "-device",
                            format!("virtio-blk-pci,{isolated},drive=interno"),
                        );
                        format!("{system},{bus},id={name}")
                    } else {
                        format!("usb-storage,{bus},drive=disco{index},id=unita{index}")
                    }
                } else {
                    format!("{kind},bus={bus}{slot},drive=disco{index},id=unita{index}")
                };
                if is_old && index != 1 {
                    // Il firmware tradizionale prova solo il primo: vedere `installation::start_from_disk`.
                } else if devices.has_medium() {
                    // Il firmware prova prima il disco, poi il supporto.
                    write!(device, ",bootindex={index}")?;
                }
                add("-device", device);
            }
            if is_test
                || matches!(
                    devices,
                    Devices::Installed(Interface::Usb | Interface::Usb2)
                )
            {
                let control = option_value(&qmp::path(directory))?;
                add("-qmp", format!("unix:{control},server=on,wait=off"));
            }
        }
    }
    let screens = match devices {
        Devices::Sharing { screens } => screens,
        _ => 1,
    };
    let is_used = matches!(
        devices,
        Devices::Interaction
            | Devices::UsbInteraction
            | Devices::HotPlug { .. }
            | Devices::Timing
            | Devices::Components
            | Devices::Writings
            | Devices::Desktop(_)
            | Devices::Kit
            | Devices::Blank(_)
            | Devices::Damaged(_)
            | Devices::Sharing { .. }
    );
    if is_used || matches!(devices, Devices::Windows | Devices::Preferences) {
        let card = screen::CARD;
        if is_old && !devices.has_assistant() {
            // Lo schermo del firmware, come in un computer vero: nessun driver conosce la sua scheda. Lì però il puntatore
            // fa parte dell'immagine, e una prova con il mouse non potrebbe confrontarla.
            add("-device", format!("VGA,id={card},xres=1280,yres=800"));
        } else if matches!(screens, 0 | 3) {
            add("-device", format!("VGA,id={card}"));
            if screens == 3 {
                add("-device", port(9));
                add(
                    "-device",
                    format!("virtio-gpu-pci,{isolated},bus=port9,max_outputs={screens}"),
                );
            }
        } else {
            add("-device", port(9));
            add(
                "-device",
                format!(
                    "virtio-gpu-pci,{isolated},bus=port9,id={card},max_outputs={screens},xres=1280,yres=800"
                ),
            );
        }
        let control = option_value(&qmp::path(directory))?;
        add("-qmp", format!("unix:{control},server=on,wait=off"));
    }
    let external = match devices {
        Devices::Backups => Some((backups::COUNT, &backups::DEVICES[..])),
        Devices::Repairs => Some((repairs::COUNT, &repairs::DEVICES[..])),
        _ => None,
    };
    if let Some((count, devices)) = external {
        add_external_disks(&mut add, directory, count)?;
        add_usb(&mut add, port(10), 10, devices);
        let control = option_value(&qmp::path(directory))?;
        add("-qmp", format!("unix:{control},server=on,wait=off"));
    }
    if devices == Devices::KnownCards {
        add_external_disks(&mut add, directory, 3)?;
        add_hotplug(&mut add);
        for index in known_cards::PORTS {
            add("-device", bay(index));
        }
        add("-netdev", network::echo(known_cards::NETWORK));
        add("-device", known_cards::network_card());
        let control = option_value(&qmp::path(directory))?;
        add("-qmp", format!("unix:{control},server=on,wait=off"));
    }
    if is_used {
        let kinds: &[&str] = match devices {
            Devices::UsbInteraction | Devices::HotPlug { .. } => &[],
            // Con una posizione assoluta la finestra di QEMU non deve catturare il mouse.
            Devices::Desktop(Script::Real) => &["keyboard", "tablet"],
            Devices::Interaction
            | Devices::Components
            | Devices::Desktop(_)
            | Devices::Blank(
                Medium::Window | Medium::Voice | Medium::Encrypted | Medium::OldWindow,
            )
            | Devices::Damaged(Medium::Window | Medium::Encrypted) => {
                &["keyboard", "mouse", "multitouch"]
            }
            _ => &["keyboard", "mouse"],
        };
        if devices == Devices::UsbInteraction {
            add_external_disks(&mut add, directory, external::COUNT)?;
            let headphones = usb::HEADPHONES[0];
            let path = option_value(&sound::played_by_headphones(directory, 0))?;
            add("-audiodev", play_to(headphones.0, &path));
            let devices = [&usb::DEVICES[..], &external::DEVICES, &[headphones]].concat();
            add_usb(&mut add, port(10), 10, &devices);
        }
        if matches!(devices, Devices::HotPlug { .. }) {
            add_external_disks(&mut add, directory, external::COUNT)?;
            let path = option_value(&sound::played(directory))?;
            add("-audiodev", play_to(hotplug::SOUND, &path));
            let network = network::echo(hotplug::NETWORK);
            add("-netdev", network);
            add_hotplug(&mut add);
            for index in hotplug::PORTS {
                add("-device", bay(index));
            }
        }
        if devices == Devices::Desktop(Script::Cards) {
            add_external_disks(&mut add, directory, 1)?;
            add("-netdev", network::echo(hotplug::NETWORK));
            add_hotplug(&mut add);
            for index in hotplug::CARD_PORTS {
                add("-device", bay(index));
            }
        }
        if devices == Devices::Desktop(Script::Files) {
            add_external_disks(&mut add, directory, 2)?;
            let devices = [external::DEVICES[0], external::UNREADABLE];
            add_usb(&mut add, port(13), 13, &devices);
        }
        if matches!(
            devices,
            Devices::Damaged(Medium::Window | Medium::Encrypted)
        ) {
            add_external_disks(&mut add, directory, 1)?;
            add_usb(&mut add, port(13), 13, &external::DEVICES);
        }
        if devices == Devices::Desktop(Script::Copies) {
            add_external_disks(&mut add, directory, 1)?;
            add_usb(&mut add, port(13), 13, &backups::DEVICES[..1]);
        }
        if devices == Devices::Desktop(Script::Repairs) {
            let disks = &repairs::DEVICES[..repairs::IN_WINDOW];
            add_external_disks(&mut add, directory, disks.len() as u32)?;
            add_usb(&mut add, port(13), 13, disks);
        }
        if devices == Devices::Desktop(Script::SharedClipboard) {
            for (option, value) in host_text::devices(&host_text::path(directory))? {
                add(option, value);
            }
        }
        for (index, kind) in (10..).zip(kinds) {
            add("-device", port(index));
            let mut device = format!("virtio-{kind}-pci,{isolated},bus=port{index}");
            if *kind == "mouse" {
                // Anche lo schermo tattile accetta i pulsanti, e altrimenti li riceve l'ultimo pronto.
                write!(device, ",display={}", screen::CARD)?;
            }
            add("-device", device);
        }
        let trace = option_value(&screen::trace(directory))?;
        add(
            "-trace",
            format!("enable=virtio_gpu_update_cursor,file={trace}"),
        );
        for head in 0..if screens == 2 { 2 } else { 1 } {
            let path = option_value(&screen::path(directory, head))?;
            let card = screen::CARD;
            add("-vnc", format!("unix:{path},display={card},head={head}"));
        }
    }
    if matches!(
        devices,
        Devices::Network
            | Devices::RealNetwork(_)
            | Devices::LinuxNetwork
            | Devices::LinuxApplications
            | Devices::LinuxTools(_)
            | Devices::LinuxSound(_)
            | Devices::Permissions
            | Devices::Restored
            | Devices::Vpn
            | Devices::Wifi
            | Devices::Repository
            | Devices::Slots(Second::Published)
            | Devices::Desktop(
                Script::Craft(crafts::SOUNDCRAFT)
                    | Script::Controls
                    | Script::Network
                    | Script::Vpn
                    | Script::Wifi
                    | Script::NetworkTime
                    | Script::Names
                    | Script::Updates
                    | Script::Search
                    | Script::Store
                    | Script::Tools
                    | Script::Heard
                    | Script::Quiet
                    | Script::Real
                    | Script::Layout
                    | Script::Suspension(_)
                    | Script::Browser
                    | Script::BrowserSites
                    | Script::BrowserReal
                    | Script::BrowserHidden
                    | Script::BrowserPasswords
                    | Script::BrowserVideo
                    | Script::Craft(crafts::BRAVE)
            )
            | Devices::Portable { .. }
    ) {
        // `restrict` esclude ogni contatto con la rete del computer: risponde solo QEMU. `cat` rimanda
        // indietro ciò che riceve. Il suo indirizzo e quello della scheda sono anche in
        // userland/nova-test-program, `network.rs`. Per i permessi, i programmi per Linux e la pagina
        // della rete risponde invece la rete simulata da questo programma, che offre anche i nomi.
        let network = if matches!(devices, Devices::Network | Devices::RealNetwork(_)) {
            network::echo("rete0")
        } else if matches!(devices, Devices::Repository | Devices::Slots(_)) {
            // Per ogni connessione QEMU avvia di nuovo questo programma, che risponde con un file.
            let program = std::env::current_exe()?;
            let folder = volume::repository_path(directory);
            let command = format!("'{}' respond '{}'", program.display(), folder.display());
            let command = option_value(Path::new(&command))?;
            format!("user,id=rete0,restrict=on,guestfwd=tcp:10.0.2.100:80-cmd:{command}")
        } else if matches!(
            devices,
            Devices::Desktop(Script::Real) | Devices::Portable { is_open: true, .. }
        ) {
            // Chi lo usa deve poter provare la rete.
            local_store::network(directory)?
        } else if matches!(devices, Devices::Desktop(_) | Devices::Portable { .. })
            && !matches!(
                devices,
                Devices::Desktop(
                    Script::Network
                        | Script::Store
                        | Script::Search
                        | Script::Vpn
                        | Script::Wifi
                        | Script::NetworkTime
                        | Script::Names
                        | Script::BrowserSites
                        | Script::BrowserReal
                        | Script::BrowserHidden
                        | Script::BrowserPasswords
                        | Script::BrowserVideo
                        | Script::Craft(crafts::BRAVE)
                )
            )
        {
            // Basta un indirizzo, che assegna QEMU.
            "user,id=rete0,restrict=on".into()
        } else {
            let path = option_value(&network::path(directory))?;
            // Con la scrivania i comandi ci sono già.
            if !matches!(devices, Devices::Desktop(_)) {
                let control = option_value(&qmp::path(directory))?;
                add("-qmp", format!("unix:{control},server=on,wait=off"));
            }
            format!("stream,id=rete0,server=off,addr.type=unix,addr.path={path}")
        };
        add("-netdev", network);
        if devices == Devices::Desktop(Script::Browser) {
            let path = option_value(&volume::network_dump(directory))?;
            add(
                "-object",
                format!("filter-dump,id=ascolto,netdev=rete0,file={path}"),
            );
        }
        let card = match devices {
            Devices::RealNetwork(card) => card.into(),
            // La sceglie `drivers/nova-simulated-radio`.
            _ if devices.has_radio() => "igb".into(),
            _ if devices.is_old() => "rtl8139".into(),
            _ => format!("virtio-net-pci,{isolated}"),
        };
        // Una scheda PCI non entra in una porta PCI Express.
        let bus = if card == "rtl8139" {
            ""
        } else {
            add("-device", port(8));
            "bus=port8,"
        };
        add(
            "-device",
            format!(
                "{card},{bus}netdev=rete0,id={},mac=52:54:00:4e:4f:56,romfile=",
                network::CARD
            ),
        );
        if devices == Devices::Wifi {
            // Chi si collega ritrova ciò che ha inviato.
            let network = "user,id=cavo,restrict=on,guestfwd=tcp:10.0.2.100:7-cmd:cat";
            add("-netdev", network.into());
            add("-device", port(9));
            let card = format!("virtio-net-pci,{isolated},bus=port9,netdev=cavo");
            let address = "mac=52:54:00:4e:4f:57,romfile=";
            add("-device", format!("{card},id={},{address}", wifi::CARD));
        }
    }
    if has_sound(devices) {
        let path = option_value(&sound::played(directory))?;
        add("-audiodev", play_to("audio0", &path));
        // Senza try-poll=off QEMU legge il file senza pause, e non resta tempo per altro.
        add(
            "-audiodev",
            format!(
                "alsa,id=audio1,in.dev={0},out.dev={0},in.try-poll=off,out.try-poll=off,{1},{2}",
                sound::DEVICE,
                sound_format("in"),
                sound_format("out")
            ),
        );
        // La prima scheda ha una sola uscita; la seconda un'uscita e un ingresso.
        // Ogni coda ha il proprio interrupt.
        // Dopo le porte di schermo, tastiera, mouse e tocco, se ci sono.
        let first = if is_used { SOUND_PORT } else { 9 };
        for (index, streams) in [1, 2].into_iter().enumerate() {
            let bus = first + index as u32;
            add("-device", port(bus));
            if devices == Devices::HdaSound {
                // Con un proprio orologio QEMU perde l'inizio di un suono dopo una pausa.
                let codec = ["hda-output", "hda-duplex"][index];
                add(
                    "-device",
                    format!("ich9-intel-hda,id=hda{index},bus=port{bus}"),
                );
                add(
                    "-device",
                    format!("{codec},bus=hda{index}.0,audiodev=audio{index},use-timer=off"),
                );
                continue;
            }
            add(
                "-device",
                format!(
                    "virtio-sound-pci,{isolated},bus=port{bus},audiodev=audio{index},\
                     streams={streams},vectors=4"
                ),
            );
        }
    }
    Ok(args)
}

/// Lo stesso formato dei programmi: QEMU non converte nulla.
fn sound_format(side: &str) -> String {
    format!("{side}.frequency=48000,{side}.channels=2,{side}.format=s16")
}

/// Uscita audio che scrive in un file.
fn play_to(name: &str, path: &str) -> String {
    let format = sound_format("out");
    format!("wav,id={name},path={path},timer-period=2000,{format}")
}

fn has_sound(devices: Devices) -> bool {
    matches!(
        devices,
        Devices::Sound
            | Devices::HdaSound
            | Devices::Permissions
            | Devices::SoundFault
            | Devices::Kit
            | Devices::Restored
            | Devices::LinuxSound(_)
            | Devices::Blank(Medium::Voice)
            | Devices::Desktop(
                Script::Controls
                    | Script::Sounds
                    | Script::Heard
                    | Script::Quiet
                    | Script::Voice
                    | Script::NaturalVoice
                    | Script::SlowVoice
                    | Script::Layout
                    | Script::BrowserVideo
                    | Script::Suspension(_)
                    | Script::Vpn
                    | Script::Wifi
                    | Script::Updates
                    | Script::Search
                    | Script::FileChoice
                    | Script::Craft(crafts::BRAVE)
            )
    )
}

/// Contenuto della tabella ACPI che descrive l'unità Intel di QEMU. Riserva alla scheda grafica `card` un'area libera e
/// una che si trova nella memoria del sistema, come farebbe un firmware difettoso.
fn isolation_table(card: u8) -> Vec<u8> {
    const REGISTERS: u64 = 0xfed9_0000;
    const AREAS: [(u64, u64); 2] = [(0xfe00_0000, 0xfe00_1fff), (0x100_0000, 0x100_0fff)];
    // Indirizzi di 39 bit e controllo degli interrupt.
    let mut table = vec![38, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    // Un'unità per tutti i dispositivi.
    table.extend([0, 0, 16, 0, 1, 0, 0, 0]);
    table.extend(REGISTERS.to_le_bytes());
    for (start, last) in AREAS {
        table.extend([1, 0, 32, 0, 0, 0, 0, 0]);
        table.extend(start.to_le_bytes());
        table.extend(last.to_le_bytes());
        table.extend([1, 8, 0, 0, 0, 0, card, 0]);
    }
    table
}

/// Nelle opzioni di QEMU la virgola separa i campi: in un valore va raddoppiata.
pub(crate) fn option_value(path: &Path) -> Result<String, Error> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("il percorso non è UTF-8 valido: {}", path.display()))?;
    Ok(text.replace(',', ",,"))
}

/// Avvia il sistema in una finestra e attende che venga chiuso. `directory` contiene il disco, che resta.
pub(crate) fn open(
    options: &DesktopOptions,
    scenario: &Scenario,
    image: &Path,
    directory: &Path,
) -> Result<(), Error> {
    let log = image.with_extension("log");
    let sound = pulse_server(
        env::var("PULSE_SERVER").ok().as_deref(),
        env::var("XDG_RUNTIME_DIR").ok().as_deref(),
    )
    .filter(|path| UnixStream::connect(path).is_ok())
    .map(|path| option_value(&path))
    .transpose()?;
    if sound.is_none() {
        println!("Non trovo l'audio di questo computer: NOVA OS resta in silenzio.");
    }
    let window = is_gtk(&options.display)
        .then(|| window_settings(directory, env::var_os("XDG_DATA_DIRS")))
        .transpose()?;
    // Una presa non può stare nelle cartelle di Windows, e il suo percorso dev'essere corto.
    let sockets = WorkDir::create()?;
    let clipboard = host_text::path(&sockets.0);
    let is_shared = scenario.devices.has_host_text();
    let windows = is_shared.then(host_text::Windows::start).flatten();
    if is_shared && windows.is_none() {
        println!("NOVA OS e questo computer hanno appunti separati: si condividono solo in WSL.");
    }
    let text = windows.as_ref().map(|_| host_text::devices(&clipboard));
    let text = text.transpose()?;
    let changes = |command: &mut Command, args: Vec<OsString>| {
        command.envs(window.into_iter().flatten());
        let mut args = for_a_person(args, &options.display, sound.as_deref());
        let text = text.into_iter().flatten();
        args.extend(text.flat_map(|(option, value)| [option.into(), value.into()]));
        args
    };
    let image = Some((image, scenario));
    let mut qemu = start_in(&options.vm, directory, &log, image, changes)?;
    if let Some(windows) = windows {
        host_text::share(&clipboard, windows)?;
    }
    let status = qemu.0.wait()?;
    if status.success() {
        return Ok(());
    }
    Err(format!("QEMU è terminato ({status}){}", log_tail(&read_log(&log)?)).into())
}

fn is_gtk(display: &str) -> bool {
    display.split(',').next() == Some("gtk")
}

/// Con `gtk` la finestra partirebbe da 640x480, e il sistema si adatterebbe a quella misura. QEMU non ha un'opzione per
/// cambiarla: la dà un tema, uguale a quello normale tranne che per la dimensione minima. Restituisce le variabili
/// d'ambiente che lo scelgono.
fn window_settings(
    directory: &Path,
    data: Option<OsString>,
) -> Result<[(&'static str, OsString); 2], Error> {
    const THEME: &str = "NovaOS";
    const CONTENT: &str = "@import url(\"resource:///org/gtk/libgtk/theme/Adwaita/gtk-contained.css\");\n\
                           window notebook { min-width: 1280px; min-height: 800px; }\n";
    let root = path::absolute(directory.join("finestra"))?;
    let folder = root.join("themes").join(THEME).join("gtk-3.0");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("gtk.css"), CONTENT)?;
    // Senza la variabile valgono queste due cartelle, che contengono anche icone e tipi di file.
    let data = data
        .filter(|data| !data.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut folders = root.into_os_string();
    folders.push(":");
    folders.push(data);
    Ok([("GTK_THEME", THEME.into()), ("XDG_DATA_DIRS", folders)])
}

/// Dove risponde il servizio audio del computer, PulseAudio o PipeWire. WSL ne indica uno proprio. QEMU non parte se glielo
/// si chiede e non c'è.
fn pulse_server(server: Option<&str>, runtime: Option<&str>) -> Option<PathBuf> {
    match server {
        Some(server) => server.strip_prefix("unix:").map(PathBuf::from),
        None => Some(Path::new(runtime?).join("pulse/native")),
    }
}

/// Le prove osservano lo schermo da sole: una persona ha bisogno di una finestra, dell'ora vera, di sentire e di poter
/// riavviare. `sound` è la presa del servizio audio: senza indicarla QEMU ne cerca uno avviato sullo stesso sistema, che
/// in WSL non c'è, e si ferma.
fn for_a_person(args: Vec<OsString>, display: &str, sound: Option<&str>) -> Vec<OsString> {
    let mut kept = Vec::new();
    let mut args = args.into_iter();
    while let Some(option) = args.next() {
        match option.to_str() {
            Some("-no-reboot") => {}
            Some("-display" | "-rtc" | "-vnc" | "-trace" | "-qmp") => drop(args.next()),
            _ => kept.push(option),
        }
    }
    kept.extend(["-display", display, "-rtc", "base=utc"].map(OsString::from));
    if let Some(server) = sound {
        let port = format!(
            "pcie-root-port,id=port{SOUND_PORT},chassis={},hotplug=off",
            SOUND_PORT + 1
        );
        let card = format!(
            "virtio-sound-pci,disable-legacy=on,iommu_platform=on,bus=port{SOUND_PORT},audiodev=casse,streams=1,\
             vectors=4"
        );
        let output = format!(
            "pa,id=casse,server=unix:{server},out.frequency=48000,out.channels=2,out.format=s16"
        );
        let args = ["-audiodev", &output, "-device", &port, "-device", &card];
        kept.extend(args.map(OsString::from));
    }
    kept
}

fn wait_for_firmware(mut qemu: Qemu, log: &Path, timeout: Duration) -> Result<(), Error> {
    let started = Instant::now();
    loop {
        // Lo stato si legge prima del log, per non perdere le ultime righe di un processo concluso.
        let exit = qemu.0.try_wait()?;
        let output = read_log(log)?;
        if output
            .windows(FIRMWARE_READY.len())
            .any(|window| window == FIRMWARE_READY)
        {
            return Ok(());
        }
        if let Some(status) = exit {
            return Err(format!(
                "QEMU è terminato prima dell'avvio del firmware ({status}){}",
                log_tail(&output)
            )
            .into());
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "il firmware non si è avviato entro {} secondi{}",
                timeout.as_secs(),
                log_tail(&output)
            )
            .into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Attende che la macchina si spenga. Dopo un controllo fallito le lascia solo il tempo di scrivere che cosa è successo.
fn wait_for_shutdown(
    mut qemu: Qemu,
    log: &Path,
    timeout: Duration,
    check: Option<&Check>,
) -> Result<ExitStatus, Error> {
    const LAST_MESSAGES: Duration = Duration::from_secs(5);
    let started = Instant::now();
    let mut timeout = timeout;
    let mut has_failed = false;
    loop {
        if let Some(status) = qemu.0.try_wait()? {
            return Ok(status);
        }
        if !has_failed && check.is_some_and(Check::has_failed) {
            has_failed = true;
            timeout = timeout.min(started.elapsed() + LAST_MESSAGES);
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "la macchina non si è spenta entro {} secondi{}",
                timeout.as_secs(),
                log_tail(&read_log(log)?)
            )
            .into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Avvia la macchina e la ferma appena sulla seriale sono comparsi i messaggi attesi, nell'ordine indicato. Fallisce se
/// compare quello vietato, anche poco dopo.
pub(crate) fn expect_messages(
    options: &VmOptions,
    directory: &Path,
    log: &Path,
    image: (&Path, &Scenario),
    expected: &[&str],
    forbidden: &str,
) -> Result<(), Error> {
    /// Un avvio che non si è fermato prosegue entro questo tempo.
    const AFTER: Duration = Duration::from_secs(5);
    match fs::remove_file(log) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let mut qemu = start_in(options, directory, log, Some(image), |_, args| args)?;
    let started = Instant::now();
    let mut found = None;
    loop {
        let exit = qemu.0.try_wait()?;
        let output = read_log(log)?;
        let text = plain(&output);
        if text.contains(forbidden) {
            return Err(format!("è comparso \"{forbidden}\"{}", log_tail(&output)).into());
        }
        let mut rest = Some(text.as_str());
        for message in expected {
            rest = rest.and_then(|rest| Some(rest.split_once(message)?.1));
        }
        if rest.is_some() {
            let found = *found.get_or_insert_with(Instant::now);
            if exit.is_some() || found.elapsed() >= AFTER {
                return Ok(());
            }
        }
        if let Some(status) = exit {
            return Err(format!("QEMU è terminato ({status}){}", log_tail(&output)).into());
        }
        if found.is_none() && started.elapsed() >= options.timeout {
            return Err(format!(
                "messaggi {expected:?} assenti dopo {} secondi{}",
                options.timeout.as_secs(),
                log_tail(&output)
            )
            .into());
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Testo della seriale, senza le sequenze con cui il firmware sposta il cursore. Tornando a sinistra si va a capo.
pub(crate) fn plain(output: &[u8]) -> String {
    let source = String::from_utf8_lossy(output);
    let mut parts = source.split("\u{1b}[");
    let mut text: String = parts.next().unwrap_or_default().into();
    for part in parts {
        let end = part.find(|character: char| character.is_ascii_alphabetic());
        let (command, rest) = part.split_at(end.map_or(part.len(), |end| end + 1));
        if command.ends_with(";01H") && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(rest);
    }
    text.retain(|character| character == '\n' || !character.is_control());
    text
}

/// Come [`plain`], da un file.
pub(crate) fn readable_log(log: &Path) -> Result<String, Error> {
    Ok(plain(&read_log(log)?))
}

fn read_log(log: &Path) -> io::Result<Vec<u8>> {
    match fs::read(log) {
        // QEMU crea il file dopo l'avvio.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

fn log_tail(output: &[u8]) -> String {
    let text = plain(output);
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return ". La seriale è vuota".into();
    }
    let tail = &lines[lines.len().saturating_sub(LOG_TAIL_LINES)..];
    format!(". Ultime righe della seriale:\n{}", tail.join("\n"))
}

/// Processo QEMU, chiuso in ogni caso all'uscita: OVMF senza immagine non termina da solo.
struct Qemu(Child);

impl Drop for Qemu {
    fn drop(&mut self) {
        // Se il processo è già terminato non resta nulla da chiudere.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Cartella temporanea della singola esecuzione, eliminata all'uscita.
struct WorkDir(PathBuf);

impl WorkDir {
    fn create() -> Result<Self, Error> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = env::temp_dir().join(Self::name(nanos));
        // create_dir fallisce se il percorso esiste già, quindi non si riusano cartelle altrui.
        fs::create_dir(&path)
            .map_err(|error| format!("impossibile creare {}: {error}", path.display()))?;
        Ok(Self(path))
    }

    /// Gli scenari in parallelo hanno lo stesso numero di processo e possono leggere la stessa ora: li
    /// distingue un contatore.
    fn name(nanos: u128) -> String {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        format!("nova-vm-{}-{nanos}-{count}", process::id())
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "avviso: impossibile eliminare {}: {error}",
                self.0.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_gets_most_of_the_memory() {
        let host = |mebibytes: u64| {
            total_memory(&format!(
                "MemTotal:       {} kB\nMemFree: 1 kB\n",
                mebibytes << 10
            ))
        };
        assert_eq!(desktop_memory(host(31 << 10)), 15 << 10);
        assert_eq!(desktop_memory(host(16 << 10)), 8 << 10);
        assert_eq!(desktop_memory(host(8 << 10)), 4 << 10);
        assert_eq!(desktop_memory(total_memory("")), 4 << 10);
    }

    #[test]
    fn cursor_movements_are_not_text() {
        let output =
            b"\x1b[2J\x1b[01;01H\x1b[=3hSt\x1b[01;02Ha\x1b[01;03Hto\r\n\x1b[02;01H\x1b[02;01Hfine";
        assert_eq!(plain(output), "\nStato\nfine");
        assert_eq!(plain(b"testo\x1b[2"), "testo");
    }

    #[test]
    fn runs_started_at_the_same_time_use_different_directories() {
        assert_ne!(WorkDir::name(1), WorkDir::name(1));
    }

    fn locate(code: Option<&str>, vars: Option<&str>) -> Result<Firmware, Error> {
        Firmware::locate(
            code.map(PathBuf::from),
            vars.map(PathBuf::from),
            [UBUNTU_OVMF_CODE, UBUNTU_OVMF_VARS],
            "ovmf",
        )
    }

    #[test]
    fn firmware_files_must_be_given_together() {
        let error = locate(Some("code.fd"), None).unwrap_err();
        assert!(error.to_string().contains("insieme"));
        assert!(locate(None, Some("vars.fd")).is_err());
    }

    #[test]
    fn missing_firmware_is_reported_with_its_path() {
        let error = locate(Some("manca-code.fd"), Some("manca-vars.fd")).unwrap_err();
        assert!(error.to_string().contains("manca-code.fd"));
    }

    #[test]
    fn qemu_gets_read_only_code_and_no_default_devices() {
        let args = qemu_args(
            Accelerator::Tcg,
            Path::new("a,b.fd"),
            Path::new("vars.fd"),
            Path::new("log"),
            None,
        )
        .unwrap();
        assert!(args.contains(&"-nodefaults".into()));
        assert!(args.contains(&"if=pflash,format=raw,unit=0,readonly=on,file=a,,b.fd".into()));
        assert!(args.contains(&"if=pflash,format=raw,unit=1,file=vars.fd".into()));
        assert!(!args.iter().any(|arg| arg == "virtio-blk-pci,drive=esp"));
    }

    #[test]
    fn image_is_attached_read_only() {
        let path = Path::new("x");
        let args = qemu_args(
            Accelerator::Tcg,
            path,
            path,
            path,
            Some((Path::new("nova.img"), &crate::scenario::DEFAULT)),
        )
        .unwrap();
        assert!(
            args.contains(&"if=none,id=esp,format=raw,readonly=on,file=nova.img".into()),
            "{args:?}"
        );
    }

    #[test]
    fn kvm_is_optional_and_never_replaces_a_specific_processor() {
        for scenario in crate::scenario::ALL {
            assert_eq!(Accelerator::choose(false, Some(scenario)), Accelerator::Tcg);
            // Il processore del computer di prova non esegue il kernel per ARM64.
            let is_emulated =
                scenario.processor.is_specific() || scenario.program == Program::Arm64Kernel;
            let expected = if is_emulated {
                Accelerator::Tcg
            } else {
                Accelerator::Kvm
            };
            assert_eq!(Accelerator::choose(true, Some(scenario)), expected);
        }
        assert_eq!(Accelerator::choose(true, None), Accelerator::Kvm);

        let path = Path::new("x");
        let image = Some((path, &crate::scenario::DEFAULT));
        let args = qemu_args(Accelerator::Kvm, path, path, path, image).unwrap();
        assert!(args.contains(&"kvm,kernel-irqchip=split".into()));
        assert!(args.contains(&"host,migratable=no".into()));
    }

    #[test]
    fn a_person_hears_the_system_only_when_the_computer_can_play() {
        let path = |server, runtime| pulse_server(server, runtime);
        let wsl = Some(PathBuf::from("/mnt/wslg/PulseServer"));
        assert_eq!(path(Some("unix:/mnt/wslg/PulseServer"), Some("/run")), wsl);
        assert_eq!(path(None, Some("/run")), Some("/run/pulse/native".into()));
        assert_eq!(path(Some("tcp:computer"), Some("/run")), None);
        assert_eq!(path(None, None), None);
        let args = |sound| for_a_person(vec!["-no-reboot".into()], "sdl", sound);
        assert!(!args(None).contains(&"-audiodev".into()));
        let args = args(Some("/mnt/wslg/PulseServer"));
        let output = args.iter().position(|arg| arg == "-audiodev").unwrap() + 1;
        let output = args[output].to_str().unwrap();
        assert!(output.starts_with("pa,id=casse,server=unix:/mnt/wslg/PulseServer,"));
    }

    #[test]
    fn the_window_opens_large_without_hiding_the_other_folders() {
        assert!(is_gtk("gtk") && is_gtk("gtk,zoom-to-fit=on"));
        assert!(!is_gtk("sdl") && !is_gtk("vnc=:1"));
        let directory = WorkDir::create().unwrap();
        for (data, expected) in [
            (None, ":/usr/local/share:/usr/share"),
            (Some(""), ":/usr/local/share:/usr/share"),
            (Some("/altro"), ":/altro"),
        ] {
            let [(_, theme), (_, folders)] =
                window_settings(&directory.0, data.map(OsString::from)).unwrap();
            let folders = folders.to_str().unwrap();
            let own = Path::new(folders.strip_suffix(expected).unwrap());
            let file = own.join("themes").join(theme).join("gtk-3.0/gtk.css");
            assert!(fs::read_to_string(file).unwrap().contains("1280px"));
        }
    }

    #[test]
    fn all_messages_are_required_in_order() {
        let scenario = &crate::scenario::DEFAULT;
        let complete = format!("BdsDxe\r\n{}\r\n", scenario.messages.join("\r\n"));
        assert!(check_messages(scenario, complete.as_bytes()).is_ok());

        let mut reversed = scenario.messages.to_vec();
        reversed.reverse();
        let reversed = reversed.join("\r\n");
        for output in ["", scenario.messages[0], &reversed] {
            assert!(
                check_messages(scenario, output.as_bytes()).is_err(),
                "{output}"
            );
        }
    }

    #[test]
    fn log_tail_removes_terminal_sequences() {
        assert!(!log_tail(b"\x1b[2Jriga\r\n").contains(['\x1b', '\r']));
    }

    #[test]
    fn log_tail_keeps_only_the_last_lines() {
        let log: String = (0..50).map(|line| format!("riga {line}\n")).collect();
        let tail = log_tail(log.as_bytes());
        assert!(tail.contains("riga 49") && tail.contains("riga 30"));
        assert!(!tail.contains("riga 29"));
        assert!(log_tail(b"").contains("vuota"));
    }
}
