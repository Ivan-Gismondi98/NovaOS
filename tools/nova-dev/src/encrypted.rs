//! Disco dello scenario `disco-cifrato`: lo stesso di `volumi`, con il volume in un contenitore LUKS2.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::Path;

use nova_encrypted_volume::{Cost, EncryptedDisk, Header, LENGTH};
use nova_vfs::{Disk, DiskError, SECTOR};

use crate::volume::{DISK, FROM_LINUX, FROM_NOVA, NEIGHBOR, PATTERN, VOLUME};
use crate::{Error, disk, volume};

// Gli stessi valori sono in userland/nova-test-program, `encrypted.rs`: vanno cambiati insieme.
const PHRASE: &[u8] = "una frase di pr\u{f2}va".as_bytes();
const RECOVERY: &[u8] = b"RECUPERO-DI-PROVA";
/// Poco, perché QEMU è lento.
pub(crate) const COST: Cost = Cost {
    memory: 1024,
    passes: 1,
};

/// KiB per il calcolo della frase, al massimo: più di quanti ne usa l'installazione.
const MAX_MEMORY: u32 = 1 << 20;

struct Memory(Vec<u8>);

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        let part = self.0.get(start..start + target.len()).ok_or(DiskError)?;
        target.copy_from_slice(part);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        let part = self.0.get_mut(start..start + source.len());
        part.ok_or(DiskError)?.copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn open(mut disk: Memory, secret: &[u8]) -> Result<EncryptedDisk<Memory>, Error> {
    let name = |error| format!("volume cifrato: {error:?}");
    let header = Header::read(&mut disk).map_err(name)?;
    let key = header.unlock(&mut disk, secret, COST.memory);
    Ok(EncryptedDisk::new(disk, &header, &key.map_err(name)?).map_err(name)?)
}

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let content = volume::add_programs(directory, &[])?;
    let plain = directory.join("in-chiaro.img");
    let length = VOLUME.end - VOLUME.start;
    volume::format(&content, &plain, length - LENGTH)?;

    let mut partition = Memory(vec![0; length as usize]);
    let secrets = [PHRASE, RECOVERY];
    let mut random = File::open("/dev/urandom")?;
    nova_encrypted_volume::format(&mut partition, &secrets, COST, |data| {
        random.read_exact(data).map_err(|_| DiskError)
    })
    .map_err(|error| format!("volume cifrato: {error:?}"))?;
    let mut encrypted = open(partition, PHRASE)?;
    let written = encrypted.write(0, &fs::read(&plain)?);
    written.map_err(|_| "volume cifrato non scritto")?;
    fs::remove_file(plain)?;

    let disk = File::create(disk::path(directory, 0))?;
    disk.set_len(DISK)?;
    volume::write_table(&disk, 1, 0)?;
    disk.write_all_at(&encrypted.into_inner().0, VOLUME.start)?;
    let neighbor = vec![PATTERN; (NEIGHBOR.end - NEIGHBOR.start) as usize];
    disk.write_all_at(&neighbor, NEIGHBOR.start)?;
    Ok(())
}

/// Sul disco non si legge nulla dei file, e dopo averlo decifrato i file sono quelli attesi.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    let path = volume::extract_partition(directory)?;
    let data = fs::read(&path)?;
    for text in [FROM_LINUX, FROM_NOVA, "linux.txt", "ultimo.txt"] {
        let text = text.as_bytes();
        if data.windows(text.len()).any(|window| window == text) {
            return Err("un file del volume cifrato si legge nel disco".into());
        }
    }
    let mut encrypted = open(Memory(data), RECOVERY)?;
    let mut data = vec![0; encrypted.sectors() as usize * SECTOR];
    let read = encrypted.read(0, &mut data);
    read.map_err(|_| "volume cifrato non letto")?;
    fs::write(&path, data)?;
    volume::check_filesystem(&path)?;
    volume::expect_managed(&path)
}

/// Vero se la partizione si apre con questo segreto.
pub(crate) fn is_opened_by(path: &Path, secret: &str) -> Result<bool, Error> {
    let mut disk = RawFile(File::open(path)?);
    let name = |error| format!("dati cifrati: {error:?}");
    let header = Header::read(&mut disk).map_err(name)?;
    match header.unlock(&mut disk, secret.as_bytes(), MAX_MEMORY) {
        Ok(_) => Ok(true),
        Err(nova_encrypted_volume::Error::WrongSecret) => Ok(false),
        Err(error) => Err(name(error).into()),
    }
}

/// Il contenuto di una partizione cifrata.
pub(crate) fn decrypt<D: Disk>(mut disk: D, secret: &str) -> Result<EncryptedDisk<D>, Error> {
    let name = |error| format!("dati cifrati: {error:?}");
    let header = Header::read(&mut disk).map_err(name)?;
    let key = header.unlock(&mut disk, secret.as_bytes(), MAX_MEMORY);
    Ok(EncryptedDisk::new(disk, &header, &key.map_err(name)?).map_err(name)?)
}

/// Decifra una partizione in un file, che resta con lo stesso nome. Prima controlla che non vi si legga nessuno di questi
/// testi, e dopo che ci siano tutti.
pub(crate) fn reveal(path: &Path, secret: &str, texts: &[&str]) -> Result<(), Error> {
    const BLOCK: usize = 1 << 20;

    let find = |data: &[u8], found: &mut Vec<bool>| {
        for (text, found) in texts.iter().zip(found) {
            let text = text.as_bytes();
            *found = *found || data.windows(text.len()).any(|window| window == text);
        }
    };
    let disk = RawFile(File::open(path)?);
    let mut encrypted = decrypt(disk, secret)?;

    let source = File::open(path)?;
    let plain_path = path.with_extension("decifrato");
    let plain = File::create(&plain_path)?;
    plain.set_len(encrypted.sectors() * SECTOR as u64)?;
    let (mut before, mut after) = (vec![false; texts.len()], vec![false; texts.len()]);
    let mut block = vec![0; BLOCK];
    for start in (0..encrypted.sectors() * SECTOR as u64).step_by(BLOCK) {
        source.read_exact_at(&mut block, start + LENGTH)?;
        // Mai scritta: decifrarla darebbe dati a caso, e il file occuperebbe tutta la partizione.
        if block.iter().all(|byte| *byte == 0) {
            continue;
        }
        find(&block, &mut before);
        let read = encrypted.read(start / SECTOR as u64, &mut block);
        read.map_err(|_| "dati cifrati non letti")?;
        find(&block, &mut after);
        plain.write_all_at(&block, start)?;
    }
    if before.contains(&true) {
        return Err(format!("nel disco si legge in chiaro: {texts:?}, {before:?}").into());
    }
    if after.contains(&false) {
        return Err(format!("tra i dati decifrati manca: {texts:?}, {after:?}").into());
    }
    fs::rename(plain_path, path)?;
    Ok(())
}

struct RawFile(File);

impl Disk for RawFile {
    fn sectors(&self) -> u64 {
        self.0.metadata().map_or(0, |data| data.len()) / SECTOR as u64
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let read = self.0.read_exact_at(target, sector * SECTOR as u64);
        read.map_err(|_| DiskError)
    }

    fn write(&mut self, _sector: u64, _source: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}
