//! Creazione ed estrazione di archivi ZIP, un passo breve alla volta.
//!
//! Valgono le regole delle copie: gli originali non si modificano, nulla di ciò che esiste viene sostituito e il
//! risultato ha il proprio nome solo quando è completo, riletto e permanente sul disco.

use std::collections::{BTreeSet, VecDeque};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Take, Write};
use std::path::{Path, PathBuf};
use std::vec;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::text;
use crate::transfer::{CHUNK, Failure, at, clean, free_name, names, partial_name, save_folder};
use crate::zip::{self, Fault, MAX_DEPTH, Member, Method, Written};

/// Lunghezza da cui un file si scrive con numeri di 64 bit, con un margine per ciò che la compressione aggiunge.
const LARGE: u64 = 0xf000_0000;
/// Elementi elencati nell'anteprima.
const SHOWN: usize = 20;

fn check<T>(path: &Path, result: Result<T, Fault>) -> Result<T, Failure> {
    result.map_err(|fault| Failure::Archive(path.into(), fault))
}

/// Dati di un elemento, da decomprimere.
#[derive(Debug)]
enum Data {
    Stored(Take<File>),
    Deflated(Box<DeflateDecoder<Take<File>>>),
}

/// Elemento che si legge, con ciò che se ne sa finora.
#[derive(Debug)]
struct Reader {
    member: Member,
    data: Data,
    crc: crc32fast::Hasher,
    size: u64,
}

impl Reader {
    fn open(archive: &Path, member: Member) -> Result<Self, Fault> {
        let mut file = File::open(archive)?;
        zip::seek_data(&mut file, &member)?;
        let data = file.take(member.compressed);
        Ok(Self {
            data: match member.method {
                Method::Stored => Data::Stored(data),
                Method::Deflated => Data::Deflated(Box::new(DeflateDecoder::new(data))),
            },
            member,
            crc: crc32fast::Hasher::new(),
            size: 0,
        })
    }

    /// Legge ancora. Zero alla fine, dopo aver controllato lunghezza e somma.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Fault> {
        let result = match &mut self.data {
            Data::Stored(data) => data.read(buffer),
            Data::Deflated(data) => data.read(buffer),
        };
        let count = result.map_err(|error| match error.kind() {
            // Dati compressi errati.
            ErrorKind::InvalidInput | ErrorKind::InvalidData => Fault::Damaged,
            _ => Fault::from(error),
        })?;
        self.crc.update(&buffer[..count]);
        self.size += count as u64;
        let is_over = self.size > self.member.size;
        let is_wrong =
            self.size != self.member.size || self.crc.clone().finalize() != self.member.crc;
        if is_over || count == 0 && is_wrong {
            return Err(Fault::Damaged);
        }
        Ok(count)
    }
}

#[derive(Debug)]
enum Unpacking {
    /// Legge l'elenco.
    Start,
    Next(vec::IntoIter<Member>),
    Write(vec::IntoIter<Member>, Box<Reader>, PathBuf, File),
    /// Rilegge dal disco ciò che ha scritto.
    Compare(vec::IntoIter<Member>, u32, crc32fast::Hasher, PathBuf, File),
    Publish,
    Done,
}

/// Estrazione di un archivio in una cartella.
#[derive(Debug)]
pub struct Unpack {
    archive: PathBuf,
    folder: PathBuf,
    partial: PathBuf,
    /// Cartelle create.
    folders: BTreeSet<PathBuf>,
    stage: Unpacking,
    done: Option<PathBuf>,
    bytes: u64,
    total: u64,
    buffer: Vec<u8>,
}

