//! Passa al linker la disposizione in memoria del kernel.

fn main() {
    let architecture = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let folder = env!("CARGO_MANIFEST_DIR");
    let script = format!("{folder}/{architecture}.ld");
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rustc-link-arg-bins=-T{script}");
    if architecture == "aarch64" {
        // Come su x86-64, dove è predefinito: il loader sceglie la posizione del kernel.
        println!("cargo:rustc-link-arg-bins=-pie");
        println!("cargo:rustc-link-arg-bins=--no-dynamic-linker");
        // La libreria di base ha indirizzi anche nei dati costanti: li corregge il loader, prima di proteggerli.
        println!("cargo:rustc-link-arg-bins=-znotext");
    }
}
