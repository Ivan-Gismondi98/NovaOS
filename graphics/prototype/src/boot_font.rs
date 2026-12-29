//! Prepara i caratteri con cui il kernel scrive sullo schermo se l'avvio si interrompe.
//!
//! Il kernel non contiene un interprete di caratteri: riceve quanto ogni punto è coperto, da 0 a 255.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, fontdb};

/// Come in `kernel/nova-boot-screen/src/text.rs`.
pub const WIDTH: usize = 10;
pub const HEIGHT: usize = 20;
/// ASCII stampabile e Latin-1, senza i codici di controllo.
pub fn characters() -> impl Iterator<Item = char> {
    (' '..='~').chain('\u{a0}'..='ÿ')
}

/// La larghezza di Noto Sans Mono è sei decimi del corpo.
const SIZE: f32 = WIDTH as f32 / 0.6;

const FONT: &[u8] = include_bytes!("../../rusty-terminal/assets/NotoSansMono.ttf");

/// Un carattere dopo l'altro, riga per riga, un byte per punto.
pub fn render() -> Vec<u8> {
    let mut database = fontdb::Database::new();
    database.load_font_data(FONT.to_vec());
    let family = database
        .faces()
        .find_map(|face| Some(face.families.first()?.0.clone()))
        .unwrap_or_default();
    let mut fonts = FontSystem::new_with_locale_and_db("it".into(), database);
    let mut cache = SwashCache::new();
    let mut result = Vec::new();
    for character in characters() {
        let mut cell = [0_u8; WIDTH * HEIGHT];
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(SIZE, HEIGHT as f32));
        let attributes = Attrs::new().family(Family::Name(&family));
        buffer.set_text(&character.to_string(), &attributes, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut fonts, false);
        let white = Color::rgb(255, 255, 255);
        buffer.draw(&mut fonts, &mut cache, white, |x, y, _, _, color| {
            let place = usize::try_from(x).ok().zip(usize::try_from(y).ok());
            if let Some((x, y)) = place.filter(|(x, y)| *x < WIDTH && *y < HEIGHT) {
                let point = &mut cell[y * WIDTH + x];
                *point = (*point).max(color.a());
            }
        });
        result.extend(cell);
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_kernel_uses_the_current_font() {
        let used = include_bytes!("../../../kernel/nova-boot-screen/assets/caratteri.bin");
        assert!(
            used[..] == super::render()[..],
            "rigenerare il file con il comando `caratteri-avvio`"
        );
    }
}