impl Unpack {
    #[must_use]
    pub fn new(archive: PathBuf, folder: PathBuf) -> Self {
        Self {
            archive,
            partial: partial_name(&folder),
            folder,
            folders: BTreeSet::new(),
            stage: Unpacking::Start,
            done: None,
            bytes: 0,
            total: 0,
            buffer: vec![0; CHUNK],
        }
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Ciò che è stato estratto, quando è completo.
    #[must_use]
    pub fn done(&self) -> Option<&Path> {
        self.done.as_deref()
    }

    /// Byte scritti, e quelli che l'archivio contiene.
    #[must_use]
    pub fn progress(&self) -> (u64, u64) {
        (self.bytes, self.total)
    }

    /// Esegue un passo. Falso quando il lavoro è finito.
    pub fn step(&mut self) -> Result<bool, Failure> {
        self.stage = match std::mem::replace(&mut self.stage, Unpacking::Done) {
            Unpacking::Start => self.start()?,
            Unpacking::Next(members) => self.next(members)?,
            Unpacking::Write(members, reader, path, file) => {
                self.write(members, reader, path, file)?
            }
            Unpacking::Compare(members, crc, hasher, path, file) => {
                self.compare(members, crc, hasher, path, file)?
            }
            Unpacking::Publish => self.publish()?,
            Unpacking::Done => return Ok(false),
        };
        Ok(true)
    }

    fn start(&mut self) -> Result<Unpacking, Failure> {
        let mut file = at(&self.archive, File::open(&self.archive))?;
        let members = check(&self.archive, zip::read_index(&mut file))?;
        if members.is_empty() {
            return Err(Failure::Empty(self.archive.clone()));
        }
        let sizes = members.iter().map(|member| member.size);
        self.total = sizes.fold(0, u64::saturating_add);
        self.create_folder(self.partial.clone())?;
        Ok(Unpacking::Next(members.into_iter()))
    }

    /// Crea una cartella e quelle che la contengono, se mancano.
    fn create_folder(&mut self, folder: PathBuf) -> Result<(), Failure> {
        if self.folders.contains(&folder) {
            return Ok(());
        }
        if folder != self.partial
            && let Some(parent) = folder.parent()
        {
            self.create_folder(parent.into())?;
        }
        // Se il nome è già di un file, l'archivio si contraddice.
        match fs::create_dir(&folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(self.contradiction());
            }
            result => at(&folder, result)?,
        }
        self.folders.insert(folder);
        Ok(())
    }

    fn contradiction(&self) -> Failure {
        Failure::Archive(self.archive.clone(), Fault::Damaged)
    }

    fn next(&mut self, mut members: vec::IntoIter<Member>) -> Result<Unpacking, Failure> {
        let Some(member) = members.next() else {
            return Ok(Unpacking::Publish);
        };
        let path = self.partial.join(&member.path);
        if member.is_folder {
            self.create_folder(path)?;
            return Ok(Unpacking::Next(members));
        }
        if let Some(parent) = path.parent() {
            self.create_folder(parent.into())?;
        }
        let file = match File::create_new(&path) {
            // Due elementi con lo stesso nome, o che il disco non distingue.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(self.contradiction());
            }
            result => at(&path, result)?,
        };
        let reader = check(&self.archive, Reader::open(&self.archive, member))?;
        Ok(Unpacking::Write(members, Box::new(reader), path, file))
    }

    fn write(
        &mut self,
        members: vec::IntoIter<Member>,
        mut reader: Box<Reader>,
        path: PathBuf,
        mut file: File,
    ) -> Result<Unpacking, Failure> {
        let count = check(&self.archive, reader.read(&mut self.buffer))?;
        if count > 0 {
            at(&path, file.write_all(&self.buffer[..count]))?;
            self.bytes += count as u64;
            return Ok(Unpacking::Write(members, reader, path, file));
        }
        at(&path, file.sync_all())?;
        let file = at(&path, File::open(&path))?;
        let crc = reader.member.crc;
        let hasher = crc32fast::Hasher::new();
        Ok(Unpacking::Compare(members, crc, hasher, path, file))
    }

    fn compare(
        &mut self,
        members: vec::IntoIter<Member>,
        crc: u32,
        mut hasher: crc32fast::Hasher,
        path: PathBuf,
        mut file: File,
    ) -> Result<Unpacking, Failure> {
        let count = at(&path, file.read(&mut self.buffer))?;
        if count > 0 {
            hasher.update(&self.buffer[..count]);
            return Ok(Unpacking::Compare(members, crc, hasher, path, file));
        }
        if hasher.finalize() != crc {
            return Err(Failure::Different(self.archive.clone()));
        }
        Ok(Unpacking::Next(members))
    }

    /// Se tutto sta in un solo elemento prende il suo nome, altrimenti una cartella con quello dell'archivio.
    fn publish(&mut self) -> Result<Unpacking, Failure> {
        for folder in &self.folders {
            at(folder, save_folder(folder))?;
        }
        let mut names = Vec::new();
        for entry in at(&self.partial, fs::read_dir(&self.partial))?.take(2) {
            names.push(at(&self.partial, entry)?.file_name());
        }
        let to = match &names[..] {
            // Un nome nascosto sembrerebbe un'estrazione andata persa.
            [name] if !name.to_string_lossy().starts_with('.') => {
                let to = free_name(&self.folder, name);
                at(&to, fs::rename(self.partial.join(name), &to))?;
                at(&self.partial, fs::remove_dir(&self.partial))?;
                to
            }
            _ => {
                let name = self.archive.file_stem().unwrap_or(OsStr::new("Archivio"));
                let to = free_name(&self.folder, name);
                at(&to, fs::rename(&self.partial, &to))?;
                to
            }
        };
        at(&self.folder, save_folder(&self.folder))?;
        self.done = Some(to);
        Ok(Unpacking::Done)
    }

    /// Elimina ciò che non è completo.
    pub fn cancel(&mut self) -> std::io::Result<()> {
        self.stage = Unpacking::Done;
        clean(&self.folder)
    }
}

