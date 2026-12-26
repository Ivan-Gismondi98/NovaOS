//! Cartella con sfondi, icone e logo.

use std::path::PathBuf;

/// Variabile con la cartella da usare al posto di quella del repository: serve dove il repository non
/// c'è, cioè su NOVA OS.
pub const VARIABLE: &str = "NOVA_RISORSE";

pub(crate) fn path(relative: &str) -> PathBuf {
    let root = std::env::var_os(VARIABLE).map_or_else(
        || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design")),
        PathBuf::from,
    );
    root.join(relative)
}
