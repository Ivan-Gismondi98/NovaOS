//! Passa al linker la disposizione in memoria dei programmi, e mette nel driver il programma della scheda.

use std::path::PathBuf;
use std::{env, fs, io};

/// Percorso del file di Realtek. Lo indica `cargo nova` quando prepara un sistema per un computer vero.
const FIRMWARE: &str = "NOVA_RTL8821C_FIRMWARE";

fn main() -> io::Result<()> {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../userland/nova-rt/x86_64.ld"
    );
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rustc-link-arg-bins=-T{script}");

    println!("cargo:rerun-if-env-changed={FIRMWARE}");
    let content = match env::var_os(FIRMWARE) {
        Some(path) => {
            let path = PathBuf::from(path);
            println!("cargo:rerun-if-changed={}", path.display());
            fs::read(path)?
        }
        // Il driver si compila lo stesso, e all'avvio dice che cosa gli manca.
        None => Vec::new(),
    };
    let folder = env::var_os("OUT_DIR").ok_or(io::ErrorKind::NotFound)?;
    fs::write(PathBuf::from(folder).join("rtw8821c_fw.bin"), content)
}
