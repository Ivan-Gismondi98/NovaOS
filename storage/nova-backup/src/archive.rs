//! Archivio con più copie.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use zeroize::Zeroizing;

use crate::crypto::{self, ARCHIVE, BlockId, Cipher, KEY, Key, OVERHEAD, Purpose};
use crate::index::{self, Entry, Kind, Reader};
use crate::{Error, Random, RecoveryKey};

pub const HEADER: &str = "copie.nova";
pub const BLOCKS: &str = "blocchi";
pub const COPIES: &str = "copie";
/// File in corso di scrittura, senza valore finché non cambia nome.
const NEW: &str = "scrittura.nuova";
/// Lo stesso, nella cartella dove si ripristina.
const RESTORING: &str = ".ripristino.nuovo";
const VERSION: &str = "nova-copie 1";
/// Byte di ogni parte di un file, tranne l'ultima.
const BLOCK: usize = 1 << 20;

/// Cartella da copiare, con il nome che avrà nella copia.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub name: &'a str,
    pub path: &'a Path,
}

/// Durata delle copie: 90 giorni.
pub const KEEP_FOR: Duration = Duration::from_hours(90 * 24);

/// Identificativo di una copia: istante e numero casuale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CopyId([u8; 12]);

impl CopyId {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        crypto::from_hex(text)?.try_into().ok().map(Self)
    }

    #[must_use]
    pub fn from_bytes(bytes: [u8; 12]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub fn bytes(self) -> [u8; 12] {
        self.0
    }
}

impl fmt::Display for CopyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&crypto::to_hex(&self.0))
    }
}

/// Copia conservata. Se il suo elenco è alterato non se ne conoscono le dimensioni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    pub id: CopyId,
    pub content: Option<Totals>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Secondi dal 1970, secondo l'orologio di chi ha fatto la copia.
    pub time: u64,
    pub files: u64,
    pub bytes: u64,
    /// File e cartelle che non si sono potuti leggere: la copia non è completa.
    pub skipped: u64,
}

/// Esito di una copia.
#[derive(Debug)]
pub struct Report {
    pub id: CopyId,
    pub totals: Totals,
    /// Byte aggiunti all'archivio: il resto c'era già.
    pub added: u64,
    /// Ciò che non si è potuto leggere, e perché.
    pub skipped: Vec<(String, io::Error)>,
}

/// Che cosa fare dei file che esistono già.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Existing {
    Keep,
    /// Solo dopo una conferma dell'utente.
    Replace,
}

/// Esito di un ripristino.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub files: u64,
    pub bytes: u64,
    /// File già presenti, lasciati come sono.
    pub kept: Vec<String>,
    /// File che la copia non contiene più per intero. Non se ne scrive nemmeno una parte.
    pub damaged: Vec<String>,
}

/// Esito di un controllo.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// Parti lette e riconosciute.
    pub blocks: u64,
    /// Copie senza un elenco leggibile.
    pub copies: Vec<CopyId>,
    /// File alterati, con la copia che li contiene.
    pub files: Vec<(CopyId, String)>,
}

pub struct Archive {
    root: PathBuf,
    id: [u8; ARCHIVE],
    key: Key,
    cipher: Cipher,
    /// Parti trovate alterate, da scrivere di nuovo alla prossima copia.
    damaged: BTreeSet<BlockId>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Archive({})", self.root.display())
    }
}

/// Ciò che si sta scrivendo in una copia.
struct Writer<'a, 'r> {
    archive: &'a Archive,
    random: Random<'r>,
    /// Elenco dei file, a parti come i file.
    index: Vec<u8>,
    index_blocks: Vec<BlockId>,
    totals: Totals,
    added: u64,
    skipped: Vec<(String, io::Error)>,
    buffer: Zeroizing<Vec<u8>>,
}

