//! Prove del kernel per ARM64, sulla macchina `virt` di QEMU con firmware UEFI.
//!
//! Il kernel è lo stesso di x86-64, compilato per un altro processore. Il programma iniziale non è ancora
//! disponibile: questi scenari provano le singole parti del sistema.

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::Error;
use crate::desktop;
use crate::scenario::{Devices, Processor, Scenario};
use crate::vm::{memory, needs_isolation, option_value};

/// Inizio del nome degli scenari. Il kernel riceve il resto, uguale a quello della stessa prova su x86-64.
pub(crate) const PREFIX: &str = "arm64-";

/// Percorsi del pacchetto `qemu-efi-aarch64` di Ubuntu 24.04.
pub(crate) const UBUNTU_FIRMWARE: [&str; 2] = [
    "/usr/share/AAVMF/AAVMF_CODE.fd",
    "/usr/share/AAVMF/AAVMF_VARS.fd",
];
/// Variabili di ambiente con cui indicarne altri.
pub(crate) const FIRMWARE_VARIABLES: [&str; 2] =
    ["NOVA_ARM64_FIRMWARE_CODE", "NOVA_ARM64_FIRMWARE_VARS"];

/// Eseguibile di QEMU, dal pacchetto `qemu-system-arm`.
pub(crate) fn qemu() -> OsString {
    env::var_os("NOVA_QEMU_ARM64").unwrap_or_else(|| "qemu-system-aarch64".into())
}

/// Vero se QEMU per ARM64 è installato.
pub(crate) fn is_available() -> bool {
    Command::new(qemu())
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Opzioni di QEMU per avviare `image`, senza i dispositivi della prova.
pub(crate) fn qemu_args(
    code: &Path,
    vars: &Path,
    log: &Path,
    image: &Path,
    scenario: &Scenario,
) -> Result<Vec<OsString>, Error> {
    let flash = |unit, options, file: &Path| -> Result<String, Error> {
        let file = option_value(file)?;
        Ok(format!(
            "if=pflash,format=raw,unit={unit}{options},file={file}"
        ))
    };
    let mut args = Vec::new();
    let mut add = |name: &str, value: String| args.extend([name.into(), value.into()]);
    let mut machine = String::from("virt,gic-version=3");
    if scenario.processor == Processor::Modern {
        // Il firmware e il kernel partono al livello di eccezione 2, come su molti computer reali.
        machine.push_str(",virtualization=on");
    }
    if needs_isolation(scenario.devices) {
        machine.push_str(",iommu=smmuv3");
    }
    add("-machine", machine);
    add("-accel", "tcg".into());
    let model = match scenario.processor {
        // Senza le protezioni recenti, ma al sicuro da Meltdown.
        Processor::Old => "cortex-a72",
        Processor::ExposedArm => "a64fx",
        // Un processore esistente, con le protezioni che il kernel usa.
        _ => "cortex-a76",
    };
    add("-cpu", model.into());
    add("-smp", scenario.processors.to_string());
    add("-m", memory(Some(scenario.devices)));
    add("-display", "none".into());
    // Il kernel la usa per chiudere QEMU con un esito, vedere kernel/nova-hal.
    add("-semihosting-config", "enable=on,target=native".into());
    add("-drive", flash(0, ",readonly=on", code)?);
    add("-drive", flash(1, "", vars)?);
    add(
        "-chardev",
        format!("file,id=serial0,path={}", option_value(log)?),
    );
    add("-serial", "chardev:serial0".into());
    if scenario.optional_data {
        // Uno schermo semplice, che il firmware sa usare.
        add("-device", "ramfb".into());
        // Data verificata dallo scenario.
        add("-rtc", "base=2030-01-02T03:04:00".into());
    }
    if let Devices::Desktop(_) = scenario.devices {
        // La barra mostra l'ora.
        add("-rtc", desktop::CLOCK.into());
    }
    // Altrimenti il firmware parte dal disco preparato con `installed` o `installation`.
    if !scenario.devices.has_slots() {
        let image = option_value(image)?;
        let drive = format!("if=none,id=esp,format=raw,readonly=on,file={image}");
        add("-drive", drive);
        add("-device", "virtio-blk-pci,drive=esp".into());
    }
    args.push("-nodefaults".into());
    // Solo dove il riavvio è previsto: altrove nasconderebbe un errore.
    if !scenario.devices.restarts() {
        args.push("-no-reboot".into());
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{ALL, Program};

    #[test]
    fn arm64_scenarios_have_the_prefix_and_supported_devices() {
        for scenario in ALL {
            let is_arm64 = scenario.program == Program::Arm64Kernel;
            assert_eq!(
                scenario.name.starts_with(PREFIX),
                is_arm64,
                "{}",
                scenario.name
            );
            // La macchina `virt` non ha i dispositivi integrati dei PC.
            assert!(
                !is_arm64 || !matches!(scenario.devices, Devices::Ps2 | Devices::Nodes),
                "{}",
                scenario.name
            );
        }
    }

    #[test]
    fn qemu_cannot_change_the_firmware_or_the_image() {
        let scenario = crate::scenario::find("arm64-processori").unwrap();
        let path = Path::new;
        let args = qemu_args(
            path("a,b.fd"),
            path("vars.fd"),
            path("log"),
            path("i.img"),
            scenario,
        );
        let args = args.unwrap();
        for expected in [
            "if=pflash,format=raw,unit=0,readonly=on,file=a,,b.fd",
            "if=pflash,format=raw,unit=1,file=vars.fd",
            "if=none,id=esp,format=raw,readonly=on,file=i.img",
            "-nodefaults",
            "4",
        ] {
            assert!(args.contains(&expected.into()), "{expected}: {args:?}");
        }
    }
}
