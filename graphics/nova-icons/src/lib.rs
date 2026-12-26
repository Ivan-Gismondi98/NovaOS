//! Icone SVG convertite alla dimensione richiesta e conservate.

#![forbid(unsafe_code)]

mod table;

use std::collections::HashMap;

use nova_renderer::Icons;
use nova_theme::{Color, FolderColors};
use resvg::usvg;
use tiny_skia::{Pixmap, Transform};

use crate::table::{APPLICATIONS, LOGO, PLACES, SMALL_APPLICATIONS, SMALL_SYSTEM, SYSTEM, Table};

/// Colori scritti nei sorgenti delle cartelle, sostituiti con quelli del tema.
const FOLDER_SOURCE: [&str; 3] = ["#49B3FD", "#526CFA", "#2F8FF5"];

/// Immagini conservate: ridimensionare una finestra o cambiare tema non deve riempire la memoria.
const MAX_IMAGES: usize = 256;

type Key = (&'static str, u32, Option<Color>, [Color; 3]);

pub struct IconStore {
    folder: [Color; 3],
    cache: HashMap<Key, Pixmap>,
}

impl IconStore {
    pub fn new(folder: FolderColors) -> Self {
        Self {
            folder: [folder.top, folder.bottom, folder.tab],
            cache: HashMap::new(),
        }
    }

    fn render(&self, name: &str, size: u32, color: Option<Color>) -> Result<Pixmap, String> {
        // Le varianti semplificate valgono fino alla dimensione per cui sono disegnate.
        let tables: &[Table] = match (color.is_some(), size) {
            (true, ..=18) => &[SMALL_SYSTEM, SYSTEM],
            (true, _) => &[SYSTEM],
            (false, ..=28) => &[SMALL_APPLICATIONS, APPLICATIONS, PLACES, LOGO],
            (false, _) => &[APPLICATIONS, PLACES, LOGO],
        };
        let mut source = tables
            .iter()
            .flat_map(|table| table.iter())
            .find(|(other, _)| *other == name)
            .map(|(_, source)| String::from(*source))
            .ok_or_else(|| format!("icona sconosciuta: {name}"))?;
        if let Some(color) = color {
            source = source.replace("currentColor", &hex(color));
        }
        for (original, color) in FOLDER_SOURCE.into_iter().zip(self.folder) {
            source = source.replace(original, &hex(color));
        }
        let tree = usvg::Tree::from_str(
            &source,
            &usvg::Options::default(),
            &usvg::Resolvers::default(),
        )
        .map_err(|error| format!("{name}: {error}"))?;
        let mut pixmap = Pixmap::new(size, size).ok_or("dimensione dell'icona non valida")?;
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        if let Some(Color { a, .. }) = color
            && a < 255
        {
            for channel in pixmap.data_mut() {
                *channel = (u16::from(*channel) * u16::from(a) / 255) as u8;
            }
        }
        Ok(pixmap)
    }
}

impl Icons for IconStore {
    fn get(
        &mut self,
        name: &'static str,
        size: u32,
        color: Option<Color>,
    ) -> Result<Vec<u8>, String> {
        let key = (name, size, color, self.folder);
        if let Some(icon) = self.cache.get(&key) {
            return Ok(icon.data().to_vec());
        }
        let icon = self.render(name, size, color)?;
        let data = icon.data().to_vec();
        if self.cache.len() >= MAX_IMAGES {
            self.cache.clear();
        }
        self.cache.insert(key, icon);
        Ok(data)
    }
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use nova_theme::themes;

    use super::*;

    #[test]
    fn every_icon_is_included_and_can_be_drawn() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/icons");
        let tables = [
            ("sistema", SYSTEM, true),
            ("sistema-16", SMALL_SYSTEM, true),
            ("applicazioni", APPLICATIONS, false),
            ("applicazioni-24", SMALL_APPLICATIONS, false),
            ("luoghi", PLACES, false),
        ];
        let mut icons = IconStore::new(themes::PURE.folder);
        for (folder, table, is_plain) in tables {
            let mut files: Vec<String> = std::fs::read_dir(root.join(folder))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
                .collect();
            files.sort();
            let names: Vec<&str> = table.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, files, "{folder}");
            let color = is_plain.then_some(Color::BLACK);
            for (name, _) in table {
                for size in [16, 32] {
                    let image = icons.get(name, size, color).unwrap();
                    assert!(image.iter().any(|byte| *byte > 0), "{name} vuota");
                }
            }
        }
        assert!(icons.get("inesistente", 16, None).is_err());
    }
}
