//! Icone dei file.

/// Icona di un file per il suo tipo, che si riconosce dal nome.
#[must_use]
pub fn file_icon(name: &str) -> &'static str {
    let name = name.to_lowercase();
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("txt" | "md" | "csv" | "log") => "file-text",
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp") => "file-image",
        Some("zip" | "tar" | "gz" | "xz" | "zst" | "7z") => "archive",
        _ => "file",
    }
}
