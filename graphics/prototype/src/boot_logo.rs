//! Converte il simbolo di NOVA nell'immagine che il kernel mostra all'avvio.
//!
//! Il kernel non contiene un interprete SVG: riceve pixel già sovrapposti allo sfondo.

use std::path::Path;

use resvg::usvg;
use tiny_skia::{Color, Pixmap, Transform};

pub const SIDE: u32 = 256;
/// Uguale a `BACKGROUND` in `kernel/nova-boot-screen`.
const BACKGROUND: [u8; 3] = [0x05, 0x08, 0x12];

/// Tre byte per pixel, riga per riga, senza intestazione.
pub fn render() -> Result<Vec<u8>, String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/branding/logo/simbolo.svg");
    let fail = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let source = std::fs::read_to_string(&path).map_err(|error| fail(&error))?;
    let (options, resolvers) = (usvg::Options::default(), usvg::Resolvers::default());
    let tree = usvg::Tree::from_str(&source, &options, &resolvers).map_err(|error| fail(&error))?;

    let mut pixmap = Pixmap::new(SIDE, SIDE).ok_or("dimensione non valida")?;
    let [red, green, blue] = BACKGROUND;
    pixmap.fill(Color::from_rgba8(red, green, blue, 255));
    // Conta il disegno e non il margine del file, così il simbolo risulta centrato.
    let bounds = tree.root().abs_bounding_box().ok_or("il simbolo è vuoto")?;
    let scale = SIDE as f32 / bounds.width().max(bounds.height());
    let start = |start: f32, length: f32| (SIDE as f32 - length * scale) / 2.0 - start * scale;
    let transform = Transform::from_row(
        scale,
        0.0,
        0.0,
        scale,
        start(bounds.x(), bounds.width()),
        start(bounds.y(), bounds.height()),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let pixels = pixmap.data().as_chunks::<4>().0;
    Ok(pixels
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_kernel_uses_the_current_logo() {
        let used = include_bytes!("../../../kernel/nova-boot-screen/assets/simbolo.rgb");
        let current = super::render().unwrap();
        assert_eq!(used.len(), current.len());
        let widest = used.iter().zip(&current).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(
            widest <= Some(2),
            "rigenerare il file con il comando `logo-avvio`"
        );
    }
}
