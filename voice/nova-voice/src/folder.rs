//! Cartella in sola lettura che sta nella memoria del programma, per chi non ha un disco da cui leggerla.

use nova_vfs::{Error, FileSystem, Info, Kind, Name, Node, Position, Space};

/// File con il percorso dalla cartella: ogni nome che precede un altro è una cartella.
pub type Files = &'static [(&'static str, &'static [u8])];

/// Le cartelle hanno come numero la posizione del primo file che contengono e la loro profondità; i file seguono.
pub struct Folder(pub Files);

const ROOT: Node = Node(0);
/// Livelli di cartelle che si possono distinguere.
const DEPTH: u64 = 16;

impl Folder {
    fn directory(&self, node: Node) -> Result<(&'static str, usize), Error> {
        let (first, depth) = (node.0 / DEPTH, (node.0 % DEPTH) as usize);
        let (path, _) = usize::try_from(first)
            .ok()
            .and_then(|first| self.0.get(first))
            .ok_or(if self.file(node).is_ok() {
                Error::NotDirectory
            } else {
                Error::NotFound
            })?;
        let length = path.split_inclusive('/').take(depth).map(str::len).sum();
        Ok((&path[..length], depth))
    }

    fn file(&self, node: Node) -> Result<&'static [u8], Error> {
        let number = usize::try_from(node.0 / DEPTH).unwrap_or(usize::MAX);
        let number = number.checked_sub(self.0.len()).ok_or(Error::IsDirectory)?;
        let (_, data) = self.0.get(number).ok_or(Error::NotFound)?;
        Ok(data)
    }

    /// Elementi di una cartella, uno per nome.
    fn entries(
        &self,
        directory: Node,
    ) -> Result<impl Iterator<Item = (&'static str, Node)>, Error> {
        let (prefix, depth) = self.directory(directory)?;
        let count = self.0.len() as u64;
        let mut last = "";
        Ok((0..).zip(self.0).filter_map(move |(index, (path, _))| {
            let rest = path.strip_prefix(prefix)?;
            let (name, node) = match rest.split_once('/') {
                Some((name, _)) => (name, index * DEPTH + depth as u64 + 1),
                None => (rest, (count + index) * DEPTH),
            };
            (std::mem::replace(&mut last, name) != name).then_some((name, Node(node)))
        }))
    }
}

impl FileSystem for Folder {
    fn root(&self) -> Node {
        ROOT
    }

    fn space(&self) -> Space {
        let total = self.0.iter().map(|(_, data)| data.len() as u64).sum();
        Space { total, free: 0 }
    }

    fn info(&mut self, node: Node) -> Result<Info, Error> {
        let (kind, length) = match self.file(node) {
            Ok(data) => (Kind::File, data.len() as u64),
            Err(Error::IsDirectory) => (Kind::Directory, 0),
            Err(error) => return Err(error),
        };
        Ok(Info {
            node,
            kind,
            length,
            modified: 0,
        })
    }

    fn find(&mut self, directory: Node, name: Name<'_>) -> Result<Info, Error> {
        let mut entries = self.entries(directory)?;
        let found = entries.find(|(other, _)| other.as_bytes() == name.bytes());
        let (_, node) = found.ok_or(Error::NotFound)?;
        drop(entries);
        self.info(node)
    }

