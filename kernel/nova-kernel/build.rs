//! Passa al linker la disposizione in memoria del kernel.

fn main() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/x86_64.ld");
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rustc-link-arg-bins=-T{script}");
}