impl Archive {
    /// Prepara una cartella vuota, o che non esiste ancora.
    pub fn create(root: &Path, recovery: &RecoveryKey, random: Random<'_>) -> Result<Self, Error> {
        fs::create_dir_all(root)?;
        for entry in fs::read_dir(root)? {
            // Un tentativo interrotto lascia solo questi.
            let name = entry?.file_name();
            if ![BLOCKS, COPIES, NEW].iter().any(|known| name == *known) {
                return Err(Error::NotEmpty);
            }
        }
        for directory in [BLOCKS, COPIES] {
            fs::create_dir_all(root.join(directory))?;
        }
        let mut id = [0; ARCHIVE];
        random(&mut id)?;
        let mut key = Key::default();
        random(&mut *key)?;
        let archive = Self::with_key(root, id, key);
        archive.write_header(recovery, random)?;
        Ok(archive)
    }

    fn with_key(root: &Path, id: [u8; ARCHIVE], key: Key) -> Self {
        Self {
            root: root.into(),
            id,
            cipher: Cipher::new(id, &key),
            key,
            damaged: BTreeSet::new(),
        }
    }

    pub fn open(root: &Path, recovery: &RecoveryKey) -> Result<Self, Error> {
        let header = Header::read(root)?;
        let cipher = Cipher::new(header.id, &recovery.key());
        let key = cipher.decrypt(Purpose::Key, b"", &header.key);
        let key: [u8; KEY] = key
            .and_then(|key| key.as_slice().try_into().ok())
            .ok_or(Error::Key)?;
        Self::open_with(root, &Zeroizing::new(key))
    }

    /// Apre con la [chiave di accesso](Self::key) conservata sul computer, per le copie automatiche.
    pub fn open_with(root: &Path, key: &Key) -> Result<Self, Error> {
        let header = Header::read(root)?;
        let archive = Self::with_key(root, header.id, key.clone());
        let check = archive
            .cipher
            .decrypt(Purpose::Key, b"controllo", &header.check);
        check.ok_or(Error::Key)?;
        Ok(archive)
    }

    /// Chiave che apre l'archivio senza quella di recupero. Va conservata solo tra i segreti dell'utente.
    #[must_use]
    pub fn key(&self) -> &Key {
        &self.key
    }

    /// Sostituisce la chiave di recupero. Le copie restano le stesse, e quella precedente non apre più
    /// questo archivio.
    pub fn replace_recovery(
        &self,
        recovery: &RecoveryKey,
        random: Random<'_>,
    ) -> Result<(), Error> {
        self.write_header(recovery, random)
    }

    fn write_header(&self, recovery: &RecoveryKey, random: Random<'_>) -> Result<(), Error> {
        let cipher = Cipher::new(self.id, &recovery.key());
        let key = cipher.encrypt(Purpose::Key, b"", &*self.key, random)?;
        let check = self
            .cipher
            .encrypt(Purpose::Key, b"controllo", b"", random)?;
        let text = format!(
            "{VERSION}\narchivio {}\nchiave {}\ncontrollo {}\n",
            crypto::to_hex(&self.id),
            crypto::to_hex(&key),
            crypto::to_hex(&check)
        );
        self.write(&self.root.join(HEADER), text.as_bytes())
    }

