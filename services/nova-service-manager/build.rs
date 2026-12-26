//! Passa al linker la disposizione in memoria dei programmi.

fn main() {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../userland/nova-rt/x86_64.ld"
    );
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rustc-link-arg-bins=-T{script}");
}
