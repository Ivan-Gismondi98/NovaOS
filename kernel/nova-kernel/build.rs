//! Passa al linker la disposizione in memoria del kernel.

fn main() {
    let architecture = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let folder = env!("CARGO_MANIFEST_DIR");
    let script = format!("{folder}/{architecture}.ld");
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rustc-link-arg-bins=-T{script}");
}