/// Elemento da mettere nell'archivio.
#[derive(Debug)]
struct Source {
    path: PathBuf,
    name: String,
    depth: usize,
}

#[derive(Debug)]
enum Packing {
    Next(File),
    Write(Box<DeflateEncoder<File>>, File, Written, crc32fast::Hasher),
    /// Rilegge l'archivio dal disco.
    Verify(VecDeque<Member>, Option<Box<Reader>>),
    Publish,
    Done,
}

/// Creazione di un archivio.
#[derive(Debug)]
pub struct Pack {
    folder: PathBuf,
    name: String,
    partial: PathBuf,
    waiting: Vec<Source>,
    written: Vec<Written>,
    stage: Option<Packing>,
    done: Option<PathBuf>,
    bytes: u64,
    buffer: Vec<u8>,
    utc_quarters: i8,
}

impl Pack {
    /// L'archivio prende il nome dell'unico elemento, oppure «Archivio». Le date al suo interno sono quelle del
    /// luogo che ha questi quarti d'ora in più di UTC.
    #[must_use]
    pub fn new(sources: Vec<PathBuf>, folder: PathBuf, utc_quarters: i8) -> Self {
        let name = match &sources[..] {
            [source] if source.is_dir() => source.file_name(),
            [source] => source.file_stem(),
            _ => None,
        };
        let name = name.unwrap_or(OsStr::new("Archivio")).to_string_lossy();
        let name = format!("{name}.zip");
        let sources = sources.into_iter().rev().map(|path| Source {
            path,
            name: String::new(),
            depth: 0,
        });
        Self {
            name,
            partial: partial_name(&folder),
            folder,
            waiting: sources.collect(),
            written: Vec::new(),
            stage: None,
            done: None,
            bytes: 0,
            buffer: vec![0; CHUNK],
            utc_quarters,
        }
    }

    /// L'archivio, quando è completo.
    #[must_use]
    pub fn done(&self) -> Option<&Path> {
        self.done.as_deref()
    }

    /// Byte letti finora.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Esegue un passo. Falso quando il lavoro è finito.
    pub fn step(&mut self) -> Result<bool, Failure> {
        let stage = match self.stage.replace(Packing::Done) {
            None => Packing::Next(at(&self.partial, File::create_new(&self.partial))?),
            Some(Packing::Next(file)) => self.next(file)?,
            Some(Packing::Write(encoder, source, written, crc)) => {
                self.write(encoder, source, written, crc)?
            }
            Some(Packing::Verify(members, reader)) => self.verify(members, reader)?,
            Some(Packing::Publish) => self.publish()?,
            Some(Packing::Done) => return Ok(false),
        };
        self.stage = Some(stage);
        Ok(true)
    }