    /// Copia le cartelle indicate. Ciò che non si può leggere si salta e compare nell'esito; un errore del
    /// disco di destinazione invece interrompe la copia, che allora non compare tra le altre.
    pub fn back_up(
        &mut self,
        sources: &[Source<'_>],
        time: u64,
        random: Random<'_>,
    ) -> Result<Report, Error> {
        let mut names = BTreeSet::new();
        if !sources
            .iter()
            .all(|source| index::is_valid_name(source.name) && names.insert(source.name))
        {
            return Err(Error::Name);
        }
        let mut number = [0; 4];
        random(&mut number)?;
        let mut id = [0; 12];
        id[..8].copy_from_slice(&time.to_be_bytes());
        id[8..].copy_from_slice(&number);
        let mut writer = Writer {
            archive: self,
            random,
            index: Vec::new(),
            index_blocks: Vec::new(),
            totals: Totals {
                time,
                ..Totals::default()
            },
            added: 0,
            skipped: Vec::new(),
            buffer: Zeroizing::new(vec![0; BLOCK]),
        };
        for source in sources {
            writer.folder(source.name.into(), source.path)?;
        }
        let report = writer.finish(CopyId(id))?;
        self.damaged.clear();
        Ok(report)
    }

    /// Copie dalla meno recente.
    pub fn copies(&self) -> Result<Vec<Copy>, Error> {
        let mut copies = Vec::new();
        for entry in fs::read_dir(self.root.join(COPIES))? {
            let name = entry?.file_name();
            let Some(id) = name.to_str().and_then(CopyId::parse) else {
                continue;
            };
            let content = match self.read_copy(id) {
                Ok((totals, _)) => Some(totals),
                Err(Error::Damaged) => None,
                Err(error) => return Err(error),
            };
            copies.push(Copy { id, content });
        }
        copies.sort_unstable_by_key(|copy| copy.id);
        Ok(copies)
    }

    /// Copie più vecchie di [`KEEP_FOR`], da eliminare. `now` è in secondi dal 1970.
    ///
    /// La più recente completa non scade mai: dopo mesi senza nuove copie, o con l'orologio sbagliato, resta sempre
    /// qualcosa da ripristinare. Non scadono nemmeno le copie illeggibili, di cui non si conosce la data.
    pub fn expired(&self, now: u64) -> Result<Vec<CopyId>, Error> {
        let copies = self.copies()?;
        let is_complete = |copy: &&Copy| copy.content.is_some_and(|content| content.skipped == 0);
        let latest = copies.iter().filter(is_complete).max_by_key(|copy| {
            let time = copy.content.map(|content| content.time);
            (time, copy.id)
        });
        // Senza una copia completa non si rinuncia a nulla.
        let Some(latest) = latest else {
            return Ok(Vec::new());
        };
        let is_expired = |copy: &&Copy| {
            let age = copy
                .content
                .map_or(0, |content| now.saturating_sub(content.time));
            copy.id != latest.id && age > KEEP_FOR.as_secs()
        };
        Ok(copies
            .iter()
            .filter(is_expired)
            .map(|copy| copy.id)
            .collect())
    }

    /// File e cartelle di una copia.
    pub fn entries(&self, copy: CopyId) -> Result<Vec<Entry>, Error> {
        let (_, blocks) = self.read_copy(copy)?;
        self.read_index(&blocks)
    }

    fn read_index(&self, blocks: &[BlockId]) -> Result<Vec<Entry>, Error> {
        let mut data = Zeroizing::new(Vec::new());
        for block in blocks {
            data.extend_from_slice(&self.read_block(*block)?);
        }
        index::decode(&data).ok_or(Error::Damaged)
    }

    /// Ripristina in `destination` tutta la copia, oppure solo il file o la cartella indicati da `path`.
    pub fn restore(
        &self,
        copy: CopyId,
        path: Option<&str>,
        destination: &Path,
        existing: Existing,
    ) -> Result<Restored, Error> {
        let is_chosen = |entry: &&Entry| {
            path.is_none_or(|path| {
                let rest = entry.path.strip_prefix(path);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        };
        let entries = self.entries(copy)?;
        let mut chosen = entries.iter().filter(is_chosen).peekable();
        if chosen.peek().is_none() && path.is_some() {
            return Err(Error::NotFound);
        }
        let mut result = Restored::default();
        for entry in chosen {
            let target = destination.join(&entry.path);
            let Kind::File { length } = entry.kind else {
                fs::create_dir_all(target)?;
                continue;
            };
            if existing == Existing::Keep && fs::symlink_metadata(&target).is_ok() {
                result.kept.push(entry.path.clone());
                continue;
            }
            let parent = target.parent().unwrap_or(destination);
            fs::create_dir_all(parent)?;
            let new = parent.join(RESTORING);
            match self.restore_file(entry, length, &new) {
                Ok(()) => fs::rename(new, target)?,
                Err(error) => {
                    fs::remove_file(new)?;
                    if !matches!(error, Error::Damaged) {
                        return Err(error);
                    }
                    result.damaged.push(entry.path.clone());
                    continue;
                }
            }
            result.files += 1;
            result.bytes += length;
        }
        Ok(result)
    }

    fn restore_file(&self, entry: &Entry, length: u64, path: &Path) -> Result<(), Error> {
        let mut file = File::create(path)?;
        let mut written = 0;
        for block in &entry.blocks {
            let content = self.read_block(*block)?;
            file.write_all(&content)?;
            written += content.len() as u64;
        }
        file.sync_all()?;
        if written == length {
            Ok(())
        } else {
            Err(Error::Damaged)
        }
    }

    /// Legge e controlla tutto. Le parti alterate si riscrivono con la prossima copia, se i file da
    /// copiare le contengono ancora.
    pub fn check(&mut self) -> Result<Check, Error> {
        let mut result = Check::default();
        let mut known = BTreeMap::new();
        for copy in self.copies()? {
            let entries = self.read_copy(copy.id).and_then(|(_, blocks)| {
                for block in &blocks {
                    self.check_block(*block, &mut known)?;
                }
                self.read_index(&blocks)
            });
            let entries = match entries {
                Ok(entries) => entries,
                Err(Error::Damaged) => {
                    result.copies.push(copy.id);
                    continue;
                }
                Err(error) => return Err(error),
            };
            for entry in entries {
                let mut is_intact = true;
                for block in &entry.blocks {
                    is_intact &= self.check_block(*block, &mut known)?;
                }
                if !is_intact {
                    result.files.push((copy.id, entry.path));
                }
            }
        }
        result.blocks = known.values().filter(|is_intact| **is_intact).count() as u64;
        let damaged = known.into_iter().filter(|(_, is_intact)| !is_intact);
        self.damaged = damaged.map(|(block, _)| block).collect();
        Ok(result)
    }

    /// Ogni parte si legge una volta sola.
    fn check_block(
        &self,
        block: BlockId,
        known: &mut BTreeMap<BlockId, bool>,
    ) -> Result<bool, Error> {
        if let Some(is_intact) = known.get(&block) {
            return Ok(*is_intact);
        }
        let is_intact = match self.read_block(block) {
            Ok(_) => true,
            Err(Error::Damaged) => false,
            Err(error) => return Err(error),
        };
        known.insert(block, is_intact);
        Ok(is_intact)
    }

    /// Elimina una copia. Lo spazio si libera con [`Self::clean`].
    pub fn remove(&mut self, copy: CopyId) -> Result<(), Error> {
        match fs::remove_file(self.copy_path(copy)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Err(Error::NotFound),
            result => Ok(result?),
        }
    }

    /// Elimina le parti che nessuna copia usa più, e restituisce i byte liberati. Con una copia illeggibile
    /// non elimina nulla, perché non si sa che cosa usi.
    pub fn clean(&mut self) -> Result<u64, Error> {
        let mut used = BTreeSet::new();
        for copy in self.copies()? {
            let (_, blocks) = self.read_copy(copy.id)?;
            for entry in self.read_index(&blocks)? {
                used.extend(entry.blocks);
            }
            used.extend(blocks);
        }
        let mut freed = 0;
        for directory in fs::read_dir(self.root.join(BLOCKS))? {
            for file in fs::read_dir(directory?.path())? {
                let file = file?;
                let id = file.file_name().to_str().and_then(crypto::from_hex);
                let id = id.and_then(|id| id.try_into().ok()).map(BlockId);
                // I nomi che non sono di parti non appartengono all'archivio: restano.
                if id.is_some_and(|id| !used.contains(&id)) {
                    freed += file.metadata()?.len();
                    fs::remove_file(file.path())?;
                }
            }
        }
        Ok(freed)
    }

    fn copy_path(&self, copy: CopyId) -> PathBuf {
        self.root.join(COPIES).join(copy.to_string())
    }

    fn block_path(&self, block: BlockId) -> PathBuf {
        let name = crypto::to_hex(&block.0);
        self.root.join(BLOCKS).join(&name[..2]).join(name)
    }

    fn read_copy(&self, copy: CopyId) -> Result<(Totals, Vec<BlockId>), Error> {
        let data = match fs::read(self.copy_path(copy)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(Error::NotFound),
            data => data?,
        };
        let data = self.cipher.decrypt(Purpose::Copy, &copy.0, &data);
        let data = data.ok_or(Error::Damaged)?;
        let mut reader = Reader(&data);
        let mut number = || reader.take().map(u64::from_le_bytes).ok_or(Error::Damaged);
        let totals = Totals {
            time: number()?,
            files: number()?,
            bytes: number()?,
            skipped: number()?,
        };
        let blocks = reader.blocks().filter(|_| reader.0.is_empty());
        Ok((totals, blocks.ok_or(Error::Damaged)?))
    }

    fn read_block(&self, block: BlockId) -> Result<Zeroizing<Vec<u8>>, Error> {
        let data = match fs::read(self.block_path(block)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(Error::Damaged),
            data => data?,
        };
        let content = self.cipher.decrypt(Purpose::Block, &block.0, &data);
        content.ok_or(Error::Damaged)
    }

    /// Dopo un'interruzione il file c'è per intero o non c'è.
    fn write(&self, path: &Path, data: &[u8]) -> Result<(), Error> {
        let new = self.root.join(NEW);
        let mut file = File::create(&new)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(new, path)?;
        Ok(())
    }
}

impl Writer<'_, '_> {
    /// Copia una cartella e ciò che contiene. `path` è il percorso nella copia.
    fn folder(&mut self, path: String, source: &Path) -> Result<(), Error> {
        let names = fs::read_dir(source).and_then(|entries| {
            let names = entries.map(|entry| entry.map(|entry| entry.file_name()));
            names.collect::<Result<Vec<_>, _>>()
        });
        let mut names = match names {
            Ok(names) => names,
            Err(error) => {
                self.skip(path, error);
                return Ok(());
            }
        };
        names.sort_unstable();
        self.add(&Entry {
            path: path.clone(),
            kind: Kind::Folder,
            blocks: Vec::new(),
        })?;
        for name in names {
            let source = source.join(&name);
            let path = format!("{path}/{}", name.to_string_lossy());
            if name.to_str().is_none_or(|name| !index::is_valid_name(name)) {
                self.skip(path, io::Error::from(ErrorKind::InvalidFilename));
                continue;
            }
            // L'archivio può stare in una cartella copiata.
            if source == self.archive.root {
                continue;
            }
            match fs::symlink_metadata(&source) {
                Ok(data) if data.is_dir() => self.folder(path, &source)?,
                Ok(data) if data.is_file() => self.file(path, &source)?,
                // Collegamenti e simili.
                Ok(_) => self.skip(path, io::Error::from(ErrorKind::Unsupported)),
                Err(error) => self.skip(path, error),
            }
        }
        Ok(())
    }

    fn file(&mut self, path: String, source: &Path) -> Result<(), Error> {
        let mut file = match File::open(source) {
            Ok(file) => file,
            Err(error) => {
                self.skip(path, error);
                return Ok(());
            }
        };
        let mut blocks = Vec::new();
        let mut length = 0;
        let mut buffer = core::mem::take(&mut self.buffer);
        let result = loop {
            let count = match fill(&mut file, &mut buffer) {
                Ok(0) => break Ok(()),
                Ok(count) => count,
                Err(error) => break Err(error),
            };
            blocks.push(self.block(&buffer[..count])?);
            length += count as u64;
        };
        self.buffer = buffer;
        if let Err(error) = result {
            self.skip(path, error);
            return Ok(());
        }
        self.totals.files += 1;
        self.totals.bytes += length;
        self.add(&Entry {
            path,
            kind: Kind::File { length },
            blocks,
        })
    }

    fn skip(&mut self, path: String, error: io::Error) {
        self.totals.skipped += 1;
        self.skipped.push((path, error));
    }

    /// Conserva una parte, se manca.
    fn block(&mut self, content: &[u8]) -> Result<BlockId, Error> {
        let archive = self.archive;
        let id = archive.cipher.name(content);
        let path = archive.block_path(id);
        let length = (content.len() + OVERHEAD) as u64;
        let is_present = fs::metadata(&path).is_ok_and(|data| data.len() == length);
        if is_present && !archive.damaged.contains(&id) {
            return Ok(id);
        }
        let data = archive
            .cipher
            .encrypt(Purpose::Block, &id.0, content, self.random)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        archive.write(&path, &data)?;
        self.added += length;
        Ok(id)
    }

    fn add(&mut self, entry: &Entry) -> Result<(), Error> {
        entry.encode(&mut self.index);
        while self.index.len() >= BLOCK {
            let rest = self.index.split_off(BLOCK);
            let block = core::mem::replace(&mut self.index, rest);
            let block = self.block(&block)?;
            self.index_blocks.push(block);
        }
        Ok(())
    }

    /// Scrive l'elenco e poi la copia, che da quel momento esiste.
    fn finish(mut self, id: CopyId) -> Result<Report, Error> {
        let rest = core::mem::take(&mut self.index);
        if !rest.is_empty() {
            let block = self.block(&rest)?;
            self.index_blocks.push(block);
        }
        let Totals {
            time,
            files,
            bytes,
            skipped,
        } = self.totals;
        let mut data = Vec::new();
        for number in [time, files, bytes, skipped] {
            data.extend(number.to_le_bytes());
        }
        data.extend((self.index_blocks.len() as u32).to_le_bytes());
        for block in &self.index_blocks {
            data.extend(block.0);
        }
        let archive = self.archive;
        let data = archive
            .cipher
            .encrypt(Purpose::Copy, &id.0, &data, self.random)?;
        let path = archive.copy_path(id);
        archive.write(&path, &data)?;
        // Anche il nuovo nome deve essere sul disco, prima di dire che la copia è riuscita.
        File::open(path)?.sync_all()?;
        Ok(Report {
            id,
            totals: self.totals,
            added: self.added + data.len() as u64,
            skipped: self.skipped,
        })
    }
}

/// Legge fino a riempire `buffer` o alla fine del file.
fn fill(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut count = 0;
    while count < buffer.len() {
        match file.read(&mut buffer[count..]) {
            Ok(0) => break,
            Ok(read) => count += read,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(count)
}

struct Header {
    id: [u8; ARCHIVE],
    /// Chiave dei dati, cifrata con quella di recupero.
    key: Vec<u8>,
    /// Permette di riconoscere una chiave di accesso sbagliata.
    check: Vec<u8>,
}

impl Header {
    fn read(root: &Path) -> Result<Self, Error> {
        let text = match fs::read_to_string(root.join(HEADER)) {
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
                return Err(Error::Format);
            }
            text => text?,
        };
        let mut lines = text.lines();
        if lines.next() != Some(VERSION) {
            return Err(Error::Format);
        }
        let mut field = |name: &str| {
            let (found, value) = lines.next()?.split_once(' ')?;
            (found == name).then(|| crypto::from_hex(value))?
        };
        let mut read = || {
            Some(Self {
                id: field("archivio")?.try_into().ok()?,
                key: field("chiave")?,
                check: field("controllo")?,
            })
        };
        read().ok_or(Error::Damaged)
    }
}
