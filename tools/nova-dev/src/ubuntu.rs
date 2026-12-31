//! Scarica e verifica i programmi di Ubuntu per ARM64, che il computer di chi sviluppa di solito non ha.
//!
//! Vengono dalla versione iniziale di Ubuntu 24.04, che l'archivio conserva senza modifiche. Restano in `target/nova/`:
//! servono solo alle prove e non entrano nel sistema.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, image, limine};

const ARCHIVE: &str = "https://ports.ubuntu.com/ubuntu-ports/pool/main";

/// Percorso nell'archivio e impronta di ogni pacchetto.
const PACKAGES: [(&str, &str); 9] = [
    (
        "g/glibc/libc6_2.39-0ubuntu8_arm64.deb",
        "04d7cb73e608b41713b63ef915577f7f5d75e95b1b33174e82e05687fdb6cfaf",
    ),
    (
        "g/gcc-14/libgcc-s1_14-20240412-0ubuntu1_arm64.deb",
        "bb1c262f2ac9aeb357d3344a06f22f1057306694f6200896775a03ecced08b13",
    ),
    (
        "d/dash/dash_0.5.12-6ubuntu5_arm64.deb",
        "ff6f0bbd178f02160f3b1de49650b2d9686aace1ac7bf14f85201f8502f1df20",
    ),
    (
        "c/coreutils/coreutils_9.4-3ubuntu6_arm64.deb",
        "6a49cb31be2c0d5403da0c675a5b3af9e7b2461b2d4c6a0e243f1627bed9cc81",
    ),
    (
        "b/bash/bash_5.2.21-2ubuntu4_arm64.deb",
        "1cb8aa182b8124a5304b5d5cf24300e295c9f6ff22a2565fcecae686c0492f09",
    ),
    (
        "l/less/less_590-2ubuntu2_arm64.deb",
        "e3952081e47f611e911484d5ed1e620cafbc89a22219f54af6307bb46338d6f3",
    ),
    (
        "n/nano/nano_7.2-2build1_arm64.deb",
        "865f7492f8bf39e820d3d42a19cda18e5120aec67ff9bcb9a26ddb5cb9e87413",
    ),
    (
        "n/ncurses/libtinfo6_6.4+20240113-1ubuntu2_arm64.deb",
        "e8d06277be81d0f6e7d49ce796a477a9fc88e755bf3048e0afe44fc14a310b72",
    ),
    (
        "n/ncurses/libncursesw6_6.4+20240113-1ubuntu2_arm64.deb",
        "b301f776112fadae74852adb953e9b3f8ce5f896a4b927a916b402e51d8b08a9",
    ),
];

/// Cartella con i file di tutti i pacchetti, nella disposizione di Ubuntu. Scarica solo ciò che manca o è alterato.
pub(crate) fn arm64(output: &Path) -> Result<PathBuf, Error> {
    let folder = output.join("ubuntu-arm64");
    let root = folder.join("radice");
    let mut is_new = !root.is_dir();
    fs::create_dir_all(&folder)?;
    for (path, hash) in PACKAGES {
        let name = path.rsplit('/').next().unwrap_or(path);
        let file = folder.join(name);
        if file.is_file() && limine::sha256(&file)? == hash {
            continue;
        }
        eprintln!("Scarico {name}, per le prove di ARM64");
        // Prende il nome definitivo solo dopo il controllo.
        let partial = file.with_extension("parziale");
        limine::download(&format!("{ARCHIVE}/{path}"), &partial)?;
        limine::verify(&partial, hash)?;
        fs::rename(&partial, &file)?;
        is_new = true;
    }
    if is_new {
        // Prima a parte: un'estrazione interrotta non deve sembrare completa.
        let partial = folder.join("parziale");
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir(&partial)?;
        for (path, _) in PACKAGES {
            let name = path.rsplit('/').next().unwrap_or(path);
            image::execute(
                Command::new("dpkg-deb")
                    .arg("--extract")
                    .arg(folder.join(name))
                    .arg(&partial),
            )?;
        }
        if root.exists() {
            fs::remove_dir_all(&root)?;
        }
        fs::rename(&partial, &root)?;
    }
    Ok(root)
}
