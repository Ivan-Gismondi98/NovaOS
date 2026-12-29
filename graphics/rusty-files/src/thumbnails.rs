//! Miniature delle fotografie nell'elenco, una alla volta quando non c'è altro da fare.

use std::collections::HashMap;
use std::path::PathBuf;

use nova_pictures::{Limit, Loading, Step};
use nova_ui::core::Bitmap;

use crate::folder::{Item, PICTURE};
use crate::view::MAX_SHOWN;

/// Lato di una miniatura: il doppio di un'icona, per gli schermi ad alta densità.
const THUMBNAIL: Limit = Limit::Side(64);

/// File, e quando è stato modificato: se cambia, la miniatura si prepara di nuovo.
type Key = (PathBuf, u64);

#[derive(Default)]
pub(crate) struct Thumbnails {
    /// Senza immagine se il file non ne contiene una che si possa mostrare.
    ready: HashMap<Key, Option<Bitmap>>,
    loading: Option<(Key, Loading)>,
}

/// Assente se di quel file non si cerca una miniatura.
fn key(item: &Item) -> Option<Key> {
    // La data manca nei risultati di una ricerca. Nel cestino è quella dell'eliminazione, che identifica comunque il
    // file.
    let time = item.time.filter(|_| item.is_picture())?;
    Some((item.path.clone(), time))
}

impl Thumbnails {
    pub(crate) fn get(&self, item: &Item) -> Option<&Bitmap> {
        self.ready.get(&key(item)?)?.as_ref()
    }

    /// Chiude il file che si sta leggendo: un disco esterno non si può modificare finché è aperto.
    pub(crate) fn stop(&mut self) {
        self.loading = None;
    }

    /// Tiene solo quelle di questi elementi.
    pub(crate) fn keep(&mut self, items: &[Item]) {
        let shown: Vec<_> = items.iter().take(MAX_SHOWN).filter_map(key).collect();
        self.ready.retain(|key, _| shown.contains(key));
    }

    fn next(&self, items: &[Item]) -> Option<Key> {
        let mut keys = items.iter().take(MAX_SHOWN).filter_map(key);
        keys.find(|key| !self.ready.contains_key(key))
    }

    /// Resta qualcosa da preparare per questi elementi.
    pub(crate) fn is_waiting(&self, items: &[Item]) -> bool {
        self.next(items).is_some()
    }

    /// Prepara un altro po' della prima miniatura che manca. Vero se ora c'è un'immagine in più.
    pub(crate) fn step(&mut self, items: &[Item]) -> bool {
        let Some(next) = self.next(items) else {
            self.loading = None;
            return false;
        };
        // L'elenco può essere cambiato durante la lettura.
        let loading = self.loading.take().filter(|(key, _)| *key == next);
        let result = match loading {
            Some((_, loading)) => loading.step(),
            None => match nova_pictures::open(&next.0, PICTURE) {
                Some(Ok(loading)) => Ok(Step::More(loading)),
                Some(Err(reason)) => Err(reason),
                None => Err(""),
            },
        };
        let picture = match result {
            Ok(Step::More(loading)) => {
                self.loading = Some((next, loading));
                return false;
            }
            Ok(Step::Done(picture)) => nova_pictures::shrink(&picture, THUMBNAIL),
            Err(_) => None,
        };
        if self.ready.len() >= MAX_SHOWN {
            self.keep(items);
        }
        let is_ready = picture.is_some();
        self.ready.insert(next, picture);
        is_ready
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "nelle prove un errore deve interrompere"
)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::folder;

    fn load(thumbnails: &mut Thumbnails, items: &[Item]) -> usize {
        let mut count = 0;
        while thumbnails.is_waiting(items) {
            count += usize::from(thumbnails.step(items));
        }
        count
    }

    #[test]
    fn photos_get_a_small_picture_once() {
        let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nova-pictures/tests/immagini");
        let place = std::env::temp_dir().join(format!("nova-miniature-{}", std::process::id()));
        fs::create_dir_all(place.join("cartella.jpg")).unwrap();
        fs::copy(images.join("panorama.jpg"), place.join("foto.JPG")).unwrap();
        fs::copy(images.join("colori.png"), place.join("piccola.png")).unwrap();
        fs::write(place.join("rotta.jpg"), [0xff, 0xd8, 0xff, 0]).unwrap();
        fs::write(place.join("testo.png"), "ciao").unwrap();
        fs::copy(images.join("colori.png"), place.join("senza-nome")).unwrap();
        let items = folder::read(&place).unwrap();
        let mut thumbnails = Thumbnails::default();
        assert_eq!(load(&mut thumbnails, &items), 2);
        let sizes: Vec<_> = items
            .iter()
            .filter_map(|item| Some((&item.name[..], thumbnails.get(item)?)))
            .map(|(name, picture)| (name, picture.width().max(picture.height())))
            .collect();
        assert_eq!(sizes, [("foto.JPG", 64), ("piccola.png", 48)]);
        assert!(!thumbnails.step(&items));

        // Un file cambiato si legge di nuovo.
        let file = fs::File::options()
            .write(true)
            .open(place.join("rotta.jpg"));
        fs::copy(images.join("girata.jpg"), place.join("rotta.jpg")).unwrap();
        let later = SystemTime::now() + Duration::from_secs(60);
        file.unwrap().set_modified(later).unwrap();
        let items = folder::read(&place).unwrap();
        assert_eq!(load(&mut thumbnails, &items), 1);

        // Se la memoria sta finendo restano quelle che si vedono.
        thumbnails.keep(&items);
        assert!(!thumbnails.is_waiting(&items));
        thumbnails.keep(&[]);
        assert!(thumbnails.is_waiting(&items));
        fs::remove_dir_all(place).unwrap();
    }
}
