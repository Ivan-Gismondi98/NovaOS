//! Percorsi di un programma e cartelle in cui si trovano davvero.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

/// Lunghezza massima di un percorso, compreso lo zero finale.
pub const MAX_PATH: usize = 4096;

/// Che cosa indica un percorso assoluto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// Dentro la cartella concessa con quella posizione. Il resto è vuoto se è la cartella stessa.
    Folder(usize, &'a [u8]),
    /// Esiste solo perché contiene cartelle concesse, come la radice.
    Container,
    Nowhere,
}

/// Cartelle concesse al programma e cartella corrente.
#[derive(Clone, Debug)]
pub struct Paths {
    folders: Vec<Vec<u8>>,
    pub current: Vec<u8>,
}

/// Rende assoluto un percorso e ne toglie `.`, `..` e barre ripetute. I collegamenti simbolici non
/// esistono: `..` si può risolvere senza guardare il disco.
#[must_use]
pub fn absolute(base: &[u8], path: &[u8]) -> Vec<u8> {
    let base = if path.starts_with(b"/") { b"" } else { base };
    let mut names: Vec<&[u8]> = Vec::new();
    for name in [base, path]
        .iter()
        .flat_map(|part| part.split(|byte| *byte == b'/'))
    {
        match name {
            b"" | b"." => {}
            b".." => drop(names.pop()),
            name => names.push(name),
        }
    }
    let mut result = Vec::new();
    for name in &names {
        result.push(b'/');
        result.extend_from_slice(name);
    }
    if result.is_empty() {
        result.push(b'/');
    }
    result
}

/// Parte di `path` che segue `folder`, senza la barra. Entrambi devono essere come li produce [`absolute`].
fn inside<'a>(folder: &[u8], path: &'a [u8]) -> Option<&'a [u8]> {
    if folder == b"/" {
        return path.strip_prefix(b"/");
    }
    match path.strip_prefix(folder)? {
        b"" => Some(b""),
        rest => rest.strip_prefix(b"/"),
    }
}

impl Paths {
    #[must_use]
    pub fn new(folders: impl IntoIterator<Item = Vec<u8>>, current: &[u8]) -> Self {
        Self {
            folders: folders
                .into_iter()
                .map(|folder| absolute(b"/", &folder))
                .collect(),
            current: absolute(b"/", current),
        }
    }

    /// Percorsi delle cartelle concesse, in ordine di posizione.
    #[must_use]
    pub fn folders(&self) -> &[Vec<u8>] {
        &self.folders
    }

    /// `path` dev'essere come lo produce [`absolute`]. Tra più cartelle vale la più interna.
    #[must_use]
    pub fn find<'a>(&self, path: &'a [u8]) -> Place<'a> {
        let found = self
            .folders
            .iter()
            .enumerate()
            .filter_map(|(index, folder)| Some((index, inside(folder, path)?)))
            .min_by_key(|(_, rest)| rest.len());
        match found {
            Some((index, rest)) => Place::Folder(index, rest),
            None if path == b"/" || !self.children(path).is_empty() => Place::Container,
            None => Place::Nowhere,
        }
    }

    /// Nomi in un [`Place::Container`].
    #[must_use]
    pub fn children(&self, path: &[u8]) -> BTreeSet<&[u8]> {
        self.folders
            .iter()
            .filter_map(|folder| inside(path, folder)?.split(|byte| *byte == b'/').next())
            .filter(|name| !name.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_simplified() {
        for (base, path, expected) in [
            ("/", "", "/"),
            ("/a/b", "", "/a/b"),
            ("/a/b", "c//d/.", "/a/b/c/d"),
            ("/a/b", "../c", "/a/c"),
            ("/a/b", "/c/", "/c"),
            ("/a", "../../../..", "/"),
            ("/a", "/../b/..", "/"),
            ("/a", "...", "/a/..."),
        ] {
            let result = absolute(base.as_bytes(), path.as_bytes());
            assert_eq!(result, expected.as_bytes(), "{base} {path}");
        }
    }

    #[test]
    fn the_innermost_folder_is_used() {
        let folders = ["/dati", "/dati/interna/", "/altro/lontano"];
        let folders = folders.map(|folder| folder.as_bytes().to_vec());
        let paths = Paths::new(folders, b"/dati/x/..");
        assert_eq!(paths.current, b"/dati");
        for (path, expected) in [
            ("/dati", Place::Folder(0, b"")),
            ("/dati/a/b", Place::Folder(0, b"a/b")),
            ("/dati/interna", Place::Folder(1, b"")),
            ("/dati/interna/c", Place::Folder(1, b"c")),
            ("/dati/internamente", Place::Folder(0, b"internamente")),
            ("/", Place::Container),
            ("/altro", Place::Container),
            ("/altr", Place::Nowhere),
            ("/altro/vicino", Place::Nowhere),
            ("/dat", Place::Nowhere),
        ] {
            assert_eq!(paths.find(path.as_bytes()), expected, "{path}");
        }
        let names = |path: &[u8]| paths.children(path).into_iter().collect::<Vec<_>>();
        assert_eq!(names(b"/"), [&b"altro"[..], b"dati"]);
        assert_eq!(names(b"/altro"), [b"lontano"]);

        let root = Paths::new([b"/".to_vec()], b"/");
        assert_eq!(root.find(b"/"), Place::Folder(0, b""));
        assert_eq!(root.find(b"/a/b"), Place::Folder(0, b"a/b"));
        assert_eq!(Paths::new([], b"/").find(b"/a"), Place::Nowhere);
    }
}