    fn next(&mut self, mut file: File) -> Result<Packing, Failure> {
        let position = at(&self.partial, file.stream_position())?;
        let Some(source) = self.waiting.pop() else {
            let end = zip::finish(&self.written, position);
            at(&self.partial, file.write_all(&end))?;
            at(&self.partial, file.sync_all())?;
            let mut file = at(&self.partial, File::open(&self.partial))?;
            let members = check(&self.partial, zip::read_index(&mut file))?;
            return Ok(Packing::Verify(members.into(), None));
        };
        let path = &source.path;
        let metadata = at(path, fs::symlink_metadata(path))?;
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(Failure::Special(source.path));
        }
        let own = path.file_name().and_then(OsStr::to_str);
        let own = own.ok_or_else(|| Failure::Name(path.clone()))?;
        let mut name = if source.depth == 0 {
            self.first_name(own)
        } else {
            source.name + own
        };
        if metadata.is_dir() {
            name.push('/');
        }
        if name.len() > usize::from(u16::MAX) || name.contains('\\') {
            return Err(Failure::Name(source.path));
        }
        let mut written = Written {
            time: metadata
                .modified()
                .map(|time| zip::time(time, self.utc_quarters))
                .unwrap_or_default(),
            crc: 0,
            compressed: 0,
            size: 0,
            header: position,
            is_large: metadata.is_file() && metadata.len() >= LARGE,
            name,
        };
        if metadata.is_dir() {
            if source.depth + 1 >= MAX_DEPTH {
                return Err(Failure::Deep(source.path));
            }
            let entries = at(path, fs::read_dir(path))?;
            let mut paths = Vec::new();
            for entry in entries {
                paths.push(at(path, entry)?.path());
            }
            // Dall'ultimo: il primo dell'elenco si prende per primo.
            paths.sort_unstable_by(|first, second| second.cmp(first));
            self.waiting.extend(paths.into_iter().map(|path| Source {
                path,
                name: written.name.clone(),
                depth: source.depth + 1,
            }));
            at(&self.partial, file.write_all(&written.local()))?;
            self.written.push(written);
            return Ok(Packing::Next(file));
        }
        let original = at(path, File::open(path))?;
        // Le lunghezze si scrivono dopo.
        at(&self.partial, file.write_all(&written.local()))?;
        written.compressed = at(&self.partial, file.stream_position())?;
        let encoder = Box::new(DeflateEncoder::new(file, Compression::default()));
        let crc = crc32fast::Hasher::new();
        Ok(Packing::Write(encoder, original, written, crc))
    }

    /// Gli elementi scelti possono venire da cartelle diverse e avere lo stesso nome.
    fn first_name(&self, name: &str) -> String {
        let is_taken = |name: &str| {
            let mut written = self.written.iter();
            written.any(|written| written.name.trim_end_matches('/') == name)
        };
        let mut names = names(OsStr::new(name)).map(|name| name.to_string_lossy().into_owned());
        let name = names.find(|name| !is_taken(name));
        name.unwrap_or_else(|| unreachable!("i nomi non finiscono"))
    }

    fn write(
        &mut self,
        mut encoder: Box<DeflateEncoder<File>>,
        mut source: File,
        mut written: Written,
        mut crc: crc32fast::Hasher,
    ) -> Result<Packing, Failure> {
        let path = self.partial.clone();
        let original = Path::new(&written.name);
        let count = at(original, source.read(&mut self.buffer))?;
        if count > 0 {
            crc.update(&self.buffer[..count]);
            at(&path, encoder.write_all(&self.buffer[..count]))?;
            written.size += count as u64;
            self.bytes += count as u64;
            return Ok(Packing::Write(encoder, source, written, crc));
        }
        let mut file = at(&path, encoder.finish())?;
        let end = at(&path, file.stream_position())?;
        let start = written.compressed;
        written.compressed = end - start;
        written.crc = crc.finalize();
        if !written.is_large && written.size.max(written.compressed) >= u32::MAX.into() {
            // Cresciuto durante la lettura.
            return Err(Failure::Different(PathBuf::from(written.name)));
        }
        at(&path, file.seek(SeekFrom::Start(written.header)))?;
        at(&path, file.write_all(&written.local()))?;
        at(&path, file.seek(SeekFrom::Start(end)))?;
        self.written.push(written);
        Ok(Packing::Next(file))
    }

    /// Ogni elemento deve tornare com'era.
    fn verify(
        &mut self,
        mut members: VecDeque<Member>,
        reader: Option<Box<Reader>>,
    ) -> Result<Packing, Failure> {
        let mut reader = match reader {
            Some(reader) => reader,
            None => {
                let Some(member) = members.pop_front() else {
                    return Ok(Packing::Publish);
                };
                if member.is_folder {
                    return Ok(Packing::Verify(members, None));
                }
                Box::new(check(&self.partial, Reader::open(&self.partial, member))?)
            }
        };
        let count = check(&self.partial, reader.read(&mut self.buffer))?;
        let reader = (count > 0).then_some(reader);
        Ok(Packing::Verify(members, reader))
    }

    fn publish(&mut self) -> Result<Packing, Failure> {
        let to = free_name(&self.folder, OsStr::new(&self.name));
        at(&to, fs::rename(&self.partial, &to))?;
        at(&self.folder, save_folder(&self.folder))?;
        self.done = Some(to);
        Ok(Packing::Done)
    }

    /// Elimina ciò che non è completo.
    pub fn cancel(&mut self) -> std::io::Result<()> {
        self.stage = Some(Packing::Done);
        clean(&self.folder)
    }
}

/// Un archivio che si sa estrarre, dal nome.
pub(crate) fn is_archive(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

/// Che cosa contiene un archivio, senza estrarlo.
pub(crate) fn describe(path: &Path) -> Result<String, String> {
    let index = File::open(path).map_err(Fault::from);
    let members = index.and_then(|mut file| zip::read_index(&mut file));
    let members = members.map_err(|fault| format!("L'archivio {}", text::fault(&fault)))?;
    let files = || members.iter().filter(|member| !member.is_folder);
    let sizes = files().map(|member| member.size);
    let size = nova_ui::size(sizes.fold(0, u64::saturating_add));
    let count = match files().count() {
        1 => "1 file".into(),
        count => format!("{count} file"),
    };
    let mut lines = vec![
        format!("Contiene {count}: {size} dopo l'estrazione."),
        String::new(),
    ];
    lines.extend(
        files()
            .take(SHOWN)
            .map(|member| member.path.display().to_string()),
    );
    if files().count() > SHOWN {
        lines.push("…".into());
    }
    Ok(lines.join("\n"))
}
