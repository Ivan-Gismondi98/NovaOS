//! Icone SVG convertite alla dimensione richiesta e conservate.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use nova_renderer::Icons;
use nova_theme::{Color, FolderColors};
use resvg::usvg;
use tiny_skia::{Pixmap, Transform};

use crate::resources;

/// Colori scritti nei sorgenti delle cartelle, sostituiti con quelli del tema.
const FOLDER_SOURCE: [&str; 3] = ["#49B3FD", "#526CFA", "#2F8FF5"];

/// Il logo non sta fra le icone, ma si disegna allo stesso modo.
const MARK: &str = "../branding/logo";

type Key = (&'static str, u32, Option<Color>, [Color; 3]);

pub struct IconStore {
    root: PathBuf,
    folder: [Color; 3],
    cache: HashMap<Key, Rc<Pixmap>>,
}

impl IconStore {
    pub fn new(folder: FolderColors) -> Self {
        Self {
            root: resources::path("icons"),
            folder: [folder.top, folder.bottom, folder.tab],
            cache: HashMap::new(),
        }
    }

    /// Icona quadrata di `size` pixel fisici.
    pub fn get(
        &mut self,
        name: &'static str,
        size: u32,
        color: Option<Color>,
    ) -> Result<Rc<Pixmap>, String> {
        let key = (name, size, color, self.folder);
        if let Some(icon) = self.cache.get(&key) {
            return Ok(Rc::clone(icon));
        }
        let icon = Rc::new(self.render(name, size, color)?);
        self.cache.insert(key, Rc::clone(&icon));
        Ok(icon)
    }

    fn render(&self, name: &str, size: u32, color: Option<Color>) -> Result<Pixmap, String> {
        // Le varianti semplificate valgono fino alla dimensione per cui sono disegnate.
        let folders: &[&str] = match (color.is_some(), size) {
            (true, ..=18) => &["sistema-16", "sistema"],
            (true, _) => &["sistema"],
            (false, ..=28) => &["applicazioni-24", "applicazioni", "luoghi", MARK],
            (false, _) => &["applicazioni", "luoghi", MARK],
        };
        let path = folders
            .iter()
            .map(|folder| self.root.join(folder).join(format!("{name}.svg")))
            .find(|path| path.exists())
            .ok_or_else(|| format!("icona sconosciuta: {name}"))?;
        let mut source = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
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
        .map_err(|error| format!("{}: {error}", path.display()))?;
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
        self.get(name, size, color).map(|icon| icon.data().to_vec())
    }
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}
