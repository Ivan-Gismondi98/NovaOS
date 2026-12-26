//! Comandi Cargo eseguiti da `check`, `build` e `test`.

use std::ffi::OsString;
use std::process::Command;

use crate::Error;

type CargoArgs = &'static [&'static str];

// Kernel, programmi di NOVA OS e programma UEFI non girano su Linux: si controllano e si compilano a
// parte, ciascuno per il proprio target.
const TEST_ARGS: CargoArgs = &[
    "test",
    "--workspace",
    "--exclude",
    "nova-kernel",
    "--exclude",
    "nova-uefi-app",
    "--exclude",
    "nova-rt",
    "--exclude",
    "nova-program",
    "--exclude",
    "nova-test-program",
    "--exclude",
    "nova-service-manager",
    "--exclude",
    "nova-service",
    "--exclude",
    "nova-audit",
    "--exclude",
    "nova-identity",
    "--exclude",
    "nova-identity-client",
    "--exclude",
    "nova-permission-engine",
    "--exclude",
    "nova-permissions-client",
    "--exclude",
    "nova-secrets-client",
    "--exclude",
    "nova-secrets-service",
    "--exclude",
    "nova-driver",
    "--exclude",
    "nova-device-manager",
    "--exclude",
    "nova-random-driver",
    "--exclude",
    "nova-block-client",
    "--exclude",
    "nova-disk-driver",
    "--exclude",
    "nova-storage",
    "--exclude",
    "nova-volume-manager",
    "--exclude",
    "nova-system",
    "--locked",
];
pub(crate) const BUILD_KERNEL: CargoArgs = &[
    "build",
    "--package",
    "nova-kernel",
    "--package",
    "nova-test-program",
    "--package",
    "nova-service-manager",
    "--package",
    "nova-service",
    "--package",
    "nova-audit",
    "--package",
    "nova-identity",
    "--package",
    "nova-identity-client",
    "--package",
    "nova-permission-engine",
    "--package",
    "nova-permissions-client",
    "--package",
    "nova-secrets-client",
    "--package",
    "nova-secrets-service",
    "--package",
    "nova-driver",
    "--package",
    "nova-device-manager",
    "--package",
    "nova-random-driver",
    "--package",
    "nova-disk-driver",
    "--package",
    "nova-storage",
    "--package",
    "nova-volume-manager",
    "--package",
    "nova-system",
    "--target",
    "x86_64-unknown-none",
    "--locked",
];
pub(crate) const BUILD_UEFI: CargoArgs = &[
    "build",
    "--package",
    "nova-uefi-app",
    "--target",
    "x86_64-unknown-uefi",
    "--locked",
];

pub(crate) const CHECK: &[CargoArgs] = &[
    &["fmt", "--all", "--check"],
    &[
        "clippy",
        "--workspace",
        "--exclude",
        "nova-kernel",
        "--exclude",
        "nova-uefi-app",
        "--exclude",
        "nova-rt",
        "--exclude",
        "nova-program",
        "--exclude",
        "nova-test-program",
        "--exclude",
        "nova-service-manager",
        "--exclude",
        "nova-service",
        "--exclude",
        "nova-audit",
        "--exclude",
        "nova-identity",
        "--exclude",
        "nova-identity-client",
        "--exclude",
        "nova-permission-engine",
        "--exclude",
        "nova-permissions-client",
        "--exclude",
        "nova-secrets-client",
        "--exclude",
        "nova-secrets-service",
        "--exclude",
        "nova-driver",
        "--exclude",
        "nova-device-manager",
        "--exclude",
        "nova-random-driver",
        "--exclude",
        "nova-block-client",
        "--exclude",
        "nova-disk-driver",
        "--exclude",
        "nova-storage",
        "--exclude",
        "nova-volume-manager",
        "--exclude",
        "nova-system",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    &[
        "clippy",
        "--package",
        "nova-kernel",
        "--package",
        "nova-rt",
        "--package",
        "nova-program",
        "--package",
        "nova-test-program",
        "--package",
        "nova-service-manager",
        "--package",
        "nova-service",
        "--package",
        "nova-audit",
        "--package",
        "nova-identity",
        "--package",
        "nova-identity-client",
        "--package",
        "nova-permission-engine",
        "--package",
        "nova-permissions-client",
        "--package",
        "nova-secrets-client",
        "--package",
        "nova-secrets-service",
        "--package",
        "nova-driver",
        "--package",
        "nova-device-manager",
        "--package",
        "nova-random-driver",
        "--package",
        "nova-block-client",
        "--package",
        "nova-disk-driver",
        "--package",
        "nova-storage",
        "--package",
        "nova-volume-manager",
        "--package",
        "nova-system",
        "--target",
        "x86_64-unknown-none",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    &[
        "clippy",
        "--package",
        "nova-uefi-app",
        "--target",
        "x86_64-unknown-uefi",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    TEST_ARGS,
];
pub(crate) const BUILD: &[CargoArgs] = &[
    &[
        "build",
        "--workspace",
        "--exclude",
        "nova-kernel",
        "--exclude",
        "nova-uefi-app",
        "--exclude",
        "nova-rt",
        "--exclude",
        "nova-program",
        "--exclude",
        "nova-test-program",
        "--exclude",
        "nova-service-manager",
        "--exclude",
        "nova-service",
        "--exclude",
        "nova-audit",
        "--exclude",
        "nova-identity",
        "--exclude",
        "nova-identity-client",
        "--exclude",
        "nova-permission-engine",
        "--exclude",
        "nova-permissions-client",
        "--exclude",
        "nova-secrets-client",
        "--exclude",
        "nova-secrets-service",
        "--exclude",
        "nova-driver",
        "--exclude",
        "nova-device-manager",
        "--exclude",
        "nova-random-driver",
        "--exclude",
        "nova-block-client",
        "--exclude",
        "nova-disk-driver",
        "--exclude",
        "nova-storage",
        "--exclude",
        "nova-volume-manager",
        "--exclude",
        "nova-system",
        "--locked",
    ],
    BUILD_KERNEL,
    BUILD_UEFI,
];
pub(crate) const TEST: &[CargoArgs] = &[TEST_ARGS];

/// Cargo imposta CARGO quando avvia lo strumento: così si usa la stessa toolchain.
pub(crate) fn command() -> Command {
    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo")))
}

/// Esegue i comandi in ordine e si ferma al primo che fallisce.
pub(crate) fn run_all(commands: &[CargoArgs]) -> Result<(), Error> {
    for args in commands {
        let line = args.join(" ");
        eprintln!("> cargo {line}");
        let status = command()
            .args(*args)
            .status()
            .map_err(|error| format!("impossibile avviare cargo: {error}"))?;
        if !status.success() {
            return Err(format!("`cargo {line}` non riuscito ({status})").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_runs_the_same_checks() {
        let workflow = include_str!("../../../.github/workflows/ci.yml");
        let ci: Vec<&str> = workflow
            .lines()
            .filter_map(|line| line.trim().strip_prefix("run: cargo "))
            // `cargo nova scenarios` avvia QEMU, in un lavoro a parte.
            .filter(|command| !command.starts_with("nova "))
            .collect();
        let local: Vec<String> = CHECK.iter().map(|args| args.join(" ")).collect();
        assert_eq!(ci, local);
    }
}
