//! Gli stessi script si eseguono con bash e con brush: i risultati devono coincidere.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const BRUSH: &str = env!("CARGO_BIN_EXE_brush");
const BASH: &str = "/usr/bin/bash";

/// Cartella nuova con una copia degli script, che vi scrivono i propri file.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(folder.join("script")).unwrap();
    for file in fs::read_dir("tests/script").unwrap() {
        let file = file.unwrap();
        fs::write(
            folder.join("script").join(file.file_name()),
            fs::read(file.path()).unwrap(),
        )
        .unwrap();
    }
    fs::copy("tests/differenze.sh", folder.join("differenze.sh")).unwrap();
    folder
}

fn run(shell: &str, folder: &Path, script: &str) -> String {
    let output = Command::new(shell)
        .arg(script)
        .current_dir(folder)
        .env_clear()
        .envs([("PATH", "/usr/bin"), ("LC_ALL", "C.UTF-8")])
        .env("SHELL_DI_PROVA", shell)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    format!("{text}stato {:?}", output.status.code())
}

#[test]
fn scripts_give_the_results_of_bash() {
    let [bash, brush] = ["bash", "brush"].map(folder);
    let mut count = 0;
    for file in fs::read_dir("tests/script").unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".sh") {
            let script = format!("script/{name}");
            let expected = run(BASH, &bash, &script);
            assert_eq!(run(BRUSH, &brush, &script), expected, "{name}");
            count += 1;
        }
    }
    assert!(count >= 8, "{count}");
}

#[test]
fn known_differences_are_still_those() {
    let expected = fs::read_to_string("tests/differenze.txt").unwrap();
    let script = "differenze.sh";
    let found = run(BRUSH, &folder("differenze-brush"), script);
    assert_eq!(found, format!("{expected}stato Some(0)"));
    let bash = run(BASH, &folder("differenze-bash"), script);
    for (line, reference) in expected.lines().zip(bash.lines()) {
        assert_ne!(line, reference, "ora coincidono");
    }
}

#[test]
fn a_missing_script_is_reported() {
    let output = Command::new(BRUSH).arg("assente.sh").output().unwrap();
    assert_eq!(output.status.code(), Some(127));
    assert!(output.stdout.is_empty() && !output.stderr.is_empty());
}
