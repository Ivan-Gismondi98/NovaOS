//! Comandi Cargo eseguiti da `check`, `build` e `test`.

use std::ffi::OsString;
use std::process::Command;

use crate::Error;

type CargoArgs = &'static [&'static str];

const TEST_ARGS: CargoArgs = &["test", "--workspace", "--locked"];

pub(crate) const CHECK: &[CargoArgs] = &[
    &["fmt", "--all", "--check"],
    &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    TEST_ARGS,
];
pub(crate) const BUILD: &[CargoArgs] = &[&["build", "--workspace", "--locked"]];
pub(crate) const TEST: &[CargoArgs] = &[TEST_ARGS];

/// Esegue i comandi in ordine e si ferma al primo che fallisce.
pub(crate) fn run_all(commands: &[CargoArgs]) -> Result<(), Error> {
    // Cargo imposta CARGO quando avvia lo strumento: così si usa la stessa toolchain.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));

    for args in commands {
        let line = args.join(" ");
        eprintln!("> cargo {line}");
        let status = Command::new(&cargo)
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
            .collect();
        let local: Vec<String> = CHECK.iter().map(|args| args.join(" ")).collect();
        assert_eq!(ci, local);
    }
}