    fn list(
        &mut self,
        directory: Node,
        position: Position,
        visit: &mut dyn FnMut(Name<'_>, Node, Kind) -> bool,
    ) -> Result<Position, Error> {
        let skipped = match position {
            Position::Start => 0,
            Position::At([skipped, _]) => skipped,
            Position::End => return Ok(Position::End),
        };
        for (index, (name, node)) in (0..).zip(self.entries(directory)?) {
            let kind = match self.file(node) {
                Ok(_) => Kind::File,
                Err(_) => Kind::Directory,
            };
            if index >= skipped && !visit(Name::new(name.as_bytes())?, node, kind) {
                return Ok(Position::At([index, 0]));
            }
        }
        Ok(Position::End)
    }

    fn read(&mut self, node: Node, position: u64, target: &mut [u8]) -> Result<usize, Error> {
        let data = self.file(node)?;
        let start = usize::try_from(position).unwrap_or(usize::MAX);
        let data = data.get(start..).unwrap_or_default();
        let count = data.len().min(target.len());
        target[..count].copy_from_slice(&data[..count]);
        Ok(count)
    }

    fn create(&mut self, _: Node, _: Name<'_>, _: Kind) -> Result<Info, Error> {
        Err(Error::ReadOnly)
    }

    fn remove(&mut self, _: Node, _: Name<'_>) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn rename(&mut self, _: (Node, Name<'_>), _: (Node, Name<'_>)) -> Result<Option<Node>, Error> {
        Err(Error::ReadOnly)
    }

    fn release(&mut self, _: Node) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn write(&mut self, _: Node, _: u64, _: &[u8]) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn set_length(&mut self, _: Node, _: u64) -> Result<(), Error> {
        Err(Error::ReadOnly)
    }

    fn sync(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: Files = &[
        ("dizionario", b"parole"),
        ("lang/altre/fr", b"francese"),
        ("lang/roa/it", b"italiano"),
        ("lang/roa/sc", b""),
        ("suoni", b"onde"),
    ];

    fn walk(folder: &mut Folder, path: &str) -> Result<Info, Error> {
        path.split('/').try_fold(folder.info(ROOT)?, |info, name| {
            folder.find(info.node, Name::new(name.as_bytes())?)
        })
    }

    fn names(folder: &mut Folder, directory: Node, step: usize) -> Vec<(String, Kind)> {
        let mut found = Vec::new();
        let mut position = Position::Start;
        while position != Position::End {
            let mut left = step;
            position = folder
                .list(directory, position, &mut |name, _, kind| {
                    if left == 0 {
                        return false;
                    }
                    left -= 1;
                    found.push((String::from_utf8_lossy(name.bytes()).into_owned(), kind));
                    true
                })
                .unwrap();
        }
        found
    }

    #[test]
    fn every_file_can_be_read() {
        let mut folder = Folder(FILES);
        for (path, data) in FILES {
            let info = walk(&mut folder, path).unwrap();
            assert_eq!((info.kind, info.length), (Kind::File, data.len() as u64));
            let mut read = Vec::new();
            // Tre byte alla volta, come chi ha poco posto.
            loop {
                let mut part = [0; 3];
                let count = folder
                    .read(info.node, read.len() as u64, &mut part)
                    .unwrap();
                read.extend_from_slice(&part[..count]);
                if count < part.len() {
                    break;
                }
            }
            assert_eq!(read, *data, "{path}");
            assert_eq!(folder.read(info.node, u64::MAX, &mut [0; 3]), Ok(0));
        }
    }

    #[test]
    fn folders_are_listed_once() {
        let mut folder = Folder(FILES);
        let lang = walk(&mut folder, "lang").unwrap();
        assert_eq!(lang.kind, Kind::Directory);
        let roa = walk(&mut folder, "lang/roa").unwrap().node;
        let is = |name: &str, kind| (name.to_owned(), kind);
        for step in [1, 2, 10] {
            assert_eq!(
                names(&mut folder, ROOT, step),
                [
                    is("dizionario", Kind::File),
                    is("lang", Kind::Directory),
                    is("suoni", Kind::File)
                ]
            );
            assert_eq!(
                names(&mut folder, lang.node, step),
                [is("altre", Kind::Directory), is("roa", Kind::Directory)]
            );
            assert_eq!(
                names(&mut folder, roa, step),
                [is("it", Kind::File), is("sc", Kind::File)]
            );
        }
    }

    #[test]
    fn nothing_else_is_found_or_changed() {
        let mut folder = Folder(FILES);
        for path in ["it", "lang/it", "lang/ro", "suoni2"] {
            assert_eq!(walk(&mut folder, path), Err(Error::NotFound), "{path}");
        }
        assert_eq!(walk(&mut folder, "suoni/altro"), Err(Error::NotDirectory));
        assert_eq!(folder.info(Node(999_999)), Err(Error::NotFound));
        assert_eq!(folder.read(ROOT, 0, &mut [0; 3]), Err(Error::IsDirectory));
        let name = Name::new(b"nuovo").unwrap();
        assert_eq!(folder.create(ROOT, name, Kind::File), Err(Error::ReadOnly));
        assert_eq!(folder.write(Node(0), 0, b"x"), Err(Error::ReadOnly));
        assert_eq!(folder.space().total, 26);
    }
}
