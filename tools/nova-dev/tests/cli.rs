//! Prove dell'eseguibile completo. QEMU è sostituito da `fake-qemu.sh`: il firmware reale si
//! verifica a mano con `cargo nova vm`.

#![allow(
    clippy::unwrap_used,
    reason = "allow-unwrap-in-tests non copre le funzioni di supporto dei test"
)]

use std::process::Command;

fn nova_dev() -> Command {
    Command::new(env!("CARGO_BIN_EXE_nova-dev"))
}

#[test]
fn unknown_command_exits_with_usage() {
    let output = nova_dev().arg("avvia").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Uso: cargo nova"));
}

#[cfg(unix)]
mod vm {
    use std::fs;
    use std::path::Path;
    use std::process::Output;

    use super::nova_dev;

    /// Esegue `vm` con il finto QEMU e controlla che non restino file temporanei.
    fn run(behavior: &str) -> Output {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(behavior);
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        let temp = dir.join("tmp");
        fs::create_dir_all(&temp).unwrap();
        let (code, vars) = (dir.join("code.fd"), dir.join("vars.fd"));
        fs::write(&code, "originale").unwrap();
        fs::write(&vars, "originale").unwrap();

        let output = nova_dev()
            .args(["vm", "--timeout", "2", "--ovmf-code"])
            .arg(&code)
            .arg("--ovmf-vars")
            .arg(&vars)
            .env(
                "NOVA_QEMU",
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-qemu.sh"),
            )
            .env("FAKE_QEMU", behavior)
            .env("TMPDIR", &temp)
            .output()
            .unwrap();

        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(&vars).unwrap(), "originale");
        output
    }

    #[test]
    fn succeeds_when_the_firmware_starts() {
        let output = run("avvio");
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn fails_when_the_firmware_never_starts() {
        let output = run("attesa");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("entro 2 secondi"), "{stderr}");
        assert!(stderr.contains("altro testo"), "{stderr}");
    }

    #[test]
    fn fails_when_qemu_exits_early() {
        let output = run("uscita");
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("terminato prima"), "{stderr}");
    }
}
